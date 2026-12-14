import { useCallback, useEffect, useMemo, useState } from "react";

import type { McpServerConfig, McpServerInfo } from "../types";
import { api, listenAgentEvents } from "./ipc";

export interface McpController {
  servers: McpServerInfo[];
  loading: boolean;
  refresh: () => Promise<void>;
  reload: () => Promise<void>;
  save: (server: McpServerConfig) => Promise<void>;
  remove: (serverId: string) => Promise<void>;
  setEnabled: (serverId: string, enabled: boolean) => Promise<void>;
}

export function useMcp(): McpController {
  const [servers, setServers] = useState<McpServerInfo[]>([]);
  const [loading, setLoading] = useState(false);

  const refresh = useCallback(async () => {
    setLoading(true);
    try {
      setServers(await api.listMcpServers());
    } finally {
      setLoading(false);
    }
  }, []);

  useEffect(() => {
    refresh().catch(() => undefined);
  }, [refresh]);

  useEffect(() => {
    let unlisten: (() => void) | null = null;
    let disposed = false;
    listenAgentEvents((event) => {
      if (event.type !== "mcp_status_changed") return;
      setServers((prev) =>
        prev.map((server) =>
          server.id === event.server_id
            ? {
                ...server,
                status: event.status,
                error: event.error ?? null,
              }
            : server,
        ),
      );
      if (event.status === "ready") {
        api
          .listMcpServers()
          .then(setServers)
          .catch(() => undefined);
      }
    })
      .then((fn) => {
        if (disposed) {
          fn();
        } else {
          unlisten = fn;
        }
      })
      .catch(() => undefined);
    return () => {
      disposed = true;
      unlisten?.();
    };
  }, []);

  const save = useCallback(async (server: McpServerConfig) => {
    setServers(await api.saveMcpServer(server));
  }, []);

  const remove = useCallback(async (serverId: string) => {
    setServers(await api.deleteMcpServer(serverId));
  }, []);

  const setEnabled = useCallback(async (serverId: string, enabled: boolean) => {
    setServers(await api.setMcpEnabled(serverId, enabled));
  }, []);

  const reload = useCallback(async () => {
    setLoading(true);
    try {
      setServers(await api.refreshMcpServers());
    } finally {
      setLoading(false);
    }
  }, []);

  return useMemo(
    () => ({ servers, loading, refresh, reload, save, remove, setEnabled }),
    [servers, loading, refresh, reload, save, remove, setEnabled],
  );
}

