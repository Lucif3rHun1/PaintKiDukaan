import { useSyncExternalStore } from "react";

export type ToastVariant = "success" | "error" | "info" | "warning";

export interface Toast {
  readonly id: string;
  readonly variant: ToastVariant;
  readonly message: string;
  /** Optional hash route the Toaster renders as an "Open" link. */
  readonly href?: string;
  readonly exiting: boolean;
}

/** A toast body that may carry a link, e.g. to the record that was just saved. */
export type ToastMessage = string | { message: string; href: string };

// External store
let listeners: (() => void)[] = [];
let toasts: Toast[] = [];

function emit() {
  listeners.forEach((l) => l());
}

function subscribe(listener: () => void) {
  listeners = [...listeners, listener];
  return () => {
    listeners = listeners.filter((l) => l !== listener);
  };
}

function getSnapshot() {
  return toasts;
}

// ponytail: cap at 8 to prevent unbounded growth on error loops
const MAX_TOASTS = 8;
const AUTO_DISMISS_MS = 4000;
const EXIT_DURATION_MS = 120;

function removeToast(id: string) {
  const target = toasts.find((t) => t.id === id);
  if (!target || target.exiting) return;

  toasts = toasts.map((t) => (t.id === id ? { ...t, exiting: true } : t));
  emit();
  setTimeout(() => {
    toasts = toasts.filter((t) => t.id !== id);
    emit();
  }, EXIT_DURATION_MS);
}

function addToast(variant: ToastVariant, message: string, href?: string) {
  const id = crypto.randomUUID();
  const next = [...toasts, { id, variant, message, href, exiting: false }];
  if (next.length > MAX_TOASTS) next.splice(0, next.length - MAX_TOASTS);
  toasts = next;
  emit();
  // Errors stay until dismissed. Four seconds is not enough for a cashier
  // mid-bill to read one, and the only in-app log viewer that could recover
  // the text afterwards is owner-gated. Toaster renders a Dismiss button on
  // every toast, so a sticky one is still one click away.
  if (variant !== "error") {
    setTimeout(() => {
      removeToast(id);
    }, AUTO_DISMISS_MS);
  }
}

export const toast = {
  success: (msg: ToastMessage, _description?: string) =>
    typeof msg === "string" ? addToast("success", msg) : addToast("success", msg.message, msg.href),
  error: (msg: string, _description?: string) => addToast("error", msg),
  info: (msg: string, _description?: string) => addToast("info", msg),
  warning: (msg: string, _description?: string) => addToast("warning", msg),
  promise: <T>(
    p: Promise<T>,
    msgs: {
      loading: string;
      success: ToastMessage | ((value: T) => ToastMessage);
      error: string | ((error: unknown) => string);
    },
  ): Promise<T> => {
    const loadingId = crypto.randomUUID();
    toasts = [
      ...toasts,
      { id: loadingId, variant: "info", message: msgs.loading, exiting: false },
    ];
    emit();
    return p
      .then((v) => {
        removeToast(loadingId);
        const res = typeof msgs.success === "function" ? msgs.success(v) : msgs.success;
        if (typeof res === "string") addToast("success", res);
        else addToast("success", res.message, res.href);
        return v;
      })
      .catch((e) => {
        removeToast(loadingId);
        const msg = typeof msgs.error === "function" ? msgs.error(e) : msgs.error;
        addToast("error", msg);
        throw e;
      });
  },
  dismiss: removeToast,
  clear: () => {
    toasts = [];
    emit();
  },
};

// React hooks for Toaster component
export function useToasts(): Toast[] {
  return useSyncExternalStore(subscribe, getSnapshot, getSnapshot);
}
