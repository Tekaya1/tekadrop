import { useCallback, useEffect, useState } from "react";
import { errorCode } from "@/services/engine";
import { useApp, type Topic } from "@/stores/app";
import type { ErrorCode } from "@/types";

interface Result<T> {
  data: T | undefined;
  error: ErrorCode | undefined;
  reload: () => void;
}

/**
 * Loads data and loads it again when its topic changes or `key` changes.
 * The previous data stays visible meanwhile, and a late answer to an older
 * question is ignored.
 */
export function useEngine<T>(topic: Topic, load: () => Promise<T>, key = ""): Result<T> {
  const version = useApp((s) => s.versions[topic]);
  const [tries, setTries] = useState(0);
  const [state, setState] = useState<{ data?: T; error?: ErrorCode }>({});

  useEffect(() => {
    let current = true;
    load().then(
      (data) => current && setState({ data }),
      (error: unknown) => current && setState({ error: errorCode(error) }),
    );
    return () => {
      current = false;
    };
    // `load` is a new function on each render; `key` says when it differs.
  }, [topic, version, tries, key]);

  return { data: state.data, error: state.error, reload: useCallback(() => setTries((n) => n + 1), []) };
}
