import { useEffect, useId, useRef, useState } from "react";

import Icon from "./Icon";
import { formatNumber, formatPercent } from "../lib/format";
import type { ContextStats } from "../types";

interface Props {
  context: ContextStats | null;
  busy: boolean;
  unavailable?: string | null;
  statsOpen: boolean;
  onToggleStats: () => void;
  onCompact: () => void;
}

export default function ContextBar({
  context,
  busy,
  unavailable,
  statsOpen,
  onToggleStats,
  onCompact,
}: Props) {
  const [open, setOpen] = useState(false);
  const rootRef = useRef<HTMLDivElement>(null);
  const triggerRef = useRef<HTMLButtonElement>(null);
  const panelId = useId();
  const rawPercent = Math.min(100, Math.max(0, (context?.usage_ratio ?? 0) * 100));
  const percentText = context ? formatPercent(context.usage_ratio) : "不可用";
  const ringPercent = rawPercent > 0 ? Math.max(rawPercent, 1.5) : 0;
  const thresholdPercent = context
    ? Math.min(100, Math.round((context.threshold_tokens / Math.max(1, context.context_window)) * 100))
    : 80;
  const danger = rawPercent >= thresholdPercent;
  const circumference = 2 * Math.PI * 7;
  const ringOffset = circumference * (1 - ringPercent / 100);
  const summary = context
    ? `上下文用量 ${percentText}，估算 ${formatNumber(context.estimated_tokens)} / ${formatNumber(context.context_window)} tokens`
    : `上下文不可用：${unavailable ?? "尚未选择模型"}`;

  useEffect(() => {
    if (!open) return;
    const handlePointerDown = (event: PointerEvent) => {
      if (!rootRef.current?.contains(event.target as Node)) setOpen(false);
    };
    const handleKeyDown = (event: KeyboardEvent) => {
      if (event.key !== "Escape") return;
      setOpen(false);
      triggerRef.current?.focus();
    };
    document.addEventListener("pointerdown", handlePointerDown);
    document.addEventListener("keydown", handleKeyDown);
    return () => {
      document.removeEventListener("pointerdown", handlePointerDown);
      document.removeEventListener("keydown", handleKeyDown);
    };
  }, [open]);

  return (
    <div className="context-control" ref={rootRef}>
      <button
        ref={triggerRef}
        type="button"
        className={`context-trigger${context ? "" : " is-unavailable"}${
          danger ? " is-danger" : ""
        }${statsOpen ? " is-stats-open" : ""}`}
        aria-label={summary}
        aria-haspopup="dialog"
        aria-expanded={open}
        aria-controls={open ? panelId : undefined}
        title={summary}
        onClick={() => setOpen((value) => !value)}
      >
        <span className="context-ring" aria-hidden="true">
          <svg width="18" height="18" viewBox="0 0 18 18">
            <circle className="context-ring-track" cx="9" cy="9" r="7" />
            {context ? (
              <circle
                className="context-ring-value"
                cx="9"
                cy="9"
                r="7"
                strokeDasharray={circumference}
                strokeDashoffset={ringOffset}
                transform="rotate(-90 9 9)"
              />
            ) : null}
          </svg>
        </span>
        <span className="context-trigger-label">
          <span className="context-word">上下文</span>
          {context ? (
            <strong>{percentText}</strong>
          ) : (
            <span className="context-state">不可用</span>
          )}
        </span>
        <Icon name="chevron-down" size={12} className="context-chevron" />
      </button>

      {open ? (
        <div
          className="context-popover"
          id={panelId}
          role="dialog"
          aria-label="上下文用量"
        >
          <div className="context-popover-head">
            <div className="context-popover-title">
              <span>上下文用量</span>
              <strong className={danger && context ? "is-danger" : ""}>
                {context ? percentText : "不可用"}
              </strong>
            </div>
            <button
              type="button"
              className="icon-btn context-popover-close"
              aria-label="关闭上下文详情"
              onClick={() => {
                setOpen(false);
                triggerRef.current?.focus();
              }}
            >
              <Icon name="close" size={13} />
            </button>
          </div>
          {context ? (
            <>
              <div
                className="context-meter"
                role="progressbar"
                aria-label="上下文估算占用"
                aria-valuemin={0}
                aria-valuemax={100}
                aria-valuenow={Number(rawPercent.toFixed(1))}
              >
                <div
                  className={`context-fill ${danger ? "danger" : ""}`}
                  style={{ width: `${rawPercent}%` }}
                />
                <div
                  className="context-threshold"
                  style={{ left: `${thresholdPercent}%` }}
                />
              </div>
              <div className="context-meter-caption">
                <span>
                  {formatNumber(context.estimated_tokens)} /{" "}
                  {formatNumber(context.context_window)} tokens
                </span>
                <span>阈值 {formatNumber(context.threshold_tokens)}</span>
              </div>
              <dl className="context-facts">
                {context.last_prompt_tokens ? (
                  <div className="context-fact">
                    <dt>精确 prompt</dt>
                    <dd>{formatNumber(context.last_prompt_tokens)}</dd>
                  </div>
                ) : null}
                {context.compactions > 0 ? (
                  <>
                    <div className="context-fact">
                      <dt>已压缩</dt>
                      <dd>{context.compactions} 次</dd>
                    </div>
                    <div className="context-fact">
                      <dt>摘要</dt>
                      <dd>≈ {formatNumber(context.summary_tokens)} tokens</dd>
                    </div>
                  </>
                ) : null}
              </dl>
            </>
          ) : (
            <p className="context-empty">
              上下文不可用：{unavailable ?? "尚未选择模型"}。请确认当前会话已选择可用模型。
            </p>
          )}
          <div className="context-popover-actions">
            <button
              type="button"
              className="btn btn-sm"
              onClick={() => {
                setOpen(false);
                onCompact();
              }}
              disabled={busy || !context}
            >
              <Icon name="minimize" size={13} />
              压缩上下文
            </button>
            <button
              type="button"
              className="btn btn-sm"
              onClick={() => {
                setOpen(false);
                onToggleStats();
              }}
            >
              <Icon name="sliders" size={13} />
              {statsOpen ? "收起统计" : "查看统计"}
            </button>
          </div>
        </div>
      ) : null}
    </div>
  );
}
