import { useEffect, useState } from "react";

import Sidebar from "./components/Sidebar";
import Toast from "./components/Toast";
import { useAgent } from "./lib/useAgent";
import { useMcp } from "./lib/useMcp";
import { useProot } from "./lib/useProot";
import { usePlugins } from "./lib/usePlugins";
import { registerBackHandler } from "./lib/nativeChrome";
import { useTheme } from "./lib/useTheme";
import ChatView from "./views/ChatView";
import PluginPageView from "./views/PluginPageView";
import McpView from "./views/McpView";
import PluginsView from "./views/PluginsView";
import ReaderView from "./views/ReaderView";
import SettingsView from "./views/SettingsView";
import SkillsView from "./views/SkillsView";
import type { ToastMessage, View } from "./types";

const SIDEBAR_COLLAPSED_KEY = "minagent.sidebar-collapsed";
const MOBILE_SIDEBAR_QUERY = "(max-width: 900px)";

function readSidebarCollapsed(): boolean {
  try {
    return window.localStorage.getItem(SIDEBAR_COLLAPSED_KEY) === "1";
  } catch {
    return false;
  }
}

function isMobileSidebar(): boolean {
  return window.matchMedia(MOBILE_SIDEBAR_QUERY).matches;
}

export default function App() {
  const agent = useAgent();
  const plugins = usePlugins();
  const mcp = useMcp();
  const proot = useProot(agent.appInfo?.platform === "android");
  const theme = useTheme();
  const [view, setView] = useState<View>({ kind: "reader" });
  const [sidebarOpen, setSidebarOpen] = useState(false);
  const [sidebarCollapsed, setSidebarCollapsed] = useState(readSidebarCollapsed);
  const [toast, setToast] = useState<ToastMessage | null>(null);

  useEffect(() => {
    try {
      window.localStorage.setItem(
        SIDEBAR_COLLAPSED_KEY,
        sidebarCollapsed ? "1" : "0",
      );
    } catch {
      // 存储不可用时只影响下次启动的偏好恢复，不影响本次折叠。
    }
  }, [sidebarCollapsed]);

  useEffect(() => {
    if (agent.notice) setToast(agent.notice);
  }, [agent.notice]);

  useEffect(() => {
    if (plugins.toast) setToast(plugins.toast);
  }, [plugins.toast]);

  useEffect(() => {
    if (!toast) return;
    const timer = window.setTimeout(() => setToast(null), 4500);
    return () => window.clearTimeout(timer);
  }, [toast]);

  const navigate = (next: View) => {
    setView(next);
    setSidebarOpen(false);
  };
  const openSidebar = () => {
    if (isMobileSidebar()) setSidebarOpen(true);
    else setSidebarCollapsed(false);
  };
  const closeSidebar = () => {
    if (isMobileSidebar()) setSidebarOpen(false);
    else setSidebarCollapsed(true);
  };

  // Android 返回键：先关闭抽屉/回到聊天页，都没有可关的再由原生层退出。
  useEffect(() => {
    return registerBackHandler(() => {
      if (sidebarOpen) {
        setSidebarOpen(false);
        return true;
      }
      if (view.kind === "reader") {
        // The reader owns its own back behaviour (AI panel, session list, ...).
        return false;
      }
      if (view.kind !== "chat") {
        setView({ kind: "chat" });
        return true;
      }
      return false;
    });
  }, [sidebarOpen, view]);

  return (
    <div
      className={`app-shell${sidebarCollapsed ? " sidebar-collapsed" : ""}${
        view.kind === "reader" ? " reader-mode" : ""
      }`}
    >
      {view.kind !== "reader" ? (
        <Sidebar
          agent={agent}
          plugins={plugins}
          view={view}
          navigate={navigate}
          open={sidebarOpen}
          onClose={closeSidebar}
          onCollapse={closeSidebar}
          theme={theme.theme}
          onToggleTheme={theme.toggleTheme}
        />
      ) : null}
      <main className="main">
        <div
          className={`reader-host${view.kind === "reader" ? "" : " is-hidden"}`}
          aria-hidden={view.kind !== "reader"}
        >
          <ReaderView
            agent={agent}
            plugins={plugins}
            proot={proot}
            navigate={navigate}
            active={view.kind === "reader"}
          />
        </div>
        {view.kind === "chat" ? (
          <ChatView
            agent={agent}
            plugins={plugins}
            proot={proot}
            navigate={navigate}
            onOpenSidebar={openSidebar}
          />
        ) : null}
        {view.kind === "skills" ? (
          <SkillsView plugins={plugins} onOpenSidebar={openSidebar} />
        ) : null}
        {view.kind === "plugins" ? (
          <PluginsView
            plugins={plugins}
            appInfo={agent.appInfo}
            navigate={navigate}
            onOpenSidebar={openSidebar}
          />
        ) : null}
        {view.kind === "mcp" ? (
          <McpView mcp={mcp} onOpenSidebar={openSidebar} />
        ) : null}
        {view.kind === "settings" ? (
          <SettingsView
            agent={agent}
            plugins={plugins}
            proot={proot}
            navigate={navigate}
            onOpenSidebar={openSidebar}
            theme={theme.theme}
            onSetTheme={theme.setTheme}
          />
        ) : null}
        {view.kind === "plugin" ? (
          <PluginPageView
            view={view}
            plugins={plugins}
            navigate={navigate}
            onOpenSidebar={openSidebar}
          />
        ) : null}
      </main>
      <Toast toast={toast} onClose={() => setToast(null)} />
    </div>
  );
}
