import { useCallback, useEffect, useMemo, useState } from "react";

import type { ProotStatus } from "../types";
import { api, errorMessage } from "./ipc";

export interface ProotController {
  status: ProotStatus | null;
  loading: boolean;
  busyId: string | null;
  error: string | null;
  refresh: () => Promise<void>;
  install: (id: string) => Promise<void>;
  remove: (id: string) => Promise<void>;
  clearError: () => void;
}

/**
 * Android-only PRoot environment catalog. The hook is created once at app
 * level so the settings page and the new-session setup card share the same
 * install/remove state.
 */
export function useProot(enabled: boolean): ProotController {
  const [status, setStatus] = useState<ProotStatus | null>(null);
  const [loading, setLoading] = useState(false);
  const [busyId, setBusyId] = useState<string | null>(null);
  const [error, setError] = useState<string | null>(null);

  const refresh = useCallback(async () => {
    if (!enabled) {
      setStatus(null);
      return;
    }
    setLoading(true);
    try {
      setStatus(await api.prootStatus());
      setError(null);
    } catch (err) {
      setError(errorMessage(err));
    } finally {
      setLoading(false);
    }
  }, [enabled]);

  useEffect(() => {
    refresh().catch(() => undefined);
  }, [refresh]);

  const install = useCallback(async (id: string) => {
    setBusyId(id);
    setError(null);
    try {
      setStatus(await api.installProotEnvironment(id));
    } catch (err) {
      setError(errorMessage(err));
    } finally {
      setBusyId(null);
    }
  }, []);

  const remove = useCallback(async (id: string) => {
    setBusyId(id);
    setError(null);
    try {
      setStatus(await api.removeProotEnvironment(id));
    } catch (err) {
      setError(errorMessage(err));
    } finally {
      setBusyId(null);
    }
  }, []);

  const clearError = useCallback(() => setError(null), []);

  return useMemo(
    () => ({
      status,
      loading,
      busyId,
      error,
      refresh,
      install,
      remove,
      clearError,
    }),
    [status, loading, busyId, error, refresh, install, remove, clearError],
  );
}
