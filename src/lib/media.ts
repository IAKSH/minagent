import { isTauri } from "@tauri-apps/api/core";

import { api } from "./ipc";

/**
 * 对话里的媒体（图片/视频/音频）来源判定与解析。
 *
 * Markdown 里可能出现的来源有三类：
 *  - `data:` / `blob:` / `asset:` / `http(s):` —— WebView 可以直接加载；
 *  - 本机路径（绝对路径、`~`、相对工作区的路径、`file://` URL）—— 交给 Rust
 *    解析成真实文件，由 loopback 媒体服务返回可加载的 http URL；
 *  - 其它协议 —— 一律不加载，降级为文本提示。
 *
 * 路径解析、扩展名白名单与文件存在性检查都在 `minagent_core::media` 里完成，
 * 这里只做分类、缓存与 URL 转换。
 */

export type MediaKind = "image" | "video" | "audio";

const IMAGE_EXTENSIONS = new Set([
  "png",
  "jpg",
  "jpeg",
  "gif",
  "webp",
  "avif",
  "bmp",
  "svg",
  "ico",
]);

const VIDEO_EXTENSIONS = new Set([
  "mp4",
  "m4v",
  "webm",
  "ogv",
  "ogg",
  "mov",
  "mkv",
  "avi",
]);

const AUDIO_EXTENSIONS = new Set([
  "mp3",
  "wav",
  "m4a",
  "aac",
  "flac",
  "oga",
  "opus",
]);

/** 去掉 query/fragment 后按扩展名判断媒体类型。 */
export function mediaKindOf(value: string): MediaKind | null {
  const clean = value.split(/[?#]/, 1)[0]?.trim();
  if (!clean) return null;
  const dot = clean.lastIndexOf(".");
  if (dot === -1 || dot === clean.length - 1) return null;
  const extension = clean.slice(dot + 1).toLowerCase();
  if (IMAGE_EXTENSIONS.has(extension)) return "image";
  if (VIDEO_EXTENSIONS.has(extension)) return "video";
  if (AUDIO_EXTENSIONS.has(extension)) return "audio";
  return null;
}

export type MediaSource =
  | { kind: "direct"; src: string }
  | { kind: "local"; path: string }
  | { kind: "unsupported"; src: string; reason: "empty" | "browser" | "protocol" };

const DIRECT_SCHEMES = ["data:", "blob:", "asset:", "http:", "https:"];
const SAFE_LINK_SCHEMES = new Set(["http:", "https:", "mailto:", "tel:"]);
const SAFE_SRC_SCHEMES = new Set([
  "http:",
  "https:",
  "data:",
  "blob:",
  "asset:",
  "file:",
]);

function hasScheme(value: string, schemes: string[]): boolean {
  const lower = value.toLowerCase();
  return schemes.some((scheme) => lower.startsWith(scheme));
}

/** `file:///home/a.png` / `file:///C:/a.png` -> 本机路径。 */
function fileUrlToPath(value: string): string {
  const withoutPrefix = value.replace(/^file:\/\//i, "");
  const withoutHost = withoutPrefix.replace(/^localhost/i, "");
  let path = withoutHost;
  try {
    path = decodeURIComponent(withoutHost);
  } catch {
    // 保留原样，交给 Rust 侧再尝试一次百分号解码。
  }
  // Windows: /C:/... -> C:/...
  if (/^\/[a-zA-Z]:[\\/]/.test(path)) {
    return path.slice(1);
  }
  return path;
}

/** Markdown 里给出的 src 属于哪一类来源。 */
export function classifyMediaSrc(raw: string): MediaSource {
  const value = raw.trim();
  if (!value) return { kind: "unsupported", src: raw, reason: "empty" };
  if (hasScheme(value, DIRECT_SCHEMES)) return { kind: "direct", src: value };
  if (/^file:\/\//i.test(value)) return { kind: "local", path: fileUrlToPath(value) };
  // Windows 盘符路径不是协议。
  if (/^[a-zA-Z]:[\\/]/.test(value)) return { kind: "local", path: value };
  // 其它带协议的 URL（ftp:、javascript: 等）不加载。
  if (/^[a-zA-Z][a-zA-Z0-9+.-]*:/.test(value)) {
    return { kind: "unsupported", src: raw, reason: "protocol" };
  }
  return { kind: "local", path: value };
}

const resolvedCache = new Map<string, Promise<string | null>>();

/**
 * 把 `local` 来源解析成 WebView 可用的 URL；失败返回 null。
 * 同一个会话里的同一路径只请求一次。
 */
export function resolveLocalMedia(
  path: string,
  sessionId?: string,
): Promise<string | null> {
  if (!isTauri()) return Promise.resolve(null);
  const key = `${sessionId ?? ""}\u0000${path}`;
  const cached = resolvedCache.get(key);
  if (cached) return cached;
  const pending = api
    .resolveMediaPath(path, sessionId)
    .then((resolved) => {
      if (!resolved) {
        // 文件可能稍后才由工具写入，失败结果不缓存，下次渲染可以重试。
        resolvedCache.delete(key);
        return null;
      }
      return resolved;
    })
    .catch(() => {
      resolvedCache.delete(key);
      return null;
    });
  resolvedCache.set(key, pending);
  return pending;
}

/**
 * 自定义 `urlTransform`：在 react-markdown 默认规则（只放行 http/https/mailto）
 * 之外，额外放行媒体常见的 `data:`、`blob:`、`asset:`、`file:`。
 * `href` 仍然只允许常规链接协议，避免点到 `javascript:`。
 */
export function safeUrlTransform(value: string, key: string): string {
  const trimmed = value.trim();
  if (!trimmed) return "";
  // 相对 URL / 锚点 / 协议相对 URL 原样保留。
  if (!/^[a-zA-Z][a-zA-Z0-9+.-]*:/.test(trimmed)) return value;
  if (/^[a-zA-Z]:[\\/]/.test(trimmed)) return value;

  const scheme = /^([a-zA-Z][a-zA-Z0-9+.-]*):/.exec(
    trimmed.replace(/[\u0000-\u0020]+/g, ""),
  )?.[1];
  if (!scheme) return value;
  const normalized = `${scheme.toLowerCase()}:`;
  const allowed = key === "href" ? SAFE_LINK_SCHEMES : SAFE_SRC_SCHEMES;
  return allowed.has(normalized) ? value : "";
}
