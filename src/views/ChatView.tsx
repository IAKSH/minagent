import { useEffect, useMemo, useRef } from "react";

import Composer from "../components/Composer";
import ContextBar from "../components/ContextBar";
import Icon from "../components/Icon";
import MessageItem from "../components/MessageItem";
import SlotItems from "../components/SlotItems";
import StatsPanel from "../components/StatsPanel";
import StreamingBubble from "../components/StreamingBubble";
import type { AgentController } from "../lib/useAgent";
import type { PluginsController } from "../lib/usePlugins";
import type { Message, View } from "../types";

interface Props {
  agent: AgentController;
  plugins: PluginsController;
  navigate: (view: View) => void;
  onOpenSidebar: () => void;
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

export default function ChatView({
  agent,
  plugins,
  navigate,
  onOpenSidebar,
}: Props) {
  const messages = agent.session?.messages ?? [];
  const scrollRef = useRef<HTMLDivElement>(null);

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
    () => messages.filter((message) => message.role !== "tool"),
    [messages],
  );

  useEffect(() => {
    const element = scrollRef.current;
    if (element) {
      element.scrollTop = element.scrollHeight;
    }
  }, [visibleMessages.length, agent.streamingText, agent.busy, agent.liveTools.length]);

  const showReasoning = agent.config?.ui.show_reasoning ?? true;

  return (
    <section className={`view chat-view${agent.statsOpen ? " with-stats" : ""}`}>
      <header className="view-header">
        <button
          type="button"
          className="icon-btn menu-btn"
          aria-label="打开侧边栏"
          onClick={onOpenSidebar}
        >
          <Icon name="menu" size={18} />
        </button>
        <div className="view-title">
          <strong>{agent.session?.title ?? "MinAgent"}</strong>
          <small className="view-subtitle">
            <Icon name="folder" size={12} />
            <span>{agent.session?.workspace ?? "未选择工作区"}</span>
          </small>
        </div>
        <div className="view-actions">
          <SlotItems slot="chat_header" plugins={plugins} navigate={navigate} />
        </div>
      </header>

      <ContextBar
        context={agent.session?.context ?? null}
        busy={agent.busy}
        statsOpen={agent.statsOpen}
        onToggleStats={() => agent.setStatsOpen(!agent.statsOpen)}
        onCompact={() => {
          agent.compact().catch(() => undefined);
        }}
      />

      {agent.session && agent.session.compactions.length > 0 ? (
        <div className="compaction-banner">
          已压缩 {agent.session.compactions.length} 次历史；摘要 tokens ≈{" "}
          {agent.session.context.summary_tokens}
          {agent.session.summary ? (
            <details>
              <summary>查看摘要</summary>
              <pre>{agent.session.summary}</pre>
            </details>
          ) : null}
        </div>
      ) : null}

      <div className={`chat-body ${agent.statsOpen ? "with-stats" : ""}`}>
        <div className="messages" ref={scrollRef}>
          {visibleMessages.length === 0 && !agent.busy ? (
            <div className="empty-state">
              <div className="empty-mark" aria-hidden="true">
                ✻
              </div>
              <h2>今天想做点什么？</h2>
              <p>
                MinAgent 可以执行命令、读写文件，并加载技能、插件与 MCP
                工具。描述目标，剩下的交给 Agent。
              </p>
              <div className="suggestions">
                {suggestions.map(({ title, desc, text }) => (
                  <button
                    key={text}
                    type="button"
                    className="suggestion"
                    onClick={() => agent.send(text).catch(() => undefined)}
                  >
                    <span className="suggestion-title">{title}</span>
                    <span className="suggestion-desc">{desc}</span>
                    <Icon
                      name="arrow-up"
                      size={13}
                      className="suggestion-arrow"
                    />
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

          {visibleMessages.map((message) => (
            <MessageItem
              key={message.id}
              message={message}
              toolResults={toolResults}
              showReasoning={showReasoning}
              plugins={plugins}
              navigate={navigate}
            />
          ))}

          {agent.busy ? (
            <StreamingBubble
              text={agent.streamingText}
              reasoning={agent.streamingReasoning}
              tools={agent.liveTools}
              showReasoning={showReasoning}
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
              disabled={agent.busy}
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
        busy={agent.busy}
        onSend={(text) => {
          agent.send(text).catch(() => undefined);
        }}
        onStop={() => {
          agent.stop().catch(() => undefined);
        }}
      />
    </section>
  );
}
