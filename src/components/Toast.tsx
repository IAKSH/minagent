import type { ToastMessage } from "../types";

export default function Toast({
  toast,
  onClose,
}: {
  toast: ToastMessage | null;
  onClose: () => void;
}) {
  if (!toast) return null;
  return (
    <button type="button" className={`toast ${toast.level}`} onClick={onClose}>
      {toast.message}
    </button>
  );
}

