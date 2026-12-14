import { useEffect, useRef, useState } from "react";

import Icon from "./Icon";

export default function Composer({
  busy,
  onSend,
  onStop,
}: {
  busy: boolean;
  onSend: (text: string) => void;
  onStop: () => void;
}) {
  const [text, setText] = useState("");
  const inputRef = useRef<HTMLTextAreaElement>(null);

  useEffect(() => {
    const element = inputRef.current;
    if (!element) return;
    element.style.height = "auto";
    element.style.height = `${Math.min(200, Math.max(58, element.scrollHeight))}px`;
  }, [text]);

  const submit = () => {
    const trimmed = text.trim();
    if (!trimmed || busy) return;
    onSend(trimmed);
    setText("");
  };

  return (
    <div className="composer">
      <div className="composer-inner">
        <div className="composer-box">
          <textarea
            ref={inputRef}
            value={text}
            rows={1}
            placeholder="描述任务，或粘贴代码…"
            aria-label="消息输入框"
            onChange={(event) => setText(event.target.value)}
            onKeyDown={(event) => {
              if (
                event.key === "Enter" &&
                !event.shiftKey &&
                !event.nativeEvent.isComposing
              ) {
                event.preventDefault();
                submit();
              }
            }}
          />
          <div className="composer-bar">
            <div className="composer-hints">
              <span>
                <kbd>⏎</kbd> 发送
              </span>
              <span>
                <kbd>⇧⏎</kbd> 换行
              </span>
              <span className="composer-safety">
                ✻ 工具以当前用户权限执行（无沙盒）
              </span>
            </div>
            {busy ? (
              <button
                type="button"
                className="send-btn stop"
                title="停止本轮运行"
                aria-label="停止"
                onClick={onStop}
              >
                <Icon name="stop" size={15} />
              </button>
            ) : (
              <button
                type="button"
                className="send-btn"
                title="发送（Enter）"
                aria-label="发送"
                onClick={submit}
                disabled={!text.trim()}
              >
                <Icon name="arrow-up" size={17} />
              </button>
            )}
          </div>
        </div>
      </div>
    </div>
  );
}
