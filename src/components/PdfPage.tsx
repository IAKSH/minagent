import { memo, useEffect, useRef, useState } from "react";
import type { PDFDocumentProxy, RenderTask, TextLayer } from "pdfjs-dist";

import { PDF_BASE_SCALE, pdfjs } from "../lib/pdfjs";

interface Props {
  pdf: PDFDocumentProxy;
  pageNumber: number;
  width: number;
  height: number;
  /** Whether the page is close enough to the viewport to be rendered. */
  near: boolean;
  /** Debounced zoom used for the canvas pixel density. */
  renderZoom: number;
}

const MAX_CANVAS_PIXELS = 16_000_000;
const MAX_CANVAS_DIMENSION = 8192;

/**
 * One page in the continuous document. Its DOM box stays at the base size and
 * the parent scales the whole stage for zoom; the canvas is re-rendered at
 * zoom * devicePixelRatio so it stays sharp instead of being upscaled.
 */
function PdfPage({ pdf, pageNumber, width, height, near, renderZoom }: Props) {
  const canvasRef = useRef<HTMLCanvasElement>(null);
  const textLayerRef = useRef<HTMLDivElement>(null);
  const renderTaskRef = useRef<RenderTask | null>(null);
  const textLayerTaskRef = useRef<TextLayer | null>(null);
  const [rendered, setRendered] = useState(false);
  const [error, setError] = useState<string | null>(null);
  const [attempt, setAttempt] = useState(0);

  // Text layer: build once per visible window at the base geometry. It scales
  // together with the stage and never needs rebuilding while zooming.
  useEffect(() => {
    const container = textLayerRef.current;
    if (!container) return;
    if (!near) {
      textLayerTaskRef.current?.cancel();
      textLayerTaskRef.current = null;
      container.replaceChildren();
      return;
    }

    let cancelled = false;
    container.replaceChildren();
    const build = async () => {
      try {
        const page = await pdf.getPage(pageNumber);
        if (cancelled) return;
        const viewport = page.getViewport({ scale: PDF_BASE_SCALE });
        container.style.setProperty("--scale-factor", String(PDF_BASE_SCALE));
        container.style.setProperty(
          "--total-scale-factor",
          String(PDF_BASE_SCALE),
        );
        container.style.setProperty("--user-unit", "1");
        container.style.setProperty("--scale-round-x", "1px");
        container.style.setProperty("--scale-round-y", "1px");
        const textLayer = new pdfjs.TextLayer({
          textContentSource: page.streamTextContent({
            includeMarkedContent: true,
            disableNormalization: true,
          }),
          container,
          viewport,
        });
        textLayerTaskRef.current = textLayer;
        await textLayer.render();
      } catch (reason) {
        if (cancelled) return;
        if (
          reason instanceof Error &&
          reason.name !== "AbortException" &&
          reason.name !== "RenderingCancelledException"
        ) {
          console.warn(`text layer failed for page ${pageNumber}`, reason);
        }
      }
    };
    void build();
    return () => {
      cancelled = true;
      textLayerTaskRef.current?.cancel();
    };
  }, [near, pageNumber, pdf]);

  // Canvas: render at the current zoom into a staging canvas, then copy it to
  // the visible canvas. The old bitmap stays on screen until the sharp one is
  // ready, avoiding a white flash while zooming.
  useEffect(() => {
    const visibleCanvas = canvasRef.current;
    if (!visibleCanvas) return;

    renderTaskRef.current?.cancel();
    renderTaskRef.current = null;

    if (!near) {
      visibleCanvas.width = 0;
      visibleCanvas.height = 0;
      setRendered(false);
      setError(null);
      return;
    }

    let cancelled = false;
    const render = async () => {
      try {
        const page = await pdf.getPage(pageNumber);
        if (cancelled) return;
        const baseViewport = page.getViewport({ scale: PDF_BASE_SCALE });
        const pixelRatio = Math.min(
          Math.max(window.devicePixelRatio || 1, 1),
          3,
        );
        let scale = renderZoom * pixelRatio;
        const wantedWidth = baseViewport.width * scale;
        const wantedHeight = baseViewport.height * scale;
        const areaFactor = Math.sqrt(
          MAX_CANVAS_PIXELS / Math.max(1, wantedWidth * wantedHeight),
        );
        const dimensionFactor =
          MAX_CANVAS_DIMENSION / Math.max(wantedWidth, wantedHeight);
        scale *= Math.min(1, areaFactor, dimensionFactor);

        const viewport = page.getViewport({ scale: PDF_BASE_SCALE * scale });
        const staging = document.createElement("canvas");
        staging.width = Math.max(1, Math.floor(viewport.width));
        staging.height = Math.max(1, Math.floor(viewport.height));
        const task = page.render({
          canvas: staging,
          viewport,
          intent: "display",
        });
        renderTaskRef.current = task;
        await task.promise;
        if (cancelled) return;

        const context = visibleCanvas.getContext("2d");
        if (!context) throw new Error("无法创建 PDF 画布");
        visibleCanvas.width = staging.width;
        visibleCanvas.height = staging.height;
        context.drawImage(staging, 0, 0);
        setRendered(true);
        setError(null);
      } catch (reason) {
        if (cancelled) return;
        if (
          reason instanceof Error &&
          reason.name === "RenderingCancelledException"
        ) {
          return;
        }
        setError(
          reason instanceof Error
            ? `第 ${pageNumber} 页渲染失败：${reason.message}`
            : `第 ${pageNumber} 页渲染失败`,
        );
      }
    };
    void render();
    return () => {
      cancelled = true;
      renderTaskRef.current?.cancel();
    };
  }, [attempt, near, pageNumber, pdf, renderZoom]);

  return (
    <div
      className="pdf-page"
      data-page-number={pageNumber}
      style={{ width, height }}
      aria-label={`第 ${pageNumber} 页`}
    >
      <canvas
        ref={canvasRef}
        className="pdf-canvas"
        style={{ width, height }}
        aria-hidden="true"
      />
      <div ref={textLayerRef} className="pdf-text-layer" />
      {!rendered && !error ? (
        <div className="pdf-page-placeholder">第 {pageNumber} 页</div>
      ) : null}
      {error ? (
        <button
          type="button"
          className="pdf-page-error"
          onClick={() => {
            setError(null);
            setAttempt((value) => value + 1);
          }}
        >
          {error}，点击重试
        </button>
      ) : null}
    </div>
  );
}

export default memo(PdfPage);
