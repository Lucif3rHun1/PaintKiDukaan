import { useCallback, useEffect, useRef, useState } from "react";

// ── Module-level dirty counter for cross-component nav guards ──
// ponytail: counter instead of boolean — multiple forms can be dirty simultaneously
let _dirtyCount = 0;

export function isAnyFormDirty(): boolean {
  return _dirtyCount > 0;
}

/** Last-resort clear for nav targets no page owns. Pages that register a
 *  discard action reset their own flag; this only covers the fallback path. */
export function resetAllFormsDirty(): void {
  _dirtyCount = 0;
}

// ── Nav-guard actions ──
// The app-wide guard (App.tsx) cannot save a page's draft itself, so the
// mounted dirty page registers its save/discard cores here. Omit saveDraft
// when nothing could restore the draft (edits, master forms): the guard then
// offers Discard + Cancel only.
export interface DirtyNavGuardActions {
  saveDraft?: () => Promise<void>;
  discard: () => Promise<void>;
}

let _guardActions: DirtyNavGuardActions | null = null;

export function setNavGuardActions(actions: DirtyNavGuardActions | null): void {
  _guardActions = actions;
}

export function getNavGuardActions(): DirtyNavGuardActions | null {
  return _guardActions;
}

// ── Hook ──────────────────────────────────────────────────────
interface UseDirtyFormReturn {
  isDirty: boolean;
  markDirty: () => void;
  resetDirty: () => void;
}

export function useDirtyForm(): UseDirtyFormReturn {
  const isDirty = useRef(false);
  const [dirty, setDirty] = useState(false);

  const markDirty = useCallback(() => {
    if (!isDirty.current) {
      isDirty.current = true;
      setDirty(true);
      _dirtyCount++;
    }
  }, []);

  const resetDirty = useCallback(() => {
    if (isDirty.current) {
      isDirty.current = false;
      setDirty(false);
      _dirtyCount = Math.max(0, _dirtyCount - 1);
    }
  }, []);

  useEffect(() => {
    const handler = (e: BeforeUnloadEvent) => {
      if (isDirty.current) {
        e.preventDefault();
        e.returnValue = "";
      }
    };
    window.addEventListener("beforeunload", handler);
    return () => {
      window.removeEventListener("beforeunload", handler);
      // Decrement module-level counter on unmount
      if (isDirty.current) {
        isDirty.current = false;
        _dirtyCount = Math.max(0, _dirtyCount - 1);
      }
    };
  }, []);

  return { isDirty: dirty, markDirty, resetDirty };
}
