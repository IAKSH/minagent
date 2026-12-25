import type { MouseEventHandler } from "react";

import Icon, { type IconName } from "./Icon";

interface Props {
  name: IconName;
  label: string;
  onClick: MouseEventHandler<HTMLButtonElement>;
  title?: string;
  className?: string;
  size?: number;
  disabled?: boolean;
}

export default function IconButton({
  name,
  label,
  onClick,
  title,
  className,
  size = 15,
  disabled,
}: Props) {
  return (
    <button
      type="button"
      className={`icon-btn${className ? ` ${className}` : ""}`}
      aria-label={label}
      title={title}
      onClick={onClick}
      disabled={disabled}
    >
      <Icon name={name} size={size} />
    </button>
  );
}
