import { useEffect, useState } from "react";

import Icon from "../components/Icon";
import SlotItems from "../components/SlotItems";
import { api, errorMessage } from "../lib/ipc";
import type { AgentController } from "../lib/useAgent";
import { pickDirectory } from "../lib/pickDirectory";
import type { ProotController } from "../lib/useProot";
import type { PluginsController } from "../lib/usePlugins";
import type { Theme } from "../lib/useTheme";
import type { Config, View, WebSearchProvider } from "../types";

function clone<T>(value: T): T {
  return JSON.parse(JSON.stringify(value)) as T;
}

function formatBytes(bytes: number): string {
  if (bytes >= 1024 * 1024) return `${(bytes / 1024 / 1024).toFixed(1)} MB`;
  if (bytes >= 1024) return `${Math.round(bytes / 1024)} KB`;
  return `${bytes} B`;
}

interface Props {
  agent: AgentController;
  plugins: PluginsController;
  proot: ProotController;
  navigate: (view: View) => void;
  onOpenSidebar: () => void;
  theme: Theme;
  onSetTheme: (theme: Theme) => void;
}

export default function SettingsView({
  agent,
  plugins,
  proot,
  navigate,
  onOpenSidebar,
  theme,
  onSetTheme,
}: Props) {
  const [draft, setDraft] = useState<Config | null>(null);
  const [extraBody, setExtraBody] = useState("");
  const [models, setModels] = useState<string[]>([]);
  const [fetchingModels, setFetchingModels] = useState(false);
  const [saving, setSaving] = useState(false);
  const [webTestQuery, setWebTestQuery] = useState("");
  const [webTestResult, setWebTestResult] = useState("");
  const [webTestError, setWebTestError] = useState<string | null>(null);
  const [testingWeb, setTestingWeb] = useState(false);
  const [removeCandidate, setRemoveCandidate] = useState<string | null>(null);
  const [message, setMessage] = useState<string | null>(null);
  const [error, setError] = useState<string | null>(null);

  useEffect(() => {
    if (!agent.config) return;
    setDraft(clone(agent.config));
    setExtraBody(
      agent.config.provider.extra_body
        ? JSON.stringify(agent.config.provider.extra_body, null, 2)
        : "",
    );
  }, [agent.config]);

  const patch = (apply: (next: Config) => void) => {
    setDraft((prev) => {
      if (!prev) return prev;
      const next = clone(prev);
      apply(next);
      return next;
    });
  };

  const fetchModels = async () => {
    setFetchingModels(true);
    setError(null);
    try {
      setModels(await api.listModels());
      setMessage("模型列表已更新");
    } catch (err) {
      setError(errorMessage(err));
    } finally {
      setFetchingModels(false);
    }
  };

  const save = async () => {
    if (!draft) return;
    let extra: unknown = null;
    if (extraBody.trim()) {
      try {
        extra = JSON.parse(extraBody);
      } catch {
        setError("extra_body 不是合法 JSON");
        return;
      }
    }
    const next: Config = {
      ...draft,
      provider: { ...draft.provider, extra_body: extra },
    };
    setSaving(true);
    setError(null);
    setMessage(null);
    try {
      await agent.saveConfig(next);
      setMessage("配置已保存");
      plugins.notify("配置已保存");
    } catch (err) {
      setError(errorMessage(err));
    } finally {
      setSaving(false);
    }
  };

  const testWebSearch = async () => {
    if (!draft) return;
    setTestingWeb(true);
    setWebTestError(null);
    try {
      setWebTestResult(await api.testWebSearch(draft.web, webTestQuery));
    } catch (err) {
      setWebTestResult("");
      setWebTestError(errorMessage(err));
    } finally {
      setTestingWeb(false);
    }
  };

  const chooseDefaultWorkspace = async () => {
    try {
      const picked = await pickDirectory(draft?.workspace || agent.appInfo?.workspace);
      if (!picked) return;
      patch((next) => {
        next.workspace = picked;
      });
    } catch (err) {
      setError(errorMessage(err));
    }
  };

  const info = agent.appInfo;

  return (
    <section className="view settings-view">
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
          <strong>设置</strong>
          <small>Provider、上下文、Agent、联网与工作区</small>
        </div>
        <div className="view-actions">
          <button
            type="button"
            className="btn btn-sm"
            onClick={() => {
              if (agent.config) {
                setDraft(clone(agent.config));
                setExtraBody(
                  agent.config.provider.extra_body
                    ? JSON.stringify(agent.config.provider.extra_body, null, 2)
                    : "",
                );
              }
            }}
            disabled={!agent.config}
          >
            重置
          </button>
          <button
            type="button"
            className="btn btn-primary btn-sm"
            onClick={() => {
              save().catch(() => undefined);
            }}
            disabled={!draft || saving}
          >
            {saving ? "保存中…" : "保存"}
          </button>
        </div>
      </header>

      {error ? <div className="inline-error">{error}</div> : null}
      {message ? <div className="inline-success">{message}</div> : null}

      {draft ? (
        <div className="settings-body">
          <section className="settings-section appearance-section">
            <div className="section-head">
              <h3>外观</h3>
              <span className="section-note">一键切换，立即生效</span>
            </div>
            <div className="theme-options" role="radiogroup" aria-label="主题模式">
              {(
                [
                  {
                    mode: "light",
                    icon: "sun",
                    name: "日间模式",
                    desc: "蓝白底色，适合白天与明亮环境",
                  },
                  {
                    mode: "dark",
                    icon: "moon",
                    name: "夜间模式",
                    desc: "深色界面，适合夜间与低光环境",
                  },
                ] as const
              ).map(({ mode, icon, name, desc }) => (
                <button
                  key={mode}
                  type="button"
                  role="radio"
                  aria-checked={theme === mode}
                  className={`theme-option ${theme === mode ? "active" : ""}`}
                  onClick={() => onSetTheme(mode)}
                >
                  <span className={`theme-swatch ${mode}`} aria-hidden="true">
                    <span className="swatch-side" />
                    <span className="swatch-main">
                      <i />
                      <i />
                      <i />
                    </span>
                  </span>
                  <span className="theme-option-text">
                    <span className="theme-option-name">
                      <Icon name={icon} size={14} />
                      {name}
                    </span>
                    <small>{desc}</small>
                  </span>
                  <span className="theme-check" aria-hidden="true">
                    {theme === mode ? <Icon name="check" size={14} /> : null}
                  </span>
                </button>
              ))}
            </div>
            <p className="hint">
              主题偏好保存在本机，下次启动自动应用；未手动切换时跟随系统外观。
            </p>
          </section>

          <section className="settings-section">
            <h3>Provider（OpenAI 兼容）</h3>
            <label className="form-field">
              <span>Base URL</span>
              <input
                value={draft.provider.base_url}
                onChange={(event) =>
                  patch((next) => {
                    next.provider.base_url = event.target.value;
                  })
                }
              />
            </label>
            <label className="form-field">
              <span>API Key（明文保存在本机配置中）</span>
              <input
                type="password"
                value={draft.provider.api_key}
                placeholder="留空则读取 OPENAI_API_KEY 环境变量"
                onChange={(event) =>
                  patch((next) => {
                    next.provider.api_key = event.target.value;
                  })
                }
              />
            </label>
            <div className="form-row">
              <label className="form-field grow">
                <span>模型</span>
                <input
                  list="model-options"
                  value={draft.provider.model}
                  onChange={(event) =>
                    patch((next) => {
                      next.provider.model = event.target.value;
                    })
                  }
                />
                <datalist id="model-options">
                  {models.map((model) => (
                    <option key={model} value={model} />
                  ))}
                </datalist>
              </label>
              <button
                type="button"
                className="btn"
                onClick={() => {
                  fetchModels().catch(() => undefined);
                }}
                disabled={fetchingModels}
              >
                {fetchingModels ? "获取中…" : "获取模型"}
              </button>
            </div>
            <div className="form-row">
              <label className="form-field">
                <span>temperature</span>
                <input
                  type="number"
                  step="0.1"
                  min="0"
                  max="2"
                  value={draft.provider.temperature}
                  onChange={(event) =>
                    patch((next) => {
                      next.provider.temperature = Number(event.target.value);
                    })
                  }
                />
              </label>
              <label className="form-field">
                <span>max output tokens</span>
                <input
                  type="number"
                  min="256"
                  step="256"
                  value={draft.provider.max_output_tokens}
                  onChange={(event) =>
                    patch((next) => {
                      next.provider.max_output_tokens = Number(event.target.value);
                    })
                  }
                />
              </label>
              <label className="form-field">
                <span>reasoning_effort</span>
                <select
                  value={draft.provider.reasoning_effort ?? ""}
                  onChange={(event) =>
                    patch((next) => {
                      next.provider.reasoning_effort = event.target.value || null;
                    })
                  }
                >
                  <option value="">默认</option>
                  <option value="low">low</option>
                  <option value="medium">medium</option>
                  <option value="high">high</option>
                </select>
              </label>
            </div>
            <label className="checkbox-line">
              <input
                type="checkbox"
                checked={draft.provider.include_usage}
                onChange={(event) =>
                  patch((next) => {
                    next.provider.include_usage = event.target.checked;
                  })
                }
              />
              <span>请求 usage（stream_options.include_usage）</span>
            </label>
            <label className="form-field">
              <span>extra_body（JSON，透传到请求体）</span>
              <textarea
                rows={4}
                value={extraBody}
                placeholder='例如 {"enable_thinking": true}'
                onChange={(event) => setExtraBody(event.target.value)}
              />
            </label>
          </section>

          <section className="settings-section">
            <h3>上下文</h3>
            <div className="form-row">
              <label className="form-field">
                <span>context window</span>
                <input
                  type="number"
                  min="1024"
                  step="1024"
                  value={draft.context.context_window}
                  onChange={(event) =>
                    patch((next) => {
                      next.context.context_window = Number(event.target.value);
                    })
                  }
                />
              </label>
              <label className="form-field">
                <span>压缩阈值</span>
                <input
                  type="number"
                  min="0.1"
                  max="0.95"
                  step="0.05"
                  value={draft.context.compression_threshold}
                  onChange={(event) =>
                    patch((next) => {
                      next.context.compression_threshold = Number(event.target.value);
                    })
                  }
                />
              </label>
              <label className="form-field">
                <span>保留最近消息数</span>
                <input
                  type="number"
                  min="2"
                  max="100"
                  value={draft.context.keep_recent_messages}
                  onChange={(event) =>
                    patch((next) => {
                      next.context.keep_recent_messages = Number(event.target.value);
                    })
                  }
                />
              </label>
              <label className="form-field">
                <span>摘要 max tokens</span>
                <input
                  type="number"
                  min="128"
                  step="128"
                  value={draft.context.summary_max_tokens}
                  onChange={(event) =>
                    patch((next) => {
                      next.context.summary_max_tokens = Number(event.target.value);
                    })
                  }
                />
              </label>
            </div>
          </section>

          <section className="settings-section">
            <h3>Agent</h3>
            <div className="form-row">
              <label className="form-field">
                <span>最大工具轮数</span>
                <input
                  type="number"
                  min="1"
                  max="100"
                  value={draft.agent.max_iterations}
                  onChange={(event) =>
                    patch((next) => {
                      next.agent.max_iterations = Number(event.target.value);
                    })
                  }
                />
              </label>
              <label className="form-field">
                <span>工具输出上限（字符）</span>
                <input
                  type="number"
                  min="1000"
                  step="1000"
                  value={draft.agent.max_tool_output_chars}
                  onChange={(event) =>
                    patch((next) => {
                      next.agent.max_tool_output_chars = Number(event.target.value);
                    })
                  }
                />
              </label>
              <label className="form-field">
                <span>命令超时（秒）</span>
                <input
                  type="number"
                  min="1"
                  max="3600"
                  value={draft.agent.shell_timeout_secs}
                  onChange={(event) =>
                    patch((next) => {
                      next.agent.shell_timeout_secs = Number(event.target.value);
                    })
                  }
                />
              </label>
              <label className="form-field">
                <span>插件超时（毫秒）</span>
                <input
                  type="number"
                  min="1000"
                  step="1000"
                  value={draft.agent.plugin_timeout_ms}
                  onChange={(event) =>
                    patch((next) => {
                      next.agent.plugin_timeout_ms = Number(event.target.value);
                    })
                  }
                />
              </label>
            </div>
            <label className="checkbox-line">
              <input
                type="checkbox"
                checked={draft.ui.show_reasoning}
                onChange={(event) =>
                  patch((next) => {
                    next.ui.show_reasoning = event.target.checked;
                  })
                }
              />
              <span>显示思考过程</span>
            </label>
            <label className="checkbox-line">
              <input
                type="checkbox"
                checked={draft.ui.thinking_tags}
                onChange={(event) =>
                  patch((next) => {
                    next.ui.thinking_tags = event.target.checked;
                  })
                }
              />
              <span>解析 &lt;thinking&gt; 标签</span>
            </label>
          </section>

          <section className="settings-section">
            <h3>联网搜索（web_search / web_fetch）</h3>
            <label className="checkbox-line">
              <input
                type="checkbox"
                checked={draft.web.enabled}
                onChange={(event) =>
                  patch((next) => {
                    next.web.enabled = event.target.checked;
                  })
                }
              />
              <span>启用联网工具（关闭后模型看不到这两个工具）</span>
            </label>
            <div className="form-row">
              <label className="form-field">
                <span>搜索来源</span>
                <select
                  value={draft.web.provider}
                  onChange={(event) =>
                    patch((next) => {
                      next.web.provider = event.target.value as WebSearchProvider;
                    })
                  }
                >
                  <option value="bing">Bing 中国网页（免费，无需 Key）</option>
                  <option value="searxng">自建 SearXNG（JSON API）</option>
                </select>
              </label>
              <label className="form-field">
                <span>每次最多结果数</span>
                <input
                  type="number"
                  min={1}
                  max={10}
                  value={draft.web.max_results}
                  onChange={(event) =>
                    patch((next) => {
                      next.web.max_results = Number(event.target.value);
                    })
                  }
                />
              </label>
              <label className="form-field">
                <span>超时（秒）</span>
                <input
                  type="number"
                  min={5}
                  max={120}
                  value={draft.web.timeout_secs}
                  onChange={(event) =>
                    patch((next) => {
                      next.web.timeout_secs = Number(event.target.value);
                    })
                  }
                />
              </label>
            </div>
            {draft.web.provider === "searxng" ? (
              <label className="form-field">
                <span>SearXNG 地址</span>
                <input
                  value={draft.web.searxng_url}
                  placeholder="http://127.0.0.1:8888"
                  onChange={(event) =>
                    patch((next) => {
                      next.web.searxng_url = event.target.value;
                    })
                  }
                />
              </label>
            ) : null}
            <label className="form-field">
              <span>网页正文上限（字符）</span>
              <input
                type="number"
                min={1000}
                max={200000}
                step={1000}
                value={draft.web.fetch_max_chars}
                onChange={(event) =>
                  patch((next) => {
                    next.web.fetch_max_chars = Number(event.target.value);
                  })
                }
              />
            </label>
            <div className="form-row">
              <label className="form-field grow">
                <span>测试搜索</span>
                <input
                  value={webTestQuery}
                  placeholder="输入关键词，用当前草稿配置试搜一次"
                  onChange={(event) => setWebTestQuery(event.target.value)}
                />
              </label>
              <button
                type="button"
                className="btn"
                onClick={() => {
                  testWebSearch().catch(() => undefined);
                }}
                disabled={testingWeb || !webTestQuery.trim()}
              >
                {testingWeb ? "搜索中…" : "测试"}
              </button>
            </div>
            {webTestError ? <div className="inline-error">{webTestError}</div> : null}
            {webTestResult ? (
              <label className="form-field">
                <span>测试结果</span>
                <textarea readOnly rows={6} value={webTestResult} />
              </label>
            ) : null}
            <div className="hint">
              Bing 中国走网页检索而非官方 API，可能受地区、反爬或页面改版影响；SearXNG
              需在 settings.yml 的 search.formats 中启用 json。搜索与抓取的网页内容会作为不可信数据交给模型，回答需附来源。
            </div>
          </section>

          <section className="settings-section">
            <h3>工作区</h3>
            <label className="form-field">
              <span>路径（留空使用应用默认工作区）</span>
              <div className="input-with-button">
                <input
                  value={draft.workspace ?? ""}
                  placeholder={info?.workspace ?? ""}
                  onChange={(event) =>
                    patch((next) => {
                      next.workspace = event.target.value || null;
                    })
                  }
                />
                {info?.platform !== "android" ? (
                  <button
                    type="button"
                    className="btn btn-sm"
                    onClick={() => {
                      chooseDefaultWorkspace().catch(() => undefined);
                    }}
                  >
                    选择目录
                  </button>
                ) : null}
              </div>
            </label>
            <div className="hint">
              修改工作区只影响之后新建的会话；已有会话保留创建时的工作区。
              {info?.platform === "android"
                ? " Android 仅支持应用私有目录内的路径。"
                : " 新建会话时仍可单独指定其它工作区。"}
            </div>
          </section>

          {info?.platform === "android" ? (
            <section className="settings-section">
              <div className="section-head">
                <h3>Linux 环境（PRoot）</h3>
                <span className="section-note">仅 Android arm64</span>
              </div>
              <div className="hint">
                PRoot 是可选环境：在新建会话中选择后，<code>run_command</code>{" "}
                会在 Linux 用户态中执行；工作区仍使用宿主项目目录，文件工具、附件与媒体不受影响。
                它只提供 Linux 工具链，不是沙盒。
              </div>
              {!proot.status && proot.loading ? (
                <div className="empty-hint">正在检查 PRoot 运行时…</div>
              ) : null}
              {proot.status && !proot.status.supported ? (
                <div className="inline-warning">
                  {proot.status.reason ?? "当前设备或构建不支持 PRoot 环境"}
                </div>
              ) : null}
              {proot.status?.supported ? (
                <div className="proot-list">
                  {proot.status.environments.map((environment) => (
                    <div className="proot-row" key={environment.id}>
                      <div className="proot-main">
                        <strong>
                          {environment.name}
                          {environment.installed ? (
                            <span className="status-pill">已安装</span>
                          ) : null}
                        </strong>
                        <span>{environment.description}</span>
                        <small>
                          rootfs 下载约 {formatBytes(environment.download_size)}；安装后可跨会话复用
                        </small>
                      </div>
                      {environment.installed ? (
                        removeCandidate === environment.id ? (
                          <div className="proot-actions">
                            <button
                              type="button"
                              className="btn btn-sm"
                              disabled={Boolean(proot.busyId) || agent.busy}
                              onClick={() => setRemoveCandidate(null)}
                            >
                              取消
                            </button>
                            <button
                              type="button"
                              className="btn btn-sm btn-primary"
                              disabled={Boolean(proot.busyId) || agent.busy}
                              onClick={() => {
                                setRemoveCandidate(null);
                                proot.remove(environment.id).catch(() => undefined);
                              }}
                            >
                              {proot.busyId === environment.id ? "删除中…" : "确认删除"}
                            </button>
                          </div>
                        ) : (
                          <button
                            type="button"
                            className="btn btn-sm"
                            disabled={Boolean(proot.busyId) || agent.busy}
                            onClick={() => setRemoveCandidate(environment.id)}
                          >
                            删除
                          </button>
                        )
                      ) : (
                        <button
                          type="button"
                          className="btn btn-sm btn-primary"
                          disabled={Boolean(proot.busyId) || agent.busy}
                          onClick={() => {
                            proot.install(environment.id).catch(() => undefined);
                          }}
                        >
                          {proot.busyId === environment.id ? "安装中…" : "安装"}
                        </button>
                      )}
                    </div>
                  ))}
                </div>
              ) : null}
              {proot.error ? <div className="inline-error">{proot.error}</div> : null}
              {proot.status?.supported ? (
                <div className="hint">
                  首次安装需要联网下载 rootfs，期间请保持应用在前台。环境被会话引用时不能删除。
                  PRoot 来自 Termux proot 项目（GPLv2），rootfs 来自 Termux proot-distro。
                </div>
              ) : null}
            </section>
          ) : null}

          <section className="settings-section">
            <h3>应用信息</h3>
            {info ? (
              <dl className="info-grid">
                <div>
                  <dt>版本</dt>
                  <dd>
                    {info.version} ({info.platform}/{info.arch})
                  </dd>
                </div>
                <div>
                  <dt>配置目录</dt>
                  <dd>{info.config_dir}</dd>
                </div>
                <div>
                  <dt>数据目录</dt>
                  <dd>{info.data_dir}</dd>
                </div>
                <div>
                  <dt>技能目录</dt>
                  <dd>{info.skills_dir}</dd>
                </div>
                <div>
                  <dt>插件目录</dt>
                  <dd>{info.plugins_dir}</dd>
                </div>
                <div>
                  <dt>默认工作区</dt>
                  <dd>{info.workspace}</dd>
                </div>
              </dl>
            ) : (
              <div className="empty-hint">加载中…</div>
            )}
          </section>

          <SlotItems slot="settings_sections" plugins={plugins} navigate={navigate} />
        </div>
      ) : (
        <div className="empty-hint">加载配置中…</div>
      )}
    </section>
  );
}
