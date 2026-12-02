import { useCallback, useRef, useState } from "react";

/**
 * Dirty guard for dialog-hosted forms (customer/item/formula create dialogs).
 * The form itself has no draft to restore, so the guard offers Discard
 * (danger) + Cancel only — never Save as Draft, never a stacked overlay.
 *
 * Usage: wrap the form in `<div onChange={guard.markDirty}>`, route every
 * close (X, backdrop, Esc, Cancel button) through
 * `guard.requestClose(close)`, and render one UnsavedChangesModal:
 *
 *   <UnsavedChangesModal
 *     open={guard.guardOpen}
 *     onDiscard={guard.discardAndClose}
 *     onCancel={guard.keepEditing}
 *   />
 */
export function useUnsavedCloseGuard() {
  const [dirty, setDirty] = useState(false);
  const [guardOpen, setGuardOpen] = useState(false);
  const pendingClose = useRef<() => void>(() => {});

  const markDirty = useCallback(() => setDirty(true), []);
  const clearDirty = useCallback(() => setDirty(false), []);

  const requestClose = useCallback(
    (close: () => void) => {
      if (dirty) {
        pendingClose.current = close;
        setGuardOpen(true);
      } else {
        close();
      }
    },
    [dirty],
  );

  const discardAndClose = useCallback(() => {
    setGuardOpen(false);
    setDirty(false);
    pendingClose.current();
  }, []);

  const keepEditing = useCallback(() => {
    setGuardOpen(false);
  }, []);

  return { dirty, markDirty, clearDirty, requestClose, guardOpen, discardAndClose, keepEditing };
}
