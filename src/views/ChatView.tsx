import { useEffect, useMemo, useRef } from "react";

import Composer from "../components/Composer";
import ContextBar from "../components/ContextBar";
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
    <section className="view chat-view">
      <header className="view-header">
        <button type="button" className="icon-btn menu-btn" onClick={onOpenSidebar}>
          ☰
        </button>
        <div className="view-title">
          <strong>{agent.session?.title ?? "MinAgent"}</strong>
          <small>{agent.session?.workspace ?? "未选择工作区"}</small>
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
              <h2>开始一个任务</h2>
              <p>Agent 可以执行命令、读写文件、加载技能与插件工具。</p>
              <div className="suggestions">
                {[
                  "列出当前工作区的文件",
                  "创建一个 hello.txt 并写入内容，然后读回",
                  "介绍一下你有哪些工具和技能",
                ].map((text) => (
                  <button
                    key={text}
                    type="button"
                    className="suggestion"
                    onClick={() => agent.send(text).catch(() => undefined)}
                  >
                    {text}
                  </button>
                ))}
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
            <button type="button" className="icon-btn" onClick={agent.clearError}>
              ×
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

