import { useCallback, useEffect, useRef, useState, type RefObject } from "react";
import { saveDraft, getDraft, deleteDraft } from "../api";
import type { Draft } from "../../domain/types";
import { toast } from "../../lib/feedback/toast";
import { extractError } from "../../lib/extractError";
import { takeUiLease } from "../../lib/security/state";
import type { WriteIntent } from "../../lib/useWriteIntent";

export type SaveStatus = "idle" | "dirty" | "saving" | "saved" | "error";

interface UseAutosaveReturn {
  draft: Draft | null;
  loading: boolean;
  status: SaveStatus;
  saveNow: (value?: unknown) => Promise<void>;
  resetDraft: () => Promise<void>;
}

const isEmptyData = (data: unknown): boolean => {
  if (data === null || data === undefined) return true;
  if (Array.isArray(data)) return data.length === 0;
  if (typeof data === "object") return Object.keys(data as Record<string, unknown>).length === 0;
  return false;
};

export function useAutosave(
  formType: string, data: unknown, memoryRestored = false, intent?: RefObject<WriteIntent | undefined>,
): UseAutosaveReturn {
  const [draft, setDraft] = useState<Draft | null>(null);
  const [loading, setLoading] = useState(!memoryRestored);
  const [status, setStatus] = useState<SaveStatus>("idle");
  const timer = useRef<ReturnType<typeof setTimeout> | null>(null);
  const inFlight = useRef<Promise<unknown> | null>(null);
  const isInitialMount = useRef(true);
  const isRestoring = useRef(false);
  const memoryBaseline = useRef(memoryRestored ? data : undefined);

  // A delayed draft must never overwrite the request ID saved before submission.
  const enqueue = useCallback(<T,>(run: () => Promise<T>) => {
    const next = inFlight.current ? inFlight.current.then(run, run) : run();
    inFlight.current = next;
    const done = () => { if (inFlight.current === next) inFlight.current = null; };
    void next.then(done, done);
    return next;
  }, []);

  const persist = useCallback((value: unknown) => {
    const live = takeUiLease();
    const json = JSON.stringify(intent?.current ? { ...value as object, intent: intent.current } : value);
    return enqueue(async () => {
      if (!live()) throw new Error("Draft was not saved in this session.");
      return saveDraft(formType, json);
    });
  }, [enqueue, formType, intent]);

  const saveNow = useCallback(async (value: unknown = data) => {
    if (isEmptyData(value)) return;
    if (timer.current) clearTimeout(timer.current);
    const live = takeUiLease();
    setStatus("saving");
    try {
      const saved = await persist(value);
      if (live()) {
        setDraft(saved);
        setStatus("saved");
      }
    } catch (e) {
      if (live()) setStatus("error");
      throw e;
    }
  }, [data, persist]);

  // Load existing draft on mount
  useEffect(() => {
    if (memoryRestored) return;
    let cancelled = false;
    const live = takeUiLease();
    setLoading(true);

    getDraft(formType)
      .then((existingDraft) => {
        if (!cancelled && live()) {
          setDraft(existingDraft);
          setStatus(existingDraft ? "saved" : "idle");
          setLoading(false);
          if (existingDraft) isRestoring.current = true;
        }
      })
      .catch(() => {
        if (!cancelled && live()) {
          setLoading(false);
        }
      });

    return () => {
      cancelled = true;
    };
  }, [formType, memoryRestored]);

  // Auto-save on data change
  useEffect(() => {
    let cancelled = false;
    const live = takeUiLease();
    if (isInitialMount.current) {
      isInitialMount.current = false;
      return;
    }

    if (data === memoryBaseline.current || isEmptyData(data)) return;

    // Skip dirty marking when the data change is from draft restoration
    if (isRestoring.current) {
      isRestoring.current = false;
      return;
    }

    if (timer.current) clearTimeout(timer.current);

    setStatus("dirty");

    timer.current = setTimeout(() => {
      if (!live()) return;
      setStatus("saving");
      void persist(data)
        .then((saved) => {
          if (!cancelled && live()) {
            setDraft(saved);
            setStatus("saved");
          }
        })
        .catch((e) => {
          if (!cancelled && live()) {
            setStatus("error");
            toast.error(extractError(e));
          }
        });
    }, 2000);

    return () => {
      cancelled = true;
      if (timer.current) clearTimeout(timer.current);
    };
  }, [formType, data, persist]);

  // Reset draft: cancel pending save, delete from DB and clear local state
  const resetDraft = useCallback(async () => {
    const live = takeUiLease();
    if (timer.current) clearTimeout(timer.current);
    if (intent) intent.current = undefined;
    try {
      await enqueue(async () => {
        if (live()) await deleteDraft(formType);
      });
    } catch {
      // ignore — best effort
    }
    if (live()) {
      setDraft(null);
      setStatus("idle");
    }
  }, [enqueue, formType, intent]);

  return { draft, loading, status, saveNow, resetDraft };
}
