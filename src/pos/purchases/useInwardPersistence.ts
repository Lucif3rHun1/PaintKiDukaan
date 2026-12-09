import { useCallback, useEffect, useLayoutEffect, useRef, useState } from "react";
import type { Draft } from "../../domain/types";
import { extractError } from "../../lib/extractError";
import { takeUiLease } from "../../lib/security/state";
import { deleteDraft, getDraft, saveDraft } from "../api";
import type { SaveStatus } from "../hooks/useAutosave";

const KEY = "purchase";
let queue = Promise.resolve();

export function useInwardPersistence(json: string | null, memoryRestored: boolean, paused: boolean) {
  const [draft, setDraft] = useState<Draft | null>(null);
  const [loading, setLoading] = useState(!memoryRestored);
  const [status, setStatus] = useState<SaveStatus>("idle");
  const [error, setError] = useState<string | null>(null);
  const [loadError, setLoadError] = useState<string | null>(null);
  const [attempt, setAttempt] = useState(0);
  const written = useRef<string | null>(memoryRestored ? json : null);
  const timer = useRef<number>(undefined);
  const mounted = useRef(false);
  useLayoutEffect(() => {
    mounted.current = true;
    return () => { mounted.current = false; };
  }, []);

  const enqueue = useCallback(<T,>(run: () => Promise<T>) => {
    const pending = queue.then(run);
    queue = pending.then(() => {}, () => {});
    return pending;
  }, []);
  const cancelScheduled = useCallback(() => window.clearTimeout(timer.current), []);

  useEffect(() => {
    if (memoryRestored) return;
    const live = takeUiLease();
    let mounted = true;
    setLoading(true);
    setLoadError(null);
    void getDraft(KEY).then((saved) => {
      if (!mounted || !live()) return;
      setDraft(saved);
      written.current = saved?.data_json ?? null;
      setStatus(saved ? "saved" : "idle");
    }, (e: unknown) => {
      if (mounted && live()) setLoadError(`Could not load draft: ${extractError(e)}`);
    }).finally(() => {
      if (mounted && live()) setLoading(false);
    });
    return () => { mounted = false; };
  }, [attempt, memoryRestored]);

  const persist = useCallback((run: (live: () => boolean) => Promise<{ saved?: Draft; payload: string }>) => {
    cancelScheduled();
    const live = takeUiLease();
    setStatus("saving");
    setError(null);
    const current = () => live() && mounted.current;
    return enqueue(() => {
      if (!current()) throw new Error("Draft was not saved in this session.");
      return run(current);
    }).then(({ saved, payload }) => {
      if (!live()) return;
      written.current = payload;
      if (saved != null) setDraft(saved);
      setStatus("saved");
      return saved;
    }, (e: unknown) => {
      if (live()) {
        setError(`Could not save draft: ${extractError(e)}`);
        setStatus("error");
      }
      throw e;
    });
  }, [cancelScheduled, enqueue]);

  const save = useCallback((payload: string, force = false) => persist(async () => ({
    saved: !force && written.current === payload ? undefined : await saveDraft(KEY, payload), payload,
  })), [persist]);

  function clearRejected(draftId: number) {
    return persist(async (live) => {
      const existing = await getDraft(KEY);
      if (!live()) throw new Error("Draft was not saved in this session.");
      if (existing?.id !== draftId) throw new Error("The rejected draft is no longer available.");
      const data: unknown = JSON.parse(existing.data_json);
      if (typeof data !== "object" || data === null || !("draftLines" in data)) {
        throw new Error("The rejected draft is unreadable.");
      }
      if (!("pendingReceipt" in data)) return { saved: existing, payload: existing.data_json };
      const { pendingReceipt, ...original } = data;
      const payload = JSON.stringify(original);
      const saved = await saveDraft(KEY, payload);
      if (saved.id !== draftId) throw new Error("The rejected draft changed during recovery.");
      return { saved, payload };
    });
  }

  useEffect(() => {
    if (paused || loading || loadError || json == null || json === written.current) return;
    setStatus("dirty");
    timer.current = window.setTimeout(() => { void save(json).catch(() => {}); }, 2000);
    return cancelScheduled;
  }, [cancelScheduled, json, loadError, loading, paused, save]);

  const remove = () => {
    const live = takeUiLease();
    cancelScheduled();
    setError(null);
    return enqueue(async () => {
      if (!live()) throw new Error("Draft was not deleted in this session.");
      await deleteDraft(KEY);
    }).then(() => {
      if (!live()) return;
      written.current = null;
      setDraft(null);
      setStatus("idle");
    }, (e: unknown) => {
      if (live()) {
        setError(`Could not delete draft: ${extractError(e)}`);
        setStatus("error");
      }
      throw e;
    });
  };
  function consumed() {
    cancelScheduled();
    written.current = null;
    setDraft(null);
    setStatus("idle");
    setError(null);
  }
  return { draft, loading, status, error, loadError, retryLoad: () => setAttempt((n) => n + 1), save, remove, consumed, clearRejected };
}
