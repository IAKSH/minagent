import { useEffect, useState, type ComponentProps } from "react";

import { isTauri } from "@tauri-apps/api/core";

import {
  classifyMediaSrc,
  resolveLocalMedia,
  type MediaSource,
} from "../../lib/media";
import Icon from "../Icon";
import Lightbox from "./Lightbox";
import { useMediaSession } from "./mediaContext";

type MediaStatus = "pending" | "ready" | "failed";

interface MediaState {
  status: MediaStatus;
  src?: string;
  reason?: string;
}

function initialMediaState(raw: string): MediaState {
  const source = classifyMediaSrc(raw);
  if (source.kind === "direct") return { status: "ready", src: source.src };
  if (source.kind === "unsupported") {
    return { status: "failed", reason: source.reason };
  }
  // 浏览器里跑 Vite 预览时没有 Tauri asset 协议，本地文件无法展示。
  if (!isTauri()) return { status: "failed", reason: "browser" };
  return { status: "pending" };
}

/** 把一个原始 src（URL 或本机路径）解析成 WebView 可加载的地址。 */
function useMediaSource(raw: string | undefined): MediaState {
  const value = raw ?? "";
  const sessionId = useMediaSession();
  const [state, setState] = useState<MediaState>(() => initialMediaState(value));

  useEffect(() => {
    if (!value) {
      setState({ status: "failed", reason: "empty" });
      return;
    }
    const source: MediaSource = classifyMediaSrc(value);
    if (source.kind !== "local") {
      setState(initialMediaState(value));
      return;
    }
    if (!isTauri()) {
      setState({ status: "failed", reason: "browser" });
      return;
    }
    let cancelled = false;
    setState({ status: "pending" });
    resolveLocalMedia(source.path, sessionId).then((resolved) => {
      if (cancelled) return;
      setState(
        resolved
          ? { status: "ready", src: resolved }
          : { status: "failed", reason: "missing" },
      );
    });
    return () => {
      cancelled = true;
    };
  }, [value, sessionId]);

  return state;
}

function MediaFallback({
  label,
  reason,
  raw,
}: {
  label: string;
  reason?: string;
  raw?: string;
}) {
  const hint =
    reason === "browser"
      ? "只有 Tauri 桌面/移动端可以显示本地文件"
      : reason === "missing"
        ? "文件不存在或不是支持的图片/视频/音频格式"
        : reason === "protocol"
          ? "不支持该链接协议"
          : undefined;
  return (
    <span className="media-fallback" title={hint ?? raw}>
      <Icon name="alert" size={12} />
      <span className="media-fallback-label">{label}</span>
      {raw ? <code>{raw}</code> : null}
    </span>
  );
}

type ImageProps = ComponentProps<"img"> & { node?: unknown };

export function MediaImage({ src, alt, title }: ImageProps) {
  const raw = typeof src === "string" ? src : "";
  const state = useMediaSource(raw);
  const [broken, setBroken] = useState<string | null>(null);
  const [zoomed, setZoomed] = useState(false);

  useEffect(() => {
    setBroken(null);
  }, [raw]);

  if (!raw) return null;
  if (state.status === "failed" || broken) {
    return (
      <MediaFallback
        label="图片无法显示"
        reason={broken ?? state.reason}
        raw={raw}
      />
    );
  }
  if (state.status === "pending" || !state.src) {
    return <span className="media-pending" aria-label="图片加载中" />;
  }
  return (
    <>
      <img
        className="md-image"
        src={state.src}
        alt={alt ?? ""}
        title={title ?? undefined}
        loading="lazy"
        decoding="async"
        onClick={() => setZoomed(true)}
        onError={() => setBroken("load")}
      />
      {zoomed ? (
        <Lightbox
          src={state.src}
          alt={alt ?? undefined}
          onClose={() => setZoomed(false)}
        />
      ) : null}
    </>
  );
}

type VideoProps = ComponentProps<"video"> & { node?: unknown };

export function MediaVideo({ src, poster, width, height, title }: VideoProps) {
  const raw = typeof src === "string" ? src : "";
  const state = useMediaSource(raw);
  const [broken, setBroken] = useState(false);

  useEffect(() => {
    setBroken(false);
  }, [raw]);

  if (!raw) return null;
  if (state.status === "failed" || broken) {
    return (
      <MediaFallback
        label="视频无法播放"
        reason={broken ? "codec" : state.reason}
        raw={raw}
      />
    );
  }
  if (state.status === "pending" || !state.src) {
    return <span className="media-pending" aria-label="视频加载中" />;
  }
  return (
    <video
      className="md-video"
      src={state.src}
      poster={typeof poster === "string" ? poster : undefined}
      controls
      preload="metadata"
      playsInline
      width={typeof width === "string" || typeof width === "number" ? width : undefined}
      height={
        typeof height === "string" || typeof height === "number" ? height : undefined
      }
      title={title ?? undefined}
      onError={() => setBroken(true)}
    />
  );
}

type AudioProps = ComponentProps<"audio"> & { node?: unknown };

export function MediaAudio({ src }: AudioProps) {
  const raw = typeof src === "string" ? src : "";
  const state = useMediaSource(raw);
  const [broken, setBroken] = useState(false);

  useEffect(() => {
    setBroken(false);
  }, [raw]);

  if (!raw) return null;
  if (state.status === "failed" || broken) {
    return (
      <MediaFallback
        label="音频无法播放"
        reason={broken ? "codec" : state.reason}
        raw={raw}
      />
    );
  }
  if (state.status === "pending" || !state.src) {
    return <span className="media-pending" aria-label="音频加载中" />;
  }
  return (
    <audio
      className="md-audio"
      src={state.src}
      controls
      preload="metadata"
      onError={() => setBroken(true)}
    />
  );
}
