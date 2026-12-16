import { useCallback, useEffect, useMemo, useRef, useState } from "react";

import type {
  AppInfo,
  Attachment,
  Config,
  Message,
  SessionView,
  SessionSummary,
  SessionEnvironment,
  ToastMessage,
} from "../types";
import { truncateOutputTail } from "./format";
import { api, errorMessage, listenAgentEvents } from "./ipc";
import { getAndroidNativeLibDir, syncNativeRunActive } from "./nativeChrome";

const MAX_LIVE_OUTPUT_CHARS = 20_000;

export interface LiveTool {
  id: string;
  name: string;
  args: unknown;
  running: boolean;
  ok?: boolean;
  output?: string;
}

function appendLiveOutput(tool: LiveTool, text: string): string {
  return truncateOutputTail(
    `${tool.output ?? ""}${text}`,
    MAX_LIVE_OUTPUT_CHARS,
  );
}

export interface AgentController {
  config: Config | null;
  appInfo: AppInfo | null;
  sessions: SessionSummary[];
  session: SessionView | null;
  busy: boolean;
  streamingText: string;
  streamingReasoning: string;
  liveTools: LiveTool[];
  error: string | null;
  notice: ToastMessage | null;
  statsOpen: boolean;
  setStatsOpen: (open: boolean) => void;
  send: (text: string, files?: File[]) => Promise<void>;
  stop: () => Promise<void>;
  retry: () => Promise<void>;
  compact: () => Promise<void>;
  newSession: () => Promise<void>;
  updateSessionSetup: (
    workspace: string,
    environment: SessionEnvironment,
  ) => Promise<void>;
  selectSession: (id: string) => Promise<void>;
  deleteSession: (id: string) => Promise<void>;
  renameSession: (id: string, title: string) => Promise<void>;
  refreshConfig: () => Promise<void>;
  saveConfig: (config: Config) => Promise<Config>;
  refreshSessions: () => Promise<void>;
  clearError: () => void;
}

function readFileAsBase64(file: File): Promise<{ data: string; mime: string }> {
  return new Promise((resolve, reject) => {
    const reader = new FileReader();
    reader.onerror = () => reject(new Error(`读取文件失败：${file.name}`));
    reader.onload = () => {
      const result = String(reader.result ?? "");
      const comma = result.indexOf(",");
      if (comma < 0) {
        reject(new Error(`读取文件失败：${file.name}`));
        return;
      }
      resolve({
        data: result.slice(comma + 1),
        mime: file.type || "application/octet-stream",
      });
    };
    reader.readAsDataURL(file);
  });
}

export function useAgent(): AgentController {
  const [config, setConfig] = useState<Config | null>(null);
  const [appInfo, setAppInfo] = useState<AppInfo | null>(null);
  const [sessions, setSessions] = useState<SessionSummary[]>([]);
  const [session, setSession] = useState<SessionView | null>(null);
  const [busy, setBusy] = useState(false);
  const [streamingText, setStreamingText] = useState("");
  const [streamingReasoning, setStreamingReasoning] = useState("");
  const [liveTools, setLiveTools] = useState<LiveTool[]>([]);
  const [error, setError] = useState<string | null>(null);
  const [notice, setNotice] = useState<ToastMessage | null>(null);
  const [statsOpen, setStatsOpen] = useState(false);

  const sessionRef = useRef<SessionView | null>(null);
  const busyRef = useRef(false);
  const initialized = useRef(false);

  useEffect(() => {
    sessionRef.current = session;
    busyRef.current = busy;
  }, [session, busy]);

  useEffect(() => {
    syncNativeRunActive(busy);
  }, [busy]);

  const refreshSessions = useCallback(async () => {
    const list = await api.listSessions();
    setSessions(list);
  }, []);

  const loadSession = useCallback(async (id: string) => {
    const view = await api.getSession(id);
    setSession(view);
    setStreamingText("");
    setStreamingReasoning("");
    setLiveTools([]);
  }, []);

  const bootstrap = useCallback(async () => {
    const nativeLibDir = getAndroidNativeLibDir();
    if (nativeLibDir) {
      try {
        await api.setAndroidNativeLibDir(nativeLibDir);
      } catch (err) {
        console.warn("无法登记 Android 原生库目录", err);
      }
    }
    const [loadedConfig, info] = await Promise.all([api.getConfig(), api.appInfo()]);
    setConfig(loadedConfig);
    setAppInfo(info);
    const list = await api.listSessions();
    setSessions(list);
    const status = await api.getStatus();
    if (status.running && status.session_id) {
      setBusy(true);
      syncNativeRunActive(true);
      await loadSession(status.session_id);
      return;
    }
    if (list.length > 0) {
      await loadSession(list[0].id);
    } else {
      const view = await api.newSession();
      setSession(view);
      setSessions(await api.listSessions());
    }
  }, [loadSession]);

  useEffect(() => {
    if (initialized.current) return;
    initialized.current = true;
    bootstrap().catch((err) => setError(errorMessage(err)));
  }, [bootstrap]);

  useEffect(() => {
    let unlisten: (() => void) | null = null;
    let disposed = false;
    listenAgentEvents((event) => {
      switch (event.type) {
        case "run_started":
          setBusy(true);
          syncNativeRunActive(true);
          break;
        case "user_message":
          setSession((prev) =>
            prev ? { ...prev, messages: [...prev.messages, event.message] } : prev,
          );
          break;
        case "assistant_delta":
          setStreamingText((text) => text + event.text);
          break;
        case "reasoning_delta":
          setStreamingReasoning((text) => text + event.text);
          break;
        case "assistant_message":
          setSession((prev) =>
            prev ? { ...prev, messages: [...prev.messages, event.message] } : prev,
          );
          setStreamingText("");
          setStreamingReasoning("");
          break;
        case "tool_started":
          setLiveTools((prev) => [
            ...prev.filter((tool) => tool.id !== event.id),
            { id: event.id, name: event.name, args: event.args, running: true },
          ]);
          break;
        case "tool_output_delta":
          setLiveTools((prev) =>
            prev.map((tool) =>
              tool.id === event.id && tool.running
                ? {
                    ...tool,
                    output: appendLiveOutput(tool, event.text),
                  }
                : tool,
            ),
          );
          break;
        case "tool_finished":
          setLiveTools((prev) =>
            prev.map((tool) =>
              tool.id === event.id
                ? {
                    ...tool,
                    running: false,
                    ok: event.ok,
                    output: event.output,
                  }
                : tool,
            ),
          );
          break;
        case "turn_finished":
          setSession(event.session);
          setBusy(false);
          syncNativeRunActive(false);
          setStreamingText("");
          setStreamingReasoning("");
          setLiveTools([]);
          refreshSessions().catch(() => undefined);
          break;
        case "run_finished":
          setBusy(false);
          syncNativeRunActive(false);
          if (event.error) {
            setError(event.error);
          } else if (event.canceled) {
            setNotice({ level: "info", message: "已停止本轮运行" });
          }
          {
            const current = sessionRef.current;
            if (current) {
              api
                .getSession(current.id)
                .then(setSession)
                .catch(() => undefined);
            }
          }
          break;
        case "notice":
          setNotice({ level: event.level, message: event.message });
          if (event.level === "error") {
            setError(event.message);
          }
          break;
        case "usage":
          break;
        case "context_compacted":
          setNotice({
            level: "info",
            message: `已压缩 ${event.removed_messages} 条历史消息`,
          });
          break;
        default:
          break;
      }
    })
      .then((fn) => {
        if (disposed) {
          fn();
        } else {
          unlisten = fn;
        }
      })
      .catch((err) => setError(errorMessage(err)));
    return () => {
      disposed = true;
      unlisten?.();
    };
  }, [refreshSessions]);

  useEffect(() => {
    if (!notice) return;
    const timer = window.setTimeout(() => setNotice(null), 4000);
    return () => window.clearTimeout(timer);
  }, [notice]);

  // Android 切回前台时校准运行状态：如果后台期间事件没有送达或运行已结束，
  // 重新拉取会话并停止前台服务，避免界面卡在 busy 或通知残留。
  useEffect(() => {
    const onVisibilityChange = () => {
      if (document.visibilityState !== "visible") return;
      api
        .getStatus()
        .then((status) => {
          setBusy(status.running);
          syncNativeRunActive(status.running);
          if (status.running) return;
          const current = sessionRef.current;
          if (current) {
            loadSession(current.id).catch(() => undefined);
            refreshSessions().catch(() => undefined);
          }
        })
        .catch(() => undefined);
    };
    document.addEventListener("visibilitychange", onVisibilityChange);
    return () => {
      document.removeEventListener("visibilitychange", onVisibilityChange);
    };
  }, [loadSession, refreshSessions]);

  const send = useCallback(async (text: string, files: File[] = []) => {
    const trimmed = text.trim();
    if (!trimmed && files.length === 0) return;
    try {
      let current = sessionRef.current;
      if (!current) {
        current = await api.newSession();
        setSession(current);
      }
      setError(null);
      setBusy(true);
      syncNativeRunActive(true);
      setStreamingText("");
      setStreamingReasoning("");
      setLiveTools([]);
      const attachments: Attachment[] = [];
      for (const file of files) {
        const { data, mime } = await readFileAsBase64(file);
        attachments.push(
          await api.saveAttachment(current.id, file.name, mime, data),
        );
      }
      await api.sendMessage(current.id, trimmed, attachments);
    } catch (err) {
      setBusy(false);
      syncNativeRunActive(false);
      setError(errorMessage(err));
      throw err;
    }
  }, []);

  const stop = useCallback(async () => {
    try {
      await api.cancelTurn();
    } catch (err) {
      setError(errorMessage(err));
    }
  }, []);

  const retry = useCallback(async () => {
    const current = sessionRef.current;
    if (!current) return;
    try {
      setError(null);
      setBusy(true);
      syncNativeRunActive(true);
      await api.retryTurn(current.id);
    } catch (err) {
      setBusy(false);
      syncNativeRunActive(false);
      setError(errorMessage(err));
    }
  }, []);

  const compact = useCallback(async () => {
    const current = sessionRef.current;
    if (!current || busyRef.current) return;
    try {
      setError(null);
      const compacted = await api.compactSession(current.id);
      if (!compacted) {
        setNotice({ level: "info", message: "消息太少，无需压缩" });
      }
      await loadSession(current.id);
    } catch (err) {
      setError(errorMessage(err));
    }
  }, [loadSession]);

  const newSession = useCallback(async () => {
    if (busyRef.current) return;
    try {
      const view = await api.newSession();
      setSession(view);
      setError(null);
      await refreshSessions();
    } catch (err) {
      setError(errorMessage(err));
    }
  }, [refreshSessions]);

  const updateSessionSetup = useCallback(
    async (workspace: string, environment: SessionEnvironment) => {
      const current = sessionRef.current;
      if (!current) return;
      try {
        const view = await api.updateSessionSetup(
          current.id,
          workspace,
          environment,
        );
        if (sessionRef.current?.id !== current.id) return;
        setSession(view);
        setError(null);
      } catch (err) {
        setError(errorMessage(err));
        throw err;
      }
    },
    [],
  );

  const selectSession = useCallback(
    async (id: string) => {
      if (busyRef.current || sessionRef.current?.id === id) return;
      try {
        await loadSession(id);
        setError(null);
      } catch (err) {
        setError(errorMessage(err));
      }
    },
    [loadSession],
  );

  const deleteSession = useCallback(
    async (id: string) => {
      if (busyRef.current) return;
      try {
        await api.deleteSession(id);
        const list = await api.listSessions();
        setSessions(list);
        if (sessionRef.current?.id === id) {
          if (list.length > 0) {
            await loadSession(list[0].id);
          } else {
            const view = await api.newSession();
            setSession(view);
            setSessions(await api.listSessions());
          }
        }
      } catch (err) {
        setError(errorMessage(err));
      }
    },
    [loadSession],
  );

  const renameSession = useCallback(
    async (id: string, title: string) => {
      try {
        await api.renameSession(id, title);
        await refreshSessions();
        setSession((prev) => (prev && prev.id === id ? { ...prev, title } : prev));
      } catch (err) {
        setError(errorMessage(err));
      }
    },
    [refreshSessions],
  );

  const refreshConfig = useCallback(async () => {
    const loaded = await api.getConfig();
    setConfig(loaded);
  }, []);

  const saveConfig = useCallback(async (next: Config) => {
    const saved = await api.saveConfig(next);
    setConfig(saved);
    setAppInfo(await api.appInfo());
    return saved;
  }, []);

  const clearError = useCallback(() => setError(null), []);

  return useMemo(
    () => ({
      config,
      appInfo,
      sessions,
      session,
      busy,
      streamingText,
      streamingReasoning,
      liveTools,
      error,
      notice,
      statsOpen,
      setStatsOpen,
      send,
      stop,
      retry,
      compact,
      newSession,
      updateSessionSetup,
      selectSession,
      deleteSession,
      renameSession,
      refreshConfig,
      saveConfig,
      refreshSessions,
      clearError,
    }),
    [
      config,
      appInfo,
      sessions,
      session,
      busy,
      streamingText,
      streamingReasoning,
      liveTools,
      error,
      notice,
      statsOpen,
      send,
      stop,
      retry,
      compact,
      newSession,
      updateSessionSetup,
      selectSession,
      deleteSession,
      renameSession,
      refreshConfig,
      saveConfig,
      refreshSessions,
      clearError,
    ],
  );
}

export function findToolResult(
  messages: Message[],
  toolCallId: string,
): Message | undefined {
  return messages.find(
    (message) => message.role === "tool" && message.tool_call_id === toolCallId,
  );
}
