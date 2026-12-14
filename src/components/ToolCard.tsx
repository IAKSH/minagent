import { useState } from "react";

import { truncate } from "../lib/format";
import { prettyJson } from "../lib/ipc";
import Icon from "./Icon";

export default function ToolCard({
  name,
  args,
  running,
  ok,
  output,
  durationMs,
}: {
  name: string;
  args: unknown;
  running?: boolean;
  ok?: boolean;
  output?: string;
  durationMs?: number;
}) {
  const [open, setOpen] = useState(false);
  const status = running ? "运行中" : ok === false ? "失败" : "完成";
  return (
    <div className={`tool-card ${running ? "running" : ok === false ? "failed" : "ok"}`}>
      <button
        type="button"
        className="tool-head"
        aria-expanded={open}
        onClick={() => setOpen((value) => !value)}
      >
        <span className="tool-dot" />
        <span className="tool-name">{name}</span>
        <span className="tool-status">{status}</span>
        {durationMs !== undefined ? (
          <span className="tool-duration">{durationMs} ms</span>
        ) : null}
        <span className="tool-chevron">
          <Icon name={open ? "chevron-up" : "chevron-down"} size={13} />
        </span>
      </button>
      {open ? (
        <div className="tool-body">
          <div className="tool-label">参数</div>
          <pre className="tool-pre">{truncate(prettyJson(args), 4000)}</pre>
          {output !== undefined ? (
            <>
              <div className="tool-label">输出</div>
              <pre className="tool-pre">{truncate(output, 8000)}</pre>
            </>
          ) : null}
        </div>
      ) : null}
    </div>
  );
}
