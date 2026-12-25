import { memo, useEffect, useMemo, useRef } from "react";

import Composer, { type ComposerInjection } from "../components/Composer";
import ContextBar from "../components/ContextBar";
import Icon, { BrandMark } from "../components/Icon";
import MessageItem from "../components/MessageItem";
import SessionSetup from "../components/SessionSetup";
import SlotItems from "../components/SlotItems";
import StatsPanel from "../components/StatsPanel";
import StreamingBubble from "../components/StreamingBubble";
import type { AgentController, LiveTool } from "../lib/useAgent";
import { environmentLabel } from "../lib/environment";
import type { ProotController } from "../lib/useProot";
import type { PluginsController } from "../lib/usePlugins";
import type { Message, View } from "../types";

interface Props {
  agent: AgentController;
  plugins: PluginsController;
  proot: ProotController;
  navigate: (view: View) => void;
  onOpenSidebar: () => void;
  /** Compact variant used inside the reader's AI dialog. */
  embedded?: boolean;
  injection?: ComposerInjection | null;
  onInjectionConsumed?: (id: number) => void;
}

const suggestions = [
  {
    title: "看看工作区",
    desc: "列出当前目录的文件，快速了解项目",
    text: "列出当前工作区的文件",
  },
  {
    title: "写个小文件",
    desc: "创建 hello.txt 并写入内容，再读回验证",
    text: "创建一个 hello.txt 并写入内容，然后读回",
  },
  {
    title: "认识我的工具",
    desc: "介绍可用的工具、技能、插件与 MCP",
    text: "介绍一下你有哪些工具和技能",
  },
];

function greetingFor(hour: number): string {
  if (hour < 5) return "夜深了";
  if (hour < 12) return "上午好";
  if (hour < 18) return "下午好";
  return "晚上好";
}

function ChatView({
  agent,
  plugins,
  proot,
  navigate,
  onOpenSidebar,
  embedded = false,
  injection,
  onInjectionConsumed,
}: Props) {
  const messages = agent.session?.messages ?? [];
  const scrollRef = useRef<HTMLDivElement>(null);
  const atBottomRef = useRef(true);
  const lastSessionRef = useRef<string | null>(null);
  const sessionId = agent.session?.id ?? "";
  const sessionBusy = agent.sessionBusy;

  const toolResults = useMemo(() => {
    const map = new Map<string, Message>();
    for (const message of messages) {
      if (message.role === "tool" && message.tool_call_id) {
        map.set(message.tool_call_id, message);
      }
    }
    return map;
  }, [messages]);

  const visibleMessages = useMemo(
    () =>
      messages.filter(
        (message) => message.role !== "tool" && !message.hidden,
      ),
    [messages],
  );
  const hasConversation = visibleMessages.some(
    (message) => message.role !== "system",
  );

  // 工具卡属于某条 assistant 消息（按 tool_call_id 对应）；运行中的状态先由
  // liveTools 提供，回合结束后由持久化的 tool 消息提供。
  const liveTools = useMemo(() => {
    const map = new Map<string, LiveTool>();
    for (const tool of agent.liveTools) {
      map.set(tool.id, tool);
    }
    return map;
  }, [agent.liveTools]);

  // 跟随滚动，但用户主动上翻时不强行拉回底部；键盘弹出/收起时保持贴底。
  useEffect(() => {
    const element = scrollRef.current;
    if (!element) return;
    const updateAtBottom = () => {
      atBottomRef.current =
        element.scrollHeight - element.scrollTop - element.clientHeight < 80;
    };
    const keepAtBottomOnResize = () => {
      // 空会话的“会话设置”卡片可能比可视区高，此时保持在最顶部而不是滚到底。
      if (element.querySelector(".empty-state")) {
        element.scrollTop = 0;
        return;
      }
      if (atBottomRef.current) {
        element.scrollTop = element.scrollHeight;
      }
    };
    updateAtBottom();
    element.addEventListener("scroll", updateAtBottom, { passive: true });
    window.addEventListener("resize", keepAtBottomOnResize);
    const viewport = window.visualViewport;
    viewport?.addEventListener("resize", keepAtBottomOnResize);
    return () => {
      element.removeEventListener("scroll", updateAtBottom);
      window.removeEventListener("resize", keepAtBottomOnResize);
      viewport?.removeEventListener("resize", keepAtBottomOnResize);
    };
  }, []);

  useEffect(() => {
    const element = scrollRef.current;
    if (!element) return;
    if (lastSessionRef.current !== sessionId) {
      lastSessionRef.current = sessionId;
      atBottomRef.current = true;
    }
    if (!hasConversation) {
      element.scrollTop = 0;
      atBottomRef.current = true;
      return;
    }
    if (atBottomRef.current) {
      element.scrollTop = element.scrollHeight;
    }
  }, [
    sessionId,
    hasConversation,
    visibleMessages.length,
    sessionBusy,
    sessionBusy ? agent.streamingText : "",
    sessionBusy ? agent.liveTools.length : 0,
  ]);

  const showReasoning = agent.config?.ui.show_reasoning ?? true;
  const environment = agent.session?.environment;
  const greeting = greetingFor(new Date().getHours());

  return (
    <section
      className={`view chat-view${embedded ? " is-embedded" : ""}${
        agent.statsOpen ? " with-stats" : ""
      }`}
    >
      {!embedded ? (
        <header className="view-header">
          <button
            type="button"
            className="icon-btn menu-btn"
            aria-label="打开侧边栏"
            title="打开侧边栏"
            onClick={onOpenSidebar}
          >
            <Icon name="menu" size={18} />
          </button>
          <div className="view-title">
            <strong>{agent.session?.title ?? "MinAgent"}</strong>
            <small className="view-subtitle">
              <Icon name="folder" size={12} />
              <span>{agent.session?.workspace ?? "未选择工作区"}</span>
              {environment?.kind === "proot" ? (
                <span className="view-env-badge">
                  {environmentLabel(environment, proot.status?.environments)}
                </span>
              ) : null}
            </small>
          </div>
          <div className="view-actions">
            {environment?.kind === "proot" ? (
              <span className="view-env-mobile">
                {environmentLabel(environment, proot.status?.environments)}
              </span>
            ) : null}
            <SlotItems slot="chat_header" plugins={plugins} navigate={navigate} />
            <ContextBar
              context={agent.session?.context ?? null}
              unavailable={
                agent.session
                  ? agent.session.model.error ?? "当前模型不可用"
                  : "正在加载会话"
              }
              busy={sessionBusy}
              statsOpen={agent.statsOpen}
              onToggleStats={() => agent.setStatsOpen(!agent.statsOpen)}
              onCompact={() => {
                agent.compact().catch(() => undefined);
              }}
            />
          </div>
        </header>
      ) : null}

      {agent.session && agent.session.compactions.length > 0 ? (
        <div className="compaction-banner">
          已压缩 {agent.session.compactions.length} 次历史
          {agent.session.context
            ? `；摘要 tokens ≈ ${agent.session.context.summary_tokens}`
            : ""}
          {agent.session.summary ? (
            <details>
              <summary>查看摘要</summary>
              <pre>{agent.session.summary}</pre>
            </details>
          ) : null}
        </div>
      ) : null}

      <div className={`chat-body ${agent.statsOpen ? "with-stats" : ""}`}>
        <div
          className={`messages ${
            !hasConversation && !sessionBusy ? "is-empty" : ""
          }`}
          ref={scrollRef}
        >
          {visibleMessages.map((message) => (
            <MessageItem
              key={message.id}
              message={message}
              toolResults={toolResults}
              liveTools={liveTools}
              busy={sessionBusy}
              showReasoning={showReasoning}
              sessionId={agent.session?.id ?? ""}
              plugins={plugins}
              navigate={navigate}
            />
          ))}

          {!hasConversation && !sessionBusy && embedded ? (
            <div className="reader-chat-empty">
              <span className="reader-chat-empty-mark" aria-hidden="true">
                <BrandMark size={18} />
              </span>
              <h3>从论文里带一段过来</h3>
              <p>
                在 PDF 上选中文字后右键「引用」，或用「快速截图」框选区域。
                内容会填进下方输入框，由你确认后再发送。
              </p>
            </div>
          ) : null}

          {!hasConversation && !sessionBusy && !embedded ? (
            <div className="empty-state">
              <div className="empty-head">
                <div className="empty-mark" aria-hidden="true">
                  <BrandMark size={21} />
                </div>
                <div className="empty-intro">
                  <span className="empty-eyebrow">本地智能工作台</span>
                  <h2>{greeting}，想做点什么？</h2>
                </div>
              </div>
              <p className="empty-lede">
                MinAgent 可以执行命令、读写文件，也能调用技能、插件与 MCP
                工具。描述目标，剩下的交给它。
              </p>
              <SessionSetup agent={agent} proot={proot} navigate={navigate} />
              <div className="suggestions-head">
                <span>快速开始</span>
                <span>点击即发送</span>
              </div>
              <div className="suggestions">
                {suggestions.map(({ title, desc, text }, index) => (
                  <button
                    key={text}
                    type="button"
                    className="suggestion"
                    disabled={sessionBusy}
                    onClick={() => agent.send(text).catch(() => undefined)}
                  >
                    <span className="suggestion-top">
                      <span className="suggestion-index" aria-hidden="true">
                        {String(index + 1).padStart(2, "0")}
                      </span>
                      <Icon
                        name="arrow-up"
                        size={14}
                        className="suggestion-arrow"
                      />
                    </span>
                    <span className="suggestion-title">{title}</span>
                    <span className="suggestion-desc">{desc}</span>
                  </button>
                ))}
              </div>
              <div className="empty-foot">
                <span>
                  <kbd>⏎</kbd> 发送
                </span>
                <span>
                  <kbd>⇧⏎</kbd> 换行
                </span>
                <span>工具以当前用户权限运行</span>
              </div>
            </div>
          ) : null}

          {sessionBusy &&
          (agent.streamingText ||
            agent.streamingReasoning ||
            !agent.liveTools.some((tool) => tool.running)) ? (
            <StreamingBubble
              text={agent.streamingText}
              reasoning={agent.streamingReasoning}
              showReasoning={showReasoning}
              sessionId={agent.session?.id ?? ""}
            />
          ) : null}
        </div>

        {agent.statsOpen ? (
          <StatsPanel
            context={agent.session?.context ?? null}
            stats={agent.session?.stats ?? null}
            onClose={() => agent.setStatsOpen(false)}
          />
        ) : null}
      </div>

      {agent.error ? (
        <div className="error-banner">
          <Icon name="alert" size={15} />
          <span>{agent.error}</span>
          <div className="error-actions">
            <button
              type="button"
              className="btn btn-sm"
              onClick={() => agent.retry().catch(() => undefined)}
              disabled={sessionBusy}
            >
              重试
            </button>
            <button
              type="button"
              className="icon-btn"
              aria-label="关闭错误提示"
              onClick={agent.clearError}
            >
              <Icon name="close" size={14} />
            </button>
          </div>
        </div>
      ) : null}

      <SlotItems slot="composer_toolbar" plugins={plugins} navigate={navigate} compact />
      <Composer
        busy={sessionBusy}
        config={agent.config}
        model={agent.session?.model ?? null}
        onSend={(text, files) => agent.send(text, files)}
        onStop={() => {
          agent.stop().catch(() => undefined);
        }}
        onSetModel={(providerId, modelId) =>
          agent.setSessionModel(providerId, modelId)
        }
        onSetReasoning={(effort) => agent.setSessionReasoning(effort)}
        onConfigure={() => navigate({ kind: "settings" })}
        injection={injection}
        onInjectionConsumed={onInjectionConsumed}
      />
    </section>
  );
}

export default memo(ChatView);
