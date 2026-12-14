import { formatNumber } from "../lib/format";
import type { ContextStats } from "../types";

interface Props {
  context: ContextStats | null;
  busy: boolean;
  statsOpen: boolean;
  onToggleStats: () => void;
  onCompact: () => void;
}

export default function ContextBar({
  context,
  busy,
  statsOpen,
  onToggleStats,
  onCompact,
}: Props) {
  const ratio = Math.min(100, Math.round((context?.usage_ratio ?? 0) * 100));
  const thresholdPercent = context
    ? Math.min(100, Math.round((context.threshold_tokens / Math.max(1, context.context_window)) * 100))
    : 80;
  const danger = ratio >= thresholdPercent;
  return (
    <div className="context-bar">
      <div className="context-meter" title="估算上下文占用">
        <div className={`context-fill ${danger ? "danger" : ""}`} style={{ width: `${ratio}%` }} />
        <div className="context-threshold" style={{ left: `${thresholdPercent}%` }} />
      </div>
      <div className="context-meta">
        <span>
          上下文 ≈ {formatNumber(context?.estimated_tokens ?? 0)} /{" "}
          {formatNumber(context?.context_window ?? 0)}
        </span>
        {context?.last_prompt_tokens ? (
          <span className="muted">精确 prompt {formatNumber(context.last_prompt_tokens)}</span>
        ) : null}
        {context && context.compactions > 0 ? (
          <span className="muted">压缩 {context.compactions} 次</span>
        ) : null}
      </div>
      <div className="context-actions">
        <button type="button" className="btn btn-sm" onClick={onCompact} disabled={busy}>
          压缩
        </button>
        <button type="button" className="btn btn-sm" onClick={onToggleStats}>
          {statsOpen ? "收起统计" : "统计"}
        </button>
      </div>
    </div>
  );
}

