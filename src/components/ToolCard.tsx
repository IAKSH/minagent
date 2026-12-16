import { useEffect, useRef, useState } from "react";

import { truncate, truncateOutputTail } from "../lib/format";
import { prettyJson } from "../lib/ipc";
import Icon from "./Icon";

const MAX_OUTPUT_CHARS = 8000;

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
  const followRef = useRef(true);
  const outputRef = useRef<HTMLPreElement>(null);
  const status = running ? "运行中" : ok === false ? "失败" : "完成";
  const displayOutput =
    output === undefined
      ? undefined
      : running
        ? truncateOutputTail(output, MAX_OUTPUT_CHARS)
        : truncate(output, MAX_OUTPUT_CHARS);

  useEffect(() => {
    const element = outputRef.current;
    if (!element || !open) return;
    if (!running) {
      element.scrollTop = 0;
      return;
    }
    if (followRef.current) element.scrollTop = element.scrollHeight;
  }, [open, running, output]);

  return (
    <div className={`tool-card ${running ? "running" : ok === false ? "failed" : "ok"}`}>
      <button
        type="button"
        className="tool-head"
        aria-expanded={open}
        onClick={() => {
          if (!open) followRef.current = true;
          setOpen((value) => !value);
        }}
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
          {running ? (
            <>
              <div className="tool-label">实时输出</div>
              {displayOutput !== undefined ? (
                <pre
                  ref={outputRef}
                  className="tool-pre live"
                  onScroll={(event) => {
                    const element = event.currentTarget;
                    followRef.current =
                      element.scrollHeight - element.scrollTop - element.clientHeight < 24;
                  }}
                >
                  {displayOutput}
                </pre>
              ) : (
                <div className="tool-empty">等待命令输出…</div>
              )}
            </>
          ) : displayOutput !== undefined ? (
            <>
              <div className="tool-label">输出</div>
              <pre ref={outputRef} className="tool-pre">
                {displayOutput}
              </pre>
            </>
          ) : null}
        </div>
      ) : null}
    </div>
  );
}
