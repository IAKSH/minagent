import type { ReactNode } from "react";

import IconButton from "./IconButton";

interface Props {
  title: ReactNode;
  subtitle: ReactNode;
  children: ReactNode;
  onOpenSidebar: () => void;
}

export default function ViewHeader({
  title,
  subtitle,
  children,
  onOpenSidebar,
}: Props) {
  return (
    <header className="view-header">
      <IconButton
        name="menu"
        label="打开侧边栏"
        title="打开侧边栏"
        className="menu-btn"
        size={18}
        onClick={onOpenSidebar}
      />
      <div className="view-title">
        <strong>{title}</strong>
        <small className="view-subtitle">{subtitle}</small>
      </div>
      <div className="view-actions">{children}</div>
    </header>
  );
}
