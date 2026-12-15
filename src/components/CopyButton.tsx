import { useEffect, useRef, useState } from "react";

import Icon from "./Icon";

interface Props {
  text: string;
}

type CopyState = "idle" | "copied" | "failed";

async function writeClipboard(text: string): Promise<boolean> {
  try {
    if (navigator.clipboard && window.isSecureContext) {
      await navigator.clipboard.writeText(text);
      return true;
    }
  } catch {
    // 继续走降级方案
  }
  try {
    const textarea = document.createElement("textarea");
    textarea.value = text;
    textarea.readOnly = true;
    textarea.setAttribute("aria-hidden", "true");
    textarea.style.position = "fixed";
    textarea.style.top = "0";
    textarea.style.left = "-9999px";
    textarea.style.opacity = "0";
    document.body.appendChild(textarea);
    textarea.focus();
    textarea.select();
    textarea.setSelectionRange(0, text.length);
    const copied = document.execCommand("copy");
    textarea.remove();
    return copied;
  } catch {
    return false;
  }
}

export default function CopyButton({ text }: Props) {
  const [state, setState] = useState<CopyState>("idle");
  const timerRef = useRef<number | null>(null);

  useEffect(() => {
    return () => {
      if (timerRef.current !== null) window.clearTimeout(timerRef.current);
    };
  }, []);

  const copy = async () => {
    const copied = await writeClipboard(text);
    setState(copied ? "copied" : "failed");
    if (timerRef.current !== null) window.clearTimeout(timerRef.current);
    timerRef.current = window.setTimeout(() => {
      setState("idle");
      timerRef.current = null;
    }, 1600);
  };

  const label =
    state === "copied" ? "已复制" : state === "failed" ? "复制失败" : "复制消息";
  const icon = state === "copied" ? "check" : state === "failed" ? "alert" : "copy";

  return (
    <button
      type="button"
      className={`icon-btn copy-btn${state === "idle" ? "" : ` ${state}`}`}
      title={label}
      aria-label={label}
      onClick={() => {
        void copy();
      }}
    >
      <Icon name={icon} size={14} />
    </button>
  );
}
