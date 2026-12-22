import { useCallback, useEffect, useMemo, useRef, useState } from "react";

import type {
  AppInfo,
  Attachment,
  Config,
  Message,
  ReaderDocument,
  ReasoningEffort,
  SessionView,
  SessionSummary,
  SessionEnvironment,
  ToastMessage,
} from "../types";
import { truncateOutputTail } from "./format";
import { readFileAsBase64 } from "./files";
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

interface RunState {
  streamingText: string;
  streamingReasoning: string;
  liveTools: LiveTool[];
  view: SessionView | null;
}

const EMPTY_TOOLS: LiveTool[] = [];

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
  /** 是否有任意会话正在运行。 */
  busy: boolean;
  /** 当前查看的会话是否正在运行。 */
  sessionBusy: boolean;
  /** 正在运行的会话 ID 列表；用于会话栏标记与启动/恢复校准。 */
  runningSessionIds: string[];
  streamingText: string;
  streamingReasoning: string;
  liveTools: LiveTool[];
  error: string | null;
  notice: ToastMessage | null;
  statsOpen: boolean;
  setStatsOpen: (open: boolean) => void;
  send: (text: string, files?: File[]) => Promise<void>;
  /** 记录阅读器当前打开的 PDF；下一次发送时作为系统消息附在用户消息前。 */
  setReaderDocument: (document: ReaderDocument | null) => void;
  stop: () => Promise<void>;
  retry: () => Promise<void>;
  compact: () => Promise<void>;
  newSession: () => Promise<void>;
  updateSessionSetup: (
    workspace: string,
    environment: SessionEnvironment,
  ) => Promise<void>;
  setSessionModel: (providerId: string, modelId: string) => Promise<void>;
  setSessionReasoning: (reasoningEffort: ReasoningEffort | null) => Promise<void>;
  selectSession: (id: string) => Promise<void>;
  deleteSession: (id: string) => Promise<void>;
  renameSession: (id: string, title: string) => Promise<void>;
  refreshConfig: () => Promise<void>;
  saveConfig: (config: Config) => Promise<Config>;
  refreshSessions: () => Promise<void>;
  clearError: () => void;
}

export function useAgent(): AgentController {
  const [config, setConfig] = useState<Config | null>(null);
  const [appInfo, setAppInfo] = useState<AppInfo | null>(null);
  const [sessions, setSessions] = useState<SessionSummary[]>([]);
  const [session, setSession] = useState<SessionView | null>(null);
  const [runs, setRuns] = useState<Record<string, RunState>>({});
  const [errors, setErrors] = useState<Record<string, string>>({});
  const [notice, setNotice] = useState<ToastMessage | null>(null);
  const [statsOpen, setStatsOpen] = useState(false);

  const sessionRef = useRef<SessionView | null>(null);
  const runsRef = useRef<Record<string, RunState>>({});
  const readerDocumentRef = useRef<ReaderDocument | null>(null);
  const sessionRequestRef = useRef(0);
  const initialized = useRef(false);

  const runningSessionIds = useMemo(() => Object.keys(runs), [runs]);
  const busy = runningSessionIds.length > 0;
  const currentRun = session ? runs[session.id] : undefined;
  const sessionBusy = Boolean(currentRun);
  const streamingText = currentRun?.streamingText ?? "";
  const streamingReasoning = currentRun?.streamingReasoning ?? "";
  const liveTools = currentRun?.liveTools ?? EMPTY_TOOLS;
  const visibleError = errors[session?.id ?? ""] ?? errors[""] ?? null;

  useEffect(() => {
    sessionRef.current = session;
  }, [session]);

  useEffect(() => {
    syncNativeRunActive(busy);
  }, [busy]);

  const applySession = useCallback((view: SessionView | null) => {
    sessionRef.current = view;
    setSession(view);
  }, []);

  const commitRuns = useCallback((next: Record<string, RunState>) => {
    runsRef.current = next;
    setRuns(next);
  }, []);

  const updateRun = useCallback(
    (id: string, update: (run: RunState) => RunState) => {
      const previous = runsRef.current;
      const current = previous[id];
      if (!current) return;
      commitRuns({ ...previous, [id]: update(current) });
    },
    [commitRuns],
  );

  const createRun = useCallback(
    (id: string, view: SessionView | null) => {
      commitRuns({
        ...runsRef.current,
        [id]: {
          streamingText: "",
          streamingReasoning: "",
          liveTools: [],
          view,
        },
      });
    },
    [commitRuns],
  );

  const endRun = useCallback(
    (id: string) => {
      if (!(id in runsRef.current)) return;
      const next = { ...runsRef.current };
      delete next[id];
      commitRuns(next);
    },
    [commitRuns],
  );

  const setRunView = useCallback(
    (id: string, view: SessionView) => {
      if (runsRef.current[id]) {
        updateRun(id, (run) => ({ ...run, view }));
      }
      if (sessionRef.current?.id === id) applySession(view);
    },
    [applySession, updateRun],
  );

  const beginRun = useCallback(
    (id: string, view: SessionView | null) => {
      createRun(id, view);
    },
    [createRun],
  );

  const setSessionError = useCallback(
    (message: string, sessionId?: string | null) => {
      const key =
        sessionId === undefined ? (sessionRef.current?.id ?? "") : (sessionId ?? "");
      setErrors((previous) => ({ ...previous, [key]: message }));
    },
    [],
  );

  const clearSessionError = useCallback((sessionId: string) => {
    setErrors((previous) => {
      if (!(sessionId in previous)) return previous;
      const next = { ...previous };
      delete next[sessionId];
      return next;
    });
  }, []);

  const setReaderDocument = useCallback((document: ReaderDocument | null) => {
    readerDocumentRef.current = document;
  }, []);

  const appendRunMessage = useCallback(
    (id: string, message: Message) => {
      const run = runsRef.current[id];
      const base =
        run?.view ?? (sessionRef.current?.id === id ? sessionRef.current : null);
      if (!base) return;
      const view = { ...base, messages: [...base.messages, message] };
      if (run) updateRun(id, (current) => ({ ...current, view }));
      if (sessionRef.current?.id === id) applySession(view);
    },
    [applySession, updateRun],
  );

  // 运行会话没有缓存视图时（如启动时已有后台运行）从落盘快照补齐，
  // 之后的实时事件会继续叠加到该视图上。
  const hydrateRun = useCallback(
    async (id: string) => {
      try {
        const view = await api.getSession(id);
        const run = runsRef.current[id];
        if (!run || run.view) return;
        setRunView(id, view);
      } catch {
        // 运行事件仍可继续填充，无法取到初始视图时保留空缓存。
      }
    },
    [setRunView],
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
      const run = runsRef.current[id];
      applySession(run?.view ?? view);
      if (run && !run.view) updateRun(id, (current) => ({ ...current, view }));
    },
    [applySession, updateRun],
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
    for (const id of status.sessions) {
      if (!runsRef.current[id]) createRun(id, null);
    }
    if (status.sessions.length > 0) {
      const id = status.sessions[0];
      const view = await api.getSession(id);
      const run = runsRef.current[id];
      if (run && !run.view) updateRun(id, (current) => ({ ...current, view }));
      applySession(runsRef.current[id]?.view ?? view);
      for (const other of status.sessions.slice(1)) {
        hydrateRun(other).catch(() => undefined);
      }
      return;
    }
    if (list.length > 0) {
      await loadSession(list[0].id);
    } else {
      const view = await api.newSession();
      applySession(view);
      setSessions(await api.listSessions());
    }
  }, [applySession, createRun, hydrateRun, loadSession, updateRun]);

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
          const id = event.session_id;
          if (!runsRef.current[id]) {
            const viewed =
              sessionRef.current?.id === id ? sessionRef.current : null;
            createRun(id, viewed);
            if (!viewed) hydrateRun(id).catch(() => undefined);
          } else if (!runsRef.current[id].view && sessionRef.current?.id === id) {
            const viewed = sessionRef.current;
            updateRun(id, (run) => ({ ...run, view: viewed }));
          }
          break;
        }
        case "user_message":
          appendRunMessage(event.session_id, event.message);
          break;
        case "system_message":
          appendRunMessage(event.session_id, event.message);
          break;
        case "assistant_delta": {
          const id = event.session_id;
          updateRun(id, (run) => ({
            ...run,
            streamingText: run.streamingText + event.text,
          }));
          break;
        }
        case "reasoning_delta": {
          const id = event.session_id;
          updateRun(id, (run) => ({
            ...run,
            streamingReasoning: run.streamingReasoning + event.text,
          }));
          break;
        }
        case "assistant_message": {
          const id = event.session_id;
          appendRunMessage(id, event.message);
          updateRun(id, (run) => ({
            ...run,
            streamingText: "",
            streamingReasoning: "",
          }));
          break;
        }
        case "tool_started": {
          const id = event.session_id;
          updateRun(id, (run) => ({
            ...run,
            liveTools: [
              ...run.liveTools.filter((tool) => tool.id !== event.id),
              { id: event.id, name: event.name, args: event.args, running: true },
            ],
          }));
          break;
        }
        case "tool_output_delta": {
          const id = event.session_id;
          updateRun(id, (run) => ({
            ...run,
            liveTools: run.liveTools.map((tool) =>
              tool.id === event.id && tool.running
                ? { ...tool, output: appendLiveOutput(tool, event.text) }
                : tool,
            ),
          }));
          break;
        }
        case "tool_finished": {
          const id = event.session_id;
          updateRun(id, (run) => ({
            ...run,
            liveTools: run.liveTools.map((tool) =>
              tool.id === event.id
                ? {
                    ...tool,
                    running: false,
                    ok: event.ok,
                    output: event.output,
                  }
                : tool,
            ),
          }));
          break;
        }
        case "turn_finished": {
          const id = event.session_id;
          if (runsRef.current[id]) {
            updateRun(id, (run) => ({
              ...run,
              view: event.session,
              streamingText: "",
              streamingReasoning: "",
              liveTools: [],
            }));
          }
          if (sessionRef.current?.id === id) applySession(event.session);
          break;
        }
        case "run_finished": {
          const id = event.session_id;
          endRun(id);
          if (event.error) {
            setSessionError(event.error, id);
          } else if (event.canceled) {
            setNotice({ level: "info", message: "已停止本轮运行" });
          }
          refreshSessions().catch(() => undefined);
          if (sessionRef.current?.id === id) {
            api
              .getSession(id)
              .then((view) => {
                if (runsRef.current[id]) return;
                if (sessionRef.current?.id === id) applySession(view);
              })
              .catch(() => undefined);
          }
          break;
        }
        case "notice":
          setNotice({ level: event.level, message: event.message });
          if (event.level === "error" && event.session_id) {
            setSessionError(event.message, event.session_id);
          }
          break;
        case "context_compacted":
          setNotice({
            level: "info",
            message: `已压缩 ${event.removed_messages} 条历史消息`,
          });
          break;
        case "usage":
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
    createRun,
    endRun,
    hydrateRun,
    refreshSessions,
    setSessionError,
    updateRun,
  ]);

  useEffect(() => {
    if (!notice) return;
    const timer = window.setTimeout(() => setNotice(null), 4000);
    return () => window.clearTimeout(timer);
  }, [notice]);

  // Android 切回前台时校准运行状态：后台期间事件可能丢失或运行已结束，
  // 用后端的运行会话列表重建本地运行状态，避免界面卡在 busy 或通知残留。
  useEffect(() => {
    const onVisibilityChange = () => {
      if (document.visibilityState !== "visible") return;
      api
        .getStatus()
        .then((status) => {
          const active = new Set(status.sessions);
          let next = runsRef.current;
          let changed = false;
          for (const id of Object.keys(next)) {
            if (!active.has(id)) {
              if (!changed) {
                next = { ...next };
                changed = true;
              }
              delete next[id];
            }
          }
          if (changed) commitRuns(next);
          for (const id of status.sessions) {
            if (!runsRef.current[id]) {
              createRun(id, null);
              hydrateRun(id).catch(() => undefined);
            }
          }
          const current = sessionRef.current;
          if (current && !runsRef.current[current.id]) {
            loadSession(current.id).catch(() => undefined);
          }
          refreshSessions().catch(() => undefined);
        })
        .catch(() => undefined);
    };
    document.addEventListener("visibilitychange", onVisibilityChange);
    return () => {
      document.removeEventListener("visibilitychange", onVisibilityChange);
    };
  }, [
    commitRuns,
    createRun,
    hydrateRun,
    loadSession,
    refreshSessions,
    updateRun,
  ]);

  const send = useCallback(
    async (text: string, files: File[] = []) => {
      const trimmed = text.trim();
      if (!trimmed && files.length === 0) return;
      let target = sessionRef.current;
      if (!target) {
        try {
          target = await api.newSession();
          sessionRequestRef.current += 1;
          applySession(target);
          refreshSessions().catch(() => undefined);
        } catch (err) {
          setSessionError(errorMessage(err), null);
          throw err;
        }
      }
      if (runsRef.current[target.id]) {
        const message = "当前会话正在运行，请等待完成或先停止";
        setNotice({ level: "warn", message });
        throw new Error(message);
      }
      clearSessionError(target.id);
      beginRun(target.id, target);
      try {
        const attachments: Attachment[] = [];
        for (const file of files) {
          const { data, mime } = await readFileAsBase64(file);
          attachments.push(
            await api.saveAttachment(target.id, file.name, mime, data),
          );
        }
        const readerDocument = readerDocumentRef.current;
        await api.sendMessage(target.id, trimmed, attachments, readerDocument);
        if (readerDocumentRef.current === readerDocument) {
          readerDocumentRef.current = null;
        }
      } catch (err) {
        endRun(target.id);
        setSessionError(errorMessage(err), target.id);
        throw err;
      }
    },
    [
      applySession,
      beginRun,
      clearSessionError,
      endRun,
      refreshSessions,
      setSessionError,
    ],
  );

  const stop = useCallback(async () => {
    const current = sessionRef.current;
    if (!current) return;
    try {
      await api.cancelTurn(current.id);
    } catch (err) {
      setSessionError(errorMessage(err), current.id);
    }
  }, [setSessionError]);

  const retry = useCallback(async () => {
    const current = sessionRef.current;
    if (!current) return;
    if (runsRef.current[current.id]) {
      setNotice({
        level: "warn",
        message: "当前会话正在运行，请等待完成或先停止",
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
    if (!current || runsRef.current[current.id]) return;
    try {
      clearSessionError(current.id);
      beginRun(current.id, current);
      await api.compactSession(current.id);
    } catch (err) {
      endRun(current.id);
      setSessionError(errorMessage(err), current.id);
    }
  }, [beginRun, clearSessionError, endRun, setSessionError]);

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
      if (runsRef.current[current.id]) {
        const message = "当前会话正在运行，请等待完成后再修改会话设置";
        setSessionError(message, current.id);
        throw new Error(message);
      }
      try {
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

  const setSessionModel = useCallback(
    async (providerId: string, modelId: string) => {
      const current = sessionRef.current;
      if (!current) return;
      if (runsRef.current[current.id]) {
        const message = "当前会话正在运行，结束或停止后才能切换模型";
        setSessionError(message, current.id);
        throw new Error(message);
      }
      try {
        const view = await api.setSessionModel(current.id, providerId, modelId);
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

  const setSessionReasoning = useCallback(
    async (reasoningEffort: ReasoningEffort | null) => {
      const current = sessionRef.current;
      if (!current) return;
      if (runsRef.current[current.id]) {
        const message = "当前会话正在运行，结束或停止后才能修改推理等级";
        setSessionError(message, current.id);
        throw new Error(message);
      }
      try {
        const view = await api.setSessionReasoning(current.id, reasoningEffort);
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
        const cached = runsRef.current[id]?.view;
        if (cached) {
          // 切回运行中的会话时直接用缓存视图，避免请求与实时事件互相覆盖。
          sessionRequestRef.current += 1;
          applySession(cached);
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
      if (runsRef.current[id]) return;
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
    const current = sessionRef.current;
    if (current && !runsRef.current[current.id]) {
      try {
        const view = await api.getSession(current.id);
        if (sessionRef.current?.id === current.id) applySession(view);
      } catch (err) {
        setSessionError(errorMessage(err), current.id);
      }
    }
    return saved;
  }, [applySession, setSessionError]);

  const clearError = useCallback(() => {
    const key = sessionRef.current?.id ?? "";
    setErrors((previous) => {
      const next = { ...previous };
      delete next[key];
      delete next[""];
      return next;
    });
  }, []);

  return useMemo(
    () => ({
      config,
      appInfo,
      sessions,
      session,
      busy,
      sessionBusy,
      runningSessionIds,
      streamingText,
      streamingReasoning,
      liveTools,
      error: visibleError,
      notice,
      statsOpen,
      setStatsOpen,
      send,
      setReaderDocument,
      stop,
      retry,
      compact,
      newSession,
      updateSessionSetup,
      setSessionModel,
      setSessionReasoning,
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
      runningSessionIds,
      streamingText,
      streamingReasoning,
      liveTools,
      visibleError,
      notice,
      statsOpen,
      send,
      setReaderDocument,
      stop,
      retry,
      compact,
      newSession,
      updateSessionSetup,
      setSessionModel,
      setSessionReasoning,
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
