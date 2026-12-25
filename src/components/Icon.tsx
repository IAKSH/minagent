import type { ReactNode } from "react";

export type IconName =
  | "chat"
  | "sparkle"
  | "plug"
  | "server"
  | "sliders"
  | "plus"
  | "menu"
  | "close"
  | "pencil"
  | "trash"
  | "chevron-down"
  | "chevron-up"
  | "sun"
  | "moon"
  | "arrow-up"
  | "stop"
  | "folder"
  | "refresh"
  | "check"
  | "copy"
  | "alert"
  | "terminal"
  | "book"
  | "paperclip"
  | "file"
  | "panel-left"
  | "chevron-left"
  | "chevron-right"
  | "zoom-in"
  | "zoom-out"
  | "search"
  | "fit"
  | "fit-width"
  | "crop"
  | "quote"
  | "maximize"
  | "minimize";

const paths: Record<IconName, ReactNode> = {
  chat: (
    <path d="M20.5 11.5a8.5 8.5 0 0 1-12.4 7.5L3.5 20l1.1-4.4A8.5 8.5 0 1 1 20.5 11.5Z" />
  ),
  sparkle: (
    <>
      <path d="M12 3.2 13.7 9l5.8 1.7-5.8 1.7L12 18.2l-1.7-5.8L4.5 10.7 10.3 9 12 3.2Z" />
      <path d="m18.4 15.4.6 1.9 1.9.6-1.9.6-.6 1.9-.6-1.9-1.9-.6 1.9-.6.6-1.9Z" />
    </>
  ),
  plug: (
    <>
      <path d="M9 3v4M15 3v4M6 7h12v4a6 6 0 0 1-12 0V7Z" />
      <path d="M12 17v4" />
    </>
  ),
  server: (
    <>
      <rect x="3" y="4" width="18" height="6.5" rx="1.6" />
      <rect x="3" y="13.5" width="18" height="6.5" rx="1.6" />
      <path d="M7 7.25h.01M7 16.75h.01" />
    </>
  ),
  sliders: (
    <>
      <path d="M4 7h9M18.5 7H20M4 17h4.5M13 17h7" />
      <circle cx="15.75" cy="7" r="2.25" />
      <circle cx="10.25" cy="17" r="2.25" />
    </>
  ),
  plus: <path d="M12 5v14M5 12h14" />,
  menu: <path d="M4 7h16M4 12h16M4 17h16" />,
  close: <path d="m6 6 12 12M18 6 6 18" />,
  pencil: (
    <>
      <path d="m4 20 4.6-1.1L19 8.5a2.1 2.1 0 0 0-3-3L5.6 15.9 4 20Z" />
      <path d="m13.5 6.5 3 3" />
    </>
  ),
  trash: (
    <>
      <path d="M4 7h16M9.5 7V4h5v3M6.5 7l.9 13h9.2l.9-13" />
      <path d="M10.5 11v5.5M13.5 11v5.5" />
    </>
  ),
  "chevron-down": <path d="m6 9.5 6 6 6-6" />,
  "chevron-up": <path d="m6 14.5 6-6 6 6" />,
  "chevron-left": <path d="m14.5 6-6 6 6 6" />,
  "chevron-right": <path d="m9.5 6 6 6-6 6" />,
  sun: (
    <>
      <circle cx="12" cy="12" r="4" />
      <path d="M12 2v2M12 20v2M2 12h2M20 12h2M4.9 4.9l1.4 1.4M17.7 17.7l1.4 1.4M19.1 4.9l-1.4 1.4M6.3 17.7l-1.4 1.4" />
    </>
  ),
  moon: <path d="M20.5 13.3A8.5 8.5 0 1 1 10.7 3.5a7 7 0 0 0 9.8 9.8Z" />,
  "arrow-up": <path d="M12 19V5M6 11l6-6 6 6" />,
  stop: (
    <rect
      x="7"
      y="7"
      width="10"
      height="10"
      rx="1.6"
      fill="currentColor"
      stroke="none"
    />
  ),
  folder: (
    <path d="M3.5 7.5A1.5 1.5 0 0 1 5 6h4l2 2h8a1.5 1.5 0 0 1 1.5 1.5v8A1.5 1.5 0 0 1 19 19H5a1.5 1.5 0 0 1-1.5-1.5v-10Z" />
  ),
  refresh: <path d="M20 11a8 8 0 1 0-.7 4M20 5v6h-6" />,
  check: <path d="M20 6 9 17l-5-5" />,
  copy: (
    <>
      <rect x="9" y="9" width="11" height="11" rx="2" />
      <path d="M5 15V6a2 2 0 0 1 2-2h8" />
    </>
  ),
  alert: (
    <>
      <path d="M12 3 2.8 19h18.4L12 3Z" />
      <path d="M12 9v4M12 16.5h.01" />
    </>
  ),
  terminal: (
    <>
      <rect x="3" y="4" width="18" height="16" rx="2" />
      <path d="m7 9 3 3-3 3M13 15h4" />
    </>
  ),
  book: (
    <>
      <path d="M4 5.5A2.5 2.5 0 0 1 6.5 3H20v15.5H6.5A2.5 2.5 0 0 0 4 21V5.5Z" />
      <path d="M4 18.5A2.5 2.5 0 0 1 6.5 16H20" />
    </>
  ),
  paperclip: (
    <path d="m20.5 11.5-7.7 7.7a4.9 4.9 0 0 1-6.9-6.9l8-8a3.25 3.25 0 0 1 4.6 4.6l-7.8 7.8a1.6 1.6 0 0 1-2.3-2.3l7.1-7.1" />
  ),
  file: (
    <>
      <path d="M14 3H7a2 2 0 0 0-2 2v14a2 2 0 0 0 2 2h10a2 2 0 0 0 2-2V8l-5-5Z" />
      <path d="M14 3v5h5" />
    </>
  ),
  "panel-left": (
    <>
      <rect x="3" y="4" width="18" height="16" rx="2" />
      <path d="M9 4v16" />
    </>
  ),
  "zoom-in": (
    <>
      <circle cx="10.5" cy="10.5" r="6.5" />
      <path d="m15.5 15.5 4.5 4.5M10.5 7.8v5.4M7.8 10.5h5.4" />
    </>
  ),
  "zoom-out": (
    <>
      <circle cx="10.5" cy="10.5" r="6.5" />
      <path d="m15.5 15.5 4.5 4.5M7.8 10.5h5.4" />
    </>
  ),
  search: (
    <>
      <circle cx="10.5" cy="10.5" r="6.5" />
      <path d="m15.5 15.5 4.5 4.5" />
    </>
  ),
  fit: (
    <>
      <path d="M8 3H5a2 2 0 0 0-2 2v3M16 3h3a2 2 0 0 1 2 2v3M8 21H5a2 2 0 0 1-2-2v-3M16 21h3a2 2 0 0 0 2-2v-3" />
      <rect x="7" y="7" width="10" height="10" rx="1.4" />
    </>
  ),
  "fit-width": (
    <>
      <path d="M3 5v14M21 5v14M7 12h10M10 9l-3 3 3 3M14 9l3 3-3 3" />
    </>
  ),
  crop: (
    <>
      <path d="M6 3v13a2 2 0 0 0 2 2h13" />
      <path d="M3 6h13a2 2 0 0 1 2 2v13" />
    </>
  ),
  quote: (
    <>
      <path d="M9.5 6.5H6a2 2 0 0 0-2 2v3.2a2 2 0 0 0 2 2h1.5v.3c0 1.4-.8 2.4-2.2 2.8" />
      <path d="M19 6.5h-3.5a2 2 0 0 0-2 2v3.2a2 2 0 0 0 2 2H17v.3c0 1.4-.8 2.4-2.2 2.8" />
    </>
  ),
  maximize: (
    <path d="M8 3H3v5M16 3h5v5M8 21H3v-5M16 21h5v-5" />
  ),
  minimize: (
    <path d="M8 3v5H3M16 3v5h5M8 21v-5H3M16 21v-5h5" />
  ),
};

export default function Icon({
  name,
  size = 16,
  className,
}: {
  name: IconName;
  size?: number;
  className?: string;
}) {
  return (
    <svg
      className={className}
      width={size}
      height={size}
      viewBox="0 0 24 24"
      fill="none"
      stroke="currentColor"
      strokeWidth={1.7}
      strokeLinecap="round"
      strokeLinejoin="round"
      aria-hidden="true"
      focusable="false"
    >
      {paths[name]}
    </svg>
  );
}

/**
 * The MinAgent mark: a two-leaf sprout drawn as one continuous stem. It keeps
 * the "growing agent" idea without relying on a font glyph, so the brand looks
 * identical across desktop WebViews and Android.
 */
export function BrandMark({
  size = 18,
  className,
}: {
  size?: number;
  className?: string;
}) {
  return (
    <svg
      className={className}
      width={size}
      height={size}
      viewBox="0 0 24 24"
      fill="none"
      stroke="currentColor"
      strokeWidth={1.6}
      strokeLinecap="round"
      strokeLinejoin="round"
      aria-hidden="true"
      focusable="false"
    >
      <path d="M12 20.5V9.2" />
      <path d="M12 14.4C8 14.4 5.2 11.8 5.2 7.7c4 0 6.8 2.6 6.8 6.7Z" />
      <path d="M12 11.4c0-3.3 2.3-5.7 5.9-5.7 0 3.4-2.3 5.7-5.9 5.7Z" />
      <path d="M8.3 20.5h7.4" />
    </svg>
  );
}
