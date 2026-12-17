import { useState } from "react";

import Icon from "../components/Icon";
import type { PluginsController } from "../lib/usePlugins";
import type { AppInfo, PluginInfo, PluginStatus, View } from "../types";

interface Props {
  plugins: PluginsController;
  appInfo: AppInfo | null;
  navigate: (view: View) => void;
  onOpenSidebar: () => void;
}

const statusText: Record<PluginStatus, string> = {
  ready: "就绪",
  disabled: "已禁用",
  error: "错误",
  loading: "加载中",
  unavailable: "不可用",
};

function firstPage(plugin: PluginInfo, plugins: PluginsController) {
  const declarative = plugins.ui[plugin.id]?.pages[0];
  if (declarative) {
    return { pageId: declarative.id, js: false };
  }
  const js = plugins.jsPages.find((page) => page.pluginId === plugin.id);
  if (js) {
    return { pageId: js.id, js: true };
  }
  return null;
}

export default function PluginsView({
  plugins,
  appInfo,
  navigate,
  onOpenSidebar,
}: Props) {
  const [busyId, setBusyId] = useState<string | null>(null);

  const toggle = async (plugin: PluginInfo, enabled: boolean) => {
    setBusyId(plugin.id);
    try {
      await plugins.setEnabled(plugin.id, enabled);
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
          <strong>插件</strong>
          <small>原生动态库 + 声明式 UI / 可选 ui.js</small>
        </div>
        <div className="view-actions">
          <button
            type="button"
            className="btn btn-sm"
            disabled={plugins.loading}
            onClick={() => {
              plugins.refresh().catch(() => undefined);
            }}
          >
            {plugins.loading ? "刷新中…" : "刷新"}
          </button>
        </div>
      </header>

      <div className="warning-box">
        原生插件是以当前用户权限执行的任意代码，没有沙盒；插件崩溃会导致应用退出。只安装可信来源的
        .so / .dll。原生插件更新后需要重启应用。
      </div>

      {appInfo ? (
        <div className="plugin-path">
          <span>插件目录</span>
          <code>{appInfo.plugins_dir}</code>
        </div>
      ) : null}

      <div className="plugin-list">
        {plugins.plugins.length === 0 ? (
          <div className="empty-state">
            <h2>还没有插件</h2>
            <p>
              把插件目录放入上方路径，或运行 <code>scripts/build-plugin-linux.sh</code>{" "}
              构建示例插件。每个插件目录需要 <code>plugin.json</code> 与按平台编译的动态库。
            </p>
          </div>
        ) : (
          plugins.plugins.map((plugin) => {
            const page = firstPage(plugin, plugins);
            return (
              <article className="plugin-card" key={plugin.id}>
                <div className="plugin-card-head">
                  <div>
                    <strong>{plugin.name}</strong>
                    <span className="plugin-id">{plugin.id}</span>
                    {plugin.version ? (
                      <span className="plugin-version">v{plugin.version}</span>
                    ) : null}
                  </div>
                  <div className="plugin-card-actions">
                    <span className={`badge ${plugin.status}`}>
                      {statusText[plugin.status] ?? plugin.status}
                    </span>
                    <label className="switch" title={plugin.disabled ? "启用" : "禁用"}>
                      <input
                        type="checkbox"
                        checked={!plugin.disabled}
                        disabled={busyId === plugin.id}
                        onChange={(event) => {
                          toggle(plugin, event.target.checked).catch(() => undefined);
                        }}
                      />
                      <span />
                    </label>
                  </div>
                </div>
                {plugin.description ? (
                  <p className="plugin-desc">{plugin.description}</p>
                ) : null}
                {plugin.error ? (
                  <div className="inline-error">{plugin.error}</div>
                ) : null}
                {plugin.tools.length > 0 ? (
                  <div className="plugin-section">
                    <div className="section-label">工具</div>
                    <ul className="plugin-tools">
                      {plugin.tools.map((tool) => (
                        <li key={tool.name}>
                          <code>{tool.name}</code>
                          <span>{tool.description}</span>
                        </li>
                      ))}
                    </ul>
                  </div>
                ) : null}
                <div className="plugin-card-foot">
                  <span className="muted">
                    {plugin.ui_module ? `UI: ${plugin.ui_module}` : "无 UI 模块"}
                    {plugin.skills.length > 0
                      ? ` · 技能 ${plugin.skills.length} 个`
                      : ""}
                  </span>
                  {page ? (
                    <button
                      type="button"
                      className="btn btn-sm"
                      onClick={() =>
                        navigate({
                          kind: "plugin",
                          pluginId: plugin.id,
                          pageId: page.pageId,
                          js: page.js,
                        })
                      }
                    >
                      打开页面
                    </button>
                  ) : null}
                </div>
              </article>
            );
          })
        )}
      </div>
    </section>
  );
}
