import type { ProotEnvironmentInfo, SessionEnvironment } from "../types";

export function environmentKey(environment: SessionEnvironment): string {
  return environment.kind === "proot"
    ? `proot:${environment.id}`
    : "native";
}

export function environmentLabel(
  environment: SessionEnvironment,
  environments?: ProotEnvironmentInfo[] | null,
): string {
  if (environment.kind === "native") return "Android 原生";
  const name = environments?.find((item) => item.id === environment.id)?.name;
  return `PRoot · ${name ?? environment.id}`;
}
