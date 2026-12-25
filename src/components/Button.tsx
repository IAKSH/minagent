import type { ComponentProps } from "react";

interface Props extends Omit<ComponentProps<"button">, "className"> {
  primary?: boolean;
  size?: "sm";
  className?: string;
}

export default function Button({
  primary = false,
  size,
  className,
  type = "button",
  ...props
}: Props) {
  const classes = [
    "btn",
    primary && "btn-primary",
    size === "sm" && "btn-sm",
    className,
  ]
    .filter(Boolean)
    .join(" ");
  return <button type={type} className={classes} {...props} />;
}
