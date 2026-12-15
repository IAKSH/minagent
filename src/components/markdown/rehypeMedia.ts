/**
 * 把 Markdown 里的媒体引用统一成可渲染的 hast 节点。
 *
 * 只处理「媒体」这一个子集，不启用 raw HTML 渲染：
 *  - 独立成段的视频/音频链接（`[demo](out.mp4)`、裸 URL）转成 `<video>/<audio>`；
 *  - `![demo](out.mp4)` 这种图片语法但扩展名是视频/音频的，转成对应媒体元素；
 *  - raw HTML 只在整体就是一个 `<img>` / `<video>` / `<audio>` 时解析（属性白名单），
 *    其余 HTML 保持 react-markdown 的「按文本展示」。
 *
 * mdast 会把 `<video ...></video>` 拆成 opening tag、`<source>`、closing tag 几个
 * inline raw 节点，所以这里按段落把连续的 raw 节点合并后再解析。
 */

import { mediaKindOf } from "../../lib/media";

export interface HastNode {
  type: string;
  tagName?: string;
  properties?: Record<string, unknown>;
  children?: HastNode[];
  value?: string;
}

type MediaTag = "video" | "audio";

const IMAGE_ATTRIBUTES = new Set(["src", "alt", "title", "width", "height"]);
const MEDIA_ATTRIBUTES = new Set([
  "src",
  "poster",
  "width",
  "height",
  "title",
  "preload",
  "loop",
  "muted",
  "playsinline",
]);
const SOURCE_ATTRIBUTES = new Set(["src", "type"]);

const MEDIA_OPENING = /^<(video|audio)\b/i;
const MEDIA_CLOSING = /^<\/(video|audio|source)\s*>$/i;
const IMAGE_CLOSING = /^<\/img\s*>$/i;
const MEDIA_CLOSING_ANYWHERE = /<\/(video|audio)\s*>/i;

function element(tagName: string, properties: Record<string, unknown>): HastNode {
  return { type: "element", tagName, properties, children: [] };
}

function parseAttributes(text: string): Record<string, string | true> {
  const attributes: Record<string, string | true> = {};
  const pattern =
    /([a-zA-Z_:][-a-zA-Z0-9_:.]*)(?:\s*=\s*(?:"([^"]*)"|'([^']*)'|([^\s"'=<>`]+)))?/g;
  let match: RegExpExecArray | null;
  while ((match = pattern.exec(text)) !== null) {
    const name = match[1].toLowerCase();
    const value = match[2] ?? match[3] ?? match[4];
    attributes[name] = value === undefined ? true : value;
  }
  return attributes;
}

function pickAttributes(
  attributes: Record<string, string | true>,
  allowed: Set<string>,
): Record<string, string | true> {
  const picked: Record<string, string | true> = {};
  for (const [name, value] of Object.entries(attributes)) {
    if (allowed.has(name)) {
      picked[name] = value;
    }
  }
  return picked;
}

function mediaTagOf(value: string): MediaTag | null {
  const kind = mediaKindOf(value);
  return kind === "video" || kind === "audio" ? kind : null;
}

function isWhitespaceText(node: HastNode): boolean {
  return node.type === "text" && !(node.value ?? "").trim();
}

/** 单个（或合并后的）raw HTML -> 媒体元素；不是媒体标签返回 null。 */
function mediaFromRawHtml(raw: string): HastNode | null {
  const text = raw.trim();

  const imageMatch = /^<img\b([^>]*?)\/?>$/i.exec(text);
  if (imageMatch) {
    const properties = pickAttributes(parseAttributes(imageMatch[1]), IMAGE_ATTRIBUTES);
    const source = properties.src;
    if (typeof source !== "string" || !source) return null;
    const tag = mediaTagOf(source);
    if (tag) {
      return element(tag, { ...properties, controls: true });
    }
    return element("img", properties);
  }

  const mediaMatch = /^<(video|audio)\b([^>]*)>/i.exec(text);
  if (mediaMatch) {
    const tag = mediaMatch[1].toLowerCase() as MediaTag;
    const properties: Record<string, unknown> = pickAttributes(
      parseAttributes(mediaMatch[2]),
      MEDIA_ATTRIBUTES,
    );
    if (properties.playsinline !== undefined) {
      properties.playsInline = properties.playsinline;
      delete properties.playsinline;
    }
    if (typeof properties.src !== "string" || !properties.src) {
      const sourceMatch = /<source\b([^>]*?)\/?>/i.exec(text.slice(mediaMatch[0].length));
      if (sourceMatch) {
        const source = pickAttributes(parseAttributes(sourceMatch[1]), SOURCE_ATTRIBUTES);
        if (typeof source.src === "string" && source.src) {
          properties.src = source.src;
        }
      }
    }
    if (typeof properties.src !== "string" || !properties.src) return null;
    properties.controls = true;
    if (tag === "video") properties.playsInline = true;
    return element(tag, properties);
  }

  return null;
}

/** 单独成段的媒体链接 -> 媒体元素。 */
function mediaFromParagraph(node: HastNode): HastNode | null {
  const meaningful = (node.children ?? []).filter((child) => !isWhitespaceText(child));
  if (meaningful.length !== 1) return null;
  const only = meaningful[0];
  if (only.type !== "element" || only.tagName !== "a") return null;
  const href = only.properties?.href;
  if (typeof href !== "string" || !href) return null;
  const tag = mediaTagOf(href);
  if (!tag) return null;
  return element(tag, { src: href, controls: true, playsInline: tag === "video" });
}

function convertNode(node: HastNode): HastNode | null {
  if (node.type !== "element") return null;
  if (node.tagName === "p") return mediaFromParagraph(node);
  if (node.tagName === "img") {
    const source = node.properties?.src;
    if (typeof source !== "string") return null;
    const tag = mediaTagOf(source);
    if (!tag) return null;
    return element(tag, {
      src: source,
      alt: node.properties?.alt,
      controls: true,
      playsInline: tag === "video",
    });
  }
  return null;
}

/** 段落里只剩一个视频/音频元素时，去掉多余的 `<p>`。 */
function unwrapMediaParagraph(node: HastNode): HastNode | null {
  if (node.type !== "element" || node.tagName !== "p") return null;
  const meaningful = (node.children ?? []).filter((child) => !isWhitespaceText(child));
  if (meaningful.length !== 1) return null;
  const only = meaningful[0];
  if (only.type !== "element") return null;
  return only.tagName === "video" || only.tagName === "audio" ? only : null;
}

/** 紧邻的前一个非空白兄弟是否是媒体元素（用于丢弃多余的闭合标签）。 */
function previousIsMediaElement(children: HastNode[], index: number): boolean {
  for (let cursor = index - 1; cursor >= 0; cursor -= 1) {
    const sibling = children[cursor];
    if (isWhitespaceText(sibling)) continue;
    if (sibling.type !== "element") return false;
    return (
      sibling.tagName === "img" ||
      sibling.tagName === "video" ||
      sibling.tagName === "audio"
    );
  }
  return false;
}

function transformChildren(parent: HastNode): void {
  const children = parent.children;
  if (!children) return;
  let index = 0;
  while (index < children.length) {
    const child = children[index];

    if (child.type === "raw" && typeof child.value === "string") {
      const value = child.value.trim();

      // raw HTML 里的 <img> 是独立 raw 节点，不会变成 Markdown 的 img 元素；
      // 这里只接受完整的一个 <img> 标签，属性仍走白名单。
      if (/^<img\b/i.test(value)) {
        const image = mediaFromRawHtml(value);
        if (image) {
          children.splice(index, 1, image);
          index += 1;
          continue;
        }
      }

      if (MEDIA_OPENING.test(value)) {
        // 合并被 mdast 拆开的 opening tag / <source> / closing tag
        let html = child.value;
        let end = index;
        while (!MEDIA_CLOSING_ANYWHERE.test(html) && end + 1 < children.length) {
          const next = children[end + 1];
          if (next.type === "raw" && typeof next.value === "string") {
            html += next.value;
            end += 1;
          } else if (isWhitespaceText(next)) {
            html += next.value ?? "";
            end += 1;
          } else {
            break;
          }
        }
        const media = mediaFromRawHtml(html);
        if (media) {
          children.splice(index, end - index + 1, media);
          index += 1;
          continue;
        }
      } else if (
        (MEDIA_CLOSING.test(value) || IMAGE_CLOSING.test(value)) &&
        previousIsMediaElement(children, index)
      ) {
        children.splice(index, 1);
        continue;
      }
    }

    const replacement = convertNode(child);
    if (replacement) {
      children.splice(index, 1, replacement);
      index += 1;
      continue;
    }

    transformChildren(child);
    const unwrapped = unwrapMediaParagraph(child);
    if (unwrapped) {
      children.splice(index, 1, unwrapped);
    }
    index += 1;
  }
}

export default function rehypeMedia() {
  return (tree: unknown) => {
    transformChildren(tree as HastNode);
  };
}
