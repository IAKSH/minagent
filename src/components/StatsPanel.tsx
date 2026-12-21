import { formatNumber } from "../lib/format";
import type { ContextStats, SessionStats } from "../types";
import Icon from "./Icon";

export default function StatsPanel({
  context,
  stats,
  onClose,
}: {
  context: ContextStats | null;
  stats: SessionStats | null;
  onClose: () => void;
}) {
  const rows: { label: string; value: string }[] = [
    { label: "估算 tokens", value: formatNumber(context?.estimated_tokens ?? 0) },
    { label: "上下文窗口", value: formatNumber(context?.context_window ?? 0) },
    { label: "压缩阈值", value: formatNumber(context?.threshold_tokens ?? 0) },
    {
      label: "占用比例",
      value: `${Math.round((context?.usage_ratio ?? 0) * 100)}%`,
    },
    { label: "消息数", value: formatNumber(context?.message_count ?? 0) },
    { label: "摘要 tokens", value: formatNumber(context?.summary_tokens ?? 0) },
    { label: "工具数", value: formatNumber(context?.tool_count ?? 0) },
    {
      label: "上次 prompt（精确）",
      value: context?.last_prompt_tokens
        ? formatNumber(context.last_prompt_tokens)
        : "—",
    },
    {
      label: "上次 completion",
      value: context?.last_completion_tokens
        ? formatNumber(context.last_completion_tokens)
        : "—",
    },
    { label: "累计 prompt", value: formatNumber(stats?.prompt_tokens_total ?? 0) },
    {
      label: "累计 completion",
      value: formatNumber(stats?.completion_tokens_total ?? 0),
    },
    { label: "LLM 调用", value: formatNumber(stats?.llm_calls ?? 0) },
    { label: "工具调用", value: formatNumber(stats?.tool_calls ?? 0) },
    { label: "压缩次数", value: formatNumber(stats?.compactions ?? 0) },
    {
      label: "压缩消耗 tokens",
      value: formatNumber(stats?.compaction_tokens ?? 0),
    },
  ];
  return (
    <aside className="stats-panel">
      <div className="stats-head">
        <strong>上下文统计</strong>
        <button
          type="button"
          className="icon-btn"
          aria-label="关闭统计"
          onClick={onClose}
        >
          <Icon name="close" size={15} />
        </button>
      </div>
      {!context ? (
        <p className="hint">当前模型不可用，上下文统计暂不可用；历史调用统计仍保留。</p>
      ) : null}
      <dl className="stats-grid">
        {rows.map(({ label, value }) => (
          <div className="stats-row" key={label}>
            <dt>{label}</dt>
            <dd>{value}</dd>
          </div>
        ))}
      </dl>
      <p className="hint">估算值基于字符启发式；精确值来自 API usage（若提供）。</p>
    </aside>
  );
}
