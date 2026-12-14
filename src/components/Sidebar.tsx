import { formatTime, truncate } from "../lib/format";
import type { AgentController } from "../lib/useAgent";
import type { PluginsController } from "../lib/usePlugins";
import type { View } from "../types";
import SlotItems from "./SlotItems";

interface Props {
  agent: AgentController;
  plugins: PluginsController;
  view: View;
  navigate: (view: View) => void;
  open: boolean;
  onClose: () => void;
}

export default function Sidebar({
  agent,
  plugins,
  view,
  navigate,
  open,
  onClose,
}: Props) {
  const readyPlugins = new Set(
    plugins.plugins
      .filter((plugin) => plugin.status === "ready" && !plugin.disabled)
      .map((plugin) => plugin.id),
  );
  const pluginPages = [
    ...Object.entries(plugins.ui)
      .filter(([pluginId]) => readyPlugins.has(pluginId))
      .flatMap(([pluginId, state]) =>
        state.pages.map((page) => ({
          pluginId,
          pageId: page.id,
          title: page.title,
          js: false,
        })),
      ),
    ...plugins.jsPages
      .filter((page) => readyPlugins.has(page.pluginId))
      .map((page) => ({
        pluginId: page.pluginId,
        pageId: page.id,
        title: page.title,
        js: true,
      })),
  ];

  return (
    <>
      {open ? <button type="button" className="sidebar-backdrop" onClick={onClose} /> : null}
      <aside className={`sidebar ${open ? "open" : ""}`}>
        <div className="brand">
          <span className="brand-logo">M</span>
          <div>
            <strong>MinAgent</strong>
            <small>本地 Agent 框架</small>
          </div>
        </div>

        <button
          type="button"
          className="btn btn-primary new-chat"
          disabled={agent.busy}
          onClick={() => {
            agent.newSession().catch(() => undefined);
            navigate({ kind: "chat" });
          }}
        >
          + 新会话
        </button>

        <nav className="nav">
          {(
            [
              ["chat", "聊天"],
              ["skills", "技能"],
              ["plugins", "插件"],
              ["mcp", "MCP"],
              ["settings", "设置"],
            ] as const
          ).map(([kind, label]) => (
            <button
              key={kind}
              type="button"
              className={`nav-item ${view.kind === kind ? "active" : ""}`}
              onClick={() => navigate({ kind })}
            >
              {label}
            </button>
          ))}
        </nav>

        <div className="section-title">会话</div>
        <div className="session-list">
          {agent.sessions.length === 0 ? (
            <div className="empty-hint">暂无会话</div>
          ) : (
            agent.sessions.map((session) => (
              <div
                key={session.id}
                className={`session-item ${
                  agent.session?.id === session.id ? "active" : ""
                }`}
              >
                <button
                  type="button"
                  className="session-main"
                  disabled={agent.busy}
                  onClick={() => {
                    agent.selectSession(session.id).catch(() => undefined);
                    navigate({ kind: "chat" });
                  }}
                >
                  <span className="session-title">
                    {truncate(session.title, 28)}
                  </span>
                  <span className="session-meta">
                    {session.message_count} 条 · {formatTime(session.updated_at)}
                  </span>
                </button>
                <button
                  type="button"
                  className="icon-btn"
                  title="重命名"
                  disabled={agent.busy}
                  onClick={() => {
                    const title = window.prompt("会话名称", session.title);
                    if (title !== null) {
                      agent.renameSession(session.id, title).catch(() => undefined);
                    }
                  }}
                >
                  ✎
                </button>
                <button
                  type="button"
                  className="icon-btn danger"
                  title="删除"
                  disabled={agent.busy}
                  onClick={() => {
                    if (window.confirm(`删除会话「${session.title}」？`)) {
                      agent.deleteSession(session.id).catch(() => undefined);
                    }
                  }}
                >
                  ×
                </button>
              </div>
            ))
          )}
        </div>

        {pluginPages.length > 0 ? (
          <>
            <div className="section-title">插件页面</div>
            <div className="plugin-pages">
              {pluginPages.map((page) => (
                <button
                  key={`${page.pluginId}:${page.pageId}:${page.js}`}
                  type="button"
                  className={`page-item ${
                    view.kind === "plugin" &&
                    view.pluginId === page.pluginId &&
                    view.pageId === page.pageId
                      ? "active"
                      : ""
                  }`}
                  onClick={() =>
                    navigate({
                      kind: "plugin",
                      pluginId: page.pluginId,
                      pageId: page.pageId,
                      js: page.js,
                    })
                  }
                >
                  <span>{page.title}</span>
                  <small>{page.pluginId}</small>
                </button>
              ))}
            </div>
          </>
        ) : null}

        <div className="sidebar-footer">
          <SlotItems
            slot="sidebar_footer"
            plugins={plugins}
            navigate={navigate}
            compact
          />
          <div className="status-line">
            <span className={`status-dot ${agent.busy ? "busy" : ""}`} />
            {agent.busy ? "运行中…" : agent.session ? "就绪" : "初始化…"}
          </div>
        </div>
      </aside>
    </>
  );
}

