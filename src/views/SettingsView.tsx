import { useEffect, useState } from "react";

import Icon from "../components/Icon";
import SlotItems from "../components/SlotItems";
import { api, errorMessage } from "../lib/ipc";
import type { AgentController } from "../lib/useAgent";
import { useMemory } from "../lib/useMemory";
import { pickDirectory } from "../lib/pickDirectory";
import type { ProotController } from "../lib/useProot";
import type { PluginsController } from "../lib/usePlugins";
import type { Theme } from "../lib/useTheme";
import type {
  Config,
  ModelConfig,
  ProviderConfig,
  View,
  WebSearchProvider,
} from "../types";

function clone<T>(value: T): T {
  return JSON.parse(JSON.stringify(value)) as T;
}

function formatBytes(bytes: number): string {
  if (bytes >= 1024 * 1024) return `${(bytes / 1024 / 1024).toFixed(1)} MB`;
  if (bytes >= 1024) return `${Math.round(bytes / 1024)} KB`;
  return `${bytes} B`;
}

function createId(prefix: string): string {
  const uuid = globalThis.crypto?.randomUUID?.();
  return uuid ?? `${prefix}-${Date.now().toString(36)}-${Math.random().toString(36).slice(2, 10)}`;
}

function emptyModel(): ModelConfig {
  return {
    id: createId("model"),
    model: "",
    temperature: 0.7,
    max_output_tokens: 4096,
    context_window: 128000,
    supports_images: true,
    reasoning_effort: null,
    extra_body: null,
    include_usage: true,
  };
}

function extraBodyText(value: unknown): string {
  return value ? JSON.stringify(value, null, 2) : "";
}

function collectExtraBodies(config: Config): Record<string, string> {
  const result: Record<string, string> = {};
  for (const provider of config.providers) {
    for (const model of provider.models) {
      result[model.id] = extraBodyText(model.extra_body);
    }
  }
  return result;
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
  const [extraBodies, setExtraBodies] = useState<Record<string, string>>({});
  const [providerModels, setProviderModels] = useState<Record<string, string[]>>({});
  const [fetchingProvider, setFetchingProvider] = useState<string | null>(null);
  const [defaultPrompt, setDefaultPrompt] = useState("");
  const [saving, setSaving] = useState(false);
  const [webTestQuery, setWebTestQuery] = useState("");
  const [webTestResult, setWebTestResult] = useState("");
  const [webTestError, setWebTestError] = useState<string | null>(null);
  const [testingWeb, setTestingWeb] = useState(false);
  const memory = useMemory();
  const [memoryTestResult, setMemoryTestResult] = useState("");
  const [memoryTestError, setMemoryTestError] = useState<string | null>(null);
  const [memoryActionError, setMemoryActionError] = useState<string | null>(null);
  const [testingMemory, setTestingMemory] = useState(false);
  const [memoryWorkspace, setMemoryWorkspace] = useState("");
  const [removeCandidate, setRemoveCandidate] = useState<string | null>(null);
  const [message, setMessage] = useState<string | null>(null);
  const [error, setError] = useState<string | null>(null);

  useEffect(() => {
    if (!agent.config) return;
    setDraft(clone(agent.config));
    setExtraBodies(collectExtraBodies(agent.config));
  }, [agent.config]);

  useEffect(() => {
    if (!draft) return;
    setMemoryWorkspace(
      (previous) => previous || draft.workspace || agent.appInfo?.workspace || "",
    );
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [draft?.workspace, agent.appInfo?.workspace]);

  useEffect(() => {
    let cancelled = false;
    api
      .defaultSystemPrompt()
      .then((prompt) => {
        if (!cancelled) setDefaultPrompt(prompt);
      })
      .catch(() => undefined);
    return () => {
      cancelled = true;
    };
  }, [agent.config]);

  const patch = (apply: (next: Config) => void) => {
    setDraft((prev) => {
      if (!prev) return prev;
      const next = clone(prev);
      apply(next);
      return next;
    });
  };

  const fetchModels = async (provider: ProviderConfig) => {
    setFetchingProvider(provider.id);
    setError(null);
    try {
      const list = await api.listProviderModels(
        provider.base_url,
        provider.api_key,
      );
      setProviderModels((previous) => ({ ...previous, [provider.id]: list }));
      setMessage(`「${provider.name || "Provider"}」模型列表已更新`);
    } catch (err) {
      setError(errorMessage(err));
    } finally {
      setFetchingProvider(null);
    }
  };

  const save = async () => {
    if (!draft) return;
    const next = clone(draft);
    for (const provider of next.providers) {
      for (const model of provider.models) {
        const text = (extraBodies[model.id] ?? "").trim();
        if (!text) {
          model.extra_body = null;
          continue;
        }
        try {
          model.extra_body = JSON.parse(text);
        } catch {
          setError(`「${model.model || "未命名模型"}」的 extra_body 不是合法 JSON`);
          return;
        }
      }
    }
    setSaving(true);
    setError(null);
    setMessage(null);
    try {
      await agent.saveConfig(next);
      await memory.refresh().catch(() => undefined);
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

  const testMemoryEmbedding = async () => {
    if (!draft) return;
    setTestingMemory(true);
    setMemoryTestError(null);
    try {
      const dimension = await memory.test(draft.memory);
      setMemoryTestResult(`成功，向量维度：${dimension}`);
    } catch (err) {
      setMemoryTestResult("");
      setMemoryTestError(errorMessage(err));
    } finally {
      setTestingMemory(false);
    }
  };

  const runMemoryAction = (task: () => Promise<void>) => {
    setMemoryActionError(null);
    task().catch((err) => setMemoryActionError(errorMessage(err)));
  };

  const memoryWorkspacePath = () => {
    const path = memoryWorkspace.trim() || draft?.workspace || info?.workspace || "";
    if (!path) {
      setMemoryActionError("请先选择要索引的工作区");
      return null;
    }
    return path;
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
                setExtraBodies(collectExtraBodies(agent.config));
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
                    desc: "暖纸底色与森林绿，适合白天与明亮环境",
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
            <h3>Providers 与模型</h3>
            <p className="hint">
              Provider 保存连接信息；模型参数逐模型保存。输入框左下角的推理等级是会话级设置，新会话从模型的默认等级开始。
            </p>
            {draft.providers.length === 0 ? (
              <p className="hint">尚未配置 Provider。添加后填写连接信息和模型。</p>
            ) : null}
            {draft.providers.some((provider) => provider.models.length > 0) &&
            !draft.default_model ? (
              <p className="hint">
                尚未设置新会话默认模型；新会话不会自动选择第一个模型，需要手动选择或先在这里设为默认。
              </p>
            ) : null}
            {draft.providers.map((provider, providerIndex) => (
              <div className="provider-card" key={provider.id}>
                <div className="provider-head">
                  <label className="form-field grow">
                    <span>Provider 名称</span>
                    <input
                      value={provider.name}
                      placeholder="例如 OpenAI、本地推理"
                      onChange={(event) =>
                        patch((next) => {
                          next.providers[providerIndex].name = event.target.value;
                        })
                      }
                    />
                  </label>
                  <button
                    type="button"
                    className="btn"
                    onClick={() => {
                      setExtraBodies((previous) => {
                        const next = { ...previous };
                        provider.models.forEach((model) => delete next[model.id]);
                        return next;
                      });
                      patch((next) => {
                        next.providers = next.providers.filter(
                          (item) => item.id !== provider.id,
                        );
                        if (next.default_model?.provider_id === provider.id) {
                          next.default_model = null;
                        }
                      });
                    }}
                  >
                    删除 Provider
                  </button>
                </div>
                <div className="form-row">
                  <label className="form-field grow">
                    <span>Base URL</span>
                    <input
                      value={provider.base_url}
                      placeholder="https://api.openai.com/v1"
                      onChange={(event) =>
                        patch((next) => {
                          next.providers[providerIndex].base_url =
                            event.target.value;
                        })
                      }
                    />
                  </label>
                  <label className="form-field grow">
                    <span>API Key（明文保存在本机配置中）</span>
                    <input
                      type="password"
                      value={provider.api_key}
                      placeholder="留空则读取 OPENAI_API_KEY"
                      onChange={(event) =>
                        patch((next) => {
                          next.providers[providerIndex].api_key =
                            event.target.value;
                        })
                      }
                    />
                  </label>
                </div>
                <div className="provider-models-head">
                  <span>模型（参数逐模型保存）</span>
                  <div className="provider-model-actions">
                    <button
                      type="button"
                      className="btn btn-sm"
                      disabled={fetchingProvider === provider.id}
                      onClick={() => {
                        fetchModels(provider).catch(() => undefined);
                      }}
                    >
                      {fetchingProvider === provider.id ? "获取中…" : "获取模型"}
                    </button>
                    <button
                      type="button"
                      className="btn btn-sm"
                      onClick={() => {
                        const model = emptyModel();
                        setExtraBodies((previous) => ({
                          ...previous,
                          [model.id]: "",
                        }));
                        patch((next) => {
                          next.providers[providerIndex].models.push(model);
                        });
                      }}
                    >
                      添加模型
                    </button>
                  </div>
                </div>
                {provider.models.length === 0 ? (
                  <p className="hint">该 Provider 还没有模型。</p>
                ) : null}
                {provider.models.map((model, modelIndex) => {
                  const isDefault =
                    draft.default_model?.provider_id === provider.id &&
                    draft.default_model?.model_id === model.id;
                  return (
                    <div
                      className={`model-card${isDefault ? " is-default" : ""}`}
                      key={model.id}
                    >
                      <div className="model-card-head">
                        <strong>{model.model || "新模型"}</strong>
                        <div className="provider-model-actions">
                          <button
                            type="button"
                            className={`btn btn-sm${isDefault ? " btn-primary" : ""}`}
                            onClick={() =>
                              patch((next) => {
                                next.default_model = {
                                  provider_id: provider.id,
                                  model_id: model.id,
                                };
                              })
                            }
                          >
                            {isDefault ? "新会话默认" : "设为新会话默认"}
                          </button>
                          <button
                            type="button"
                            className="btn btn-sm"
                            onClick={() => {
                              setExtraBodies((previous) => {
                                const next = { ...previous };
                                delete next[model.id];
                                return next;
                              });
                              patch((next) => {
                                next.providers[providerIndex].models =
                                  next.providers[providerIndex].models.filter(
                                    (item) => item.id !== model.id,
                                  );
                                if (
                                  next.default_model?.provider_id === provider.id &&
                                  next.default_model?.model_id === model.id
                                ) {
                                  next.default_model = null;
                                }
                              });
                            }}
                          >
                            删除模型
                          </button>
                        </div>
                      </div>
                      <div className="form-row">
                        <label className="form-field grow">
                          <span>模型名称</span>
                          <input
                            list={`provider-models-${provider.id}`}
                            value={model.model}
                            placeholder="API 中的 model 字段"
                            onChange={(event) =>
                              patch((next) => {
                                next.providers[providerIndex].models[modelIndex].model =
                                  event.target.value;
                              })
                            }
                          />
                          <datalist id={`provider-models-${provider.id}`}>
                            {(providerModels[provider.id] ?? []).map((name) => (
                              <option key={name} value={name} />
                            ))}
                          </datalist>
                        </label>
                        <label className="form-field">
                          <span>temperature</span>
                          <input
                            type="number"
                            step="0.1"
                            min="0"
                            max="2"
                            value={model.temperature}
                            onChange={(event) =>
                              patch((next) => {
                                next.providers[providerIndex].models[modelIndex].temperature =
                                  Number(event.target.value);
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
                            value={model.max_output_tokens}
                            onChange={(event) =>
                              patch((next) => {
                                next.providers[providerIndex].models[modelIndex].max_output_tokens =
                                  Number(event.target.value);
                              })
                            }
                          />
                        </label>
                      </div>
                      <div className="form-row">
                        <label className="form-field">
                          <span>上下文窗口</span>
                          <input
                            type="number"
                            min="1024"
                            step="1024"
                            value={model.context_window}
                            onChange={(event) =>
                              patch((next) => {
                                next.providers[providerIndex].models[modelIndex].context_window =
                                  Number(event.target.value);
                              })
                            }
                          />
                        </label>
                        <label className="form-field">
                          <span>默认推理等级</span>
                          <select
                            value={model.reasoning_effort ?? ""}
                            onChange={(event) =>
                              patch((next) => {
                                next.providers[providerIndex].models[modelIndex].reasoning_effort =
                                  event.target.value
                                    ? (event.target.value as "low" | "medium" | "high")
                                    : null;
                              })
                            }
                          >
                            <option value="">不指定</option>
                            <option value="low">low</option>
                            <option value="medium">medium</option>
                            <option value="high">high</option>
                          </select>
                        </label>
                        <label className="checkbox-line">
                          <input
                            type="checkbox"
                            checked={model.include_usage}
                            onChange={(event) =>
                              patch((next) => {
                                next.providers[providerIndex].models[modelIndex].include_usage =
                                  event.target.checked;
                              })
                            }
                          />
                          <span>请求 usage</span>
                        </label>
                        <label className="checkbox-line">
                          <input
                            type="checkbox"
                            checked={model.supports_images}
                            onChange={(event) =>
                              patch((next) => {
                                next.providers[providerIndex].models[modelIndex].supports_images =
                                  event.target.checked;
                              })
                            }
                          />
                          <span>支持图片输入</span>
                        </label>
                      </div>
                      <p className="hint">
                        开启后，用户发送的图片附件（PNG/JPEG/WebP/GIF，单张 ≤ 20 MB、每条消息合计 ≤ 32 MB）会以 image_url 直接交给模型；纯文本模型请关闭。
                      </p>
                      <label className="form-field">
                        <span>extra_body（JSON，仅此模型）</span>
                        <textarea
                          rows={3}
                          value={extraBodies[model.id] ?? extraBodyText(model.extra_body)}
                          placeholder='例如 {"enable_thinking": true}'
                          onChange={(event) =>
                            setExtraBodies((previous) => ({
                              ...previous,
                              [model.id]: event.target.value,
                            }))
                          }
                        />
                      </label>
                    </div>
                  );
                })}
              </div>
            ))}
            <button
              type="button"
              className="btn"
              onClick={() => {
                const providerId = createId("provider");
                patch((next) => {
                  let index = next.providers.length + 1;
                  while (
                    next.providers.some(
                      (provider) => provider.name === `Provider ${index}`,
                    )
                  ) {
                    index += 1;
                  }
                  next.providers.push({
                    id: providerId,
                    name: `Provider ${index}`,
                    base_url: "https://api.openai.com/v1",
                    api_key: "",
                    models: [],
                  });
                });
              }}
            >
              添加 Provider
            </button>
          </section>

          <section className="settings-section">
            <h3>上下文</h3>
            <p className="hint">
              上下文窗口按模型在上方设置；这里是所有模型共用的压缩策略。
            </p>
            <div className="form-row">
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
                checked={draft.agent.notify_model_changes}
                onChange={(event) =>
                  patch((next) => {
                    next.agent.notify_model_changes = event.target.checked;
                  })
                }
              />
              <span>新建会话及切换模型/推理等级时，显示并发送系统消息</span>
            </label>
            <p className="hint">
              默认关闭。系统消息会显示在对话中，说明当前或变化前后的模型与推理等级，同时作为 system 消息进入模型上下文；关闭时不会删除已经写入的历史。
            </p>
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
            <h3>系统提示词（全局）</h3>
            <p className="hint">
              留空时使用内置默认提示词，并在下方以灰色显示当前默认内容。实际默认值会随工具、工作区、运行环境和技能目录变化。
            </p>
            <label className="form-field system-prompt-field">
              <span>自定义系统提示词</span>
              <textarea
                rows={12}
                value={draft.agent.system_prompt ?? ""}
                placeholder={defaultPrompt || "留空时使用内置默认系统提示词"}
                onChange={(event) =>
                  patch((next) => {
                    next.agent.system_prompt = event.target.value || null;
                  })
                }
              />
            </label>
            <p className="hint">
              填写后会完整替换内置系统提示词，不再自动追加工作区、运行环境、时间、工具规则和技能目录等内容。
            </p>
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
            <h3>记忆与检索（RAG）</h3>
            <label className="checkbox-line">
              <input
                type="checkbox"
                checked={draft.memory.enabled}
                onChange={(event) =>
                  patch((next) => {
                    next.memory.enabled = event.target.checked;
                  })
                }
              />
              <span>启用记忆与检索（全局聊天记忆 + 当前工作区文档）</span>
            </label>
            <p className="hint">
              启用后，会话中可见的用户/assistant 消息和工作区内的文本、代码、PDF/Office
              文档会被发送到下方配置的云端 embedding 服务，并在本地保存向量索引。聊天记忆跨会话共享；文档检索按工作区隔离。关闭后不会自动召回，也不会注册检索工具。
            </p>
            <div className="form-row">
              <label className="form-field grow">
                <span>Embedding Base URL</span>
                <input
                  value={draft.memory.embedding.base_url}
                  placeholder="https://api.openai.com/v1"
                  onChange={(event) =>
                    patch((next) => {
                      next.memory.embedding.base_url = event.target.value;
                    })
                  }
                />
              </label>
              <label className="form-field">
                <span>Embedding API Key</span>
                <input
                  type="password"
                  value={draft.memory.embedding.api_key}
                  placeholder="留空回退 OPENAI_API_KEY"
                  onChange={(event) =>
                    patch((next) => {
                      next.memory.embedding.api_key = event.target.value;
                    })
                  }
                />
              </label>
              <label className="form-field">
                <span>Embedding 模型</span>
                <input
                  value={draft.memory.embedding.model}
                  placeholder="text-embedding-3-small"
                  onChange={(event) =>
                    patch((next) => {
                      next.memory.embedding.model = event.target.value;
                    })
                  }
                />
              </label>
            </div>
            <div className="form-row">
              <label className="form-field">
                <span>向量维度（可选）</span>
                <input
                  type="number"
                  min={1}
                  max={8192}
                  value={draft.memory.embedding.dimensions ?? ""}
                  placeholder="由模型决定"
                  onChange={(event) =>
                    patch((next) => {
                      next.memory.embedding.dimensions = event.target.value
                        ? Number(event.target.value)
                        : null;
                    })
                  }
                />
              </label>
              <label className="form-field">
                <span>批量大小</span>
                <input
                  type="number"
                  min={1}
                  max={128}
                  value={draft.memory.embedding.batch_size}
                  onChange={(event) =>
                    patch((next) => {
                      next.memory.embedding.batch_size = Number(event.target.value);
                    })
                  }
                />
              </label>
              <label className="form-field">
                <span>Embedding 超时（秒）</span>
                <input
                  type="number"
                  min={5}
                  max={300}
                  value={draft.memory.embedding.timeout_secs}
                  onChange={(event) =>
                    patch((next) => {
                      next.memory.embedding.timeout_secs = Number(event.target.value);
                    })
                  }
                />
              </label>
            </div>
            <div className="form-row">
              <label className="checkbox-line">
                <input
                  type="checkbox"
                  checked={draft.memory.auto_recall}
                  onChange={(event) =>
                    patch((next) => {
                      next.memory.auto_recall = event.target.checked;
                    })
                  }
                />
                <span>自动召回（发送消息前自动检索并注入）</span>
              </label>
              <label className="checkbox-line">
                <input
                  type="checkbox"
                  checked={draft.memory.workspace.enabled}
                  onChange={(event) =>
                    patch((next) => {
                      next.memory.workspace.enabled = event.target.checked;
                    })
                  }
                />
                <span>索引工作区文档</span>
              </label>
              <label className="checkbox-line">
                <input
                  type="checkbox"
                  checked={draft.memory.workspace.auto_index}
                  onChange={(event) =>
                    patch((next) => {
                      next.memory.workspace.auto_index = event.target.checked;
                    })
                  }
                />
                <span>自动后台增量索引</span>
              </label>
            </div>
            <details>
              <summary>高级检索设置</summary>
              <div className="form-row">
                <label className="form-field">
                  <span>聊天记忆 top-k</span>
                  <input
                    type="number"
                    min={1}
                    max={20}
                    value={draft.memory.recall.chat_top_k}
                    onChange={(event) =>
                      patch((next) => {
                        next.memory.recall.chat_top_k = Number(event.target.value);
                      })
                    }
                  />
                </label>
                <label className="form-field">
                  <span>工作区文档 top-k</span>
                  <input
                    type="number"
                    min={1}
                    max={20}
                    value={draft.memory.recall.workspace_top_k}
                    onChange={(event) =>
                      patch((next) => {
                        next.memory.recall.workspace_top_k = Number(event.target.value);
                      })
                    }
                  />
                </label>
                <label className="form-field">
                  <span>最低相似度</span>
                  <input
                    type="number"
                    min={0}
                    max={1}
                    step={0.05}
                    value={draft.memory.recall.min_similarity}
                    onChange={(event) =>
                      patch((next) => {
                        next.memory.recall.min_similarity = Number(event.target.value);
                      })
                    }
                  />
                </label>
                <label className="form-field">
                  <span>召回 token 上限</span>
                  <input
                    type="number"
                    min={128}
                    max={8192}
                    step={128}
                    value={draft.memory.recall.max_context_tokens}
                    onChange={(event) =>
                      patch((next) => {
                        next.memory.recall.max_context_tokens = Number(event.target.value);
                      })
                    }
                  />
                </label>
              </div>
            </details>
            <div className="form-row">
              <button
                type="button"
                className="btn btn-sm"
                onClick={() => {
                  testMemoryEmbedding().catch(() => undefined);
                }}
                disabled={testingMemory}
              >
                {testingMemory ? "测试中…" : "测试 Embedding"}
              </button>
              {memoryTestResult ? <span className="hint">{memoryTestResult}</span> : null}
            </div>
            {memoryTestError ? <div className="inline-error">{memoryTestError}</div> : null}
            <div className="form-row">
              <label className="form-field grow">
                <span>索引工作区</span>
                <div className="input-with-button">
                  <input
                    value={memoryWorkspace}
                    placeholder={info?.workspace ?? ""}
                    onChange={(event) => setMemoryWorkspace(event.target.value)}
                  />
                  {info?.platform !== "android" ? (
                    <button
                      type="button"
                      className="btn btn-sm"
                      onClick={() => {
                        pickDirectory(memoryWorkspace || draft.workspace || info?.workspace)
                          .then((picked) => {
                            if (picked) setMemoryWorkspace(picked);
                          })
                          .catch(() => undefined);
                      }}
                    >
                      选择目录
                    </button>
                  ) : null}
                </div>
              </label>
            </div>
            <div className="form-row">
              <button
                type="button"
                className="btn btn-sm"
                disabled={memory.busy}
                onClick={() => {
                  const workspace = memoryWorkspacePath();
                  if (workspace) runMemoryAction(() => memory.indexWorkspace(workspace));
                }}
              >
                索引此工作区
              </button>
              <button
                type="button"
                className="btn btn-sm"
                disabled={memory.busy}
                onClick={() => {
                  const workspace = memoryWorkspacePath();
                  if (workspace) {
                    runMemoryAction(() => memory.rebuild("workspace", workspace));
                  }
                }}
              >
                重建此工作区
              </button>
              <button
                type="button"
                className="btn btn-sm"
                disabled={memory.busy}
                onClick={() => {
                  if (!window.confirm("确定清除此工作区的文档索引？")) return;
                  const workspace = memoryWorkspacePath();
                  if (workspace) {
                    runMemoryAction(() => memory.clear("workspace", workspace));
                  }
                }}
              >
                清除此工作区索引
              </button>
              <button
                type="button"
                className="btn btn-sm"
                disabled={memory.busy}
                onClick={() => runMemoryAction(() => memory.rebuild("chat"))}
              >
                重建聊天记忆
              </button>
              <button
                type="button"
                className="btn btn-sm"
                disabled={memory.busy}
                onClick={() => {
                  if (!window.confirm("确定清除全部聊天记忆索引？")) return;
                  runMemoryAction(() => memory.clear("chat"));
                }}
              >
                清除聊天记忆
              </button>
              <button
                type="button"
                className="btn btn-sm"
                disabled={memory.busy}
                onClick={() => runMemoryAction(() => memory.rebuild("all"))}
              >
                重建全部索引
              </button>
            </div>
            <p className="hint">
              索引操作使用已保存的配置；修改上方配置后请先点击保存。重建聊天记忆会丢失已被会话压缩掉的旧消息索引。
            </p>
            {memoryActionError ? <div className="inline-error">{memoryActionError}</div> : null}
            {memory.status ? (
              <div className="hint">
                聊天记忆：{memory.status.chat_sessions} 个会话 /{" "}
                {memory.status.chat_messages} 条消息 / {memory.status.chat_chunks} 个片段；
                工作区索引：{memory.status.workspaces.length} 个。
                {memory.status.active_job
                  ? ` 正在处理：${memory.status.active_job.kind} ${memory.status.active_job.target}`
                  : ""}
              </div>
            ) : null}
            {memory.status?.needs_rebuild ? (
              <div className="inline-warning">
                当前 Embedding 配置与已有索引不一致，请重建索引后再使用检索。
              </div>
            ) : null}
            {memory.status?.last_error ? (
              <div className="inline-error">{memory.status.last_error}</div>
            ) : null}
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
