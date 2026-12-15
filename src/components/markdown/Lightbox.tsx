import { useEffect } from "react";
import { createPortal } from "react-dom";

import Icon from "../Icon";
import { registerBackHandler } from "../../lib/nativeChrome";

interface Props {
  src: string;
  alt?: string;
  onClose: () => void;
}

/** 点击图片后的全屏预览；Esc 或点击空白处关闭。 */
export default function Lightbox({ src, alt, onClose }: Props) {
  useEffect(
    () =>
      registerBackHandler(() => {
        onClose();
        return true;
      }),
    [onClose],
  );

  useEffect(() => {
    const onKeyDown = (event: KeyboardEvent) => {
      if (event.key === "Escape") {
        event.preventDefault();
        onClose();
      }
    };
    window.addEventListener("keydown", onKeyDown);
    const previousOverflow = document.body.style.overflow;
    document.body.style.overflow = "hidden";
    return () => {
      window.removeEventListener("keydown", onKeyDown);
      document.body.style.overflow = previousOverflow;
    };
  }, [onClose]);

  return createPortal(
    <div className="media-lightbox" role="dialog" aria-modal="true" onClick={onClose}>
      <button
        type="button"
        className="media-lightbox-close"
        aria-label="关闭预览"
        onClick={onClose}
      >
        <Icon name="close" size={18} />
      </button>
      <img
        src={src}
        alt={alt ?? ""}
        onClick={(event) => event.stopPropagation()}
      />
    </div>,
    document.body,
  );
}
