import type { LiveTool } from "../lib/useAgent";
import Markdown from "./Markdown";
import ToolCard from "./ToolCard";

export default function StreamingBubble({
  text,
  reasoning,
  tools,
  showReasoning,
}: {
  text: string;
  reasoning: string;
  tools: LiveTool[];
  showReasoning: boolean;
}) {
  return (
    <article className="message assistant streaming">
      <div className="avatar spinning" aria-hidden="true">
        ✻
      </div>
      <div className="message-body">
        {showReasoning && reasoning ? (
          <details className="reasoning" open>
            <summary>思考中…</summary>
            <pre>{reasoning}</pre>
          </details>
        ) : null}
        {text ? (
          <Markdown text={text} />
        ) : (
          <span className="typing">正在生成…</span>
        )}
        {tools.map((tool) => (
          <ToolCard
            key={tool.id}
            name={tool.name}
            args={tool.args}
            running={tool.running}
            ok={tool.ok}
            output={tool.output}
          />
        ))}
      </div>
    </article>
  );
}
