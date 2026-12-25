import { useEffect, useRef, useState, type DragEvent } from "react";

import { formatBytes } from "../lib/format";
import Icon, { BrandMark } from "./Icon";
import type { Config, ModelView, ReasoningEffort } from "../types";

const MAX_FILES = 8;
const MAX_FILE_BYTES = 20 * 1024 * 1024;

interface PendingAttachment {
  id: number;
  file: File;
  preview: string | null;
}

/** A draft inserted from outside the composer (for example a PDF quote or screenshot). */
export interface ComposerInjection {
  id: number;
  text?: string;
  files?: File[];
}

interface Props {
  busy: boolean;
  config: Config | null;
  model: ModelView | null;
  onSend: (text: string, files: File[]) => Promise<void> | void;
  onStop: () => void;
  onSetModel: (providerId: string, modelId: string) => Promise<void>;
  onSetReasoning: (effort: ReasoningEffort | null) => Promise<void>;
  onConfigure: () => void;
  injection?: ComposerInjection | null;
  onInjectionConsumed?: (id: number) => void;
}

export default function Composer({
  busy,
  config,
  model,
  onSend,
  onStop,
  onSetModel,
  onSetReasoning,
  onConfigure,
  injection,
  onInjectionConsumed,
}: Props) {
  const [text, setText] = useState("");
  const [pending, setPending] = useState<PendingAttachment[]>([]);
  const [warning, setWarning] = useState<string | null>(null);
  const [submitting, setSubmitting] = useState(false);
  const [selectionPending, setSelectionPending] = useState(false);
  const [dragging, setDragging] = useState(false);
  const inputRef = useRef<HTMLTextAreaElement>(null);
  const fileInputRef = useRef<HTMLInputElement>(null);
  const previewUrlsRef = useRef<string[]>([]);
  const nextIdRef = useRef(1);
  const processedInjectionRef = useRef<number | null>(null);
  const dragDepthRef = useRef(0);
  const modelReady = Boolean(model?.available);
  const providerModels =
    config?.providers.flatMap((provider) =>
      provider.models.map((entry) => ({
        providerId: provider.id,
        providerName: provider.name,
        modelId: entry.id,
        label: entry.model,
      })),
    ) ?? [];
  const hasModels = providerModels.length > 0;
  const currentModelValue =
    model?.available && model.provider_id && model.model_id
      ? `${model.provider_id}/${model.model_id}`
      : "";

  useEffect(() => {
    const element = inputRef.current;
    if (!element) return;
    element.style.height = "auto";
    element.style.height = `${Math.min(200, Math.max(64, element.scrollHeight))}px`;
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

  useEffect(() => {
    if (!injection || processedInjectionRef.current === injection.id) return;
    processedInjectionRef.current = injection.id;
    setWarning(null);
    if (injection.files && injection.files.length > 0) {
      addFiles(injection.files);
    }
    if (injection.text) {
      const block = injection.text.replace(/\s+$/, "");
      if (block) {
        setText((previous) => {
          const base = previous.replace(/\s+$/, "");
          return base ? `${base}\n\n${block}\n\n` : `${block}\n\n`;
        });
      }
    }
    window.requestAnimationFrame(() => inputRef.current?.focus());
    onInjectionConsumed?.(injection.id);
  }, [injection, onInjectionConsumed]);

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
    if (busy || submitting || (!trimmed && pending.length === 0)) {
      return;
    }
    if (!modelReady) {
      setWarning("请先在输入框左下角选择可用模型");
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

  const hasFiles = (event: DragEvent<HTMLDivElement>) =>
    Array.from(event.dataTransfer.types).includes("Files");

  const enterDrag = (event: DragEvent<HTMLDivElement>) => {
    if (!hasFiles(event)) return;
    event.preventDefault();
    dragDepthRef.current += 1;
    setDragging(true);
  };

  const leaveDrag = (event: DragEvent<HTMLDivElement>) => {
    if (!hasFiles(event)) return;
    dragDepthRef.current = Math.max(0, dragDepthRef.current - 1);
    if (dragDepthRef.current === 0) setDragging(false);
  };

  const changeModel = async (value: string) => {
    if (!value) return;
    const separator = value.indexOf("/");
    if (separator <= 0) return;
    const providerId = value.slice(0, separator);
    const modelId = value.slice(separator + 1);
    setSelectionPending(true);
    try {
      await onSetModel(providerId, modelId);
    } catch {
      // 上层已展示错误，控件保持在后端确认的状态。
    } finally {
      setSelectionPending(false);
    }
  };

  const changeReasoning = async (value: string) => {
    setSelectionPending(true);
    try {
      await onSetReasoning(
        value ? (value as ReasoningEffort) : null,
      );
    } catch {
      // 上层已展示错误，控件保持在后端确认的状态。
    } finally {
      setSelectionPending(false);
    }
  };

  return (
    <div className="composer">
      <div className="composer-inner">
        <div
          className={`composer-box${dragging ? " is-dragging" : ""}`}
          onDragEnter={enterDrag}
          onDragLeave={leaveDrag}
          onDragOver={(event) => {
            if (!hasFiles(event)) return;
            event.preventDefault();
            event.dataTransfer.dropEffect = "copy";
          }}
          onDrop={(event) => {
            if (!hasFiles(event)) return;
            event.preventDefault();
            dragDepthRef.current = 0;
            setDragging(false);
            addFiles(Array.from(event.dataTransfer.files));
          }}
        >
          {dragging ? (
            <div className="composer-drop" aria-hidden="true">
              <Icon name="paperclip" size={18} />
              <span>松开以添加附件</span>
            </div>
          ) : null}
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
          <textarea
            ref={inputRef}
            value={text}
            rows={1}
            placeholder="描述目标，或粘贴代码…"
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
              disabled={busy || submitting}
            >
              <Icon name="paperclip" size={16} />
            </button>
            <div className="composer-model-controls">
              <select
                className="composer-select model-select"
                aria-label="当前模型"
                title={
                  busy
                    ? "当前会话运行中，结束或停止后才能切换模型"
                    : model?.error ?? "切换当前会话使用的 Provider 与模型"
                }
                value={currentModelValue}
                disabled={busy || selectionPending || !hasModels}
                onChange={(event) => void changeModel(event.target.value)}
              >
                <option value="">
                  {model?.error ?? (hasModels ? "选择模型" : "未配置模型")}
                </option>
                {config?.providers.map((provider) =>
                  provider.models.length > 0 ? (
                    <optgroup key={provider.id} label={provider.name}>
                      {provider.models.map((entry) => (
                        <option
                          key={entry.id}
                          value={`${provider.id}/${entry.id}`}
                        >
                          {entry.model || "未命名模型"}
                        </option>
                      ))}
                    </optgroup>
                  ) : null,
                )}
              </select>
              <select
                className="composer-select reasoning-select"
                aria-label="推理等级"
                title="当前会话的推理等级，不指定时由服务商或 extra_body 决定"
                value={model?.reasoning_effort ?? ""}
                disabled={busy || selectionPending || !modelReady}
                onChange={(event) => void changeReasoning(event.target.value)}
              >
                <option value="">推理：不指定</option>
                <option value="low">推理：低</option>
                <option value="medium">推理：中</option>
                <option value="high">推理：高</option>
              </select>
              {!modelReady ? (
                <button
                  type="button"
                  className="model-config-link"
                  onClick={onConfigure}
                >
                  配置模型
                </button>
              ) : null}
            </div>
            <div className="composer-hints">
              <span>
                <kbd>⏎</kbd> 发送
              </span>
              <span>
                <kbd>⇧⏎</kbd> 换行
              </span>
              <span className="composer-safety">
                <BrandMark size={12} /> 工具以当前用户权限执行（无沙盒）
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
                onClick={() => void submit()}
                disabled={
                  submitting ||
                  !modelReady ||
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
