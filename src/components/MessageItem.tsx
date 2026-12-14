import { parseArguments } from "../lib/format";
import type { PluginsController } from "../lib/usePlugins";
import type { Message, View } from "../types";
import Markdown from "./Markdown";
import SlotItems from "./SlotItems";
import ToolCard from "./ToolCard";

interface Props {
  message: Message;
  toolResults: Map<string, Message>;
  showReasoning: boolean;
  plugins: PluginsController;
  navigate: (view: View) => void;
}

export default function MessageItem({
  message,
  toolResults,
  showReasoning,
  plugins,
  navigate,
}: Props) {
  if (message.role === "user") {
    return (
      <article className="message user">
        <div className="bubble">{message.content}</div>
      </article>
    );
  }
  if (message.role === "tool") {
    return null;
  }
  return (
    <article className="message assistant">
      <div className="avatar" aria-hidden="true">
        ✻
      </div>
      <div className="message-body">
        {showReasoning && message.reasoning ? (
          <details className="reasoning">
            <summary>思考过程</summary>
            <pre>{message.reasoning}</pre>
          </details>
        ) : null}
        {message.content ? <Markdown text={message.content} /> : null}
        {message.tool_calls?.map((call) => {
          const result = toolResults.get(call.id);
          return (
            <ToolCard
              key={call.id}
              name={call.name}
              args={parseArguments(call.arguments)}
              running={false}
              ok={result ? !result.is_error : undefined}
              output={result?.content}
            />
          );
        })}
        <SlotItems slot="message_actions" plugins={plugins} navigate={navigate} compact />
      </div>
    </article>
  );
}
