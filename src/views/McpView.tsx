import { useState } from "react";

import Icon from "../components/Icon";
import { errorMessage } from "../lib/ipc";
import type { McpController } from "../lib/useMcp";
import type {
  McpServerConfig,
  McpServerInfo,
  McpStatus,
  McpTransport,
} from "../types";

interface Props {
  mcp: McpController;
  onOpenSidebar: () => void;
}

interface Draft {
  id: string;
  name: string;
  enabled: boolean;
  transport: McpTransport;
  command: string;
  argsText: string;
  envText: string;
  cwd: string;
  url: string;
  headersText: string;
  timeout_ms: number;
}

const statusText: Record<McpStatus, string> = {
  ready: "就绪",
  connecting: "连接中",
  error: "错误",
  disabled: "已禁用",
};

function emptyDraft(): Draft {
  return {
    id: "",
    name: "",
    enabled: true,
    transport: "stdio",
    command: "",
    argsText: "",
    envText: "",
    cwd: "",
    url: "",
    headersText: "",
    timeout_ms: 30000,
  };
}

function toDraft(server: McpServerInfo): Draft {
  return {
    id: server.id,
    name: server.name,
    enabled: server.enabled,
    transport: server.transport,
    command: server.command ?? "",
    argsText: server.args.join("\n"),
    envText: Object.entries(server.env)
      .map(([key, value]) => `${key}=${value}`)
      .join("\n"),
    cwd: server.cwd ?? "",
    url: server.url ?? "",
    headersText: Object.entries(server.headers)
      .map(([key, value]) => `${key}: ${value}`)
      .join("\n"),
    timeout_ms: server.timeout_ms,
  };
}

function parseMap(text: string, separator: "=" | ":"): Record<string, string> {
  const map: Record<string, string> = {};
  for (const line of text.split("\n")) {
    const trimmed = line.trim();
    if (!trimmed || trimmed.startsWith("#")) continue;
    const index = trimmed.indexOf(separator);
    if (index <= 0) continue;
    map[trimmed.slice(0, index).trim()] = trimmed.slice(index + 1).trim();
  }
  return map;
}

function fromDraft(draft: Draft): McpServerConfig {
  return {
    id: draft.id.trim(),
    name: draft.name.trim(),
    enabled: draft.enabled,
    transport: draft.transport,
    command: draft.transport === "stdio" ? draft.command.trim() : null,
    args:
      draft.transport === "stdio"
        ? draft.argsText
            .split("\n")
            .map((line) => line.trim())
            .filter(Boolean)
        : [],
    env:
      draft.transport === "stdio"
        ? parseMap(draft.envText, "=")
        : {},
    cwd: draft.transport === "stdio" && draft.cwd.trim() ? draft.cwd.trim() : null,
    url: draft.transport === "http" ? draft.url.trim() : null,
    headers:
      draft.transport === "http"
        ? parseMap(draft.headersText, ":")
        : {},
    timeout_ms: draft.timeout_ms,
  };
}

export default function McpView({ mcp, onOpenSidebar }: Props) {
  const [draft, setDraft] = useState<Draft | null>(null);
  const [editingExisting, setEditingExisting] = useState(false);
  const [error, setError] = useState<string | null>(null);
  const [busyId, setBusyId] = useState<string | null>(null);

  const patch = (apply: (draft: Draft) => void) => {
    setDraft((prev) => {
      if (!prev) return prev;
      const next = { ...prev };
      apply(next);
      return next;
    });
  };

  const startNew = () => {
    setDraft(emptyDraft());
    setEditingExisting(false);
    setError(null);
  };

  const startEdit = (server: McpServerInfo) => {
    setDraft(toDraft(server));
    setEditingExisting(true);
    setError(null);
  };

  const save = async () => {
    if (!draft) return;
    setError(null);
    try {
      await mcp.save(fromDraft(draft));
      setDraft(null);
    } catch (error) {
      setError(errorMessage(error));
    }
  };

  const remove = async (id: string) => {
    if (!window.confirm(`删除 MCP 服务器「${id}」？`)) return;
    setBusyId(id);
    try {
      await mcp.remove(id);
    } catch (error) {
      setError(errorMessage(error));
    } finally {
      setBusyId(null);
    }
  };

  const toggle = async (server: McpServerInfo, enabled: boolean) => {
    setBusyId(server.id);
    try {
      await mcp.setEnabled(server.id, enabled);
    } catch (error) {
      setError(errorMessage(error));
    } finally {
      setBusyId(null);
    }
  };

  return (
    <section className="view">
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
          <strong>MCP</strong>
          <small>Model Context Protocol 服务器（stdio / Streamable HTTP）</small>
        </div>
        <div className="view-actions">
          <button type="button" className="btn btn-sm" onClick={startNew}>
            添加
          </button>
          <button
            type="button"
            className="btn btn-sm"
            disabled={mcp.loading}
            onClick={() => {
              mcp.reload().catch((error) => setError(errorMessage(error)));
            }}
          >
            {mcp.loading ? "刷新中…" : "重连全部"}
          </button>
        </div>
      </header>

      <div className="warning-box">
        stdio 服务器会作为子进程运行，拥有当前用户权限且没有沙盒；只添加可信命令。Android
        上通常只能启动系统二进制，建议使用 HTTP 传输。
      </div>

      {error ? <div className="inline-error">{error}</div> : null}

      {draft ? (
        <div className="mcp-form">
          <h3>{editingExisting ? `编辑 ${draft.id}` : "添加 MCP 服务器"}</h3>
          <div className="form-row">
            <label className="form-field">
              <span>ID</span>
              <input
                value={draft.id}
                disabled={editingExisting}
                placeholder="fetch"
                onChange={(event) => patch((next) => { next.id = event.target.value; })}
              />
            </label>
            <label className="form-field">
              <span>名称</span>
              <input
                value={draft.name}
                placeholder="Fetch"
                onChange={(event) => patch((next) => { next.name = event.target.value; })}
              />
            </label>
            <label className="form-field">
              <span>传输</span>
              <select
                value={draft.transport}
                onChange={(event) =>
                  patch((next) => {
                    next.transport = event.target.value as McpTransport;
                  })
                }
              >
                <option value="stdio">stdio</option>
                <option value="http">http</option>
              </select>
            </label>
            <label className="form-field">
              <span>超时（ms）</span>
              <input
                type="number"
                min="1000"
                step="1000"
                value={draft.timeout_ms}
                onChange={(event) =>
                  patch((next) => {
                    next.timeout_ms = Number(event.target.value);
                  })
                }
              />
            </label>
          </div>

          {draft.transport === "stdio" ? (
            <>
              <label className="form-field">
                <span>命令</span>
                <input
                  value={draft.command}
                  placeholder="uvx"
                  onChange={(event) =>
                    patch((next) => {
                      next.command = event.target.value;
                    })
                  }
                />
              </label>
              <label className="form-field">
                <span>参数（每行一个）</span>
                <textarea
                  rows={3}
                  value={draft.argsText}
                  placeholder="mcp-server-fetch"
                  onChange={(event) =>
                    patch((next) => {
                      next.argsText = event.target.value;
                    })
                  }
                />
              </label>
              <div className="form-row">
                <label className="form-field grow">
                  <span>环境变量（KEY=VALUE，每行一个）</span>
                  <textarea
                    rows={2}
                    value={draft.envText}
                    onChange={(event) =>
                      patch((next) => {
                        next.envText = event.target.value;
                      })
                    }
                  />
                </label>
                <label className="form-field grow">
                  <span>工作目录（可选）</span>
                  <input
                    value={draft.cwd}
                    onChange={(event) =>
                      patch((next) => {
                        next.cwd = event.target.value;
                      })
                    }
                  />
                </label>
              </div>
            </>
          ) : (
            <>
              <label className="form-field">
                <span>URL</span>
                <input
                  value={draft.url}
                  placeholder="https://example.com/mcp"
                  onChange={(event) =>
                    patch((next) => {
                      next.url = event.target.value;
                    })
                  }
                />
              </label>
              <label className="form-field">
                <span>请求头（KEY: VALUE，每行一个）</span>
                <textarea
                  rows={3}
                  value={draft.headersText}
                  placeholder="Authorization: Bearer ..."
                  onChange={(event) =>
                    patch((next) => {
                      next.headersText = event.target.value;
                    })
                  }
                />
              </label>
            </>
          )}

          <div className="editor-actions">
            <label className="checkbox-line">
              <input
                type="checkbox"
                checked={draft.enabled}
                onChange={(event) =>
                  patch((next) => {
                    next.enabled = event.target.checked;
                  })
                }
              />
              <span>保存后立即启用</span>
            </label>
            <button type="button" className="btn" onClick={() => setDraft(null)}>
              取消
            </button>
            <button type="button" className="btn btn-primary" onClick={() => save().catch(() => undefined)}>
              保存
            </button>
          </div>
        </div>
      ) : null}

      <div className="plugin-list">
        {mcp.servers.length === 0 ? (
          <div className="empty-state">
            <h2>还没有 MCP 服务器</h2>
            <p>
              添加一个 stdio 服务器（例如 <code>uvx mcp-server-fetch</code>）或 Streamable HTTP
              URL；连接成功后它的工具会出现在 Agent 的工具列表中。
            </p>
          </div>
        ) : (
          mcp.servers.map((server) => (
            <article className="plugin-card" key={server.id}>
              <div className="plugin-card-head">
                <div>
                  <strong>{server.name || server.id}</strong>
                  <span className="plugin-id">{server.id}</span>
                  <span className="plugin-version">{server.transport}</span>
                </div>
                <div className="plugin-card-actions">
                  <span className={`badge ${server.status}`}>
                    {statusText[server.status]}
                  </span>
                  <label className="switch" title={server.enabled ? "禁用" : "启用"}>
                    <input
                      type="checkbox"
                      checked={server.enabled}
                      disabled={busyId === server.id}
                      onChange={(event) =>
                        toggle(server, event.target.checked).catch(() => undefined)
                      }
                    />
                    <span />
                  </label>
                </div>
              </div>

              {server.error ? <div className="inline-error">{server.error}</div> : null}

              <div className="mcp-meta">
                {server.transport === "stdio" ? (
                  <code>
                    {server.command ?? ""} {(server.args ?? []).join(" ")}
                  </code>
                ) : (
                  <code>{server.url ?? ""}</code>
                )}
                <span className="muted">超时 {server.timeout_ms}ms</span>
              </div>

              {server.tools.length > 0 ? (
                <div className="plugin-section">
                  <div className="section-label">工具（{server.tools.length}）</div>
                  <div className="mcp-tools">
                    {server.tools.map((tool) => (
                      <code key={tool.name} title={tool.description}>
                        {tool.llm_name}
                      </code>
                    ))}
                  </div>
                </div>
              ) : null}

              <div className="plugin-card-foot">
                <span className="muted">
                  {server.status === "ready" ? "已连接" : "未连接"}
                </span>
                <div className="plugin-card-actions">
                  <button type="button" className="btn btn-sm" onClick={() => startEdit(server)}>
                    编辑
                  </button>
                  <button
                    type="button"
                    className="btn btn-sm"
                    disabled={busyId === server.id}
                    onClick={() => remove(server.id).catch(() => undefined)}
                  >
                    删除
                  </button>
                </div>
              </div>
            </article>
          ))
        )}
      </div>
    </section>
  );
}
