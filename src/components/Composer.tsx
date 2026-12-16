import { useEffect, useRef, useState } from "react";

import { formatBytes } from "../lib/format";
import Icon from "./Icon";

const MAX_FILES = 8;
const MAX_FILE_BYTES = 20 * 1024 * 1024;

interface PendingAttachment {
  id: number;
  file: File;
  preview: string | null;
}

interface Props {
  busy: boolean;
  blocked?: boolean;
  onSend: (text: string, files: File[]) => Promise<void> | void;
  onStop: () => void;
}

export default function Composer({
  busy,
  blocked = false,
  onSend,
  onStop,
}: Props) {
  const [text, setText] = useState("");
  const [pending, setPending] = useState<PendingAttachment[]>([]);
  const [warning, setWarning] = useState<string | null>(null);
  const [submitting, setSubmitting] = useState(false);
  const inputRef = useRef<HTMLTextAreaElement>(null);
  const fileInputRef = useRef<HTMLInputElement>(null);
  const previewUrlsRef = useRef<string[]>([]);
  const nextIdRef = useRef(1);

  useEffect(() => {
    const element = inputRef.current;
    if (!element) return;
    element.style.height = "auto";
    element.style.height = `${Math.min(200, Math.max(58, element.scrollHeight))}px`;
  }, [text]);

  useEffect(() => {
    return () => {
      previewUrlsRef.current.forEach((url) => URL.revokeObjectURL(url));
      previewUrlsRef.current = [];
    };
  }, []);

  const releasePreview = (preview: string | null) => {
    if (!preview) return;
    URL.revokeObjectURL(preview);
    previewUrlsRef.current = previewUrlsRef.current.filter((url) => url !== preview);
  };

  const addFiles = (incoming: File[]) => {
    if (incoming.length === 0) return;
    const next = [...pending];
    let message: string | null = null;
    for (const file of incoming) {
      if (next.length >= MAX_FILES) {
        message = `最多添加 ${MAX_FILES} 个附件`;
        break;
      }
      if (file.size > MAX_FILE_BYTES) {
        message = `「${file.name}」超过 20 MB，已跳过`;
        continue;
      }
      if (
        next.some(
          (item) =>
            item.file.name === file.name &&
            item.file.size === file.size &&
            item.file.lastModified === file.lastModified,
        )
      ) {
        continue;
      }
      const preview = file.type.startsWith("image/")
        ? URL.createObjectURL(file)
        : null;
      if (preview) previewUrlsRef.current.push(preview);
      next.push({ id: nextIdRef.current++, file, preview });
    }
    setPending(next);
    setWarning(message);
  };

  const removeFile = (id: number) => {
    const target = pending.find((item) => item.id === id);
    if (!target) return;
    releasePreview(target.preview);
    setPending(pending.filter((item) => item.id !== id));
  };

  const clearAttachments = () => {
    pending.forEach((item) => releasePreview(item.preview));
    setPending([]);
  };

  const submit = async () => {
    const trimmed = text.trim();
    if (busy || blocked || submitting || (!trimmed && pending.length === 0)) {
      return;
    }
    setSubmitting(true);
    setWarning(null);
    try {
      await onSend(
        trimmed,
        pending.map((item) => item.file),
      );
      setText("");
      clearAttachments();
    } catch {
      // 发送失败时保留输入与附件，错误由上层横幅展示。
    } finally {
      setSubmitting(false);
    }
  };

  const pickFiles = () => {
    fileInputRef.current?.click();
  };

  return (
    <div className="composer">
      <div className="composer-inner">
        <div className="composer-box">
          {pending.length > 0 ? (
            <div className="composer-attachments" aria-label="待发送的附件">
              {pending.map((item) => (
                <div className="composer-attachment" key={item.id}>
                  {item.preview ? (
                    <img
                      className="composer-attachment-thumb"
                      src={item.preview}
                      alt=""
                    />
                  ) : (
                    <span className="composer-attachment-icon">
                      <Icon name="file" size={15} />
                    </span>
                  )}
                  <span
                    className="composer-attachment-name"
                    title={item.file.name}
                  >
                    {item.file.name}
                  </span>
                  <span className="composer-attachment-size">
                    {formatBytes(item.file.size)}
                  </span>
                  <button
                    type="button"
                    className="icon-btn composer-attachment-remove"
                    aria-label={`移除 ${item.file.name}`}
                    onClick={() => removeFile(item.id)}
                  >
                    <Icon name="close" size={12} />
                  </button>
                </div>
              ))}
            </div>
          ) : null}
          {warning ? <div className="composer-warning">{warning}</div> : null}
          {blocked && !busy ? (
            <div className="composer-warning" role="status">
              另一个会话正在运行，完成或停止后才能发送
            </div>
          ) : null}
          <textarea
            ref={inputRef}
            value={text}
            rows={1}
            placeholder="描述任务，或粘贴代码…"
            aria-label="消息输入框"
            onChange={(event) => setText(event.target.value)}
            onPaste={(event) => {
              const pasted = Array.from(event.clipboardData.files ?? []);
              if (pasted.length > 0) {
                addFiles(pasted);
                if (!event.clipboardData.getData("text/plain")) {
                  event.preventDefault();
                }
              }
            }}
            onKeyDown={(event) => {
              if (
                event.key !== "Enter" ||
                event.shiftKey ||
                event.nativeEvent.isComposing
              ) {
                return;
              }
              // 触屏键盘上 Enter 负责换行，发送走右下角按钮；桌面端保持 Enter 发送。
              const touch =
                typeof window.matchMedia === "function" &&
                window.matchMedia("(pointer: coarse)").matches;
              if (touch) return;
              event.preventDefault();
              void submit();
            }}
          />
          <div className="composer-bar">
            <input
              ref={fileInputRef}
              type="file"
              multiple
              className="composer-file-input"
              onChange={(event) => {
                const picked = Array.from(event.target.files ?? []);
                event.target.value = "";
                addFiles(picked);
              }}
            />
            <button
              type="button"
              className="icon-btn attach-btn"
              aria-label="添加文件"
              title="添加文件"
              onClick={pickFiles}
              disabled={busy || blocked || submitting}
            >
              <Icon name="paperclip" size={16} />
            </button>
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
                title={blocked ? "另一个会话正在运行" : "发送（Enter）"}
                aria-label="发送"
                onClick={() => void submit()}
                disabled={
                  blocked ||
                  submitting ||
                  (!text.trim() && pending.length === 0)
                }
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
