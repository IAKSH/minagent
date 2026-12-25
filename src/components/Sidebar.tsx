import { useEffect, useMemo, useRef, useState } from "react";

import Icon, { BrandMark } from "./Icon";
import SlotItems from "./SlotItems";
import ThemeToggle from "./ThemeToggle";
import { formatTime, truncate } from "../lib/format";
import type { AgentController } from "../lib/useAgent";
import type { PluginsController } from "../lib/usePlugins";
import type { Theme } from "../lib/useTheme";
import type { View } from "../types";

interface Props {
  agent: AgentController;
  plugins: PluginsController;
  view: View;
  navigate: (view: View) => void;
  open: boolean;
  onClose: () => void;
  onCollapse: () => void;
  theme: Theme;
  onToggleTheme: () => void;
}

const navGroups = [
  {
    label: "工作台",
    items: [
      { kind: "reader", label: "阅读", icon: "book" },
      { kind: "chat", label: "聊天", icon: "chat" },
    ],
  },
  {
    label: "扩展",
    items: [
      { kind: "skills", label: "技能", icon: "sparkle" },
      { kind: "plugins", label: "插件", icon: "plug" },
      { kind: "mcp", label: "MCP", icon: "server" },
    ],
  },
  {
    label: "偏好",
    items: [{ kind: "settings", label: "设置", icon: "sliders" }],
  },
] as const;

export default function Sidebar({
  agent,
  plugins,
  view,
  navigate,
  open,
  onClose,
  onCollapse,
  theme,
  onToggleTheme,
}: Props) {
  const [query, setQuery] = useState("");
  const filteredSessions = useMemo(() => {
    const needle = query.trim().toLocaleLowerCase();
    if (!needle) return agent.sessions;
    return agent.sessions.filter((session) =>
      session.title.toLocaleLowerCase().includes(needle),
    );
  }, [agent.sessions, query]);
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

  const touchStartX = useRef<number | null>(null);
  const scrollRef = useRef<HTMLDivElement>(null);

  // 新会话/切换会话后，让当前会话保持在列表可见范围内，避免选中项藏在滚动区外。
  useEffect(() => {
    const container = scrollRef.current;
    if (!container) return;
    const active = container.querySelector<HTMLElement>(".session-item.active");
    if (!active) return;
    const containerBox = container.getBoundingClientRect();
    const activeBox = active.getBoundingClientRect();
    if (activeBox.top < containerBox.top + 8) {
      container.scrollTop -= containerBox.top + 8 - activeBox.top;
    } else if (activeBox.bottom > containerBox.bottom - 8) {
      container.scrollTop += activeBox.bottom - (containerBox.bottom - 8);
    }
  }, [agent.session?.id, filteredSessions.length]);

  return (
    <>
      {open ? (
        <button
          type="button"
          className="sidebar-backdrop"
          aria-label="关闭侧边栏"
          onClick={onClose}
        />
      ) : null}
      <aside
        className={`sidebar ${open ? "open" : ""}`}
        onTouchStart={(event) => {
          touchStartX.current = event.touches[0]?.clientX ?? null;
        }}
        onTouchEnd={(event) => {
          const start = touchStartX.current;
          touchStartX.current = null;
          if (start === null || !open) return;
          const end = event.changedTouches[0]?.clientX ?? start;
          // 手机上从右向左滑动关闭抽屉
          if (end - start < -60) onClose();
        }}
      >
        <div className="brand">
          <span className="brand-logo" aria-hidden="true">
            <BrandMark size={19} />
          </span>
          <div className="brand-text">
            <strong>MinAgent</strong>
            <small>本地智能工作台</small>
          </div>
          <button
            type="button"
            className="icon-btn sidebar-collapse"
            aria-label="折叠侧边栏"
            title="折叠侧边栏"
            onClick={onCollapse}
          >
            <Icon name="panel-left" size={16} />
          </button>
          <button
            type="button"
            className="icon-btn sidebar-close"
            aria-label="关闭侧边栏"
            onClick={onClose}
          >
            <Icon name="close" size={16} />
          </button>
        </div>

        <button
          type="button"
          className="btn btn-primary new-chat"
          onClick={() => {
            agent.newSession().catch(() => undefined);
            navigate({ kind: "chat" });
          }}
        >
          <Icon name="plus" size={16} />
          <span>新会话</span>
        </button>

        <nav className="nav" aria-label="主导航">
          {navGroups.map((group) => (
            <div className="nav-group" key={group.label}>
              <div className="nav-label">{group.label}</div>
              {group.items.map(({ kind, label, icon }) => {
                const active =
                  view.kind === kind ||
                  (kind === "plugins" && view.kind === "plugin");
                return (
                  <button
                    key={kind}
                    type="button"
                    className={`nav-item ${active ? "active" : ""}`}
                    aria-current={active ? "page" : undefined}
                    onClick={() => navigate({ kind })}
                  >
                    <Icon name={icon} size={16} />
                    <span>{label}</span>
                  </button>
                );
              })}
            </div>
          ))}
        </nav>

        <div className="sidebar-scroll" ref={scrollRef}>
          <div className="session-head">
            <span className="section-title">会话</span>
            <span className="session-count">{agent.sessions.length}</span>
          </div>
          <div className="session-search">
            <Icon name="search" size={14} />
            <input
              type="text"
              value={query}
              onChange={(event) => setQuery(event.target.value)}
              placeholder="搜索会话"
              aria-label="搜索会话"
              enterKeyHint="search"
              autoComplete="off"
              spellCheck={false}
            />
            {query ? (
              <button
                type="button"
                className="session-search-clear"
                aria-label="清空会话搜索"
                onClick={() => setQuery("")}
              >
                <Icon name="close" size={12} />
              </button>
            ) : null}
          </div>
          <div className="session-list">
            {filteredSessions.length === 0 ? (
              <div className="empty-hint">
                {query ? "没有匹配的会话" : "暂无会话"}
              </div>
            ) : (
              filteredSessions.map((session) => {
                const running = agent.runningSessionIds.includes(session.id);
                return (
                  <div
                    key={session.id}
                    className={`session-item ${
                      agent.session?.id === session.id ? "active" : ""
                    } ${running ? "running" : ""}`}
                  >
                    <button
                      type="button"
                      className="session-main"
                      title={session.title}
                      onClick={() => {
                        agent.selectSession(session.id).catch(() => undefined);
                        navigate({ kind: "chat" });
                      }}
                    >
                      <span className="session-title-row">
                        {running ? (
                          <span className="session-running" aria-hidden="true">
                            <span className="session-running-spinner" />
                          </span>
                        ) : null}
                        <span className="session-title">
                          {truncate(session.title, 28)}
                        </span>
                      </span>
                      <span className="session-meta">
                        {running ? "运行中 · " : ""}
                        {session.message_count} 条 ·{" "}
                        {formatTime(session.updated_at)}
                      </span>
                    </button>
                    <div className="session-tools">
                      <button
                        type="button"
                        className="icon-btn"
                        title="重命名"
                        aria-label="重命名会话"
                        disabled={running}
                        onClick={() => {
                          const title = window.prompt("会话名称", session.title);
                          if (title !== null) {
                            agent
                              .renameSession(session.id, title)
                              .catch(() => undefined);
                          }
                        }}
                      >
                        <Icon name="pencil" size={14} />
                      </button>
                      <button
                        type="button"
                        className="icon-btn danger"
                        title="删除"
                        aria-label="删除会话"
                        disabled={running}
                        onClick={() => {
                          if (window.confirm(`删除会话「${session.title}」？`)) {
                            agent.deleteSession(session.id).catch(() => undefined);
                          }
                        }}
                      >
                        <Icon name="trash" size={14} />
                      </button>
                    </div>
                  </div>
                );
              })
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
        </div>

        <div className="sidebar-footer">
          <SlotItems
            slot="sidebar_footer"
            plugins={plugins}
            navigate={navigate}
            compact
          />
          <div className="sidebar-footer-row">
            <div className="status-line">
              <span className={`status-dot ${agent.busy ? "busy" : ""}`} />
              {agent.busy ? "运行中…" : agent.session ? "就绪" : "初始化…"}
            </div>
            <ThemeToggle theme={theme} onToggle={onToggleTheme} />
          </div>
        </div>
      </aside>
    </>
  );
}
