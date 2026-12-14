import { useCallback, useEffect, useMemo, useRef, useState } from "react";

import type {
  PluginInfo,
  PluginUiState,
  SlotItem,
  ToastMessage,
} from "../types";
import { api, errorMessage, listenAgentEvents } from "./ipc";

export interface JsPageApi {
  invokeNative: (tool: string, args?: unknown) => Promise<unknown>;
  notify: (text: string, level?: string) => void;
}

export interface JsPage {
  pluginId: string;
  id: string;
  title: string;
  mount: (el: HTMLElement, api: JsPageApi) => void | (() => void);
}

export interface JsSlot {
  pluginId: string;
  slot: string;
  id: string;
  label: string;
  onClick: () => void;
}

interface PluginUiApiShape {
  readonly id: string;
  readonly version: 1;
  setPage(page: {
    id: string;
    title: string;
    mount: (el: HTMLElement, api: JsPageApi) => void | (() => void);
  }): void;
  removePage(id: string): void;
  addSlot(slot: string, item: { id: string; label: string; onClick: () => void }): void;
  removeSlot(slot: string, id: string): void;
  notify(text: string, level?: string): void;
  setStatus(text: string): void;
  invokeNative(tool: string, args?: unknown): Promise<unknown>;
  onEvent(handler: (event: unknown) => void): () => void;
}

export interface PluginsController {
  plugins: PluginInfo[];
  ui: Record<string, PluginUiState>;
  jsPages: JsPage[];
  jsSlots: JsSlot[];
  loading: boolean;
  toast: ToastMessage | null;
  dismissToast: () => void;
  refresh: () => Promise<void>;
  setEnabled: (id: string, enabled: boolean) => Promise<void>;
  action: (pluginId: string, tool: string, args?: unknown) => Promise<unknown>;
  notify: (message: string, level?: string) => void;
  declarativeSlots: (slot: string) => { pluginId: string; item: SlotItem }[];
}

export function usePlugins(): PluginsController {
  const [plugins, setPlugins] = useState<PluginInfo[]>([]);
  const [ui, setUi] = useState<Record<string, PluginUiState>>({});
  const [jsPages, setJsPages] = useState<JsPage[]>([]);
  const [jsSlots, setJsSlots] = useState<JsSlot[]>([]);
  const [loading, setLoading] = useState(false);
  const [toast, setToast] = useState<ToastMessage | null>(null);
  const loadedJs = useRef<Set<string>>(new Set());
  const initialized = useRef(false);

  const notify = useCallback((message: string, level = "info") => {
    setToast({ level, message });
  }, []);

  const dismissToast = useCallback(() => setToast(null), []);

  const action = useCallback(
    async (pluginId: string, tool: string, args?: unknown) => {
      try {
        return await api.pluginAction(pluginId, tool, args);
      } catch (error) {
        setToast({ level: "error", message: errorMessage(error) });
        throw error;
      }
    },
    [],
  );

  const loadJs = useCallback(
    async (plugin: PluginInfo) => {
      if (!plugin.ui_module || loadedJs.current.has(plugin.id)) return;
      loadedJs.current.add(plugin.id);
      try {
        const source = await api.readPluginUiSource(plugin.id);
        const url = URL.createObjectURL(
          new Blob([source], { type: "text/javascript" }),
        );
        let module: {
          register?: (api: PluginUiApiShape) => unknown;
          default?: (api: PluginUiApiShape) => unknown;
        };
        try {
          module = await import(/* @vite-ignore */ url);
        } finally {
          URL.revokeObjectURL(url);
        }
        const register = module.register ?? module.default;
        if (typeof register !== "function") {
          throw new Error("ui.js 未导出 register(ui)");
        }
        const pages: JsPage[] = [];
        const slots: JsSlot[] = [];
        const apiShape: PluginUiApiShape = {
          id: plugin.id,
          version: 1,
          setPage: (page) => {
            pages.push({ pluginId: plugin.id, ...page });
          },
          removePage: (id) => {
            const index = pages.findIndex((page) => page.id === id);
            if (index >= 0) pages.splice(index, 1);
          },
          addSlot: (slot, item) => {
            slots.push({ pluginId: plugin.id, slot, ...item });
          },
          removeSlot: (slot, id) => {
            const index = slots.findIndex(
              (entry) => entry.slot === slot && entry.id === id,
            );
            if (index >= 0) slots.splice(index, 1);
          },
          notify: (text, level = "info") => setToast({ level, message: text }),
          setStatus: () => undefined,
          invokeNative: (tool, args) => action(plugin.id, tool, args),
          onEvent: () => () => undefined,
        };
        await register(apiShape);
        setJsPages((prev) => [
          ...prev.filter((page) => page.pluginId !== plugin.id),
          ...pages,
        ]);
        setJsSlots((prev) => [
          ...prev.filter((entry) => entry.pluginId !== plugin.id),
          ...slots,
        ]);
      } catch (error) {
        loadedJs.current.delete(plugin.id);
        setToast({
          level: "error",
          message: `插件 ${plugin.id} 的 UI 加载失败: ${errorMessage(error)}`,
        });
      }
    },
    [action],
  );

  const refresh = useCallback(async () => {
    setLoading(true);
    try {
      const [list, snapshot] = await Promise.all([
        api.listPlugins(),
        api.getPluginUi(),
      ]);
      setPlugins(list);
      setUi(snapshot);
      for (const plugin of list) {
        if (plugin.status === "ready" && plugin.ui_module) {
          await loadJs(plugin);
        }
      }
    } catch (error) {
      setToast({ level: "error", message: errorMessage(error) });
    } finally {
      setLoading(false);
    }
  }, [loadJs]);

  useEffect(() => {
    if (initialized.current) return;
    initialized.current = true;
    refresh().catch(() => undefined);
    const timer = window.setTimeout(() => {
      refresh().catch(() => undefined);
    }, 1500);
    return () => window.clearTimeout(timer);
  }, [refresh]);

  useEffect(() => {
    let unlisten: (() => void) | null = null;
    let disposed = false;
    listenAgentEvents((event) => {
      if (event.type === "plugin_ui_changed") {
        setUi((prev) => ({ ...prev, [event.plugin_id]: event.state }));
      } else if (event.type === "plugin_status_changed") {
        setPlugins((prev) =>
          prev.map((plugin) =>
            plugin.id === event.plugin_id
              ? {
                  ...plugin,
                  status: event.status,
                  error: event.error ?? null,
                }
              : plugin,
          ),
        );
      } else if (event.type === "plugin_notice") {
        setToast({
          level: event.level,
          message: `[${event.plugin_id}] ${event.message}`,
        });
      }
    })
      .then((fn) => {
        if (disposed) {
          fn();
        } else {
          unlisten = fn;
        }
      })
      .catch(() => undefined);
    return () => {
      disposed = true;
      unlisten?.();
    };
  }, []);

  useEffect(() => {
    if (!toast) return;
    const timer = window.setTimeout(() => setToast(null), 4000);
    return () => window.clearTimeout(timer);
  }, [toast]);

  const setEnabled = useCallback(
    async (id: string, enabled: boolean) => {
      try {
        const list = await api.setPluginEnabled(id, enabled);
        setPlugins(list);
        if (!enabled) {
          loadedJs.current.delete(id);
          setJsPages((prev) => prev.filter((page) => page.pluginId !== id));
          setJsSlots((prev) => prev.filter((entry) => entry.pluginId !== id));
        } else {
          const snapshot = await api.getPluginUi();
          setUi(snapshot);
          const plugin = list.find((item) => item.id === id);
          if (plugin?.ui_module && plugin.status === "ready") {
            await loadJs(plugin);
          }
        }
        setToast({
          level: "info",
          message: enabled ? `已启用插件 ${id}` : `已禁用插件 ${id}`,
        });
      } catch (error) {
        setToast({ level: "error", message: errorMessage(error) });
      }
    },
    [loadJs],
  );

  const declarativeSlots = useCallback(
    (slot: string) => {
      const ready = new Set(
        plugins
          .filter((plugin) => plugin.status === "ready" && !plugin.disabled)
          .map((plugin) => plugin.id),
      );
      return Object.entries(ui)
        .filter(([pluginId]) => ready.has(pluginId))
        .flatMap(([pluginId, state]) =>
          (state.slots[slot] ?? []).map((item) => ({ pluginId, item })),
        )
        .sort((a, b) => (a.item.order ?? 0) - (b.item.order ?? 0));
    },
    [ui, plugins],
  );

  return useMemo(
    () => ({
      plugins,
      ui,
      jsPages,
      jsSlots,
      loading,
      toast,
      dismissToast,
      refresh,
      setEnabled,
      action,
      notify,
      declarativeSlots,
    }),
    [
      plugins,
      ui,
      jsPages,
      jsSlots,
      loading,
      toast,
      dismissToast,
      refresh,
      setEnabled,
      action,
      notify,
      declarativeSlots,
    ],
  );
}

