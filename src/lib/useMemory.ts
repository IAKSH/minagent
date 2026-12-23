import { useCallback, useEffect, useMemo, useState } from "react";

import type { MemoryConfig, MemoryIndexScope, MemoryStatus } from "../types";
import { api, listenAgentEvents } from "./ipc";

export interface MemoryController {
  status: MemoryStatus | null;
  loading: boolean;
  busy: boolean;
  refresh: () => Promise<void>;
  test: (config: MemoryConfig) => Promise<number>;
  indexWorkspace: (workspace?: string | null) => Promise<void>;
  rebuild: (scope: MemoryIndexScope, workspace?: string | null) => Promise<void>;
  clear: (scope: MemoryIndexScope, workspace?: string | null) => Promise<void>;
}

export function useMemory(): MemoryController {
  const [status, setStatus] = useState<MemoryStatus | null>(null);
  const [loading, setLoading] = useState(false);

  const refresh = useCallback(async () => {
    setLoading(true);
    try {
      setStatus(await api.getMemoryStatus());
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
      if (event.type !== "memory_status_changed") return;
      setStatus(event.status);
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

  const test = useCallback(async (config: MemoryConfig) => {
    return api.testMemoryEmbedding(config);
  }, []);

  const indexWorkspace = useCallback(
    async (workspace?: string | null) => {
      await api.indexMemoryWorkspace(workspace);
      await refresh();
    },
    [refresh],
  );

  const rebuild = useCallback(
    async (scope: MemoryIndexScope, workspace?: string | null) => {
      await api.rebuildMemoryIndex(scope, workspace);
      await refresh();
    },
    [refresh],
  );

  const clear = useCallback(
    async (scope: MemoryIndexScope, workspace?: string | null) => {
      await api.clearMemoryIndex(scope, workspace);
      await refresh();
    },
    [refresh],
  );

  const busy = Boolean(status?.active_job);
  return useMemo(
    () => ({
      status,
      loading,
      busy,
      refresh,
      test,
      indexWorkspace,
      rebuild,
      clear,
    }),
    [status, loading, busy, refresh, test, indexWorkspace, rebuild, clear],
  );
}
