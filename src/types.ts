export type Role = "user" | "assistant" | "tool" | "system";

export interface ToolCall {
  id: string;
  name: string;
  arguments: string;
}

export type ToolStream = "stdout" | "stderr";

export interface Attachment {
  id: string;
  name: string;
  path: string;
  mime: string;
  size: number;
  kind: string;
}

/** 阅读器中当前打开的 PDF，在下一次用户发送时作为系统消息附在用户消息之前。 */
export interface ReaderDocument {
  name: string;
  path?: string | null;
  pages?: number | null;
}

export interface Message {
  id: string;
  role: Role;
  content: string;
  reasoning?: string | null;
  tool_calls?: ToolCall[];
  tool_call_id?: string | null;
  attachments?: Attachment[];
  is_error?: boolean;
  interrupted?: boolean;
  hidden?: boolean;
  created_at: string;
}

export interface SessionStats {
  llm_calls: number;
  tool_calls: number;
  compactions: number;
  prompt_tokens_total: number;
  completion_tokens_total: number;
  last_prompt_tokens?: number | null;
  last_completion_tokens?: number | null;
  compaction_tokens: number;
}

export interface CompactionRecord {
  at: string;
  removed_messages: number;
  summary_chars: number;
}

export interface Session {
  id: string;
  title: string;
  created_at: string;
  updated_at: string;
  workspace: string;
  environment: SessionEnvironment;
  model_state_initialized: boolean;
  model_selection?: ModelSelection | null;
  messages: Message[];
  summary?: string | null;
  compactions: CompactionRecord[];
  stats: SessionStats;
}

export interface ContextStats {
  estimated_tokens: number;
  context_window: number;
  threshold_tokens: number;
  usage_ratio: number;
  message_count: number;
  summary_tokens: number;
  tool_count: number;
  prompt_tokens_total: number;
  completion_tokens_total: number;
  last_prompt_tokens?: number | null;
  last_completion_tokens?: number | null;
  llm_calls: number;
  tool_calls: number;
  compactions: number;
  compaction_tokens: number;
}

export interface SessionView extends Session {
  context: ContextStats | null;
  model: ModelView;
}

export interface SessionSummary {
  id: string;
  title: string;
  updated_at: string;
  message_count: number;
}

export type SessionEnvironment =
  | { kind: "native" }
  | { kind: "proot"; id: string };

export interface ProotEnvironmentInfo {
  id: string;
  name: string;
  description: string;
  download_size: number;
  installed: boolean;
  rootfs_path?: string | null;
}

export interface ProotStatus {
  supported: boolean;
  reason?: string | null;
  environments: ProotEnvironmentInfo[];
}

export interface ProviderConfig {
  id: string;
  name: string;
  base_url: string;
  api_key: string;
  models: ModelConfig[];
}

export interface ModelConfig {
  id: string;
  model: string;
  temperature: number;
  max_output_tokens: number;
  context_window: number;
  supports_images: boolean;
  reasoning_effort: ReasoningEffort | null;
  extra_body: unknown;
  include_usage: boolean;
}

export type ReasoningEffort = "low" | "medium" | "high";

export interface ModelRef {
  provider_id: string;
  model_id: string;
}

export interface ModelSelection {
  provider_id: string;
  model_id: string;
  reasoning_effort: ReasoningEffort | null;
}

export interface ModelView {
  provider_id: string | null;
  model_id: string | null;
  provider_name: string | null;
  model: string | null;
  reasoning_effort: ReasoningEffort | null;
  available: boolean;
  error: string | null;
}

export interface ContextConfig {
  compression_threshold: number;
  keep_recent_messages: number;
  summary_max_tokens: number;
}

export interface AgentConfig {
  max_iterations: number;
  max_tool_output_chars: number;
  shell_timeout_secs: number;
  plugin_timeout_ms: number;
  notify_model_changes: boolean;
  system_prompt: string | null;
}

export interface UiConfig {
  show_reasoning: boolean;
  thinking_tags: boolean;
}

export type WebSearchProvider = "bing" | "searxng";

export interface WebConfig {
  enabled: boolean;
  provider: WebSearchProvider;
  searxng_url: string;
  max_results: number;
  timeout_secs: number;
  fetch_max_chars: number;
}

export interface MemoryEmbeddingConfig {
  base_url: string;
  api_key: string;
  model: string;
  dimensions: number | null;
  batch_size: number;
  timeout_secs: number;
}

export interface MemoryRecallConfig {
  chat_top_k: number;
  workspace_top_k: number;
  min_similarity: number;
  max_context_tokens: number;
  recent_messages: number;
  max_query_chars: number;
}

export interface MemoryWorkspaceConfig {
  enabled: boolean;
  auto_index: boolean;
}

export interface MemoryConfig {
  enabled: boolean;
  auto_recall: boolean;
  embedding: MemoryEmbeddingConfig;
  recall: MemoryRecallConfig;
  workspace: MemoryWorkspaceConfig;
}

export interface MemoryJobStatus {
  kind: string;
  target: string;
  processed: number;
  total: number | null;
  state: string;
}

export interface WorkspaceMemoryStatus {
  path: string;
  files: number;
  chunks: number;
  updated_at: string | null;
}

export interface MemoryStatus {
  enabled: boolean;
  auto_recall: boolean;
  workspace_enabled: boolean;
  embedding_configured: boolean;
  embedding_model: string;
  embedding_dimensions: number | null;
  needs_rebuild: boolean;
  chat_sessions: number;
  chat_messages: number;
  chat_chunks: number;
  workspaces: WorkspaceMemoryStatus[];
  active_job: MemoryJobStatus | null;
  last_error: string | null;
}

export type MemoryIndexScope = "chat" | "workspace" | "all";

export interface Config {
  version: number;
  providers: ProviderConfig[];
  default_model: ModelRef | null;
  context: ContextConfig;
  agent: AgentConfig;
  ui: UiConfig;
  skills_disabled: string[];
  plugins_disabled: string[];
  web: WebConfig;
  memory: MemoryConfig;
  workspace: string | null;
}

export interface AppInfo {
  version: string;
  platform: string;
  arch: string;
  config_dir: string;
  data_dir: string;
  workspace: string;
  skills_dir: string;
  plugins_dir: string;
}

export interface RunStatus {
  /** 正在运行的会话 ID 列表。 */
  sessions: string[];
}

export type SkillSource =
  | { kind: "builtin" }
  | { kind: "user" }
  | { kind: "plugin"; id: string };

export interface SkillInfo {
  name: string;
  description: string;
  source: SkillSource;
  enabled: boolean;
  chars: number;
}

export type PluginStatus = "ready" | "disabled" | "error" | "loading" | "unavailable";

export interface PluginToolDecl {
  name: string;
  description: string;
  parameters: Record<string, unknown>;
}

export interface PluginInfo {
  id: string;
  name: string;
  version: string;
  description: string;
  status: PluginStatus;
  error: string | null;
  ui_module: string | null;
  tools: PluginToolDecl[];
  skills: string[];
  disabled: boolean;
}

export interface TableColumn {
  key: string;
  label: string;
}

export interface FormField {
  name: string;
  label: string;
  kind: "text" | "textarea" | "number" | "select" | "checkbox";
  placeholder?: string | null;
  options?: { value: string; label: string }[];
  value?: string | null;
}

export interface FormSubmit {
  label: string;
  tool: string;
  args?: unknown;
}

export type Widget =
  | { type: "text"; text: string }
  | { type: "markdown"; markdown: string }
  | { type: "table"; columns: TableColumn[]; rows: Record<string, unknown>[] }
  | { type: "list"; items: { title: string; subtitle?: string | null; badge?: string | null }[] }
  | { type: "kv"; items: { k: string; v: string }[] }
  | { type: "form"; fields: FormField[]; submit: FormSubmit }
  | {
      type: "button";
      label: string;
      tool?: string | null;
      args?: unknown;
      page?: string | null;
    }
  | { type: "progress"; value: number; label?: string | null };

export interface PageSpec {
  id: string;
  title: string;
  widgets: Widget[];
}

export interface SlotItem {
  id: string;
  label: string;
  tool?: string | null;
  args?: unknown;
  page?: string | null;
  order?: number;
}

export interface PluginUiState {
  pages: PageSpec[];
  slots: Record<string, SlotItem[]>;
  status?: string | null;
}

export type McpTransport = "stdio" | "http";
export type McpStatus = "disabled" | "connecting" | "ready" | "error";

export interface McpServerConfig {
  id: string;
  name: string;
  enabled: boolean;
  transport: McpTransport;
  command?: string | null;
  args: string[];
  env: Record<string, string>;
  cwd?: string | null;
  url?: string | null;
  headers: Record<string, string>;
  timeout_ms: number;
}

export interface McpToolInfo {
  name: string;
  description: string;
  llm_name: string;
}

export interface McpServerInfo extends McpServerConfig {
  status: McpStatus;
  error: string | null;
  tools: McpToolInfo[];
}

export type AgentEvent =
  | { type: "run_started"; session_id: string }
  | { type: "system_message"; session_id: string; message: Message }
  | { type: "user_message"; session_id: string; message: Message }
  | { type: "assistant_delta"; session_id: string; text: string }
  | { type: "reasoning_delta"; session_id: string; text: string }
  | { type: "assistant_message"; session_id: string; message: Message }
  | {
      type: "tool_started";
      session_id: string;
      id: string;
      name: string;
      args: unknown;
    }
  | {
      type: "tool_output_delta";
      session_id: string;
      id: string;
      stream: ToolStream;
      text: string;
    }
  | {
      type: "tool_finished";
      session_id: string;
      id: string;
      name: string;
      ok: boolean;
      output: string;
      duration_ms: number;
    }
  | {
      type: "context_compacted";
      session_id: string;
      removed_messages: number;
      summary_chars: number;
    }
  | {
      type: "usage";
      session_id: string;
      prompt_tokens: number;
      completion_tokens: number;
      total_tokens: number;
    }
  | {
      type: "notice";
      session_id?: string;
      level: "info" | "warn" | "error";
      message: string;
    }
  | { type: "turn_finished"; session_id: string; session: SessionView }
  | {
      type: "run_finished";
      session_id: string;
      ok: boolean;
      canceled: boolean;
      error?: string | null;
    }
  | { type: "plugin_ui_changed"; plugin_id: string; state: PluginUiState }
  | { type: "plugin_status_changed"; plugin_id: string; status: PluginStatus; error?: string | null }
  | { type: "plugin_notice"; plugin_id: string; level: string; message: string }
  | {
      type: "mcp_status_changed";
      server_id: string;
      status: McpStatus;
      error?: string | null;
    }
  | { type: "memory_status_changed"; status: MemoryStatus };

export type View =
  | { kind: "reader" }
  | { kind: "chat" }
  | { kind: "skills" }
  | { kind: "plugins" }
  | { kind: "mcp" }
  | { kind: "settings" }
  | { kind: "plugin"; pluginId: string; pageId: string; js: boolean };

export interface ToastMessage {
  level: string;
  message: string;
}
