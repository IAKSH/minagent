import type { SkillSource } from "../types";

export function formatTime(iso: string): string {
  const date = new Date(iso);
  if (Number.isNaN(date.getTime())) return iso;
  const now = new Date();
  const sameDay = date.toDateString() === now.toDateString();
  return sameDay
    ? date.toLocaleTimeString("zh-CN", { hour: "2-digit", minute: "2-digit" })
    : date.toLocaleDateString("zh-CN", { month: "2-digit", day: "2-digit" });
}

export function formatNumber(value: number): string {
  return value.toLocaleString("zh-CN");
}

/** Usage ratios below one percent should not round down to a misleading "0%". */
export function formatPercent(ratio: number | null | undefined): string {
  const percent = Math.max(0, Math.min(100, (ratio ?? 0) * 100));
  if (percent > 0 && percent < 1) return "<1%";
  return `${Math.round(percent)}%`;
}

export function sourceLabel(source: SkillSource): string {
  if (source.kind === "builtin") return "内置";
  if (source.kind === "plugin") return `插件 ${source.id}`;
  return "用户";
}

export function truncate(text: string, max = 120): string {
  return text.length <= max ? text : `${text.slice(0, max)}…`;
}

export const OUTPUT_TAIL_MARKER = "…（较早输出已省略）…\n";

/** Keep the newest part of live output, never splitting a UTF-16 surrogate pair. */
export function truncateOutputTail(text: string, max: number): string {
  if (text.length <= max) return text;
  let start = text.length - max;
  const first = text.charCodeAt(start);
  if (first >= 0xdc00 && first <= 0xdfff) start += 1;
  return `${OUTPUT_TAIL_MARKER}${text.slice(start)}`;
}

export function parseArguments(raw: string): unknown {
  try {
    return JSON.parse(raw);
  } catch {
    return raw;
  }
}


export function formatBytes(bytes: number): string {
  if (!Number.isFinite(bytes) || bytes < 0) return "";
  if (bytes >= 1024 * 1024) return `${(bytes / (1024 * 1024)).toFixed(1)} MB`;
  if (bytes >= 1024) return `${(bytes / 1024).toFixed(1)} KB`;
  return `${bytes} B`;
}
