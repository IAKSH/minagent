pub mod compress;
pub mod estimate;

use serde::Serialize;

use crate::config::Config;
use crate::llm::ToolSpec;
use crate::session::Session;

#[derive(Clone, Debug, Serialize)]
pub struct ContextStats {
    pub estimated_tokens: usize,
    pub context_window: u32,
    pub threshold_tokens: usize,
    pub usage_ratio: f32,
    pub message_count: usize,
    pub summary_tokens: usize,
    pub tool_count: usize,
    pub prompt_tokens_total: u64,
    pub completion_tokens_total: u64,
    pub last_prompt_tokens: Option<u32>,
    pub last_completion_tokens: Option<u32>,
    pub llm_calls: u64,
    pub tool_calls: u64,
    pub compactions: u64,
    pub compaction_tokens: u64,
}

pub fn threshold_tokens(config: &Config) -> usize {
    let available = (config.context.context_window as f32
        - config.provider.max_output_tokens as f32)
        .max(1.0);
    (available * config.context.compression_threshold) as usize
}

pub fn stats_for(
    session: &Session,
    config: &Config,
    system_prompt: &str,
    tools: &[ToolSpec],
) -> ContextStats {
    let estimated_tokens =
        estimate::estimate_request(system_prompt, session.summary.as_deref(), &session.messages, tools);
    let threshold = threshold_tokens(config);
    ContextStats {
        estimated_tokens,
        context_window: config.context.context_window,
        threshold_tokens: threshold,
        usage_ratio: estimated_tokens as f32 / config.context.context_window.max(1) as f32,
        message_count: session.messages.len(),
        summary_tokens: session
            .summary
            .as_deref()
            .map(estimate::estimate_tokens)
            .unwrap_or(0),
        tool_count: tools.len(),
        prompt_tokens_total: session.stats.prompt_tokens_total,
        completion_tokens_total: session.stats.completion_tokens_total,
        last_prompt_tokens: session.stats.last_prompt_tokens,
        last_completion_tokens: session.stats.last_completion_tokens,
        llm_calls: session.stats.llm_calls,
        tool_calls: session.stats.tool_calls,
        compactions: session.stats.compactions,
        compaction_tokens: session.stats.compaction_tokens,
    }
}

