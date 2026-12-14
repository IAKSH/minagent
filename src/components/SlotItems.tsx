import type { PluginsController } from "../lib/usePlugins";
import type { SlotItem, View } from "../types";

interface Props {
  slot: string;
  plugins: PluginsController;
  navigate: (view: View) => void;
  compact?: boolean;
}

export default function SlotItems({ slot, plugins, navigate, compact }: Props) {
  const declarative = plugins.declarativeSlots(slot);
  const ready = new Set(
    plugins.plugins
      .filter((plugin) => plugin.status === "ready" && !plugin.disabled)
      .map((plugin) => plugin.id),
  );
  const js = plugins.jsSlots.filter(
    (entry) => entry.slot === slot && ready.has(entry.pluginId),
  );
  if (declarative.length === 0 && js.length === 0) return null;

  const run = async (pluginId: string, item: SlotItem) => {
    if (item.page) {
      navigate({ kind: "plugin", pluginId, pageId: item.page, js: false });
      return;
    }
    if (item.tool) {
      try {
        const result = await plugins.action(pluginId, item.tool, item.args);
        plugins.notify(
          typeof result === "string" ? result : JSON.stringify(result, null, 2),
          "info",
        );
      } catch {
        // error already surfaced by the plugin controller
      }
    }
  };

  return (
    <div className={compact ? "slot-items compact" : "slot-items"}>
      {declarative.map(({ pluginId, item }) => (
        <button
          key={`${pluginId}:${item.id}`}
          type="button"
          className="slot-btn"
          title={`插件 ${pluginId}`}
          onClick={() => run(pluginId, item)}
        >
          {item.label}
        </button>
      ))}
      {js.map((entry) => (
        <button
          key={`${entry.pluginId}:${entry.id}`}
          type="button"
          className="slot-btn"
          title={`插件 ${entry.pluginId}`}
          onClick={entry.onClick}
        >
          {entry.label}
        </button>
      ))}
    </div>
  );
}

