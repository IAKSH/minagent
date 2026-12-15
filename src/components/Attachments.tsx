import { formatBytes } from "../lib/format";
import type { Attachment } from "../types";
import Icon from "./Icon";
import { MediaAudio, MediaImage, MediaVideo } from "./markdown/Media";
import { MediaSessionContext } from "./markdown/mediaContext";

interface Props {
  attachments: Attachment[];
  sessionId: string;
}

/** 消息里展示用户上传的附件：图片/视频/音频可直接内联播放，其它文件显示为文件条。 */
export default function Attachments({ attachments, sessionId }: Props) {
  if (attachments.length === 0) return null;
  return (
    <MediaSessionContext.Provider value={sessionId}>
      <div className="attachments">
        {attachments.map((attachment) => {
          if (attachment.kind === "image") {
            return (
              <div className="attachment attachment-media" key={attachment.id}>
                <MediaImage src={attachment.path} alt={attachment.name} />
              </div>
            );
          }
          if (attachment.kind === "video" || attachment.kind === "audio") {
            return (
              <div className="attachment attachment-media" key={attachment.id}>
                {attachment.kind === "video" ? (
                  <MediaVideo src={attachment.path} />
                ) : (
                  <MediaAudio src={attachment.path} />
                )}
              </div>
            );
          }
          return (
            <div
              className="attachment attachment-file"
              key={attachment.id}
              title={attachment.path}
            >
              <Icon name="file" size={14} />
              <span className="attachment-name">{attachment.name}</span>
              <span className="attachment-size">
                {formatBytes(attachment.size)}
              </span>
            </div>
          );
        })}
      </div>
    </MediaSessionContext.Provider>
  );
}
