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
  /** 是否有任意会话正在运行（后端同一时刻只允许一个运行）。 */
  busy: boolean;
  /** 当前查看的会话是否正在运行。 */
  sessionBusy: boolean;
  /** 正在运行的会话 ID；用于在会话栏中标记运行中的会话。 */
  runningSessionId: string | null;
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

interface ScopedError {
  sessionId: string | null;
  message: string;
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
  const [runningSessionId, setRunningSessionId] = useState<string | null>(null);
  const [streamingText, setStreamingText] = useState("");
  const [streamingReasoning, setStreamingReasoning] = useState("");
  const [liveTools, setLiveTools] = useState<LiveTool[]>([]);
  const [error, setError] = useState<ScopedError | null>(null);
  const [notice, setNotice] = useState<ToastMessage | null>(null);
  const [statsOpen, setStatsOpen] = useState(false);

  const sessionRef = useRef<SessionView | null>(null);
  const runningSessionIdRef = useRef<string | null>(null);
  // 运行中会话的缓存视图：切换出去后仍按事件更新，切回时可直接恢复实时内容。
  const runSessionRef = useRef<SessionView | null>(null);
  const lastRunSessionIdRef = useRef<string | null>(null);
  const sessionRequestRef = useRef(0);
  const initialized = useRef(false);

  const busy = runningSessionId !== null;
  const sessionBusy =
    runningSessionId !== null && runningSessionId === session?.id;
  const visibleError =
    error && (error.sessionId === null || error.sessionId === session?.id)
      ? error.message
      : null;

  useEffect(() => {
    sessionRef.current = session;
  }, [session]);

  useEffect(() => {
    syncNativeRunActive(runningSessionId !== null);
  }, [runningSessionId]);

  const applySession = useCallback((view: SessionView | null) => {
    sessionRef.current = view;
    setSession(view);
  }, []);

  const setSessionError = useCallback(
    (message: string, sessionId?: string | null) => {
      setError({
        sessionId:
          sessionId === undefined ? (sessionRef.current?.id ?? null) : sessionId,
        message,
      });
    },
    [],
  );

  const clearSessionError = useCallback((sessionId: string | null) => {
    setError((prev) =>
      prev && (prev.sessionId === null || prev.sessionId === sessionId)
        ? null
        : prev,
    );
  }, []);

  // 登记一个运行中的会话：不触碰实时文本，供启动/可见性校准使用。
  const adoptRun = useCallback((sessionId: string, view: SessionView | null) => {
    runningSessionIdRef.current = sessionId;
    lastRunSessionIdRef.current = sessionId;
    if (view && view.id === sessionId) {
      runSessionRef.current = view;
    } else if (runSessionRef.current?.id !== sessionId) {
      runSessionRef.current = null;
    }
    setRunningSessionId(sessionId);
  }, []);

  // 从本地发起新回合：登记运行会话并清空上一回合的实时状态。
  const beginRun = useCallback(
    (sessionId: string, view: SessionView | null) => {
      adoptRun(sessionId, view);
      setStreamingText("");
      setStreamingReasoning("");
      setLiveTools([]);
    },
    [adoptRun],
  );

  const endRun = useCallback((expectedId?: string | null) => {
    if (
      expectedId &&
      runningSessionIdRef.current &&
      runningSessionIdRef.current !== expectedId
    ) {
      return;
    }
    runningSessionIdRef.current = null;
    setRunningSessionId(null);
    setStreamingText("");
    setStreamingReasoning("");
    setLiveTools([]);
  }, []);

  const appendRunMessage = useCallback(
    (message: Message) => {
      const runId = runningSessionIdRef.current;
      if (!runId) return;
      const cached = runSessionRef.current;
      if (cached && cached.id === runId) {
        const next = { ...cached, messages: [...cached.messages, message] };
        runSessionRef.current = next;
        if (sessionRef.current?.id === runId) applySession(next);
        return;
      }
      // 缓存尚未建立时，至少保证当前正在查看的运行会话不丢消息。
      if (sessionRef.current?.id === runId) {
        const next = {
          ...sessionRef.current,
          messages: [...sessionRef.current.messages, message],
        };
        runSessionRef.current = next;
        applySession(next);
      }
    },
    [applySession],
  );

  const refreshSessions = useCallback(async () => {
    const list = await api.listSessions();
    setSessions(list);
  }, []);

  const loadSession = useCallback(
    async (id: string) => {
      const requestId = ++sessionRequestRef.current;
      const view = await api.getSession(id);
      // 快速切换会话时，旧的请求不能覆盖后选中的会话。
      if (requestId !== sessionRequestRef.current) return;
      applySession(view);
      if (runningSessionIdRef.current === id) {
        runSessionRef.current = view;
      }
    },
    [applySession],
  );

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
      await loadSession(status.session_id);
      const view =
        sessionRef.current?.id === status.session_id
          ? sessionRef.current
          : null;
      adoptRun(status.session_id, view);
      return;
    }
    if (list.length > 0) {
      await loadSession(list[0].id);
    } else {
      const view = await api.newSession();
      applySession(view);
      setSessions(await api.listSessions());
    }
  }, [adoptRun, applySession, loadSession]);

  useEffect(() => {
    if (initialized.current) return;
    initialized.current = true;
    bootstrap().catch((err) => setSessionError(errorMessage(err), null));
  }, [bootstrap, setSessionError]);

  useEffect(() => {
    let unlisten: (() => void) | null = null;
    let disposed = false;
    listenAgentEvents((event) => {
      switch (event.type) {
        case "run_started": {
          const sessionId = event.session_id;
          if (runningSessionIdRef.current === sessionId) {
            if (runSessionRef.current?.id !== sessionId) {
              if (sessionRef.current?.id === sessionId) {
                runSessionRef.current = sessionRef.current;
              }
            }
          } else {
            const viewed =
              sessionRef.current?.id === sessionId ? sessionRef.current : null;
            beginRun(sessionId, viewed);
          }
          if (runSessionRef.current?.id !== sessionId) {
            api
              .getSession(sessionId)
              .then((view) => {
                if (runningSessionIdRef.current !== sessionId) return;
                if (runSessionRef.current?.id === view.id) return;
                runSessionRef.current = view;
                if (sessionRef.current?.id === view.id) applySession(view);
              })
              .catch(() => undefined);
          }
          break;
        }
        case "user_message":
          appendRunMessage(event.message);
          break;
        case "assistant_delta":
          setStreamingText((text) => text + event.text);
          break;
        case "reasoning_delta":
          setStreamingReasoning((text) => text + event.text);
          break;
        case "assistant_message":
          appendRunMessage(event.message);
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
        case "turn_finished": {
          const view = event.session;
          runSessionRef.current = view;
          if (sessionRef.current?.id === view.id) applySession(view);
          endRun(view.id);
          refreshSessions().catch(() => undefined);
          break;
        }
        case "run_finished": {
          const finishedId =
            runSessionRef.current?.id ?? lastRunSessionIdRef.current ?? null;
          if (event.error) {
            setSessionError(event.error, finishedId);
          } else if (event.canceled) {
            setNotice({ level: "info", message: "已停止本轮运行" });
          }
          const sameRun =
            runningSessionIdRef.current === null ||
            runningSessionIdRef.current === finishedId;
          endRun(finishedId);
          if (sameRun) runSessionRef.current = null;
          if (finishedId && sessionRef.current?.id === finishedId) {
            api
              .getSession(finishedId)
              .then((view) => {
                if (
                  sameRun &&
                  sessionRef.current?.id === finishedId &&
                  runningSessionIdRef.current === null
                ) {
                  applySession(view);
                }
              })
              .catch(() => undefined);
          }
          break;
        }
        case "notice":
          setNotice({ level: event.level, message: event.message });
          if (event.level === "error") {
            setSessionError(
              event.message,
              runningSessionIdRef.current ?? lastRunSessionIdRef.current ?? null,
            );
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
      .catch((err) => setSessionError(errorMessage(err), null));
    return () => {
      disposed = true;
      unlisten?.();
    };
  }, [
    appendRunMessage,
    applySession,
    beginRun,
    endRun,
    refreshSessions,
    setSessionError,
  ]);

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
          if (status.running && status.session_id) {
            const sessionId = status.session_id;
            const viewed =
              sessionRef.current?.id === sessionId ? sessionRef.current : null;
            const cached =
              runSessionRef.current?.id === sessionId
                ? runSessionRef.current
                : null;
            adoptRun(sessionId, viewed ?? cached);
            return;
          }
          endRun();
          runSessionRef.current = null;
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
  }, [adoptRun, endRun, loadSession, refreshSessions]);

  const send = useCallback(async (text: string, files: File[] = []) => {
    const trimmed = text.trim();
    if (!trimmed && files.length === 0) return;
    // 后端同一时刻只允许一个运行：查看其他会话时仍应能阅读和切换，但不能发送。
    if (runningSessionIdRef.current) {
      const message = "其他会话正在运行，请等待完成或先停止";
      setNotice({ level: "warn", message });
      throw new Error(message);
    }
    let target: SessionView | null = null;
    try {
      target = sessionRef.current;
      if (!target) {
        target = await api.newSession();
        sessionRequestRef.current += 1;
        applySession(target);
      }
      clearSessionError(target.id);
      beginRun(target.id, target);
      const attachments: Attachment[] = [];
      for (const file of files) {
        const { data, mime } = await readFileAsBase64(file);
        attachments.push(
          await api.saveAttachment(target.id, file.name, mime, data),
        );
      }
      await api.sendMessage(target.id, trimmed, attachments);
    } catch (err) {
      if (target) endRun(target.id);
      setSessionError(
        errorMessage(err),
        target?.id ?? sessionRef.current?.id ?? null,
      );
      throw err;
    }
  }, [
    applySession,
    beginRun,
    clearSessionError,
    endRun,
    setSessionError,
  ]);

  const stop = useCallback(async () => {
    try {
      await api.cancelTurn();
    } catch (err) {
      setSessionError(errorMessage(err));
    }
  }, [setSessionError]);

  const retry = useCallback(async () => {
    const current = sessionRef.current;
    if (!current) return;
    if (runningSessionIdRef.current) {
      setNotice({
        level: "warn",
        message: "其他会话正在运行，请等待完成或先停止",
      });
      return;
    }
    try {
      clearSessionError(current.id);
      beginRun(current.id, current);
      await api.retryTurn(current.id);
    } catch (err) {
      endRun(current.id);
      setSessionError(errorMessage(err), current.id);
    }
  }, [beginRun, clearSessionError, endRun, setSessionError]);

  const compact = useCallback(async () => {
    const current = sessionRef.current;
    if (!current || runningSessionIdRef.current) return;
    try {
      clearSessionError(current.id);
      beginRun(current.id, current);
      const compacted = await api.compactSession(current.id);
      if (!compacted) {
        setNotice({ level: "info", message: "消息太少，无需压缩" });
      }
      if (sessionRef.current?.id === current.id) {
        await loadSession(current.id);
      }
    } catch (err) {
      endRun(current.id);
      setSessionError(errorMessage(err), current.id);
    }
  }, [beginRun, clearSessionError, endRun, loadSession, setSessionError]);

  const newSession = useCallback(async () => {
    try {
      const view = await api.newSession();
      sessionRequestRef.current += 1;
      applySession(view);
      await refreshSessions();
    } catch (err) {
      setSessionError(errorMessage(err));
    }
  }, [applySession, refreshSessions, setSessionError]);

  const updateSessionSetup = useCallback(
    async (workspace: string, environment: SessionEnvironment) => {
      const current = sessionRef.current;
      if (!current) return;
      try {
        if (runningSessionIdRef.current) {
          const message = "有会话正在运行，请等待完成或先停止";
          setSessionError(message, current.id);
          throw new Error(message);
        }
        const view = await api.updateSessionSetup(
          current.id,
          workspace,
          environment,
        );
        if (sessionRef.current?.id !== current.id) return;
        applySession(view);
        clearSessionError(current.id);
      } catch (err) {
        setSessionError(errorMessage(err), current.id);
        throw err;
      }
    },
    [applySession, clearSessionError, setSessionError],
  );

  const selectSession = useCallback(
    async (id: string) => {
      if (sessionRef.current?.id === id) return;
      try {
        if (
          runningSessionIdRef.current === id &&
          runSessionRef.current?.id === id
        ) {
          // 切回运行中的会话时直接用缓存视图，避免请求与实时事件互相覆盖。
          sessionRequestRef.current += 1;
          applySession(runSessionRef.current);
        } else {
          await loadSession(id);
        }
      } catch (err) {
        setSessionError(errorMessage(err));
      }
    },
    [applySession, loadSession, setSessionError],
  );

  const deleteSession = useCallback(
    async (id: string) => {
      if (runningSessionIdRef.current) return;
      try {
        await api.deleteSession(id);
        const list = await api.listSessions();
        setSessions(list);
        if (sessionRef.current?.id === id) {
          if (list.length > 0) {
            await loadSession(list[0].id);
          } else {
            const view = await api.newSession();
            sessionRequestRef.current += 1;
            applySession(view);
            setSessions(await api.listSessions());
          }
        }
      } catch (err) {
        setSessionError(errorMessage(err));
      }
    },
    [applySession, loadSession, setSessionError],
  );

  const renameSession = useCallback(
    async (id: string, title: string) => {
      try {
        await api.renameSession(id, title);
        await refreshSessions();
        const current = sessionRef.current;
        if (current && current.id === id) {
          applySession({ ...current, title });
        }
      } catch (err) {
        setSessionError(errorMessage(err));
      }
    },
    [applySession, refreshSessions, setSessionError],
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

  const clearError = useCallback(() => {
    clearSessionError(sessionRef.current?.id ?? null);
  }, [clearSessionError]);

  return useMemo(
    () => ({
      config,
      appInfo,
      sessions,
      session,
      busy,
      sessionBusy,
      runningSessionId,
      streamingText,
      streamingReasoning,
      liveTools,
      error: visibleError,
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
      sessionBusy,
      runningSessionId,
      streamingText,
      streamingReasoning,
      liveTools,
      visibleError,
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
