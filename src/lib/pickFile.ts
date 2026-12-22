import { open } from "@tauri-apps/plugin-dialog";

/** Opens the desktop PDF picker and returns the selected local path. */
export async function pickPdfFile(): Promise<string | null> {
  const selected = await open({
    title: "打开 PDF",
    filters: [{ name: "PDF", extensions: ["pdf"] }],
    multiple: false,
  });
  return typeof selected === "string" ? selected : null;
}
