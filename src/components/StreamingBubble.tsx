import { BrandMark } from "./Icon";
import Markdown from "./Markdown";

export default function StreamingBubble({
  text,
  reasoning,
  showReasoning,
  sessionId,
}: {
  text: string;
  reasoning: string;
  showReasoning: boolean;
  sessionId: string;
}) {
  return (
    <article className="message assistant streaming">
      <div className="avatar spinning" aria-hidden="true">
        <BrandMark size={15} />
      </div>
      <div className="message-body">
        {showReasoning && reasoning ? (
          <details className="reasoning" open>
            <summary>思考中…</summary>
            <pre>{reasoning}</pre>
          </details>
        ) : null}
        {text ? (
          <Markdown text={text} sessionId={sessionId} />
        ) : (
          <span className="typing">正在生成…</span>
        )}
      </div>
    </article>
  );
}
