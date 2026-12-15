import { createContext, useContext } from "react";

/** 当前 Markdown 所在的会话，用于把相对路径解析到该会话的工作区。 */
export const MediaSessionContext = createContext<string | undefined>(undefined);

export function useMediaSession(): string | undefined {
  return useContext(MediaSessionContext);
}
