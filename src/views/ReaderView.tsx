import {
  useCallback,
  useEffect,
  useLayoutEffect,
  useMemo,
  useRef,
  useState,
  type DragEvent as ReactDragEvent,
  type MouseEvent as ReactMouseEvent,
  type PointerEvent as ReactPointerEvent,
} from "react";
import type {
  PDFDocumentLoadingTask,
  PDFDocumentProxy,
} from "pdfjs-dist";

import ContextBar from "../components/ContextBar";
import Icon from "../components/Icon";
import PdfPage from "../components/PdfPage";
import ChatView from "./ChatView";
import type { ComposerInjection } from "../components/Composer";
import { formatTime, truncate } from "../lib/format";
import { MAX_ATTACHMENT_BYTES, readFileAsBase64 } from "../lib/files";
import { api, errorMessage } from "../lib/ipc";
import { registerBackHandler } from "../lib/nativeChrome";
import {
  normalizeSearchQuery,
  searchPdfDocument,
  type PageSearchIndex,
  type SearchMatch,
} from "../lib/pdfSearch";
import { pickPdfFile } from "../lib/pickFile";
import { PDF_BASE_SCALE, pdfjs } from "../lib/pdfjs";
import type { AgentController } from "../lib/useAgent";
import type { PluginsController } from "../lib/usePlugins";
import type { ProotController } from "../lib/useProot";
import type { View } from "../types";

const MIN_ZOOM = 0.2;
const MAX_ZOOM = 4.5;
const MAX_PDF_BYTES = 128 * 1024 * 1024;
const NEAR_BUFFER_PX = 700;

type FitMode = "width" | "page" | "manual";

interface Rect {
  left: number;
  top: number;
  width: number;
  height: number;
}

interface ContextMenuState {
  x: number;
  y: number;
  quoteText: string;
  quoteHint: string;
  pageNumber: number;
}

interface PageSize {
  width: number;
  height: number;
}

interface PageBox {
  left: number;
  top: number;
  width: number;
  height: number;
}

interface ZoomAnchor {
  viewX: number;
  viewY: number;
  contentX: number;
  contentY: number;
}

interface VisibleRange {
  start: number;
  end: number;
}

interface Props {
  agent: AgentController;
  plugins: PluginsController;
  proot: ProotController;
  navigate: (view: View) => void;
  active: boolean;
}

interface DispatchSession {
  pointerId: number;
  startX: number;
  startY: number;
  originX: number;
  originY: number;
}

interface PinchState {
  startDistance: number;
  startZoom: number;
  startX: number;
  startY: number;
  startCenterX: number;
  startCenterY: number;
}

const clamp = (value: number, min: number, max: number) =>
  Math.min(max, Math.max(min, value));
const noop = () => undefined;
const viewportMargin = (width: number) => (width < 600 ? 18 : 28);

function isEditableTarget(target: EventTarget | null): boolean {
  if (!(target instanceof HTMLElement)) return false;
  return (
    target.tagName === "INPUT" ||
    target.tagName === "TEXTAREA" ||
    target.tagName === "SELECT" ||
    target.isContentEditable
  );
}

function cleanPdfText(raw: string): string {
  return raw
    .replace(/\u00a0/g, " ")
    .replace(/[ \t]+\n/g, "\n")
    .replace(/\n{3,}/g, "\n\n")
    .replace(/[ \t]{2,}/g, " ")
    .trim();
}

function selectionInside(viewer: HTMLElement | null): string {
  const selection = window.getSelection();
  if (!viewer || !selection || selection.isCollapsed) return "";
  const anchor = selection.anchorNode;
  const focus = selection.focusNode;
  if (!anchor || !focus) return "";
  const anchorElement =
    anchor instanceof Element ? anchor : anchor.parentElement;
  const focusElement = focus instanceof Element ? focus : focus.parentElement;
  const anchorLayer = anchorElement?.closest(".pdf-text-layer");
  const focusLayer = focusElement?.closest(".pdf-text-layer");
  if (!anchorLayer || !focusLayer) return "";
  if (!viewer.contains(anchorLayer) || !viewer.contains(focusLayer)) return "";
  return cleanPdfText(selection.toString());
}

/**
 * Quote the text line around the clicked span. This is the fallback when the
 * reader right-clicks a word without selecting anything first.
 */
function lineTextAtSpan(target: Element): string {
  const span = target.closest("span");
  const layer = span?.closest(".pdf-text-layer");
  if (!span || !layer) return "";
  const targetRect = span.getBoundingClientRect();
  if (targetRect.width === 0 || targetRect.height === 0) return "";

  const candidates: Array<{
    element: HTMLElement;
    rect: DOMRect;
    text: string;
  }> = [];
  layer
    .querySelectorAll<HTMLElement>("span:not(.markedContent)")
    .forEach((element) => {
      const text = element.textContent ?? "";
      if (!text.trim()) return;
      const rect = element.getBoundingClientRect();
      if (rect.width === 0 || rect.height === 0) return;
      candidates.push({ element, rect, text });
    });
  if (candidates.length === 0) return "";

  const sameLine = candidates.filter(({ element, rect }) => {
    if (element.contains(span) || span.contains(element)) return true;
    const center = (rect.top + rect.bottom) / 2;
    const targetCenter = (targetRect.top + targetRect.bottom) / 2;
    return (
      Math.abs(center - targetCenter) <=
      Math.max(rect.height, targetRect.height) * 0.65
    );
  });
  sameLine.sort((a, b) => a.rect.left - b.rect.left);
  const targetIndex = sameLine.findIndex(({ element }) => element === span);
  if (targetIndex < 0) return cleanPdfText(span.textContent ?? "");

  // Expand over neighbouring text runs. The gap threshold keeps a two-column
  // paper from mixing the facing column into the same quote.
  const gapLimit = Math.max(12, targetRect.height * 1.15);
  let start = targetIndex;
  let end = targetIndex;
  while (start > 0) {
    const current = sameLine[start];
    const previous = sameLine[start - 1];
    if (current.rect.left - previous.rect.right > gapLimit) break;
    start -= 1;
  }
  while (end < sameLine.length - 1) {
    const current = sameLine[end];
    const next = sameLine[end + 1];
    if (next.rect.left - current.rect.right > gapLimit) break;
    end += 1;
  }
  return cleanPdfText(
    sameLine
      .slice(start, end + 1)
      .map(({ text }) => text.trim())
      .join(" "),
  );
}

function friendlyPdfError(error: unknown): string {
  const name = error instanceof Error ? error.name : "";
  if (name === "PasswordException") {
    return "这个 PDF 受密码保护，暂不支持在阅读器中打开。";
  }
  if (name === "InvalidPDFException") {
    return "文件似乎不是有效的 PDF，已停止打开。";
  }
  if (error instanceof Error && error.message) {
    return `打开 PDF 失败：${error.message}`;
  }
  return "打开 PDF 失败，请换一个文件再试。";
}

const quickNav = [
  { kind: "chat", label: "对话", icon: "chat" },
  { kind: "skills", label: "技能", icon: "sparkle" },
  { kind: "plugins", label: "插件", icon: "plug" },
  { kind: "mcp", label: "MCP", icon: "server" },
  { kind: "settings", label: "设置", icon: "sliders" },
] as const;

export default function ReaderView({
  agent,
  plugins,
  proot,
  navigate,
  active,
}: Props) {
  const [pdf, setPdf] = useState<PDFDocumentProxy | null>(null);
  const [fileName, setFileName] = useState("");
  const [numPages, setNumPages] = useState(0);
  const [pageNumber, setPageNumber] = useState(1);
  const [opening, setOpening] = useState(false);
  const [pagesLoading, setPagesLoading] = useState(false);
  const [error, setError] = useState<string | null>(null);
  const [searchOpen, setSearchOpen] = useState(false);
  const [searchQuery, setSearchQuery] = useState("");
  const [searchMatches, setSearchMatches] = useState<SearchMatch[]>([]);
  const [searchIndex, setSearchIndex] = useState(-1);
  const [searchBusy, setSearchBusy] = useState(false);
  const [searchSearched, setSearchSearched] = useState(false);
  const [pageSizes, setPageSizes] = useState<PageSize[] | null>(null);
  const [zoom, setZoom] = useState(1);
  const [renderZoom, setRenderZoom] = useState(1);
  const [visibleRange, setVisibleRange] = useState<VisibleRange>({
    start: 0,
    end: -1,
  });
  const [fitMode, setFitMode] = useState<FitMode>("width");
  const [aiOpen, setAiOpen] = useState(false);
  const [aiFull, setAiFull] = useState(false);
  const [sessionMenuOpen, setSessionMenuOpen] = useState(false);
  const [contextMenu, setContextMenu] = useState<ContextMenuState | null>(null);
  const [captureMode, setCaptureMode] = useState(false);
  const [captureRect, setCaptureRect] = useState<Rect | null>(null);
  const [captureHint, setCaptureHint] = useState<string | null>(null);
  const [injection, setInjection] = useState<ComposerInjection | null>(null);
  const [dropActive, setDropActive] = useState(false);

  const viewportRef = useRef<HTMLDivElement>(null);
  const stageRef = useRef<HTMLDivElement>(null);
  const fileInputRef = useRef<HTMLInputElement>(null);
  const searchInputRef = useRef<HTMLInputElement>(null);
  const screenshotLayerRef = useRef<HTMLDivElement>(null);

  const loadingTaskRef = useRef<PDFDocumentLoadingTask | null>(null);
  const loadSeqRef = useRef(0);
  const pageSizesRef = useRef<PageSize[]>([]);
  const pageBoxesRef = useRef<PageBox[]>([]);
  const contentSizeRef = useRef({ width: 0, height: 0 });
  const maxPageSizeRef = useRef({ width: 0, height: 0 });
  const pendingInitialViewRef = useRef(false);
  const pageUpdateRafRef = useRef(0);
  const zoomRef = useRef(1);
  const panRef = useRef({ x: 0, y: 0 });
  const fitModeRef = useRef<FitMode>("width");
  const dragRef = useRef<DispatchSession | null>(null);
  const pointersRef = useRef(new Map<number, { x: number; y: number }>());
  const pinchRef = useRef<PinchState | null>(null);
  const spaceHeldRef = useRef(false);
  const screenshotDragRef = useRef<{
    pointerId: number;
    startX: number;
    startY: number;
  } | null>(null);
  const touchPressRef = useRef<{
    pointerId: number;
    startX: number;
    startY: number;
    timer: number;
  } | null>(null);
  const captureSeqRef = useRef(0);
  const injectionSeqRef = useRef(0);
  const searchSeqRef = useRef(0);
  const pageSearchCacheRef = useRef<
    Map<number, Promise<PageSearchIndex>>
  >(new Map());

  const currentSession = agent.session;
  const sessionId = currentSession?.id ?? "";
  const sessionRunning = agent.runningSessionIds.includes(sessionId);
  const setReaderDocument = agent.setReaderDocument;

  const applyView = useCallback((x: number, y: number, zoom: number) => {
    panRef.current = { x, y };
    zoomRef.current = zoom;
    if (stageRef.current) {
      stageRef.current.style.transform = `translate3d(${x}px, ${y}px, 0) scale(${zoom})`;
    }
  }, []);

  const constrain = useCallback((x: number, y: number, zoom: number) => {
    const viewport = viewportRef.current;
    const { width, height } = contentSizeRef.current;
    if (!viewport || width === 0 || height === 0) return { x, y };
    const margin = viewportMargin(viewport.clientWidth);
    const contentWidth = width * zoom;
    const contentHeight = height * zoom;
    const nextX =
      contentWidth + margin * 2 <= viewport.clientWidth
        ? (viewport.clientWidth - contentWidth) / 2
        : Math.min(
            margin,
            Math.max(viewport.clientWidth - contentWidth - margin, x),
          );
    const nextY =
      contentHeight + margin * 2 <= viewport.clientHeight
        ? (viewport.clientHeight - contentHeight) / 2
        : Math.min(
            margin,
            Math.max(viewport.clientHeight - contentHeight - margin, y),
          );
    return { x: nextX, y: nextY };
  }, []);

  const updateViewState = useCallback(() => {
    const viewport = viewportRef.current;
    const boxes = pageBoxesRef.current;
    if (!viewport || boxes.length === 0) return;
    const currentZoom = zoomRef.current;
    const pan = panRef.current;
    const viewportWidth = viewport.clientWidth;
    const viewportHeight = viewport.clientHeight;
    let bestPage = 1;
    let bestArea = 0;
    for (let index = 0; index < boxes.length; index += 1) {
      const box = boxes[index];
      const left = pan.x + box.left * currentZoom;
      const top = pan.y + box.top * currentZoom;
      const right = left + box.width * currentZoom;
      const bottom = top + box.height * currentZoom;
      const overlapWidth = Math.max(
        0,
        Math.min(viewportWidth, right) - Math.max(0, left),
      );
      const overlapHeight = Math.max(
        0,
        Math.min(viewportHeight, bottom) - Math.max(0, top),
      );
      const area = overlapWidth * overlapHeight;
      if (area > bestArea) {
        bestArea = area;
        bestPage = index + 1;
      }
    }
    setPageNumber((previous) => (previous === bestPage ? previous : bestPage));

    const contentTop = (-NEAR_BUFFER_PX - pan.y) / currentZoom;
    const contentBottom =
      (viewportHeight + NEAR_BUFFER_PX - pan.y) / currentZoom;
    let start = 0;
    while (
      start < boxes.length &&
      boxes[start].top + boxes[start].height < contentTop
    ) {
      start += 1;
    }
    let end = boxes.length - 1;
    while (end >= 0 && boxes[end].top > contentBottom) end -= 1;
    if (end < start) {
      start = 0;
      end = -1;
    }
    setVisibleRange((previous) =>
      previous.start === start && previous.end === end
        ? previous
        : { start, end },
    );
  }, []);

  const scheduleViewUpdate = useCallback(() => {
    if (pageUpdateRafRef.current) return;
    pageUpdateRafRef.current = window.requestAnimationFrame(() => {
      pageUpdateRafRef.current = 0;
      updateViewState();
    });
  }, [updateViewState]);

  const captureAnchorAt = useCallback((viewX?: number, viewY?: number) => {
    const viewport = viewportRef.current;
    if (!viewport) return null;
    const x = viewX ?? viewport.clientWidth / 2;
    const y = viewY ?? viewport.clientHeight / 2;
    const pan = panRef.current;
    const currentZoom = zoomRef.current;
    return {
      viewX: x,
      viewY: y,
      contentX: (x - pan.x) / currentZoom,
      contentY: (y - pan.y) / currentZoom,
    };
  }, []);

  const computeFitZoom = useCallback((mode: "width" | "page") => {
    const viewport = viewportRef.current;
    const max = maxPageSizeRef.current;
    if (!viewport || max.width === 0 || max.height === 0) {
      return zoomRef.current;
    }
    const margin = viewportMargin(viewport.clientWidth);
    const availableWidth = Math.max(80, viewport.clientWidth - margin * 2);
    const availableHeight = Math.max(80, viewport.clientHeight - margin * 2);
    const fit =
      mode === "page"
        ? Math.min(availableWidth / max.width, availableHeight / max.height)
        : availableWidth / max.width;
    return clamp(fit, MIN_ZOOM, MAX_ZOOM);
  }, []);

  const applyZoom = useCallback(
    (
      nextZoom: number,
      mode: FitMode,
      anchor?: ZoomAnchor | null,
    ) => {
      const resolvedAnchor = anchor ?? captureAnchorAt();
      if (!resolvedAnchor) return;
      const constrained = constrain(
        resolvedAnchor.viewX - resolvedAnchor.contentX * nextZoom,
        resolvedAnchor.viewY - resolvedAnchor.contentY * nextZoom,
        nextZoom,
      );
      fitModeRef.current = mode;
      setFitMode(mode);
      applyView(constrained.x, constrained.y, nextZoom);
      zoomRef.current = nextZoom;
      setZoom(nextZoom);
      scheduleViewUpdate();
    },
    [applyView, captureAnchorAt, constrain, scheduleViewUpdate],
  );

  const layoutForMode = useCallback(
    (mode: "width" | "page") => {
      const viewport = viewportRef.current;
      if (!viewport || pageSizesRef.current.length === 0) return;
      const nextZoom = computeFitZoom(mode);
      applyZoom(nextZoom, mode);
    },
    [applyZoom, computeFitZoom],
  );

  const zoomAt = useCallback(
    (factor: number, anchor?: { x: number; y: number }) => {
      const viewport = viewportRef.current;
      if (!viewport || pageSizesRef.current.length === 0) return;
      const previous = zoomRef.current;
      const next = clamp(previous * factor, MIN_ZOOM, MAX_ZOOM);
      if (Math.abs(next - previous) < 0.0001) return;
      const resolvedAnchor = captureAnchorAt(anchor?.x, anchor?.y);
      if (!resolvedAnchor) return;
      applyZoom(next, "manual", resolvedAnchor);
    },
    [applyZoom, captureAnchorAt],
  );

  const panBy = useCallback(
    (dx: number, dy: number) => {
      if (pageSizesRef.current.length === 0) return;
      const next = constrain(
        panRef.current.x + dx,
        panRef.current.y + dy,
        zoomRef.current,
      );
      applyView(next.x, next.y, zoomRef.current);
      scheduleViewUpdate();
    },
    [applyView, constrain, scheduleViewUpdate],
  );

  const resetTransientUi = useCallback(() => {
    captureSeqRef.current += 1;
    if (touchPressRef.current) {
      window.clearTimeout(touchPressRef.current.timer);
      touchPressRef.current = null;
    }
    setContextMenu(null);
    setCaptureMode(false);
    setCaptureRect(null);
    setCaptureHint(null);
    setDropActive(false);
  }, []);

  const navigateToSearchMatch = useCallback(
    (match: SearchMatch) => {
      const viewport = viewportRef.current;
      const box = pageBoxesRef.current[match.pageNumber - 1];
      if (!viewport || !box) return;
      const currentZoom = zoomRef.current;
      const contentX = box.left + match.left + match.width / 2;
      const contentY = box.top + match.top + match.height / 2;
      const constrained = constrain(
        viewport.clientWidth * 0.5 - contentX * currentZoom,
        viewport.clientHeight * 0.36 - contentY * currentZoom,
        currentZoom,
      );
      applyView(constrained.x, constrained.y, currentZoom);
      scheduleViewUpdate();
      setPageNumber(match.pageNumber);
    },
    [applyView, constrain, scheduleViewUpdate],
  );

  const stepSearchMatch = useCallback(
    (delta: number) => {
      if (searchMatches.length === 0) return;
      const next =
        (Math.max(0, searchIndex) + delta + searchMatches.length) %
        searchMatches.length;
      setSearchIndex(next);
      navigateToSearchMatch(searchMatches[next]);
    },
    [navigateToSearchMatch, searchIndex, searchMatches],
  );

  const openSearch = useCallback(() => {
    if (!pdf) return;
    resetTransientUi();
    setSessionMenuOpen(false);
    setSearchOpen(true);
    window.requestAnimationFrame(() => {
      const input = searchInputRef.current;
      input?.focus();
      input?.select();
    });
  }, [pdf, resetTransientUi]);

  const closeSearch = useCallback(() => {
    searchSeqRef.current += 1;
    setSearchOpen(false);
    setSearchQuery("");
    setSearchMatches([]);
    setSearchIndex(-1);
    setSearchBusy(false);
    setSearchSearched(false);
  }, []);

  useEffect(() => {
    if (!pdf || !searchOpen) {
      searchSeqRef.current += 1;
      setSearchMatches([]);
      setSearchIndex(-1);
      setSearchBusy(false);
      setSearchSearched(false);
      return;
    }
    const query = normalizeSearchQuery(searchQuery);
    if (!query) {
      searchSeqRef.current += 1;
      setSearchMatches([]);
      setSearchIndex(-1);
      setSearchBusy(false);
      setSearchSearched(false);
      return;
    }
    const sequence = ++searchSeqRef.current;
    setSearchBusy(true);
    setSearchSearched(false);
    setSearchMatches([]);
    setSearchIndex(-1);
    const timer = window.setTimeout(() => {
      void (async () => {
        try {
          const matches = await searchPdfDocument(
            pdf,
            query,
            pageSearchCacheRef.current,
            () => sequence !== searchSeqRef.current,
          );
          if (sequence !== searchSeqRef.current) return;
          setSearchMatches(matches);
          setSearchBusy(false);
          setSearchSearched(true);
          if (matches.length > 0) {
            setSearchIndex(0);
            navigateToSearchMatch(matches[0]);
          }
        } catch (reason) {
          if (sequence !== searchSeqRef.current) return;
          console.warn("搜索 PDF 内容失败", reason);
          setSearchMatches([]);
          setSearchBusy(false);
          setSearchSearched(true);
        }
      })();
    }, 160);
    return () => window.clearTimeout(timer);
  }, [navigateToSearchMatch, pdf, searchOpen, searchQuery]);

  const searchMatchesByPage = useMemo(() => {
    const map = new Map<number, SearchMatch[]>();
    for (const match of searchMatches) {
      const list = map.get(match.pageNumber);
      if (list) list.push(match);
      else map.set(match.pageNumber, [match]);
    }
    return map;
  }, [searchMatches]);
  const activeSearchId =
    searchIndex >= 0 ? (searchMatches[searchIndex]?.id ?? null) : null;
  const searchCountLabel = searchBusy
    ? "搜索中…"
    : searchQuery.trim()
      ? searchMatches.length > 0
        ? `${Math.max(0, searchIndex) + 1} / ${searchMatches.length}`
        : searchSearched
          ? "无结果"
          : ""
      : "";

  const notify = useCallback((message: string) => {
    setError(message);
  }, []);

  const saveReaderCopy = useCallback(
    async (file: File, targetSessionId: string): Promise<string | null> => {
      if (!targetSessionId || file.size > MAX_ATTACHMENT_BYTES) return null;
      try {
        const { data } = await readFileAsBase64(file);
        const saved = await api.saveAttachment(
          targetSessionId,
          file.name,
          "application/pdf",
          data,
        );
        return saved.path;
      } catch (reason) {
        console.warn("无法保存 PDF 副本供 AI 读取", reason);
        return null;
      }
    },
    [],
  );

  const loadFile = useCallback(
    async (file: File, sourcePath?: string | null) => {
      if (
        file.type !== "application/pdf" &&
        !file.name.toLowerCase().endsWith(".pdf")
      ) {
        notify("这里只支持打开 PDF 文件。");
        return;
      }
      if (file.size > MAX_PDF_BYTES) {
        notify("PDF 超过 128 MB，当前阅读器无法一次载入这么大的文件。");
        return;
      }
      resetTransientUi();
      setError(null);
      setReaderDocument(null);
      searchSeqRef.current += 1;
      pageSearchCacheRef.current.clear();
      setSearchOpen(false);
      setSearchQuery("");
      setSearchMatches([]);
      setSearchIndex(-1);
      setSearchBusy(false);
      setSearchSearched(false);
      setOpening(true);
      setSessionMenuOpen(false);
      setFileName(file.name);
      setNumPages(0);
      setPageNumber(1);
      setPageSizes(null);
      pageSizesRef.current = [];
      pageBoxesRef.current = [];
      contentSizeRef.current = { width: 0, height: 0 };
      maxPageSizeRef.current = { width: 0, height: 0 };
      pendingInitialViewRef.current = false;
      setPagesLoading(true);
      setVisibleRange({ start: 0, end: -1 });
      setZoom(1);
      setRenderZoom(1);
      zoomRef.current = 1;
      panRef.current = { x: 0, y: 0 };
      setPdf(null);
      fitModeRef.current = "width";
      setFitMode("width");
      loadingTaskRef.current?.destroy();
      loadingTaskRef.current = null;

      const sequence = ++loadSeqRef.current;
      try {
        const data = new Uint8Array(await file.arrayBuffer());
        if (sequence !== loadSeqRef.current) return;
        const task = pdfjs.getDocument({
          data,
          useSystemFonts: true,
          useWasm: false,
        });
        loadingTaskRef.current = task;
        const document = await task.promise;
        if (sequence !== loadSeqRef.current) {
          void task.destroy();
          return;
        }
        let path = sourcePath ?? null;
        if (!path) path = await saveReaderCopy(file, sessionId);
        if (sequence !== loadSeqRef.current) {
          void task.destroy();
          return;
        }
        setPdf(document);
        setNumPages(document.numPages);
        setPageNumber(1);
        setReaderDocument({
          name: file.name,
          path,
          pages: document.numPages,
        });
      } catch (reason) {
        if (sequence !== loadSeqRef.current) return;
        notify(friendlyPdfError(reason));
        setPdf(null);
        setNumPages(0);
        setFileName("");
        setPagesLoading(false);
      } finally {
        if (sequence === loadSeqRef.current) setOpening(false);
      }
    },
    [notify, resetTransientUi, saveReaderCopy, sessionId, setReaderDocument],
  );

  const loadPath = useCallback(
    async (path: string) => {
      const name = path.split(/[\\/]/).pop() || "document.pdf";
      if (!name.toLowerCase().endsWith(".pdf")) {
        notify("这里只支持打开 PDF 文件。");
        return;
      }
      try {
        const buffer = await api.readPdfFile(path);
        const file = new File([buffer], name, { type: "application/pdf" });
        await loadFile(file, path);
      } catch (reason) {
        notify(`打开 PDF 失败：${errorMessage(reason)}`);
      }
    },
    [loadFile, notify],
  );

  const openFilePicker = useCallback(() => {
    if (!agent.appInfo || agent.appInfo.platform === "android") {
      fileInputRef.current?.click();
      return;
    }
    pickPdfFile()
      .then((path) => {
        if (path) return loadPath(path);
      })
      .catch((reason) => {
        console.warn("系统文件选择器不可用，改用文件输入框", reason);
        fileInputRef.current?.click();
      });
  }, [agent.appInfo, loadPath]);

  // Load every page's base size once. Page canvases and text layers are
  // created lazily by PdfPage as the continuous document is panned.
  useEffect(() => {
    if (!pdf) {
      pageSizesRef.current = [];
      pageBoxesRef.current = [];
      contentSizeRef.current = { width: 0, height: 0 };
      maxPageSizeRef.current = { width: 0, height: 0 };
      pendingInitialViewRef.current = false;
      setPageSizes(null);
      setPagesLoading(false);
      return;
    }
    let cancelled = false;
    setPagesLoading(true);
    const loadSizes = async () => {
      try {
        const sizes: PageSize[] = [];
        for (let number = 1; number <= pdf.numPages; number += 1) {
          const page = await pdf.getPage(number);
          if (cancelled) return;
          const viewport = page.getViewport({ scale: PDF_BASE_SCALE });
          sizes.push({ width: viewport.width, height: viewport.height });
        }
        if (cancelled) return;
        const maxWidth = Math.max(0, ...sizes.map((size) => size.width));
        const maxHeight = Math.max(0, ...sizes.map((size) => size.height));
        maxPageSizeRef.current = { width: maxWidth, height: maxHeight };
        pageSizesRef.current = sizes;
        pageBoxesRef.current = [];
        const viewport = viewportRef.current;
        if (viewport && maxWidth > 0) {
          const margin = viewportMargin(viewport.clientWidth);
          const fitZoom = clamp(
            (viewport.clientWidth - margin * 2) / maxWidth,
            MIN_ZOOM,
            MAX_ZOOM,
          );
          fitModeRef.current = "width";
          setFitMode("width");
          zoomRef.current = fitZoom;
          setZoom(fitZoom);
          setRenderZoom(fitZoom);
          panRef.current = {
            x: (viewport.clientWidth - maxWidth * fitZoom) / 2,
            y: margin,
          };
        }
        pendingInitialViewRef.current = true;
        setPageSizes(sizes);
        setPageNumber(1);
        setVisibleRange({ start: 0, end: -1 });
      } catch (reason) {
        if (cancelled) return;
        setPagesLoading(false);
        notify(
          reason instanceof Error
            ? `读取 PDF 页面信息失败：${reason.message}`
            : "读取 PDF 页面信息失败",
        );
      }
    };
    void loadSizes();
    return () => {
      cancelled = true;
    };
  }, [notify, pdf]);

  // Once the page boxes exist, measure their layout, apply the initial fit,
  // and publish the first visible window.
  useLayoutEffect(() => {
    const viewport = viewportRef.current;
    const stage = stageRef.current;
    if (!pageSizes || !viewport || !stage) return;
    const pages = Array.from(
      stage.querySelectorAll<HTMLElement>(".pdf-page"),
    );
    if (pages.length === 0) return;
    pageBoxesRef.current = pages.map((page) => ({
      left: page.offsetLeft,
      top: page.offsetTop,
      width: page.offsetWidth,
      height: page.offsetHeight,
    }));
    contentSizeRef.current = {
      width: stage.offsetWidth,
      height: stage.offsetHeight,
    };
    if (pendingInitialViewRef.current) {
      pendingInitialViewRef.current = false;
      const constrained = constrain(
        panRef.current.x,
        panRef.current.y,
        zoomRef.current,
      );
      applyView(constrained.x, constrained.y, zoomRef.current);
      setPagesLoading(false);
      updateViewState();
    }
  }, [applyView, constrain, pageSizes, updateViewState]);

  // After zoom changes stop, re-render visible pages at the new pixel density.
  useEffect(() => {
    if (!pageSizes || Math.abs(renderZoom - zoom) < 0.0001) return;
    const timer = window.setTimeout(() => setRenderZoom(zoom), 90);
    return () => window.clearTimeout(timer);
  }, [pageSizes, renderZoom, zoom]);

  // Stop the worker and release the loaded PDF when the reader is torn down.
  useEffect(() => {
    return () => {
      loadSeqRef.current += 1;
      if (pageUpdateRafRef.current) {
        window.cancelAnimationFrame(pageUpdateRafRef.current);
      }
      loadingTaskRef.current?.destroy();
    };
  }, []);

  // Keep the page fitted when the window or the AI panel changes the layout.
  useEffect(() => {
    const viewport = viewportRef.current;
    if (!viewport) return;
    const observer = new ResizeObserver(() => {
      if (
        !pdf ||
        pageSizesRef.current.length === 0 ||
        pendingInitialViewRef.current
      ) {
        return;
      }
      if (fitModeRef.current === "manual") {
        const constrained = constrain(
          panRef.current.x,
          panRef.current.y,
          zoomRef.current,
        );
        applyView(constrained.x, constrained.y, zoomRef.current);
        scheduleViewUpdate();
      } else {
        const nextZoom = computeFitZoom(fitModeRef.current);
        if (Math.abs(nextZoom - zoomRef.current) > 0.0005) {
          applyZoom(nextZoom, fitModeRef.current);
        }
      }
    });
    observer.observe(viewport);
    return () => observer.disconnect();
  }, [
    applyView,
    applyZoom,
    computeFitZoom,
    constrain,
    pdf,
    scheduleViewUpdate,
  ]);

  // Ctrl + wheel (and trackpad pinch) zoom around the cursor. A plain wheel
  // scrolls vertically; Shift + wheel pans horizontally. Browsers differ on
  // whether Shift puts the delta in deltaY or deltaX, so accept either.
  useEffect(() => {
    const viewport = viewportRef.current;
    if (!viewport) return;
    const onWheel = (event: WheelEvent) => {
      if (active && !captureMode) setContextMenu(null);
      if (!active || captureMode || pageSizesRef.current.length === 0) return;
      event.preventDefault();
      if (event.ctrlKey || event.metaKey) {
        const bounds = viewport.getBoundingClientRect();
        const factor = Math.exp(-event.deltaY * 0.0015);
        zoomAt(factor, {
          x: event.clientX - bounds.left,
          y: event.clientY - bounds.top,
        });
        return;
      }
      const lineScale =
        event.deltaMode === 1
          ? 16
          : event.deltaMode === 2
            ? event.shiftKey
              ? viewport.clientWidth
              : viewport.clientHeight
            : 1;
      if (event.shiftKey) {
        const horizontal =
          Math.abs(event.deltaY) > Math.abs(event.deltaX)
            ? event.deltaY
            : event.deltaX;
        panBy(-horizontal * lineScale, 0);
        return;
      }
      panBy(-event.deltaX * lineScale, -event.deltaY * lineScale);
    };
    viewport.addEventListener("wheel", onWheel, { passive: false });
    return () => viewport.removeEventListener("wheel", onWheel);
  }, [active, captureMode, panBy, zoomAt]);

  useEffect(() => {
    if (!active) return;
    const onKeyDown = (event: KeyboardEvent) => {
      if (event.code !== "Space" || isEditableTarget(event.target)) return;
      spaceHeldRef.current = true;
      event.preventDefault();
    };
    const onKeyUp = (event: KeyboardEvent) => {
      if (event.code === "Space") spaceHeldRef.current = false;
    };
    const onBlur = () => {
      spaceHeldRef.current = false;
    };
    window.addEventListener("keydown", onKeyDown);
    window.addEventListener("keyup", onKeyUp);
    window.addEventListener("blur", onBlur);
    return () => {
      window.removeEventListener("keydown", onKeyDown);
      window.removeEventListener("keyup", onKeyUp);
      window.removeEventListener("blur", onBlur);
    };
  }, [active]);

  // Ctrl/Cmd + F opens the in-document search box, matching browser habit.
  useEffect(() => {
    if (!active) return;
    const onKeyDown = (event: KeyboardEvent) => {
      if (
        !(event.ctrlKey || event.metaKey) ||
        event.altKey ||
        event.key.toLowerCase() !== "f"
      ) {
        return;
      }
      if (!pdf) return;
      event.preventDefault();
      openSearch();
    };
    window.addEventListener("keydown", onKeyDown);
    return () => window.removeEventListener("keydown", onKeyDown);
  }, [active, openSearch, pdf]);

  // Close transient surfaces on Escape, and let the Android back button close
  // them before it falls back to the native exit behaviour.
  useEffect(() => {
    if (!active) return;
    const onKeyDown = (event: KeyboardEvent) => {
      if (event.key !== "Escape") return;
      if (searchOpen) {
        closeSearch();
        return;
      }
      if (captureMode) {
        captureSeqRef.current += 1;
        setCaptureMode(false);
        setCaptureRect(null);
        setCaptureHint(null);
        return;
      }
      if (contextMenu) {
        setContextMenu(null);
        return;
      }
      if (sessionMenuOpen) {
        setSessionMenuOpen(false);
        return;
      }
      if (aiOpen) {
        setAiFull(false);
        setAiOpen(false);
      }
    };
    window.addEventListener("keydown", onKeyDown);
    return () => window.removeEventListener("keydown", onKeyDown);
  }, [
    active,
    aiOpen,
    captureMode,
    closeSearch,
    contextMenu,
    searchOpen,
    sessionMenuOpen,
  ]);

  useEffect(() => {
    if (!active) return;
    return registerBackHandler(() => {
      if (searchOpen) {
        closeSearch();
        return true;
      }
      if (sessionMenuOpen) {
        setSessionMenuOpen(false);
        return true;
      }
      if (contextMenu) {
        setContextMenu(null);
        return true;
      }
      if (captureMode) {
        captureSeqRef.current += 1;
        setCaptureMode(false);
        setCaptureRect(null);
        setCaptureHint(null);
        return true;
      }
      if (aiOpen) {
        setAiFull(false);
        setAiOpen(false);
        return true;
      }
      return false;
    });
  }, [
    active,
    aiOpen,
    captureMode,
    closeSearch,
    contextMenu,
    searchOpen,
    sessionMenuOpen,
  ]);

  useEffect(() => {
    if (!contextMenu) return;
    const close = (event: PointerEvent) => {
      const target = event.target;
      if (target instanceof Element && target.closest(".reader-context-menu")) {
        return;
      }
      setContextMenu(null);
    };
    window.addEventListener("pointerdown", close, true);
    return () => window.removeEventListener("pointerdown", close, true);
  }, [contextMenu]);

  const queueInjection = useCallback(
    (payload: Omit<ComposerInjection, "id">) => {
      injectionSeqRef.current += 1;
      setInjection({ ...payload, id: injectionSeqRef.current });
      setAiOpen(true);
    },
    [],
  );

  const consumeInjection = useCallback((id: number) => {
    setInjection((previous) => (previous?.id === id ? null : previous));
  }, []);

  const goToPage = useCallback(
    (nextPage: number) => {
      if (numPages === 0) return;
      const viewport = viewportRef.current;
      const target = clamp(nextPage, 1, numPages);
      const box = pageBoxesRef.current[target - 1];
      if (!viewport || !box) return;
      const margin = viewportMargin(viewport.clientWidth);
      const currentZoom = zoomRef.current;
      const constrained = constrain(
        (viewport.clientWidth - box.width * currentZoom) / 2 -
          box.left * currentZoom,
        margin - box.top * currentZoom,
        currentZoom,
      );
      applyView(constrained.x, constrained.y, currentZoom);
      scheduleViewUpdate();
      captureSeqRef.current += 1;
      setPageNumber(target);
      setContextMenu(null);
      setCaptureMode(false);
      setCaptureRect(null);
      setCaptureHint(null);
      window.getSelection()?.removeAllRanges();
    },
    [applyView, constrain, numPages, scheduleViewUpdate],
  );

  const clearTouchPress = useCallback(() => {
    if (!touchPressRef.current) return;
    window.clearTimeout(touchPressRef.current.timer);
    touchPressRef.current = null;
  }, []);

  useEffect(() => () => clearTouchPress(), [clearTouchPress]);

  const pageNumberAtClientPoint = useCallback(
    (clientX: number, clientY: number) => {
      const viewport = viewportRef.current;
      if (!viewport) return null;
      const bounds = viewport.getBoundingClientRect();
      const x = clientX - bounds.left;
      const y = clientY - bounds.top;
      const currentZoom = zoomRef.current;
      const pan = panRef.current;
      for (let index = 0; index < pageBoxesRef.current.length; index += 1) {
        const box = pageBoxesRef.current[index];
        const left = pan.x + box.left * currentZoom;
        const top = pan.y + box.top * currentZoom;
        if (
          x >= left &&
          x <= left + box.width * currentZoom &&
          y >= top &&
          y <= top + box.height * currentZoom
        ) {
          return index + 1;
        }
      }
      return null;
    },
    [],
  );

  const showContextMenuAt = useCallback(
    (clientX: number, clientY: number, target: Element | null) => {
      if (!pdf || pageSizesRef.current.length === 0) return;
      const viewport = viewportRef.current;
      const selectionText = selectionInside(viewport);
      let quoteText = selectionText;
      let quoteHint = "选中的文字";
      if (!quoteText && target) {
        quoteText = lineTextAtSpan(target);
        if (quoteText) quoteHint = "光标所在的一行";
      }
      if (!quoteText) quoteHint = "先选中或指向正文文字";
      const pageFromTarget = target
        ?.closest(".pdf-page")
        ?.getAttribute("data-page-number");
      const menuPage = pageFromTarget
        ? Number(pageFromTarget)
        : pageNumberAtClientPoint(clientX, clientY) ?? pageNumber;
      setContextMenu({
        x: Math.max(8, Math.min(clientX, window.innerWidth - 236)),
        y: Math.max(8, Math.min(clientY, window.innerHeight - 160)),
        quoteText,
        quoteHint,
        pageNumber: menuPage,
      });
    },
    [pageNumber, pageNumberAtClientPoint, pdf],
  );

  const handleContextMenu = useCallback(
    (event: ReactMouseEvent<HTMLDivElement>) => {
      if (captureMode) return;
      event.preventDefault();
      showContextMenuAt(
        event.clientX,
        event.clientY,
        event.target instanceof Element ? event.target : null,
      );
    },
    [captureMode, showContextMenuAt],
  );

  const beginCapture = useCallback(() => {
    captureSeqRef.current += 1;
    setContextMenu(null);
    setAiOpen(false);
    setAiFull(false);
    setCaptureMode(true);
    setCaptureRect(null);
    setCaptureHint("拖动框选要发给 AI 的 PDF 区域");
    window.getSelection()?.removeAllRanges();
  }, []);

  const cancelCapture = useCallback(() => {
    captureSeqRef.current += 1;
    setCaptureMode(false);
    setCaptureRect(null);
    setCaptureHint(null);
    screenshotDragRef.current = null;
  }, []);

  const quoteSelection = useCallback(() => {
    if (!contextMenu?.quoteText) return;
    const quoted = contextMenu.quoteText
      .split(/\r?\n/)
      .map((line) => `> ${line}`)
      .join("\n");
    const paper = fileName.replace(/\.pdf$/i, "") || "PDF";
    queueInjection({
      text: `${quoted}\n\n— 来自《${paper}》第 ${contextMenu.pageNumber} 页`,
    });
    setContextMenu(null);
    window.getSelection()?.removeAllRanges();
  }, [contextMenu, fileName, queueInjection]);

  const captureRegion = useCallback(
    async (rect: Rect) => {
      const viewport = viewportRef.current;
      if (!viewport) return;
      const currentZoom = zoomRef.current;
      const pan = panRef.current;
      const boxes = pageBoxesRef.current;
      let bestIndex = -1;
      let bestArea = 0;
      let bestLeft = 0;
      let bestTop = 0;
      let bestWidth = 0;
      let bestHeight = 0;
      for (let index = 0; index < boxes.length; index += 1) {
        const box = boxes[index];
        const pageLeft = pan.x + box.left * currentZoom;
        const pageTop = pan.y + box.top * currentZoom;
        const pageWidth = box.width * currentZoom;
        const pageHeight = box.height * currentZoom;
        const overlapWidth = Math.max(
          0,
          Math.min(rect.left + rect.width, pageLeft + pageWidth) -
            Math.max(rect.left, pageLeft),
        );
        const overlapHeight = Math.max(
          0,
          Math.min(rect.top + rect.height, pageTop + pageHeight) -
            Math.max(rect.top, pageTop),
        );
        const area = overlapWidth * overlapHeight;
        if (area > bestArea) {
          bestArea = area;
          bestIndex = index;
          bestLeft = pageLeft;
          bestTop = pageTop;
          bestWidth = pageWidth;
          bestHeight = pageHeight;
        }
      }
      if (bestIndex < 0) {
        setCaptureHint("框选区域不在 PDF 页面上，请重新框选");
        return;
      }
      const pageElement = viewport.querySelector<HTMLElement>(
        `.pdf-page[data-page-number="${bestIndex + 1}"]`,
      );
      const canvas = pageElement?.querySelector<HTMLCanvasElement>(
        "canvas.pdf-canvas",
      );
      if (!pageElement || !canvas || canvas.width === 0 || canvas.height === 0) {
        setCaptureHint("该页仍在渲染，请稍后再试");
        return;
      }
      const left = Math.max(rect.left, bestLeft);
      const top = Math.max(rect.top, bestTop);
      const right = Math.min(rect.left + rect.width, bestLeft + bestWidth);
      const bottom = Math.min(rect.top + rect.height, bestTop + bestHeight);
      const width = right - left;
      const height = bottom - top;
      if (width < 8 || height < 8) {
        setCaptureHint("请拖出一块足够大的区域，或按 Esc 取消");
        return;
      }

      const scaleX = canvas.width / bestWidth;
      const scaleY = canvas.height / bestHeight;
      const sourceX = (left - bestLeft) * scaleX;
      const sourceY = (top - bestTop) * scaleY;
      const sourceWidth = width * scaleX;
      const sourceHeight = height * scaleY;
      const output = document.createElement("canvas");
      output.width = Math.max(1, Math.round(sourceWidth));
      output.height = Math.max(1, Math.round(sourceHeight));
      const context = output.getContext("2d");
      if (!context) {
        setCaptureHint("无法创建截图，请重试");
        return;
      }
      context.drawImage(
        canvas,
        sourceX,
        sourceY,
        sourceWidth,
        sourceHeight,
        0,
        0,
        output.width,
        output.height,
      );
      const sequence = captureSeqRef.current;
      const blob = await new Promise<Blob | null>((resolve) =>
        output.toBlob(resolve, "image/png"),
      );
      if (sequence !== captureSeqRef.current) return;
      if (!blob) {
        setCaptureHint("截图生成失败，请重试");
        return;
      }
      const paper = fileName.replace(/\.pdf$/i, "") || "PDF";
      const screenshot = new File(
        [blob],
        `截图-${paper}-p${bestIndex + 1}-${Date.now()}.png`,
        { type: "image/png", lastModified: Date.now() },
      );
      setCaptureMode(false);
      setCaptureRect(null);
      setCaptureHint(null);
      queueInjection({ files: [screenshot] });
    },
    [fileName, queueInjection],
  );

  const handleCapturePointerDown = useCallback(
    (event: ReactPointerEvent<HTMLDivElement>) => {
      if (event.pointerType !== "touch" && event.button !== 0) return;
      const layer = screenshotLayerRef.current;
      if (!layer) return;
      event.preventDefault();
      setContextMenu(null);
      event.currentTarget.setPointerCapture(event.pointerId);
      const bounds = layer.getBoundingClientRect();
      screenshotDragRef.current = {
        pointerId: event.pointerId,
        startX: event.clientX - bounds.left,
        startY: event.clientY - bounds.top,
      };
      setCaptureRect({
        left: event.clientX - bounds.left,
        top: event.clientY - bounds.top,
        width: 0,
        height: 0,
      });
    },
    [],
  );

  const handleCapturePointerMove = useCallback(
    (event: ReactPointerEvent<HTMLDivElement>) => {
      const drag = screenshotDragRef.current;
      const layer = screenshotLayerRef.current;
      if (!drag || !layer || drag.pointerId !== event.pointerId) return;
      const bounds = layer.getBoundingClientRect();
      const x = clamp(event.clientX - bounds.left, 0, bounds.width);
      const y = clamp(event.clientY - bounds.top, 0, bounds.height);
      setCaptureRect({
        left: Math.min(drag.startX, x),
        top: Math.min(drag.startY, y),
        width: Math.abs(x - drag.startX),
        height: Math.abs(y - drag.startY),
      });
    },
    [],
  );

  const handleCapturePointerUp = useCallback(
    (event: ReactPointerEvent<HTMLDivElement>) => {
      const drag = screenshotDragRef.current;
      if (!drag || drag.pointerId !== event.pointerId) return;
      screenshotDragRef.current = null;
      const layer = screenshotLayerRef.current;
      if (!layer) return;
      const bounds = layer.getBoundingClientRect();
      const x = clamp(event.clientX - bounds.left, 0, bounds.width);
      const y = clamp(event.clientY - bounds.top, 0, bounds.height);
      const rect = {
        left: Math.min(drag.startX, x),
        top: Math.min(drag.startY, y),
        width: Math.abs(x - drag.startX),
        height: Math.abs(y - drag.startY),
      };
      setCaptureRect(rect);
      if (rect.width < 8 || rect.height < 8) {
        setCaptureHint("请拖出一块足够大的区域，或按 Esc 取消");
        return;
      }
      void captureRegion(rect);
    },
    [captureRegion],
  );

  // Pan with the mouse (or Space + drag over text) and pinch-zoom on touch.
  const handlePointerDown = useCallback(
    (event: ReactPointerEvent<HTMLDivElement>) => {
      if (captureMode || pageSizesRef.current.length === 0) return;
      if (event.pointerType === "touch") {
        pointersRef.current.set(event.pointerId, {
          x: event.clientX,
          y: event.clientY,
        });
        event.currentTarget.setPointerCapture(event.pointerId);
        event.preventDefault();
        if (pointersRef.current.size === 2) {
          clearTouchPress();
          const [first, second] = Array.from(pointersRef.current.values());
          const bounds = viewportRef.current?.getBoundingClientRect();
          if (!bounds) return;
          dragRef.current = null;
          pinchRef.current = {
            startDistance: Math.max(
              1,
              Math.hypot(second.x - first.x, second.y - first.y),
            ),
            startZoom: zoomRef.current,
            startX: panRef.current.x,
            startY: panRef.current.y,
            startCenterX: (first.x + second.x) / 2 - bounds.left,
            startCenterY: (first.y + second.y) / 2 - bounds.top,
          };
        } else if (pointersRef.current.size === 1) {
          dragRef.current = {
            pointerId: event.pointerId,
            startX: event.clientX,
            startY: event.clientY,
            originX: panRef.current.x,
            originY: panRef.current.y,
          };
          clearTouchPress();
          const pointerId = event.pointerId;
          touchPressRef.current = {
            pointerId,
            startX: event.clientX,
            startY: event.clientY,
            timer: window.setTimeout(() => {
              const press = touchPressRef.current;
              if (!press || press.pointerId !== pointerId) return;
              touchPressRef.current = null;
              const point = pointersRef.current.get(pointerId);
              if (!point) return;
              dragRef.current = null;
              viewportRef.current?.classList.remove("is-panning");
              showContextMenuAt(
                point.x,
                point.y,
                document.elementFromPoint(point.x, point.y),
              );
            }, 520),
          };
        }
        return;
      }
      if (event.button !== 0 && event.button !== 1) return;
      const target = event.target instanceof Element ? event.target : null;
      const onText = Boolean(target?.closest(".pdf-text-layer span"));
      if (
        event.button === 0 &&
        onText &&
        !spaceHeldRef.current &&
        !event.altKey
      ) {
        return;
      }
      event.preventDefault();
      setContextMenu(null);
      event.currentTarget.setPointerCapture(event.pointerId);
      dragRef.current = {
        pointerId: event.pointerId,
        startX: event.clientX,
        startY: event.clientY,
        originX: panRef.current.x,
        originY: panRef.current.y,
      };
      viewportRef.current?.classList.add("is-panning");
    },
    [captureMode, clearTouchPress, showContextMenuAt],
  );

  const handlePointerMove = useCallback(
    (event: ReactPointerEvent<HTMLDivElement>) => {
      if (event.pointerType === "touch") {
        if (!pointersRef.current.has(event.pointerId)) return;
        const press = touchPressRef.current;
        if (press?.pointerId === event.pointerId) {
          const moved = Math.hypot(
            event.clientX - press.startX,
            event.clientY - press.startY,
          );
          if (moved > 9) clearTouchPress();
        }
        pointersRef.current.set(event.pointerId, {
          x: event.clientX,
          y: event.clientY,
        });
        const pinch = pinchRef.current;
        if (pinch && pointersRef.current.size >= 2) {
          const [first, second] = Array.from(pointersRef.current.values());
          const bounds = viewportRef.current?.getBoundingClientRect();
          if (!bounds) return;
          const distance = Math.max(
            1,
            Math.hypot(second.x - first.x, second.y - first.y),
          );
          const nextZoom = clamp(
            pinch.startZoom * (distance / pinch.startDistance),
            MIN_ZOOM,
            MAX_ZOOM,
          );
          const stageX =
            (pinch.startCenterX - pinch.startX) / pinch.startZoom;
          const stageY =
            (pinch.startCenterY - pinch.startY) / pinch.startZoom;
          const centerX = (first.x + second.x) / 2 - bounds.left;
          const centerY = (first.y + second.y) / 2 - bounds.top;
          const constrained = constrain(
            centerX - stageX * nextZoom,
            centerY - stageY * nextZoom,
            nextZoom,
          );
          fitModeRef.current = "manual";
          setFitMode("manual");
          applyView(constrained.x, constrained.y, nextZoom);
          setZoom(nextZoom);
          scheduleViewUpdate();
          event.preventDefault();
          return;
        }
        const drag = dragRef.current;
        if (
          drag &&
          drag.pointerId === event.pointerId &&
          pointersRef.current.size === 1
        ) {
          const next = constrain(
            drag.originX + event.clientX - drag.startX,
            drag.originY + event.clientY - drag.startY,
            zoomRef.current,
          );
          applyView(next.x, next.y, zoomRef.current);
          scheduleViewUpdate();
        }
        return;
      }
      const drag = dragRef.current;
      if (!drag || drag.pointerId !== event.pointerId) return;
      const next = constrain(
        drag.originX + event.clientX - drag.startX,
        drag.originY + event.clientY - drag.startY,
        zoomRef.current,
      );
      applyView(next.x, next.y, zoomRef.current);
      scheduleViewUpdate();
    },
    [applyView, clearTouchPress, constrain, scheduleViewUpdate],
  );

  const handlePointerUp = useCallback(
    (event: ReactPointerEvent<HTMLDivElement>) => {
      if (event.pointerType === "touch") {
        const press = touchPressRef.current;
        if (press?.pointerId === event.pointerId) clearTouchPress();
        const wasPinching = Boolean(pinchRef.current);
        pointersRef.current.delete(event.pointerId);
        if (pointersRef.current.size < 2) pinchRef.current = null;
        if (dragRef.current?.pointerId === event.pointerId) {
          dragRef.current = null;
        }
        if (wasPinching && pointersRef.current.size === 1) {
          const [remainingId, remaining] = Array.from(
            pointersRef.current.entries(),
          )[0];
          dragRef.current = {
            pointerId: remainingId,
            startX: remaining.x,
            startY: remaining.y,
            originX: panRef.current.x,
            originY: panRef.current.y,
          };
        }
        if (event.currentTarget.hasPointerCapture(event.pointerId)) {
          event.currentTarget.releasePointerCapture(event.pointerId);
        }
        return;
      }
      if (dragRef.current?.pointerId === event.pointerId) {
        dragRef.current = null;
        viewportRef.current?.classList.remove("is-panning");
      }
      if (event.currentTarget.hasPointerCapture(event.pointerId)) {
        event.currentTarget.releasePointerCapture(event.pointerId);
      }
    },
    [clearTouchPress],
  );

  const handleDragOver = useCallback((event: ReactDragEvent<HTMLDivElement>) => {
    if (!event.dataTransfer.types.includes("Files")) return;
    event.preventDefault();
    event.dataTransfer.dropEffect = "copy";
    setDropActive(true);
  }, []);

  const handleDragLeave = useCallback(
    (event: ReactDragEvent<HTMLDivElement>) => {
      if (event.currentTarget.contains(event.relatedTarget as Node | null)) {
        return;
      }
      setDropActive(false);
    },
    [],
  );

  const handleDrop = useCallback(
    (event: ReactDragEvent<HTMLDivElement>) => {
      if (!event.dataTransfer.files.length) return;
      event.preventDefault();
      setDropActive(false);
      const file = Array.from(event.dataTransfer.files).find(
        (candidate) =>
          candidate.type === "application/pdf" ||
          candidate.name.toLowerCase().endsWith(".pdf"),
      );
      if (file) void loadFile(file);
      else notify("拖入的文件不是 PDF。");
    },
    [loadFile, notify],
  );

  const selectSession = useCallback(
    (id: string) => {
      setSessionMenuOpen(false);
      if (id === agent.session?.id) return;
      agent.selectSession(id).catch(() => undefined);
    },
    [agent],
  );

  const newSession = useCallback(() => {
    setSessionMenuOpen(false);
    agent.newSession().catch(() => undefined);
  }, [agent]);

  const openSessionMenu = useCallback(() => {
    setContextMenu(null);
    setSessionMenuOpen(true);
  }, []);

  const sessionTitle = currentSession?.title ?? "未选择会话";
  const fileLabel = fileName || "未打开 PDF";

  return (
    <section className="reader-view">
      <header className="reader-topbar">
        <button
          type="button"
          className="reader-session-btn"
          aria-haspopup="dialog"
          aria-expanded={sessionMenuOpen}
          title="切换会话"
          onClick={openSessionMenu}
        >
          <span className="reader-session-mark" aria-hidden="true">
            <Icon name="chat" size={14} />
          </span>
          <span className="reader-session-copy">
            <small>会话</small>
            <strong>{truncate(sessionTitle, 30)}</strong>
          </span>
          {sessionRunning ? (
            <span className="reader-session-running" title="运行中" />
          ) : null}
          <Icon name="chevron-down" size={14} />
        </button>

        <div
          className={`reader-file${pdf ? " has-document" : ""}`}
          title={fileName || "还没有打开 PDF"}
        >
          <Icon name="file" size={14} />
          <span>{fileLabel}</span>
          {numPages > 0 ? <small>{pageNumber} / {numPages}</small> : null}
        </div>

        <input
          ref={fileInputRef}
          type="file"
          accept="application/pdf,.pdf"
          className="reader-file-input"
          onChange={(event) => {
            const file = event.target.files?.[0];
            event.target.value = "";
            if (file) void loadFile(file);
          }}
        />
        <button
          type="button"
          className={`icon-btn reader-search-toggle${
            searchOpen ? " active" : ""
          }`}
          aria-label="搜索 PDF 内容"
          title="搜索内容 (Ctrl+F)"
          aria-pressed={searchOpen}
          onClick={() => {
            if (searchOpen) closeSearch();
            else openSearch();
          }}
          disabled={!pdf}
        >
          <Icon name="search" size={16} />
        </button>
        <button
          type="button"
          className="btn btn-sm reader-open-btn"
          aria-label={pdf ? "打开 PDF" : "选择 PDF"}
          onClick={openFilePicker}
          disabled={opening}
        >
          <Icon name="folder" size={14} />
          <span>{pdf ? "打开" : "选择 PDF"}</span>
        </button>
      </header>

      <div
        className={`reader-body${dropActive ? " is-dropping" : ""}${
          aiOpen ? " ai-open" : ""
        }${aiFull ? " ai-full" : ""}`}
        onDragOver={handleDragOver}
        onDragLeave={handleDragLeave}
        onDrop={handleDrop}
      >
        <div
          ref={viewportRef}
          className="pdf-viewport"
          onContextMenu={handleContextMenu}
          onPointerDown={handlePointerDown}
          onPointerMove={handlePointerMove}
          onPointerUp={handlePointerUp}
          onPointerCancel={handlePointerUp}
        >
          <div
            ref={stageRef}
            className={`pdf-stage${pageSizes && pdf ? " is-ready" : ""}`}
          >
            {pageSizes && pdf ? (
              <div className="pdf-pages">
                {pageSizes.map((size, index) => (
                  <PdfPage
                    key={index + 1}
                    pdf={pdf}
                    pageNumber={index + 1}
                    width={size.width}
                    height={size.height}
                    near={
                      index >= visibleRange.start && index <= visibleRange.end
                    }
                    renderZoom={renderZoom}
                    searchMatches={searchMatchesByPage.get(index + 1)}
                    activeSearchId={activeSearchId}
                  />
                ))}
              </div>
            ) : null}
          </div>

          {!pdf && !opening ? (
            <div className="reader-empty">
              <span className="reader-empty-icon" aria-hidden="true">
                <Icon name="book" size={28} />
              </span>
              <h1>打开一篇论文开始读</h1>
              <p>
                选择或拖入本机 PDF，滚轮上下连续阅读，按住 Shift
                滚轮横向移动，拖动平移，按住 Ctrl 滚轮缩放，Ctrl + F
                搜索正文。选中文字或框选页面，右键就能把内容送进 AI
                输入框。
              </p>
              <button
                type="button"
                className="btn btn-primary"
                onClick={openFilePicker}
              >
                <Icon name="file" size={15} />
                选择 PDF
              </button>
              <small>PDF 只在本机渲染，不会自动上传。</small>
            </div>
          ) : null}

          {opening || pagesLoading ? (
            <div className="reader-loading" role="status">
              <span className="reader-spinner" />
              {opening ? "正在打开 PDF…" : "正在载入页面…"}
            </div>
          ) : null}

          {error && !opening ? (
            <div className="reader-error" role="alert">
              <Icon name="alert" size={16} />
              <span>{error}</span>
              <div className="reader-error-actions">
                <button
                  type="button"
                  className="btn btn-sm"
                  onClick={openFilePicker}
                >
                  重新选择
                </button>
                <button
                  type="button"
                  className="icon-btn"
                  aria-label="关闭错误提示"
                  onClick={() => setError(null)}
                >
                  <Icon name="close" size={14} />
                </button>
              </div>
            </div>
          ) : null}

          {captureMode ? (
            <div
              ref={screenshotLayerRef}
              className="screenshot-layer"
              onPointerDown={handleCapturePointerDown}
              onPointerMove={handleCapturePointerMove}
              onPointerUp={handleCapturePointerUp}
              onPointerCancel={cancelCapture}
              onContextMenu={(event) => event.preventDefault()}
            >
              {captureRect && captureRect.width > 0 && captureRect.height > 0 ? (
                <div
                  className="screenshot-rect"
                  style={{
                    left: captureRect.left,
                    top: captureRect.top,
                    width: captureRect.width,
                    height: captureRect.height,
                  }}
                />
              ) : null}
              <div className="screenshot-hint">
                {captureHint ?? "拖动框选截图区域"}
                <span>Esc 取消</span>
              </div>
            </div>
          ) : null}

          {dropActive ? (
            <div className="reader-drop-hint">
              <Icon name="file" size={20} />
              松开以打开 PDF
            </div>
          ) : null}
        </div>

        {searchOpen && pdf && !captureMode ? (
          <div className="reader-search" role="search">
            <div className="reader-search-row">
              <Icon name="search" size={15} />
              <input
                ref={searchInputRef}
                className="reader-search-input"
                type="text"
                value={searchQuery}
                placeholder="搜索 PDF 内容"
                aria-label="搜索 PDF 内容"
                spellCheck={false}
                autoComplete="off"
                onChange={(event) => setSearchQuery(event.target.value)}
                onKeyDown={(event) => {
                  if (event.key === "Enter") {
                    event.preventDefault();
                    stepSearchMatch(event.shiftKey ? -1 : 1);
                  }
                }}
              />
              <span className="reader-search-count" aria-live="polite">
                {searchCountLabel}
              </span>
              <button
                type="button"
                className="icon-btn reader-search-nav"
                aria-label="上一个匹配"
                title="上一个 (Shift+Enter)"
                onClick={() => stepSearchMatch(-1)}
                disabled={searchMatches.length === 0}
              >
                <Icon name="chevron-up" size={15} />
              </button>
              <button
                type="button"
                className="icon-btn reader-search-nav"
                aria-label="下一个匹配"
                title="下一个 (Enter)"
                onClick={() => stepSearchMatch(1)}
                disabled={searchMatches.length === 0}
              >
                <Icon name="chevron-down" size={15} />
              </button>
              <button
                type="button"
                className="icon-btn reader-search-close"
                aria-label="关闭搜索"
                title="关闭 (Esc)"
                onClick={closeSearch}
              >
                <Icon name="close" size={15} />
              </button>
            </div>
          </div>
        ) : null}

        {pageSizes && !captureMode ? (
          <div className="reader-controls" aria-label="PDF 阅读控制">
            <div className="reader-control-group">
              <button
                type="button"
                className="reader-tool-btn"
                aria-label="上一页"
                title="上一页"
                onClick={() => goToPage(pageNumber - 1)}
                disabled={pageNumber <= 1}
              >
                <Icon name="chevron-left" size={16} />
              </button>
              <span className="reader-page-indicator">
                {pageNumber}
                <span> / {numPages}</span>
              </span>
              <button
                type="button"
                className="reader-tool-btn"
                aria-label="下一页"
                title="下一页"
                onClick={() => goToPage(pageNumber + 1)}
                disabled={pageNumber >= numPages}
              >
                <Icon name="chevron-right" size={16} />
              </button>
            </div>
            <span className="reader-control-sep" />
            <div className="reader-control-group">
              <button
                type="button"
                className="reader-tool-btn"
                aria-label="缩小"
                title="缩小"
                onClick={() => zoomAt(1 / 1.2)}
              >
                <Icon name="zoom-out" size={16} />
              </button>
              <span className="reader-zoom-value" aria-label="缩放比例">
                {Math.round(zoom * 100)}%
              </span>
              <button
                type="button"
                className="reader-tool-btn"
                aria-label="放大"
                title="放大"
                onClick={() => zoomAt(1.2)}
              >
                <Icon name="zoom-in" size={16} />
              </button>
              <button
                type="button"
                className={`reader-tool-btn reader-fit-btn${
                  fitMode === "width" ? " active" : ""
                }`}
                title="适应宽度"
                aria-label="适应宽度"
                onClick={() => layoutForMode("width")}
              >
                <Icon name="fit-width" size={16} />
                <span className="reader-fit-label">宽度</span>
              </button>
              <button
                type="button"
                className={`reader-tool-btn reader-fit-btn${
                  fitMode === "page" ? " active" : ""
                }`}
                title="显示整页"
                aria-label="显示整页"
                onClick={() => layoutForMode("page")}
              >
                <Icon name="fit" size={16} />
                <span className="reader-fit-label">整页</span>
              </button>
            </div>
          </div>
        ) : null}

        {!captureMode ? (
          <button
            type="button"
            className={`reader-ai-trigger${aiOpen ? " active" : ""}`}
            aria-label={aiOpen ? "关闭 AI 对话" : "打开 AI 对话"}
            aria-expanded={aiOpen}
            title={aiOpen ? "关闭 AI 对话" : "打开 AI 对话"}
            onClick={() => {
              setSessionMenuOpen(false);
              setContextMenu(null);
              if (aiOpen) {
                setAiOpen(false);
                setAiFull(false);
              } else {
                setAiOpen(true);
              }
            }}
          >
            <Icon name="chat" size={15} />
            <span className="reader-ai-trigger-label">AI 对话</span>
          </button>
        ) : null}

        <aside
          className={`ai-dialog${aiOpen ? " open" : ""}${aiFull ? " full" : ""}`}
          aria-label="AI 对话"
          aria-hidden={!aiOpen}
        >
          <header className="ai-dialog-head">
            <div className="ai-dialog-title">
              <small>AI 对话</small>
              <strong>{sessionTitle}</strong>
            </div>
            <ContextBar
              context={agent.session?.context ?? null}
              unavailable={
                agent.session
                  ? agent.session.model.error ?? "当前模型不可用"
                  : "正在加载会话"
              }
              busy={agent.sessionBusy}
              statsOpen={agent.statsOpen}
              onToggleStats={() => agent.setStatsOpen(!agent.statsOpen)}
              onCompact={() => {
                agent.compact().catch(() => undefined);
              }}
            />
            <div className="ai-dialog-actions">
              <button
                type="button"
                className="icon-btn"
                aria-label={aiFull ? "恢复悬浮" : "展开为整页"}
                title={aiFull ? "恢复悬浮" : "展开为整页"}
                onClick={() => setAiFull((full) => !full)}
              >
                <Icon name={aiFull ? "minimize" : "maximize"} size={15} />
              </button>
              <button
                type="button"
                className="icon-btn"
                aria-label="关闭 AI 对话"
                title="关闭 AI 对话"
                onClick={() => {
                  setAiOpen(false);
                  setAiFull(false);
                }}
              >
                <Icon name="close" size={15} />
              </button>
            </div>
          </header>
          <div className="ai-dialog-body">
            {currentSession ? (
              <ChatView
                key={currentSession.id}
                agent={agent}
                plugins={plugins}
                proot={proot}
                navigate={navigate}
                onOpenSidebar={noop}
                embedded
                injection={injection}
                onInjectionConsumed={consumeInjection}
              />
            ) : (
              <div className="ai-dialog-placeholder">正在载入会话…</div>
            )}
          </div>
        </aside>
      </div>

      {sessionMenuOpen ? (
        <>
          <button
            type="button"
            className="reader-drawer-backdrop"
            aria-label="关闭会话列表"
            onClick={() => setSessionMenuOpen(false)}
          />
          <aside
            className="reader-session-drawer"
            aria-label="会话切换"
            role="dialog"
          >
            <div className="reader-drawer-head">
              <div>
                <small>工作台</small>
                <strong>切换会话</strong>
              </div>
              <button
                type="button"
                className="icon-btn"
                aria-label="关闭会话列表"
                onClick={() => setSessionMenuOpen(false)}
              >
                <Icon name="close" size={16} />
              </button>
            </div>
            <button
              type="button"
              className="btn btn-primary reader-new-session"
              onClick={newSession}
            >
              <Icon name="plus" size={15} />
              新会话
            </button>
            <div className="reader-session-list">
              {agent.sessions.length === 0 ? (
                <div className="empty-hint">暂无会话</div>
              ) : (
                agent.sessions.map((session) => {
                  const running = agent.runningSessionIds.includes(session.id);
                  const selected = currentSession?.id === session.id;
                  return (
                    <button
                      key={session.id}
                      type="button"
                      className={`reader-session-item${
                        selected ? " active" : ""
                      }`}
                      onClick={() => selectSession(session.id)}
                    >
                      <span className="reader-session-item-title">
                        {running ? (
                          <span className="session-running" aria-hidden="true">
                            <span className="session-running-spinner" />
                          </span>
                        ) : null}
                        <span>{truncate(session.title, 32)}</span>
                      </span>
                      <span className="reader-session-item-meta">
                        {running ? "运行中 · " : ""}
                        {session.message_count} 条 ·{" "}
                        {formatTime(session.updated_at)}
                      </span>
                    </button>
                  );
                })
              )}
            </div>
            <div className="reader-drawer-nav">
              <div className="reader-drawer-nav-title">前往</div>
              <div className="reader-drawer-nav-grid">
                {quickNav.map(({ kind, label, icon }) => (
                  <button
                    key={kind}
                    type="button"
                    className="reader-drawer-nav-item"
                    onClick={() => {
                      setSessionMenuOpen(false);
                      navigate({ kind });
                    }}
                  >
                    <Icon name={icon} size={16} />
                    <span>{label}</span>
                  </button>
                ))}
              </div>
            </div>
          </aside>
        </>
      ) : null}

      {contextMenu ? (
        <div
          className="reader-context-menu"
          role="menu"
          style={{ left: contextMenu.x, top: contextMenu.y }}
        >
          <div className="reader-context-head">
            第 {contextMenu.pageNumber} 页
          </div>
          <button
            type="button"
            className="reader-context-item"
            role="menuitem"
            onClick={beginCapture}
          >
            <span className="reader-context-icon">
              <Icon name="crop" size={16} />
            </span>
            <span className="reader-context-copy">
              <span>快速截图</span>
              <small>拖动框选 PDF 区域</small>
            </span>
          </button>
          <button
            type="button"
            className="reader-context-item"
            role="menuitem"
            disabled={!contextMenu.quoteText}
            onClick={quoteSelection}
          >
            <span className="reader-context-icon">
              <Icon name="quote" size={16} />
            </span>
            <span className="reader-context-copy">
              <span>引用</span>
              <small>{contextMenu.quoteHint}</small>
            </span>
          </button>
        </div>
      ) : null}
    </section>
  );
}
