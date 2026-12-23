import { invoke } from "@tauri-apps/api/core";
import { listen } from "@tauri-apps/api/event";

import type {
  AgentEvent,
  AppInfo,
  Attachment,
  Config,
  MemoryConfig,
  MemoryIndexScope,
  MemoryStatus,
  PluginInfo,
  PluginUiState,
  McpServerConfig,
  McpServerInfo,
  ReaderDocument,
  ReasoningEffort,
  ProotStatus,
  RunStatus,
  SessionEnvironment,
  SessionSummary,
  SessionView,
  SkillInfo,
  WebConfig,
} from "../types";

export const api = {
  getConfig: () => invoke<Config>("get_config"),
  defaultSystemPrompt: () => invoke<string>("default_system_prompt"),
  saveConfig: (config: Config) => invoke<Config>("save_config", { config }),
  testWebSearch: (config: WebConfig, query: string) =>
    invoke<string>("test_web_search", { config, query }),
  getMemoryStatus: () => invoke<MemoryStatus>("get_memory_status"),
  testMemoryEmbedding: (config: MemoryConfig) =>
    invoke<number>("test_memory_embedding", { config }),
  indexMemoryWorkspace: (workspace?: string | null) =>
    invoke<void>("index_memory_workspace", { workspace: workspace ?? null }),
  rebuildMemoryIndex: (scope: MemoryIndexScope, workspace?: string | null) =>
    invoke<void>("rebuild_memory_index", {
      scope,
      workspace: workspace ?? null,
    }),
  clearMemoryIndex: (scope: MemoryIndexScope, workspace?: string | null) =>
    invoke<void>("clear_memory_index", {
      scope,
      workspace: workspace ?? null,
    }),
  listProviderModels: (baseUrl: string, apiKey: string) =>
    invoke<string[]>("list_provider_models", { baseUrl, apiKey }),
  appInfo: () => invoke<AppInfo>("app_info"),
  resolveMediaPath: (path: string, sessionId?: string) =>
    invoke<string | null>("resolve_media_path", {
      path,
      sessionId: sessionId ?? null,
    }),

  listSessions: () => invoke<SessionSummary[]>("list_sessions"),
  getSession: (sessionId: string) => invoke<SessionView>("get_session", { sessionId }),
  newSession: (
    workspace?: string | null,
    environment?: SessionEnvironment | null,
  ) =>
    invoke<SessionView>("new_session", {
      workspace: workspace ?? null,
      environment: environment ?? null,
    }),
  updateSessionSetup: (
    sessionId: string,
    workspace: string,
    environment: SessionEnvironment,
  ) =>
    invoke<SessionView>("update_session_setup", {
      sessionId,
      workspace,
      environment,
    }),
  setSessionModel: (sessionId: string, providerId: string, modelId: string) =>
    invoke<SessionView>("set_session_model", {
      sessionId,
      providerId,
      modelId,
    }),
  setSessionReasoning: (
    sessionId: string,
    reasoningEffort: ReasoningEffort | null,
  ) =>
    invoke<SessionView>("set_session_reasoning", {
      sessionId,
      reasoningEffort,
    }),
  renameSession: (sessionId: string, title: string) =>
    invoke<void>("rename_session", { sessionId, title }),
  deleteSession: (sessionId: string) => invoke<void>("delete_session", { sessionId }),
  saveAttachment: (sessionId: string, name: string, mime: string, data: string) =>
    invoke<Attachment>("save_attachment", { sessionId, name, mime, data }),
  sendMessage: (
    sessionId: string,
    text: string,
    attachments: Attachment[] = [],
    readerDocument: ReaderDocument | null = null,
  ) =>
    invoke<void>("send_message", {
      sessionId,
      text,
      attachments,
      readerDocument,
    }),
  readPdfFile: (path: string) => invoke<ArrayBuffer>("read_pdf_file", { path }),
  retryTurn: (sessionId: string) => invoke<void>("retry_turn", { sessionId }),
  cancelTurn: (sessionId: string) => invoke<void>("cancel_turn", { sessionId }),
  compactSession: (sessionId: string) => invoke<void>("compact_session", { sessionId }),
  getStatus: () => invoke<RunStatus>("get_status"),

  listSkills: () => invoke<SkillInfo[]>("list_skills"),
  readSkill: (name: string) => invoke<string>("read_skill", { name }),
  saveSkill: (name: string, content: string) =>
    invoke<SkillInfo[]>("save_skill", { name, content }),
  deleteSkill: (name: string) => invoke<SkillInfo[]>("delete_skill", { name }),
  setSkillEnabled: (name: string, enabled: boolean) =>
    invoke<SkillInfo[]>("set_skill_enabled", { name, enabled }),

  listPlugins: () => invoke<PluginInfo[]>("list_plugins"),
  getPluginUi: () => invoke<Record<string, PluginUiState>>("get_plugin_ui"),
  readPluginUiSource: (pluginId: string) =>
    invoke<string>("read_plugin_ui_source", { pluginId }),
  setPluginEnabled: (pluginId: string, enabled: boolean) =>
    invoke<PluginInfo[]>("set_plugin_enabled", { pluginId, enabled }),
  pluginAction: (pluginId: string, tool: string, args?: unknown) =>
    invoke<unknown>("plugin_action", { pluginId, tool, args: args ?? {} }),

  listMcpServers: () => invoke<McpServerInfo[]>("list_mcp_servers"),
  saveMcpServer: (server: McpServerConfig) =>
    invoke<McpServerInfo[]>("save_mcp_server", { server }),
  deleteMcpServer: (serverId: string) =>
    invoke<McpServerInfo[]>("delete_mcp_server", { serverId }),
  setMcpEnabled: (serverId: string, enabled: boolean) =>
    invoke<McpServerInfo[]>("set_mcp_enabled", { serverId, enabled }),
  refreshMcpServers: () => invoke<McpServerInfo[]>("refresh_mcp_servers"),

  setAndroidNativeLibDir: (path: string) =>
    invoke<void>("set_android_native_lib_dir", { path }),
  prootStatus: () => invoke<ProotStatus>("proot_status"),
  installProotEnvironment: (id: string) =>
    invoke<ProotStatus>("install_proot_environment", { id }),
  removeProotEnvironment: (id: string) =>
    invoke<ProotStatus>("remove_proot_environment", { id }),
};

export async function listenAgentEvents(
  handler: (event: AgentEvent) => void,
): Promise<() => void> {
  return listen<AgentEvent>("agent://event", (event) => handler(event.payload));
}

export function errorMessage(error: unknown): string {
  if (typeof error === "string") {
    return error;
  }
  if (error && typeof error === "object" && "message" in error) {
    return String((error as { message: unknown }).message);
  }
  return String(error);
}

export function prettyJson(value: unknown): string {
  try {
    return JSON.stringify(value, null, 2);
  } catch {
    return String(value);
  }
}
