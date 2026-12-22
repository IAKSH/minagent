export const MAX_ATTACHMENT_BYTES = 20 * 1024 * 1024;

export function readFileAsBase64(
  file: File,
): Promise<{ data: string; mime: string }> {
  return new Promise((resolve, reject) => {
    const reader = new FileReader();
    reader.onerror = () => reject(new Error(`读取文件失败：${file.name}`));
    reader.onload = () => {
      const result = String(reader.result ?? "");
      const comma = result.indexOf(",");
      if (comma < 0) {
        reject(new Error(`读取文件失败：${file.name}`));
        return;
      }
      resolve({
        data: result.slice(comma + 1),
        mime: file.type || "application/octet-stream",
      });
    };
    reader.readAsDataURL(file);
  });
}
