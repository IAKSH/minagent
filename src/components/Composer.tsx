import { useState } from "react";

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

  const submit = () => {
    const trimmed = text.trim();
    if (!trimmed || busy) return;
    onSend(trimmed);
    setText("");
  };

  return (
    <div className="composer">
      <textarea
        value={text}
        rows={2}
        placeholder="描述任务；Enter 发送，Shift+Enter 换行"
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
      <div className="composer-actions">
        <span className="hint">工具直接以应用权限执行（无沙盒）</span>
        {busy ? (
          <button type="button" className="btn btn-danger" onClick={onStop}>
            停止
          </button>
        ) : (
          <button
            type="button"
            className="btn btn-primary"
            onClick={submit}
            disabled={!text.trim()}
          >
            发送
          </button>
        )}
      </div>
    </div>
  );
}

