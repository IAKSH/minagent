import { open } from "@tauri-apps/plugin-dialog";

/** Opens the desktop folder picker. Android callers must not use this. */
export async function pickDirectory(
  defaultPath?: string | null,
): Promise<string | null> {
  const selected = await open({
    title: "选择工作区",
    directory: true,
    multiple: false,
    defaultPath: defaultPath || undefined,
  });
  return typeof selected === "string" ? selected : null;
}
