import type { PDFDocumentProxy } from "pdfjs-dist";

import { PDF_BASE_SCALE } from "./pdfjs";

export interface SearchSegment {
  /** Index into the page's non-empty text items (same order as text-layer spans). */
  itemIndex: number;
  /** UTF-16 offsets inside that item's text. */
  start: number;
  end: number;
}

export interface SearchMatch {
  id: number;
  pageNumber: number;
  /** Approximate match box in the page's base CSS coordinates, used for navigation. */
  left: number;
  top: number;
  width: number;
  height: number;
  segments: SearchSegment[];
}

interface TextRecord {
  item: {
    str: string;
    transform: number[];
    width: number;
    height: number;
    fontName: string;
    hasEOL: boolean;
  };
  text: string;
  fontFamily: string;
}

interface Owner {
  recordIndex: number;
  charIndex: number;
}

export interface PageSearchIndex {
  pageNumber: number;
  pageWidth: number;
  pageHeight: number;
  transform: number[];
  records: TextRecord[];
  normalized: string;
  owners: Array<Owner | null>;
}

function transform(m1: number[], m2: number[]): number[] {
  return [
    m1[0] * m2[0] + m1[2] * m2[1],
    m1[1] * m2[0] + m1[3] * m2[1],
    m1[0] * m2[2] + m1[2] * m2[3],
    m1[1] * m2[2] + m1[3] * m2[3],
    m1[0] * m2[4] + m1[2] * m2[5] + m1[4],
    m1[1] * m2[4] + m1[3] * m2[5] + m1[5],
  ];
}

export function normalizeSearchQuery(query: string): string {
  return query.trim().replace(/\s+/g, " ").toLowerCase();
}

export async function buildPageSearchIndex(
  pdf: PDFDocumentProxy,
  pageNumber: number,
): Promise<PageSearchIndex> {
  const page = await pdf.getPage(pageNumber);
  const viewport = page.getViewport({ scale: PDF_BASE_SCALE });
  const content = await page.getTextContent({ disableNormalization: true });
  const records: TextRecord[] = [];
  const chars: string[] = [];
  const owners: Array<Owner | null> = [];
  let lastWasSpace = false;

  const pushSpace = (owner: Owner | null) => {
    if (lastWasSpace) return;
    chars.push(" ");
    owners.push(owner);
    lastWasSpace = true;
  };

  for (const item of content.items) {
    if (!("str" in item) || !item.str) continue;
    const recordIndex = records.length;
    const text = item.str;
    const fontFamily =
      content.styles[item.fontName]?.fontFamily ?? "sans-serif";
    records.push({ item, text, fontFamily });
    for (let index = 0; index < text.length; index += 1) {
      const char = text[index];
      if (/\s/.test(char)) {
        pushSpace({ recordIndex, charIndex: index });
        continue;
      }
      chars.push(char.toLowerCase());
      owners.push({ recordIndex, charIndex: index });
      lastWasSpace = false;
    }
    if (item.hasEOL) pushSpace(null);
  }

  return {
    pageNumber,
    pageWidth: viewport.width,
    pageHeight: viewport.height,
    transform: viewport.transform,
    records,
    normalized: chars.join(""),
    owners,
  };
}

let measureCanvas: HTMLCanvasElement | null = null;
let measureContext: CanvasRenderingContext2D | null = null;

function measureText(text: string, fontFamily: string): number {
  if (!measureCanvas) {
    measureCanvas = document.createElement("canvas");
    measureContext = measureCanvas.getContext("2d");
  }
  if (!measureContext) return text.length;
  const font = `100px ${fontFamily}`;
  if (measureContext.font !== font) measureContext.font = font;
  return measureContext.measureText(text).width;
}

function approximateRect(
  index: PageSearchIndex,
  segment: SearchSegment,
): Pick<SearchMatch, "left" | "top" | "width" | "height"> {
  const record = index.records[segment.itemIndex];
  if (!record) return { left: 0, top: 0, width: 0, height: 0 };
  const tx = transform(index.transform, record.item.transform);
  const fontHeight =
    Math.hypot(tx[2], tx[3]) || record.item.height * PDF_BASE_SCALE || 12;
  const totalWidth = Math.max(1, record.item.width * PDF_BASE_SCALE);
  const totalMeasured = measureText(record.text, record.fontFamily);
  const prefixMeasured = measureText(
    record.text.slice(0, segment.start),
    record.fontFamily,
  );
  const subMeasured = measureText(
    record.text.slice(segment.start, segment.end),
    record.fontFamily,
  );
  const totalRatio = totalMeasured > 0 ? totalWidth / totalMeasured : 0;
  const prefixWidth = prefixMeasured * totalRatio;
  const matchWidth = Math.max(
    1,
    subMeasured * totalRatio || (totalWidth * (segment.end - segment.start)) / Math.max(1, record.text.length),
  );
  const angle = Math.atan2(tx[1], tx[0]);
  if (Math.abs(Math.sin(angle)) < 0.01 && Math.cos(angle) > 0) {
    return {
      left: tx[4] + prefixWidth,
      top: tx[5] - fontHeight * 0.82,
      width: matchWidth,
      height: fontHeight,
    };
  }
  const center = prefixWidth + matchWidth / 2;
  const centerX = tx[4] + Math.cos(angle) * center;
  const centerY = tx[5] + Math.sin(angle) * center;
  return {
    left: centerX - matchWidth / 2,
    top: centerY - fontHeight / 2,
    width: matchWidth,
    height: fontHeight,
  };
}

function segmentsFor(
  index: PageSearchIndex,
  start: number,
  end: number,
): SearchSegment[] {
  const segments: SearchSegment[] = [];
  let current: SearchSegment | null = null;
  for (let position = start; position < end; position += 1) {
    const owner = index.owners[position];
    if (!owner) {
      current = null;
      continue;
    }
    if (
      current &&
      current.itemIndex === owner.recordIndex &&
      current.end === owner.charIndex
    ) {
      current.end += 1;
    } else {
      current = {
        itemIndex: owner.recordIndex,
        start: owner.charIndex,
        end: owner.charIndex + 1,
      };
      segments.push(current);
    }
  }
  return segments;
}

export function findPageSearchMatches(
  index: PageSearchIndex,
  query: string,
  firstId: number,
): SearchMatch[] {
  const matches: SearchMatch[] = [];
  if (!query) return matches;
  let from = 0;
  while (from <= index.normalized.length - query.length) {
    const at = index.normalized.indexOf(query, from);
    if (at < 0) break;
    from = at + Math.max(1, query.length);
    const segments = segmentsFor(index, at, at + query.length);
    if (segments.length === 0) continue;
    const rect = approximateRect(index, segments[0]);
    matches.push({
      id: firstId + matches.length,
      pageNumber: index.pageNumber,
      ...rect,
      segments,
    });
  }
  return matches;
}

export async function searchPdfDocument(
  pdf: PDFDocumentProxy,
  query: string,
  cache: Map<number, Promise<PageSearchIndex>>,
  isCancelled: () => boolean,
): Promise<SearchMatch[]> {
  const matches: SearchMatch[] = [];
  for (let pageNumber = 1; pageNumber <= pdf.numPages; pageNumber += 1) {
    if (isCancelled()) return [];
    let pending = cache.get(pageNumber);
    if (!pending) {
      pending = buildPageSearchIndex(pdf, pageNumber);
      cache.set(pageNumber, pending);
      pending.catch(() => {
        if (cache.get(pageNumber) === pending) cache.delete(pageNumber);
      });
    }
    let index: PageSearchIndex;
    try {
      index = await pending;
    } catch (reason) {
      console.warn(`无法提取第 ${pageNumber} 页文本用于搜索`, reason);
      continue;
    }
    if (isCancelled()) return [];
    const pageMatches = findPageSearchMatches(index, query, matches.length);
    matches.push(...pageMatches);
  }
  return matches;
}
