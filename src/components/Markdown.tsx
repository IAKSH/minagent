import ReactMarkdown, { type Components, type Options } from "react-markdown";
import rehypeKatex from "rehype-katex";
import remarkBreaks from "remark-breaks";
import remarkGfm from "remark-gfm";
import remarkMath from "remark-math";

import { safeUrlTransform } from "../lib/media";
import { MediaAudio, MediaImage, MediaVideo } from "./markdown/Media";
import { MediaSessionContext } from "./markdown/mediaContext";
import rehypeMedia from "./markdown/rehypeMedia";

import "katex/dist/katex.min.css";

const katexOptions = {
  throwOnError: false,
  strict: "ignore" as const,
  errorColor: "var(--danger)",
};

const REMARK_PLUGINS = [remarkGfm, remarkMath];
const REMARK_PLUGINS_WITH_BREAKS = [remarkGfm, remarkMath, remarkBreaks];
const REHYPE_PLUGINS: Options["rehypePlugins"] = [
  rehypeMedia,
  [rehypeKatex, katexOptions],
];
const COMPONENTS: Components = {
  img: MediaImage,
  video: MediaVideo,
  audio: MediaAudio,
};

interface Props {
  text: string;
  /** 所属会话；本地媒体路径会相对这个会话的工作区解析。 */
  sessionId?: string;
  /** 用户输入：保留单个换行（assistant 输出保持标准 CommonMark 语义）。 */
  breaks?: boolean;
  className?: string;
}

/**
 * 对话内容渲染器：GFM + KaTeX 数学公式 + 图片/视频/音频。
 *
 * HTML 只按文本展示（react-markdown 默认），唯一例外是整段就是一个媒体标签
 * 的情况，由 `rehypeMedia` 解析成媒体元素。
 */
export default function Markdown({ text, sessionId, breaks, className }: Props) {
  return (
    <MediaSessionContext.Provider value={sessionId}>
      <div className={className ? `markdown ${className}` : "markdown"}>
        <ReactMarkdown
          remarkPlugins={breaks ? REMARK_PLUGINS_WITH_BREAKS : REMARK_PLUGINS}
          rehypePlugins={REHYPE_PLUGINS}
          urlTransform={safeUrlTransform}
          components={COMPONENTS}
        >
          {text}
        </ReactMarkdown>
      </div>
    </MediaSessionContext.Provider>
  );
}
