import type { Theme } from "../lib/useTheme";
import Icon from "./Icon";

export default function ThemeToggle({
  theme,
  onToggle,
}: {
  theme: Theme;
  onToggle: () => void;
}) {
  const dark = theme === "dark";
  return (
    <button
      type="button"
      className="theme-toggle"
      onClick={onToggle}
      title={dark ? "切换到日间模式" : "切换到夜间模式"}
      aria-label={dark ? "切换到日间模式" : "切换到夜间模式"}
    >
      <Icon name={dark ? "sun" : "moon"} size={14} />
      <span>{dark ? "日间" : "夜间"}</span>
    </button>
  );
}
