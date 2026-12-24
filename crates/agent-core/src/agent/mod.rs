pub mod history;
pub mod prompt;

use std::collections::BTreeMap;
use std::path::PathBuf;
use std::sync::Arc;
use std::time::Instant;

use futures_util::StreamExt;
use serde::Serialize;
use serde_json::{json, Value};
use tokio_util::sync::CancellationToken;
use uuid::Uuid;

use crate::attachment::Attachment;
use crate::config::Config;
use crate::context::{self, compress, estimate};
use crate::error::{Error, Result};
use crate::llm::{ChatRequest, LlmClient, StreamEvent};
use crate::memory::{format_recall_block, MemoryRecall, RecallRequest};
use crate::model::ResolvedModel;
use crate::runtime::SessionRuntime;
use crate::session::{CompactionRecord, Message, Role, Session, SessionView, ToolCall};
use crate::skills::Skill;
use crate::thinking::ThinkingSplitter;
use crate::tools::{ToolCtx, ToolOutputStream, ToolRegistry};

const CONTINUATION_PROMPT: &str = "[系统提示] 上一条 assistant 回复在网络中断时被截断。\
请从上一条回复停下的位置继续完成，不要重复已经输出的内容；如果正文已经结束，直接补充剩余结论。";

#[derive(Clone, Debug, Serialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum AgentEvent {
    RunStarted {
        session_id: Uuid,
    },
    SystemMessage {
        message: Message,
    },
    UserMessage {
        message: Message,
    },
    AssistantDelta {
        text: String,
    },
    ReasoningDelta {
        text: String,
    },
    AssistantMessage {
        message: Message,
    },
    ToolStarted {
        id: String,
        name: String,
        args: Value,
    },
    ToolOutputDelta {
        id: String,
        stream: ToolOutputStream,
        text: String,
    },
    ToolFinished {
        id: String,
        name: String,
        ok: bool,
        output: String,
        duration_ms: u64,
    },
    ContextCompacted {
        removed_messages: usize,
        summary_chars: usize,
    },
    Usage {
        prompt_tokens: u32,
        completion_tokens: u32,
        total_tokens: u32,
    },
    Notice {
        level: String,
        message: String,
    },
    TurnFinished {
        session: SessionView,
    },
    RunFinished {
        ok: bool,
        canceled: bool,
        error: Option<String>,
    },
}

#[derive(Clone, Debug, Default)]
pub struct TurnInput {
    pub user_text: Option<String>,
    pub attachments: Vec<Attachment>,
    /// 先于用户消息写入会话的系统消息（例如阅读器当前打开的 PDF）。
    pub system_notices: Vec<String>,
    pub retry: bool,
}

impl TurnInput {
    pub fn message(text: impl Into<String>) -> Self {
        Self {
            user_text: Some(text.into()),
            attachments: Vec::new(),
            system_notices: Vec::new(),
            retry: false,
        }
    }

    pub fn message_with_attachments(text: impl Into<String>, attachments: Vec<Attachment>) -> Self {
        Self {
            user_text: Some(text.into()),
            attachments,
            system_notices: Vec::new(),
            retry: false,
        }
    }

    pub fn with_system_notice(mut self, notice: impl Into<String>) -> Self {
        self.system_notices.push(notice.into());
        self
    }

    pub fn retry() -> Self {
        Self {
            user_text: None,
            attachments: Vec::new(),
            system_notices: Vec::new(),
            retry: true,
        }
    }
}

#[derive(Clone, Debug, Default)]
pub struct RunOutcome {
    pub canceled: bool,
    pub iterations: usize,
    pub error: Option<String>,
}

pub struct TurnSink {
    emit_fn: Box<dyn FnMut(AgentEvent) + Send>,
    persist_fn: Box<dyn FnMut(&Session) + Send>,
}

impl TurnSink {
    pub fn new(
        emit: impl FnMut(AgentEvent) + Send + 'static,
        persist: impl FnMut(&Session) + Send + 'static,
    ) -> Self {
        Self {
            emit_fn: Box::new(emit),
            persist_fn: Box::new(persist),
        }
    }

    pub fn emit(&mut self, event: AgentEvent) {
        (self.emit_fn)(event);
    }

    pub fn persist(&mut self, session: &Session) {
        (self.persist_fn)(session);
    }
}

#[derive(Clone)]
pub struct Agent {
    pub config: Config,
    pub model: ResolvedModel,
    pub llm: Arc<dyn LlmClient>,
    pub tools: ToolRegistry,
    pub skills: Vec<Skill>,
    pub runtime: Option<Arc<dyn SessionRuntime>>,
    pub memory: Option<Arc<dyn MemoryRecall>>,
}

#[derive(Default)]
struct ToolCallAccum {
    id: String,
    name: String,
    arguments: String,
}

impl Agent {
    pub fn new(
        config: Config,
        model: ResolvedModel,
        llm: Arc<dyn LlmClient>,
        tools: ToolRegistry,
        skills: Vec<Skill>,
    ) -> Self {
        Self {
            config,
            model,
            llm,
            tools,
            skills,
            runtime: None,
            memory: None,
        }
    }

    pub fn with_runtime(mut self, runtime: Arc<dyn SessionRuntime>) -> Self {
        self.runtime = Some(runtime);
        self
    }

    pub fn with_memory(mut self, memory: Arc<dyn MemoryRecall>) -> Self {
        self.memory = Some(memory);
        self
    }

    pub fn system_prompt(&self, session: &Session) -> String {
        let catalog = self
            .skills
            .iter()
            .filter(|skill| skill.enabled)
            .map(|skill| format!("- {}: {}", skill.name, skill.description))
            .collect::<Vec<_>>()
            .join("\n");
        prompt::build_system_prompt(
            &self.config,
            &session.workspace,
            &session.environment,
            &catalog,
        )
    }

    pub fn session_view(&self, session: &Session) -> SessionView {
        let system = self.system_prompt(session);
        let context = context::stats_for(
            session,
            &self.config,
            &self.model,
            &system,
            &self.tools.specs(),
        );
        session.view(
            Some(context),
            crate::model::ModelView::from_resolved(&self.model),
        )
    }

    fn tool_ctx(&self, session: &Session, cancel: &CancellationToken) -> ToolCtx {
        let workspace = std::path::PathBuf::from(&session.workspace);
        let (shell_launcher, shell_error) = match &self.runtime {
            Some(runtime) => match runtime.shell_launcher(&session.environment, &workspace) {
                Ok(launcher) => (launcher, None),
                Err(error) => (None, Some(error)),
            },
            None if !session.environment.is_native() => (
                None,
                Some("当前运行环境不支持会话所选的 PRoot 环境".to_string()),
            ),
            None => (None, None),
        };
        ToolCtx {
            workspace,
            cancel: cancel.clone(),
            shell_timeout_secs: self.config.agent.shell_timeout_secs,
            max_output_chars: self.config.agent.max_tool_output_chars,
            skills: self.skills.clone(),
            shell_launcher,
            shell_error,
            live_output: None,
        }
    }

    pub async fn run_turn(
        &self,
        session: &mut Session,
        input: TurnInput,
        sink: &mut TurnSink,
        cancel: CancellationToken,
    ) -> Result<RunOutcome> {
        let mut outcome = RunOutcome::default();
        sink.emit(AgentEvent::RunStarted {
            session_id: session.id,
        });

        if input.retry {
            let continue_partial = session.retry_prepare()?;
            if continue_partial {
                session.append_hidden_user(CONTINUATION_PROMPT);
            }
            sink.persist(session);
        } else if let Some(text) = input.user_text {
            if text.trim().is_empty() && input.attachments.is_empty() {
                return Err(Error::Config("消息不能为空".to_string()));
            }
            session.drop_incomplete_tail();
            for notice in input.system_notices {
                let message = session.append_system(notice);
                sink.emit(AgentEvent::SystemMessage { message });
            }
            let message = session.append_user_with_attachments(text, input.attachments);
            sink.persist(session);
            sink.emit(AgentEvent::UserMessage { message });
        } else {
            return Err(Error::Config("缺少用户消息".to_string()));
        }

        let mut recall_block = String::new();
        if self.config.memory.enabled && self.config.memory.auto_recall {
            if let Some(memory) = &self.memory {
                if let Some(query) = recall_query(
                    session,
                    self.config.memory.recall.recent_messages,
                    self.config.memory.recall.max_query_chars,
                ) {
                    let request = RecallRequest {
                        config: self.config.memory.clone(),
                        query,
                        current_session: Some(session.id),
                        workspace: Some(PathBuf::from(&session.workspace)),
                        exclude_current_session: true,
                    };
                    let recall = memory.recall(request);
                    tokio::pin!(recall);
                    let result = tokio::select! {
                        _ = cancel.cancelled() => {
                            outcome.canceled = true;
                            None
                        }
                        result = &mut recall => Some(result),
                    };
                    match result {
                        Some(Ok(outcome)) => {
                            recall_block = format_recall_block(
                                &outcome,
                                self.config.memory.recall.max_context_tokens,
                            );
                        }
                        Some(Err(error)) => {
                            sink.emit(AgentEvent::Notice {
                                level: "warn".to_string(),
                                message: format!("记忆检索失败，本轮不使用自动召回: {error}"),
                            });
                        }
                        None => {}
                    }
                }
            }
        }

        let mut completed = false;
        'turns: for iteration in 0..self.config.agent.max_iterations {
            if cancel.is_cancelled() {
                outcome.canceled = true;
                break;
            }
            outcome.iterations = iteration + 1;

            let base_system = self.system_prompt(session);
            let system = if recall_block.is_empty() {
                base_system
            } else {
                format!("{base_system}\n\n{recall_block}")
            };
            if let Err(error) = self
                .compact_if_needed(session, false, sink, &cancel, Some(&system))
                .await
            {
                if matches!(error, Error::Canceled) {
                    outcome.canceled = true;
                    break;
                }
                sink.emit(AgentEvent::Notice {
                    level: "warn".to_string(),
                    message: format!("上下文压缩失败: {error}"),
                });
            }

            let request = ChatRequest {
                model: self.model.model.clone(),
                messages: history::build_messages(session, &system, self.model.supports_images),
                tools: self.tools.specs(),
                temperature: self.model.temperature,
                max_tokens: self.model.max_output_tokens,
                reasoning_effort: self
                    .model
                    .reasoning_effort
                    .map(|effort| effort.as_str().to_string()),
                extra_body: self.model.extra_body.clone(),
                include_usage: self.model.include_usage,
                session_id: Some(session.id.to_string()),
            };
            let request_has_images = request.messages.iter().any(|message| message.has_images());

            session.stats.llm_calls += 1;
            let mut stream = self.llm.stream(request, cancel.clone());
            let mut text = String::new();
            let mut reasoning = String::new();
            let mut splitter = ThinkingSplitter::new(self.config.ui.thinking_tags);
            let mut tool_calls: BTreeMap<usize, ToolCallAccum> = BTreeMap::new();
            let mut stream_error: Option<Error> = None;

            loop {
                let item = tokio::select! {
                    _ = cancel.cancelled() => {
                        outcome.canceled = true;
                        break;
                    }
                    item = stream.next() => item,
                };
                let Some(item) = item else { break };
                match item {
                    Err(Error::Canceled) => {
                        outcome.canceled = true;
                        break;
                    }
                    Err(error) => {
                        stream_error = Some(error);
                        break;
                    }
                    Ok(StreamEvent::Text(delta)) => {
                        let (visible, thinking) = splitter.push(&delta);
                        if !visible.is_empty() {
                            text.push_str(&visible);
                            sink.emit(AgentEvent::AssistantDelta { text: visible });
                        }
                        if !thinking.is_empty() {
                            reasoning.push_str(&thinking);
                            sink.emit(AgentEvent::ReasoningDelta { text: thinking });
                        }
                    }
                    Ok(StreamEvent::Reasoning(delta)) => {
                        reasoning.push_str(&delta);
                        sink.emit(AgentEvent::ReasoningDelta { text: delta });
                    }
                    Ok(StreamEvent::ToolCallDelta {
                        index,
                        id,
                        name,
                        arguments,
                    }) => {
                        let accum = tool_calls.entry(index).or_default();
                        if let Some(id) = id {
                            accum.id = id;
                        }
                        if let Some(name) = name {
                            accum.name = name;
                        }
                        if let Some(arguments) = arguments {
                            accum.arguments.push_str(&arguments);
                        }
                    }
                    Ok(StreamEvent::Usage(usage)) => {
                        session.stats.prompt_tokens_total += usage.prompt_tokens as u64;
                        session.stats.completion_tokens_total += usage.completion_tokens as u64;
                        session.stats.last_prompt_tokens = Some(usage.prompt_tokens);
                        session.stats.last_completion_tokens = Some(usage.completion_tokens);
                        sink.emit(AgentEvent::Usage {
                            prompt_tokens: usage.prompt_tokens,
                            completion_tokens: usage.completion_tokens,
                            total_tokens: usage.total_tokens,
                        });
                    }
                    Ok(StreamEvent::Finish(_)) => {}
                    Ok(StreamEvent::Done) => {}
                }
            }

            let (visible_tail, reasoning_tail) = splitter.finish();
            if !visible_tail.is_empty() {
                text.push_str(&visible_tail);
                sink.emit(AgentEvent::AssistantDelta { text: visible_tail });
            }
            if !reasoning_tail.is_empty() {
                reasoning.push_str(&reasoning_tail);
                sink.emit(AgentEvent::ReasoningDelta {
                    text: reasoning_tail,
                });
            }

            if let Some(error) = stream_error {
                if request_has_images {
                    if let Error::Api { status, .. } = &error {
                        if matches!(*status, 400 | 413 | 415 | 422) {
                            sink.emit(AgentEvent::Notice {
                                level: "error".to_string(),
                                message: "本次请求包含直接附加的图片。若 Provider 提示内容格式错误，请确认该模型支持图片输入（设置 → 模型 → 支持图片输入），或移除图片附件后重试。"
                                    .to_string(),
                            });
                        }
                    }
                }
                if !text.is_empty() {
                    session.append_interrupted_assistant(text, non_empty(reasoning));
                }
                sink.persist(session);
                sink.emit(AgentEvent::Notice {
                    level: "error".to_string(),
                    message: error.to_string(),
                });
                sink.emit(AgentEvent::TurnFinished {
                    session: self.session_view(session),
                });
                return Err(error);
            }

            if outcome.canceled {
                if !text.is_empty() {
                    session.append_assistant(text, non_empty(reasoning), Vec::new());
                }
                break;
            }

            let calls: Vec<ToolCall> = tool_calls
                .into_iter()
                .filter(|(_, accum)| !accum.name.is_empty())
                .map(|(index, accum)| ToolCall {
                    id: if accum.id.is_empty() {
                        format!("call_{iteration}_{index}")
                    } else {
                        accum.id
                    },
                    name: accum.name,
                    arguments: if accum.arguments.trim().is_empty() {
                        "{}".to_string()
                    } else {
                        accum.arguments
                    },
                })
                .collect();

            if text.trim().is_empty() && calls.is_empty() {
                sink.emit(AgentEvent::Notice {
                    level: "warn".to_string(),
                    message: "模型返回了空响应".to_string(),
                });
                break 'turns;
            }

            let assistant = session.append_assistant(text, non_empty(reasoning), calls.clone());
            sink.persist(session);
            sink.emit(AgentEvent::AssistantMessage { message: assistant });

            if calls.is_empty() {
                completed = true;
                break 'turns;
            }

            for call in calls {
                if cancel.is_cancelled() {
                    outcome.canceled = true;
                    break 'turns;
                }
                let args: Value = serde_json::from_str(&call.arguments)
                    .unwrap_or_else(|_| json!({ "raw": call.arguments }));
                sink.emit(AgentEvent::ToolStarted {
                    id: call.id.clone(),
                    name: call.name.clone(),
                    args: args.clone(),
                });
                let started = Instant::now();
                session.stats.tool_calls += 1;
                let mut ctx = self.tool_ctx(session, &cancel);
                let (live_output, mut live_output_rx) = tokio::sync::mpsc::unbounded_channel();
                ctx.live_output = Some(live_output);
                let tool_future = self.tools.call(&call.name, args, &ctx);
                tokio::pin!(tool_future);
                let output = loop {
                    tokio::select! {
                        output = &mut tool_future => break output,
                        Some(chunk) = live_output_rx.recv() => {
                            if !chunk.text.is_empty() {
                                sink.emit(AgentEvent::ToolOutputDelta {
                                    id: call.id.clone(),
                                    stream: chunk.stream,
                                    text: chunk.text,
                                });
                            }
                        }
                    }
                };
                while let Ok(chunk) = live_output_rx.try_recv() {
                    if !chunk.text.is_empty() {
                        sink.emit(AgentEvent::ToolOutputDelta {
                            id: call.id.clone(),
                            stream: chunk.stream,
                            text: chunk.text,
                        });
                    }
                }
                let duration_ms = started.elapsed().as_millis() as u64;
                session.append_tool_with_attachments(
                    &call.id,
                    output.content.clone(),
                    output.is_error,
                    output.attachments,
                );
                sink.persist(session);
                sink.emit(AgentEvent::ToolFinished {
                    id: call.id.clone(),
                    name: call.name.clone(),
                    ok: !output.is_error,
                    output: output.content,
                    duration_ms,
                });
            }
        }

        if !completed && !outcome.canceled {
            sink.emit(AgentEvent::Notice {
                level: "warn".to_string(),
                message: format!(
                    "达到最大工具调用轮数（{}）",
                    self.config.agent.max_iterations
                ),
            });
        }

        sink.persist(session);
        sink.emit(AgentEvent::TurnFinished {
            session: self.session_view(session),
        });
        Ok(outcome)
    }

    pub async fn compact(
        &self,
        session: &mut Session,
        force: bool,
        sink: &mut TurnSink,
        cancel: CancellationToken,
    ) -> Result<bool> {
        self.compact_if_needed(session, force, sink, &cancel, None).await
    }

    async fn compact_if_needed(
        &self,
        session: &mut Session,
        force: bool,
        sink: &mut TurnSink,
        cancel: &CancellationToken,
        system_override: Option<&str>,
    ) -> Result<bool> {
        let mut compacted = false;
        for attempt in 0..2 {
            let system = system_override
                .map(str::to_string)
                .unwrap_or_else(|| self.system_prompt(session));
            let specs = self.tools.specs();
            let estimated = estimate::estimate_request(
                &system,
                session.summary.as_deref(),
                &session.messages,
                &specs,
                self.model.supports_images,
            );
            let must_compact = if attempt == 0 && force {
                true
            } else {
                compress::should_compact(estimated, &self.config, &self.model)
            };
            if !must_compact {
                break;
            }
            let Some(cut) =
                compress::pick_cut(&session.messages, self.config.context.keep_recent_messages)
            else {
                if !compacted {
                    sink.emit(AgentEvent::Notice {
                        level: "info".to_string(),
                        message: "消息太少，无需压缩".to_string(),
                    });
                }
                break;
            };
            let transcript = compress::transcript(
                &session.messages[..cut],
                session.summary.as_deref(),
                3000,
                60_000,
            );
            let mut request = compress::compression_request(&self.config, &self.model, &transcript);
            request.session_id = Some(session.id.to_string());
            if cancel.is_cancelled() {
                return Err(Error::Canceled);
            }
            let summary = match self.llm.complete(request).await {
                Ok(completion) => {
                    if let Some(usage) = completion.usage {
                        session.stats.compaction_tokens +=
                            usage.prompt_tokens as u64 + usage.completion_tokens as u64;
                        session.stats.prompt_tokens_total += usage.prompt_tokens as u64;
                        session.stats.completion_tokens_total += usage.completion_tokens as u64;
                    }
                    let content = completion.content.trim().to_string();
                    if content.is_empty() {
                        failure_summary(cut)
                    } else {
                        content
                    }
                }
                Err(Error::Canceled) => return Err(Error::Canceled),
                Err(error) => {
                    sink.emit(AgentEvent::Notice {
                        level: "warn".to_string(),
                        message: format!("总结历史失败，使用占位摘要: {error}"),
                    });
                    failure_summary(cut)
                }
            };
            let summary_chars = summary.chars().count();
            session.summary = Some(summary);
            session.messages.drain(..cut);
            session.compactions.push(CompactionRecord {
                at: chrono::Utc::now(),
                removed_messages: cut,
                summary_chars,
            });
            session.stats.compactions += 1;
            session.touch();
            compacted = true;
            sink.persist(session);
            sink.emit(AgentEvent::ContextCompacted {
                removed_messages: cut,
                summary_chars,
            });
        }
        Ok(compacted)
    }
}

fn failure_summary(removed: usize) -> String {
    format!("（较早的 {removed} 条消息因总结失败被省略）")
}

fn non_empty(text: String) -> Option<String> {
    if text.trim().is_empty() {
        None
    } else {
        Some(text)
    }
}

fn recall_query(session: &Session, recent: usize, max_chars: usize) -> Option<String> {
    let mut parts: Vec<&str> = session
        .messages
        .iter()
        .rev()
        .filter(|message| {
            !message.hidden
                && matches!(message.role, Role::User | Role::Assistant)
                && !message.content.trim().is_empty()
        })
        .take(recent.max(1))
        .map(|message| message.content.as_str())
        .collect();
    parts.reverse();
    let query = parts.join("\n");
    let query = query.trim();
    if query.is_empty() {
        return None;
    }
    let chars: Vec<char> = query.chars().collect();
    if chars.len() > max_chars {
        Some(chars.into_iter().take(max_chars).collect())
    } else {
        Some(query.to_string())
    }
}

#[cfg(test)]
mod tests {
    use std::sync::Mutex;

    use futures_util::future::BoxFuture;
    use futures_util::stream::{self, BoxStream};

    use super::*;
    use crate::llm::{Completion, ToolSpec};
    use crate::memory::{MemoryHit, MemorySource, RecallOutcome};
    use crate::tools::{Tool, ToolOutput, ToolOutputChunk, ToolOutputStream};

    enum MockStep {
        Events(Vec<StreamEvent>),
        EventsThenError(Vec<StreamEvent>),
        Error,
    }

    #[derive(Clone, Default)]
    struct MockLlm {
        steps: Arc<Mutex<Vec<MockStep>>>,
        summary: Arc<Mutex<String>>,
        requests: Arc<Mutex<Vec<ChatRequest>>>,
    }

    impl MockLlm {
        fn new(steps: Vec<MockStep>) -> Self {
            Self {
                steps: Arc::new(Mutex::new(steps)),
                summary: Arc::new(Mutex::new("总结后的历史".to_string())),
                requests: Arc::new(Mutex::new(Vec::new())),
            }
        }
    }

    impl LlmClient for MockLlm {
        fn stream(
            &self,
            request: ChatRequest,
            _cancel: CancellationToken,
        ) -> BoxStream<'static, Result<StreamEvent>> {
            if let Ok(mut requests) = self.requests.lock() {
                requests.push(request);
            }
            let step = {
                let mut steps = self.steps.lock().unwrap();
                if steps.is_empty() {
                    None
                } else {
                    Some(steps.remove(0))
                }
            };
            match step {
                Some(MockStep::Events(events)) => {
                    Box::pin(stream::iter(events.into_iter().map(Ok)))
                }
                Some(MockStep::EventsThenError(events)) => {
                    let mut items: Vec<Result<StreamEvent>> = events.into_iter().map(Ok).collect();
                    items.push(Err(Error::Api {
                        status: 500,
                        message: "mock failure".to_string(),
                    }));
                    Box::pin(stream::iter(items))
                }
                Some(MockStep::Error) => Box::pin(stream::once(async {
                    Err(Error::Api {
                        status: 500,
                        message: "mock failure".to_string(),
                    })
                })),
                None => Box::pin(stream::iter(Vec::new())),
            }
        }

        fn complete(&self, _request: ChatRequest) -> BoxFuture<'static, Result<Completion>> {
            let summary = self.summary.lock().unwrap().clone();
            Box::pin(async move {
                Ok(Completion {
                    content: summary,
                    usage: None,
                })
            })
        }
    }

    struct EchoTool;

    struct FixedMemory {
        fail: bool,
    }

    #[async_trait::async_trait]
    impl MemoryRecall for FixedMemory {
        async fn recall(&self, _request: RecallRequest) -> Result<RecallOutcome> {
            if self.fail {
                return Err(Error::Memory("mock memory failure".to_string()));
            }
            Ok(RecallOutcome {
                chat: vec![MemoryHit {
                    source: MemorySource::Chat,
                    score: 0.9,
                    text: "remembered fact".to_string(),
                    session_id: Some(Uuid::new_v4()),
                    session_title: Some("old session".to_string()),
                    message_id: None,
                    role: Some("user".to_string()),
                    created_at: None,
                    path: None,
                    unit: None,
                }],
                workspace: Vec::new(),
            })
        }
    }

    #[async_trait::async_trait]
    impl Tool for EchoTool {
        fn spec(&self) -> ToolSpec {
            ToolSpec {
                name: "echo".to_string(),
                description: "echo".to_string(),
                parameters: json!({"type": "object"}),
            }
        }

        async fn call(&self, args: Value, _ctx: &ToolCtx) -> ToolOutput {
            ToolOutput::ok(format!("echoed {args}"))
        }
    }

    struct StreamingTool;

    struct ImageTool {
        path: String,
    }

    #[async_trait::async_trait]
    impl Tool for ImageTool {
        fn spec(&self) -> ToolSpec {
            ToolSpec {
                name: "read_image".to_string(),
                description: "read image".to_string(),
                parameters: json!({"type": "object"}),
            }
        }

        async fn call(&self, _args: Value, _ctx: &ToolCtx) -> ToolOutput {
            ToolOutput::ok_with_attachments(
                "已读取图片",
                vec![crate::attachment::Attachment {
                    id: "image-1".to_string(),
                    name: "shot.png".to_string(),
                    path: self.path.clone(),
                    mime: "image/png".to_string(),
                    size: 8,
                    kind: "image".to_string(),
                }],
            )
        }
    }

    #[async_trait::async_trait]
    impl Tool for StreamingTool {
        fn spec(&self) -> ToolSpec {
            ToolSpec {
                name: "stream".to_string(),
                description: "stream".to_string(),
                parameters: json!({"type": "object"}),
            }
        }

        async fn call(&self, _args: Value, ctx: &ToolCtx) -> ToolOutput {
            let sender = ctx.live_output.as_ref().expect("live output sender");
            sender
                .send(ToolOutputChunk {
                    stream: ToolOutputStream::Stdout,
                    text: "first ".to_string(),
                })
                .unwrap();
            sender
                .send(ToolOutputChunk {
                    stream: ToolOutputStream::Stderr,
                    text: "second".to_string(),
                })
                .unwrap();
            ToolOutput::ok("finished")
        }
    }

    fn config() -> Config {
        let mut config = Config::default();
        config.providers[0].base_url = "http://localhost".to_string();
        config.providers[0].models[0].model = "mock".to_string();
        config
    }

    fn agent_with(llm: MockLlm, tools: Vec<Arc<dyn Tool>>) -> Agent {
        let config = config();
        let model = config.resolve_model(&config.default_selection().unwrap()).unwrap();
        Agent::new(
            config,
            model,
            Arc::new(llm),
            ToolRegistry::new(tools),
            Vec::new(),
        )
    }

    fn sink() -> (TurnSink, Arc<Mutex<Vec<AgentEvent>>>) {
        let events = Arc::new(Mutex::new(Vec::new()));
        let events_clone = events.clone();
        let sink = TurnSink::new(
            move |event| events_clone.lock().unwrap().push(event),
            |_| {},
        );
        (sink, events)
    }

    fn workspace() -> String {
        std::env::temp_dir().to_string_lossy().to_string()
    }

    #[tokio::test]
    async fn runs_plain_text_turn() {
        let llm = MockLlm::new(vec![MockStep::Events(vec![
            StreamEvent::Text("hello".to_string()),
            StreamEvent::Usage(crate::llm::Usage {
                prompt_tokens: 10,
                completion_tokens: 2,
                total_tokens: 12,
                reasoning_tokens: 0,
            }),
            StreamEvent::Done,
        ])]);
        let mut agent = agent_with(llm, Vec::new());
        let mut session = Session::new(workspace());
        let (mut sink, events) = sink();
        let outcome = agent
            .run_turn(
                &mut session,
                TurnInput::message("hi"),
                &mut sink,
                CancellationToken::new(),
            )
            .await
            .unwrap();
        assert!(!outcome.canceled);
        assert_eq!(session.messages.len(), 2);
        assert_eq!(session.messages[1].content, "hello");
        assert_eq!(session.stats.prompt_tokens_total, 10);
        assert_eq!(session.stats.last_completion_tokens, Some(2));
        let events = events.lock().unwrap();
        assert!(events
            .iter()
            .any(|event| matches!(event, AgentEvent::Usage { .. })));
        assert!(events
            .iter()
            .any(|event| matches!(event, AgentEvent::TurnFinished { .. })));
    }

    #[tokio::test]
    async fn injects_auto_recall_without_persisting_it() {
        let llm = MockLlm::new(vec![MockStep::Events(vec![
            StreamEvent::Text("answer".to_string()),
            StreamEvent::Done,
        ])]);
        let requests = llm.requests.clone();
        let mut agent = agent_with(llm, Vec::new())
            .with_memory(Arc::new(FixedMemory { fail: false }));
        agent.config.memory.enabled = true;
        agent.config.memory.auto_recall = true;
        let mut session = Session::new(workspace());
        let (mut sink, _) = sink();
        agent
            .run_turn(
                &mut session,
                TurnInput::message("what did we discuss?"),
                &mut sink,
                CancellationToken::new(),
            )
            .await
            .unwrap();
        assert_eq!(session.messages.len(), 2);
        let requests = requests.lock().unwrap();
        let system = requests[0].messages[0].content.as_text().unwrap();
        assert!(system.contains("## 相关记忆与资料（自动召回）"));
        assert!(system.contains("remembered fact"));
        assert!(!session
            .messages
            .iter()
            .any(|message| message.content.contains("remembered fact")));
    }

    #[tokio::test]
    async fn recall_failure_warns_but_does_not_fail_the_turn() {
        let llm = MockLlm::new(vec![MockStep::Events(vec![
            StreamEvent::Text("still works".to_string()),
            StreamEvent::Done,
        ])]);
        let mut agent = agent_with(llm, Vec::new()).with_memory(Arc::new(FixedMemory { fail: true }));
        agent.config.memory.enabled = true;
        agent.config.memory.auto_recall = true;
        let mut session = Session::new(workspace());
        let (mut sink, events) = sink();
        let outcome = agent
            .run_turn(
                &mut session,
                TurnInput::message("hello"),
                &mut sink,
                CancellationToken::new(),
            )
            .await
            .unwrap();
        assert!(!outcome.canceled);
        assert!(session
            .messages
            .iter()
            .any(|message| message.content == "still works"));
        assert!(events.lock().unwrap().iter().any(|event| matches!(
            event,
            AgentEvent::Notice { level, message }
                if level == "warn" && message.contains("记忆检索失败")
        )));
    }

    #[tokio::test]
    async fn system_notice_precedes_user_message() {
        let llm = MockLlm::new(Vec::new());
        let agent = agent_with(llm, Vec::new());
        let mut session = Session::new(workspace());
        let (mut sink, events) = sink();
        agent
            .run_turn(
                &mut session,
                TurnInput::message("看看这篇论文").with_system_notice("阅读器打开了论文"),
                &mut sink,
                CancellationToken::new(),
            )
            .await
            .unwrap();
        assert_eq!(session.messages.len(), 2);
        assert_eq!(session.messages[0].role, crate::session::Role::System);
        assert_eq!(session.messages[0].content, "阅读器打开了论文");
        assert_eq!(session.messages[1].role, crate::session::Role::User);
        let events = events.lock().unwrap();
        let system_index = events
            .iter()
            .position(|event| matches!(event, AgentEvent::SystemMessage { .. }))
            .expect("system message event");
        let user_index = events
            .iter()
            .position(|event| matches!(event, AgentEvent::UserMessage { .. }))
            .expect("user message event");
        assert!(system_index < user_index);
    }

    #[tokio::test]
    async fn executes_tool_calls() {
        let llm = MockLlm::new(vec![
            MockStep::Events(vec![
                StreamEvent::ToolCallDelta {
                    index: 0,
                    id: Some("call_1".to_string()),
                    name: Some("echo".to_string()),
                    arguments: Some("{\"x\":1}".to_string()),
                },
                StreamEvent::Finish("tool_calls".to_string()),
                StreamEvent::Done,
            ]),
            MockStep::Events(vec![
                StreamEvent::Text("done".to_string()),
                StreamEvent::Done,
            ]),
        ]);
        let mut agent = agent_with(llm, vec![Arc::new(EchoTool)]);
        let mut session = Session::new(workspace());
        let (mut sink, events) = sink();
        agent
            .run_turn(
                &mut session,
                TurnInput::message("go"),
                &mut sink,
                CancellationToken::new(),
            )
            .await
            .unwrap();
        assert_eq!(session.messages.len(), 4);
        assert_eq!(session.messages[1].tool_calls.len(), 1);
        assert_eq!(session.messages[2].tool_call_id.as_deref(), Some("call_1"));
        assert!(session.messages[2].content.contains("echoed"));
        let events = events.lock().unwrap();
        assert!(events
            .iter()
            .any(|event| matches!(event, AgentEvent::ToolFinished { ok: true, .. })));
    }

    #[tokio::test]
    async fn persists_tool_image_attachments_and_sends_them_next_request() {
        let dir =
            std::env::temp_dir().join(format!("minagent-agent-image-{}", Uuid::new_v4()));
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("shot.png");
        std::fs::write(&path, b"fake-png").unwrap();
        let llm = MockLlm::new(vec![
            MockStep::Events(vec![
                StreamEvent::ToolCallDelta {
                    index: 0,
                    id: Some("call_img".to_string()),
                    name: Some("read_image".to_string()),
                    arguments: Some("{\"path\":\"shot.png\"}".to_string()),
                },
                StreamEvent::Finish("tool_calls".to_string()),
                StreamEvent::Done,
            ]),
            MockStep::Events(vec![
                StreamEvent::Text("看到了".to_string()),
                StreamEvent::Done,
            ]),
        ]);
        let requests = llm.requests.clone();
        let mut agent = agent_with(
            llm,
            vec![Arc::new(ImageTool {
                path: path.to_string_lossy().to_string(),
            })],
        );
        agent.model.supports_images = true;
        let mut session = Session::new(workspace());
        let (mut sink, _) = sink();
        agent
            .run_turn(
                &mut session,
                TurnInput::message("看看这张图"),
                &mut sink,
                CancellationToken::new(),
            )
            .await
            .unwrap();
        assert_eq!(session.messages.len(), 4);
        assert_eq!(session.messages[2].role, crate::session::Role::Tool);
        assert_eq!(session.messages[2].attachments.len(), 1);
        assert_eq!(session.messages[2].attachments[0].name, "shot.png");

        let requests = requests.lock().unwrap();
        assert_eq!(requests.len(), 2);
        let second = &requests[1].messages;
        assert!(second.iter().any(|message| {
            message.role == "user" && message.has_images()
        }));
        std::fs::remove_dir_all(&dir).ok();
    }

    #[tokio::test]
    async fn forwards_live_tool_output_before_finish() {
        let llm = MockLlm::new(vec![
            MockStep::Events(vec![
                StreamEvent::ToolCallDelta {
                    index: 0,
                    id: Some("call_stream".to_string()),
                    name: Some("stream".to_string()),
                    arguments: Some("{}".to_string()),
                },
                StreamEvent::Finish("tool_calls".to_string()),
                StreamEvent::Done,
            ]),
            MockStep::Events(vec![
                StreamEvent::Text("done".to_string()),
                StreamEvent::Done,
            ]),
        ]);
        let mut agent = agent_with(llm, vec![Arc::new(StreamingTool)]);
        let mut session = Session::new(workspace());
        let (mut sink, events) = sink();
        agent
            .run_turn(
                &mut session,
                TurnInput::message("go"),
                &mut sink,
                CancellationToken::new(),
            )
            .await
            .unwrap();

        let events = events.lock().unwrap();
        let first = events
            .iter()
            .position(|event| {
                matches!(
                    event,
                    AgentEvent::ToolOutputDelta {
                        text,
                        stream: ToolOutputStream::Stdout,
                        ..
                    } if text == "first "
                )
            })
            .expect("stdout delta");
        let second = events
            .iter()
            .position(|event| {
                matches!(
                    event,
                    AgentEvent::ToolOutputDelta {
                        text,
                        stream: ToolOutputStream::Stderr,
                        ..
                    } if text == "second"
                )
            })
            .expect("stderr delta");
        let finished = events
            .iter()
            .position(|event| {
                matches!(
                    event,
                    AgentEvent::ToolFinished { name, output, .. }
                        if name == "stream" && output == "finished"
                )
            })
            .expect("tool finished");
        assert!(first < second);
        assert!(second < finished);
        assert_eq!(session.messages[2].content, "finished");
    }

    #[tokio::test]
    async fn extracts_thinking_tags() {
        let llm = MockLlm::new(vec![MockStep::Events(vec![
            StreamEvent::Text("<thinking>secret</thinking>visible".to_string()),
            StreamEvent::Done,
        ])]);
        let mut agent = agent_with(llm, Vec::new());
        let mut session = Session::new(workspace());
        let (mut sink, events) = sink();
        agent
            .run_turn(
                &mut session,
                TurnInput::message("hi"),
                &mut sink,
                CancellationToken::new(),
            )
            .await
            .unwrap();
        assert_eq!(session.messages[1].content, "visible");
        assert_eq!(session.messages[1].reasoning.as_deref(), Some("secret"));
        assert!(events
            .lock()
            .unwrap()
            .iter()
            .any(|event| matches!(event, AgentEvent::ReasoningDelta { .. })));
    }

    #[tokio::test]
    async fn handles_stream_errors_without_losing_partial_text() {
        let llm = MockLlm::new(vec![MockStep::EventsThenError(vec![StreamEvent::Text(
            "partial".to_string(),
        )])]);
        let mut agent = agent_with(llm, Vec::new());
        let mut session = Session::new(workspace());
        let (mut sink, events) = sink();
        let result = agent
            .run_turn(
                &mut session,
                TurnInput::message("hi"),
                &mut sink,
                CancellationToken::new(),
            )
            .await;
        assert!(result.is_err());
        assert_eq!(session.messages.len(), 2);
        assert_eq!(session.messages[1].content, "partial");
        assert!(session.messages[1].interrupted);
        assert!(events
            .lock()
            .unwrap()
            .iter()
            .any(|event| matches!(event, AgentEvent::Notice { level, .. } if level == "error")));
    }

    #[tokio::test]
    async fn retry_continues_interrupted_assistant() {
        let llm = MockLlm::new(vec![
            MockStep::EventsThenError(vec![StreamEvent::Text("前半".to_string())]),
            MockStep::Events(vec![
                StreamEvent::Text("后半".to_string()),
                StreamEvent::Done,
            ]),
        ]);
        let mut agent = agent_with(llm, Vec::new());
        let mut session = Session::new(workspace());
        let (mut sink, _) = sink();
        let result = agent
            .run_turn(
                &mut session,
                TurnInput::message("hi"),
                &mut sink,
                CancellationToken::new(),
            )
            .await;
        assert!(result.is_err());
        assert_eq!(session.messages.len(), 2);
        assert_eq!(session.messages[1].content, "前半");
        assert!(session.messages[1].interrupted);

        let outcome = agent
            .run_turn(
                &mut session,
                TurnInput::retry(),
                &mut sink,
                CancellationToken::new(),
            )
            .await
            .unwrap();
        assert!(!outcome.canceled);
        assert_eq!(session.messages.len(), 4);
        assert_eq!(session.messages[1].role, crate::session::Role::Assistant);
        assert_eq!(session.messages[1].content, "前半");
        assert!(!session.messages[1].interrupted);
        assert_eq!(session.messages[2].role, crate::session::Role::User);
        assert!(session.messages[2].hidden);
        assert!(session.messages[2].content.contains("继续"));
        assert_eq!(session.messages[3].content, "后半");
        assert_eq!(
            session
                .messages
                .iter()
                .filter(|message| message.role == crate::session::Role::User && !message.hidden)
                .count(),
            1
        );
    }

    #[tokio::test]
    async fn retry_resumes_from_completed_tool_round() {
        let llm = MockLlm::new(vec![
            MockStep::Events(vec![
                StreamEvent::ToolCallDelta {
                    index: 0,
                    id: Some("call_1".to_string()),
                    name: Some("echo".to_string()),
                    arguments: Some("{\"x\":1}".to_string()),
                },
                StreamEvent::Done,
            ]),
            MockStep::Error,
            MockStep::Events(vec![
                StreamEvent::Text("final".to_string()),
                StreamEvent::Done,
            ]),
        ]);
        let mut agent = agent_with(llm, vec![Arc::new(EchoTool)]);
        let mut session = Session::new(workspace());
        let (mut sink, _) = sink();
        let result = agent
            .run_turn(
                &mut session,
                TurnInput::message("go"),
                &mut sink,
                CancellationToken::new(),
            )
            .await;
        assert!(result.is_err());
        assert_eq!(session.messages.len(), 3);
        assert_eq!(session.stats.tool_calls, 1);
        assert_eq!(session.messages[2].role, crate::session::Role::Tool);

        let outcome = agent
            .run_turn(
                &mut session,
                TurnInput::retry(),
                &mut sink,
                CancellationToken::new(),
            )
            .await
            .unwrap();
        assert!(!outcome.canceled);
        assert_eq!(session.messages.len(), 4);
        assert_eq!(session.messages[3].content, "final");
        assert_eq!(session.stats.tool_calls, 1);
        assert_eq!(
            session
                .messages
                .iter()
                .filter(|message| message.role == crate::session::Role::Tool)
                .count(),
            1
        );
        assert_eq!(
            session
                .messages
                .iter()
                .filter(|message| message.role == crate::session::Role::User && !message.hidden)
                .count(),
            1
        );
    }

    #[tokio::test]
    async fn cancellation_keeps_user_message() {
        let llm = MockLlm::new(vec![MockStep::Events(vec![StreamEvent::Text(
            "never".to_string(),
        )])]);
        let mut agent = agent_with(llm, Vec::new());
        let mut session = Session::new(workspace());
        let (mut sink, _) = sink();
        let cancel = CancellationToken::new();
        cancel.cancel();
        let outcome = agent
            .run_turn(&mut session, TurnInput::message("hi"), &mut sink, cancel)
            .await
            .unwrap();
        assert!(outcome.canceled);
        assert_eq!(session.messages.len(), 1);
    }

    #[tokio::test]
    async fn compacts_old_messages() {
        let llm = MockLlm::new(Vec::new());
        let mut agent = agent_with(llm, Vec::new());
        agent.model.context_window = 4000;
        agent.model.max_output_tokens = 256;
        agent.config.context.keep_recent_messages = 2;
        let mut session = Session::new(workspace());
        for index in 0..4 {
            session.append_user(format!("user {index}"));
            session.append_assistant(format!("assistant {index}"), None, Vec::new());
        }
        let (mut sink, events) = sink();
        let compacted = agent
            .compact(&mut session, true, &mut sink, CancellationToken::new())
            .await
            .unwrap();
        assert!(compacted);
        assert!(session.messages.len() < 8);
        assert_eq!(session.summary.as_deref(), Some("总结后的历史"));
        assert_eq!(session.stats.compactions, 1);
        assert!(events
            .lock()
            .unwrap()
            .iter()
            .any(|event| matches!(event, AgentEvent::ContextCompacted { .. })));
    }

    #[tokio::test]
    async fn retry_does_not_duplicate_user_message() {
        let llm = MockLlm::new(vec![MockStep::Events(vec![
            StreamEvent::Text("first".to_string()),
            StreamEvent::Done,
        ])]);
        let mut agent = agent_with(llm, Vec::new());
        let mut session = Session::new(workspace());
        let (mut sink, _) = sink();
        agent
            .run_turn(
                &mut session,
                TurnInput::message("hi"),
                &mut sink,
                CancellationToken::new(),
            )
            .await
            .unwrap();
        let users = session
            .messages
            .iter()
            .filter(|message| message.role == crate::session::Role::User)
            .count();
        assert_eq!(users, 1);
        // retry with no further script yields an empty assistant message; the
        // important assertion is that the user message is not duplicated.
        let _ = agent
            .run_turn(
                &mut session,
                TurnInput::retry(),
                &mut sink,
                CancellationToken::new(),
            )
            .await;
        let users = session
            .messages
            .iter()
            .filter(|message| message.role == crate::session::Role::User)
            .count();
        assert_eq!(users, 1);
    }
}
