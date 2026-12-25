import { parseArguments } from "../lib/format";
import type { LiveTool } from "../lib/useAgent";
import type { PluginsController } from "../lib/usePlugins";
import type { Message, View } from "../types";
import Attachments from "./Attachments";
import CopyButton from "./CopyButton";
import Icon, { BrandMark } from "./Icon";
import Markdown from "./Markdown";
import SlotItems from "./SlotItems";
import ToolCard from "./ToolCard";

interface Props {
  message: Message;
  toolResults: Map<string, Message>;
  liveTools: Map<string, LiveTool>;
  busy: boolean;
  showReasoning: boolean;
  sessionId: string;
  plugins: PluginsController;
  navigate: (view: View) => void;
}

export default function MessageItem({
  message,
  toolResults,
  liveTools,
  busy,
  showReasoning,
  sessionId,
  plugins,
  navigate,
}: Props) {
  if (message.role === "system") {
  return (
      <article className="message system" role="note" aria-label="系统消息">
        <div className="system-notice">
          <div className="system-notice-head">
            <Icon name="sliders" size={13} className="system-notice-icon" />
            <span>系统消息</span>
            <span className="system-notice-meta">已注入模型上下文</span>
          </div>
          <p className="system-notice-body">{message.content}</p>
        </div>
      </article>
    );
  }
  if (message.role === "user") {
    return (
      <article className="message user">
        <div className="user-stack">
          <div className="bubble">
            {message.attachments && message.attachments.length > 0 ? (
              <Attachments
                attachments={message.attachments}
                sessionId={sessionId}
              />
            ) : null}
            {message.content ? (
              <Markdown text={message.content} sessionId={sessionId} breaks />
            ) : null}
          </div>
          {message.content.trim() ? (
            <div className="message-footer">
              <CopyButton text={message.content} />
            </div>
          ) : null}
        </div>
      </article>
    );
  }
  if (message.role === "tool") {
    return null;
  }
    return (
    <article className="message assistant">
      <div className="avatar" aria-hidden="true">
        <BrandMark size={15} />
      </div>
      <div className="message-body">
        {showReasoning && message.reasoning ? (
          <details className="reasoning">
            <summary>思考过程</summary>
            <pre>{message.reasoning}</pre>
          </details>
        ) : null}
        {message.content ? (
          <Markdown text={message.content} sessionId={sessionId} />
        ) : null}
        {message.tool_calls?.map((call) => {
          const result = toolResults.get(call.id);
          const live = liveTools.get(call.id);
          const running = result ? false : live ? live.running : busy;
          const ok = result ? !result.is_error : live?.ok;
          const output = result ? result.content : live?.output;
          return (
            <ToolCard
              key={call.id}
              name={call.name}
              args={parseArguments(call.arguments)}
              running={running}
              ok={ok}
              output={output}
            />
          );
        })}
        <div className="message-footer">
          {message.content.trim() ? <CopyButton text={message.content} /> : null}
          <SlotItems slot="message_actions" plugins={plugins} navigate={navigate} compact />
        </div>
      </div>
    </article>
  );
}
