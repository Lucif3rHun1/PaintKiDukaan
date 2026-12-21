import { type RefObject, useContext, useLayoutEffect, useRef } from "react";

import { listen } from "@tauri-apps/api/event";
import { ipc } from "../../shell/lib/ipc";
import { canDo } from "../security/acl";
import { isUsbAccessSuspended, takeUiLease, useSecurity } from "../security/state";
import { UsbGateContext, usbAdmissionOpen } from "../security/usb";

export interface ScanEventPayload {
  barcode: string;
  ts: number;
  terminator?: string;
}

export interface UseBarcodeScanOptions {
  /**
   * Called for every scan emitted by the Rust hook. The Rust hook reads
   * `scanner_min_length` and `scanner_avg_ms_per_char` from settings on every
   * keystroke, so timing-tuning happens in the Settings → Scanner panel
   * without restarting the hook.
   *
   * IMPORTANT: This callback may fire from a Tauri event handler. Keep it
   * pure or wrap state updates in `queueMicrotask`/`flushSync` as needed.
   */
  onScan: (barcode: string, ts: number, current: () => boolean) => void;
  inputRef: RefObject<HTMLInputElement | null>;
  /**
   * Optional filter — return false to ignore the event. Useful to drop
   * scans that arrive while the wrong page is mounted.
   */
  enabled?: boolean;
}

// The native hook has one target for the entire window. Serialize handoffs,
// including cleanup of a target whose activation is still in flight.
let targetWrites = Promise.resolve();
let owner: symbol | null = null;

function visible(element: Element): boolean {
  if (element.closest('[hidden], [inert], [aria-hidden="true"], dialog:not([open]), .hidden, .invisible')) return false;
  if (element.checkVisibility) return element.checkVisibility({ checkVisibilityCSS: true, checkOpacity: true });
  for (let node: Element | null = element; node; node = node.parentElement) {
    const style = getComputedStyle(node);
    if (style.display === "none" || style.visibility === "hidden" || style.opacity === "0") return false;
  }
  return true;
}

function ownsFocus(input: HTMLInputElement): boolean {
  if (!document.hasFocus() || document.hidden || !input.isConnected || input.matches(":disabled") || input.readOnly) return false;
  const focus = document.activeElement;
  if (focus !== input) {
    if (focus !== document.body || document.body.isContentEditable) return false;
    for (const other of document.querySelectorAll('input[data-scan-enabled="true"]')) {
      if (other !== input && visible(other)) return false;
    }
  }
  if (!visible(input)) return false;
  for (const dialog of document.querySelectorAll('dialog[open], [role="dialog"], [role="alertdialog"], [aria-modal="true"]')) {
    if (!dialog.contains(input) && (dialog.matches("dialog[open]") || visible(dialog))) return false;
  }
  return true;
}

/**
 * Listens to the Tauri "barcode:scan" event emitted by `src-tauri/src/scan.rs`.
 *
 * On macOS dev the Rust hook is disabled (see `lib.rs` — TSMGetInputSourceProperty
 * dispatch_assert_queue crash). To test scanner integration on macOS, expose the
 * page and use the manual "Simulate scan" button in Settings → Scanner which
 * calls the same event path via the dev bridge.
 *
 * On Windows, plug in a USB HID keyboard-wedge scanner — no driver required.
 * The hook buffers keystrokes based on `scanner_min_length` /
 * `scanner_avg_ms_per_char` and emits a single event per scan.
 */
export function useBarcodeScan({ inputRef, onScan, enabled = true }: UseBarcodeScanOptions): void {
  const cbRef = useRef(onScan);
  useLayoutEffect(() => { cbRef.current = onScan; });
  const gate = useContext(UsbGateContext);
  const session = useSecurity(({ phase, session }) =>
    phase === "unlocked" && !session.locked && canDo(session.user?.role, "set_scan_target") ? session : null);
  const subscribe = gate?.subscribe;
  const currentStatus = gate?.current;

  useLayoutEffect(() => {
    const input = inputRef.current;
    if (!enabled || !input || !session) return;
    const live = takeUiLease();
    let disposed = false;
    let stop: (() => void) | undefined;
    let claim: symbol | null = null;
    let armedAt: number | null = null;
    const eligible = () => !disposed && live() && !isUsbAccessSuspended()
      && (!currentStatus || usbAdmissionOpen(currentStatus())) && ownsFocus(input);

    function sync() {
      if (!stop) return;
      if (!eligible()) {
        if (claim && owner === claim) {
          owner = null;
          targetWrites = targetWrites.then(() => ipc.setScanTarget("")).catch(() => {});
        }
        claim = null;
        armedAt = null;
        return;
      }
      if (claim) return;
      const token = Symbol();
      claim = owner = token;
      targetWrites = targetWrites.then(async () => {
        if (owner !== token || !eligible()) return;
        await ipc.setScanTarget("sales");
        if (owner === token && eligible()) armedAt = Date.now();
      }).catch(() => {});
    }

    void listen<ScanEventPayload>("barcode:scan", ({ payload }) => {
      const token = claim;
      const current = () => token !== null && owner === token && eligible();
      if (armedAt === null || !current() || typeof payload?.barcode !== "string"
          || !Number.isFinite(payload.ts) || payload.ts < armedAt) return;
      cbRef.current(payload.barcode, payload.ts, current);
    }).then((unlisten) => {
      if (disposed) return unlisten();
      stop = unlisten;
      sync();
    }).catch(() => {});

    const unsubscribe = subscribe?.(sync);
    const observer = new MutationObserver(sync);
    observer.observe(document.body, {
      subtree: true, childList: true,
      attributeFilter: ["open", "hidden", "inert", "aria-hidden", "aria-modal", "role", "disabled", "readonly",
        "data-scan-enabled", "contenteditable", "style", "class"],
    });
    const afterFocusOut = () => queueMicrotask(sync);
    document.addEventListener("focusin", sync);
    document.addEventListener("focusout", afterFocusOut);
    document.addEventListener("visibilitychange", sync);
    document.addEventListener("transitionend", sync);
    window.addEventListener("focus", sync);
    window.addEventListener("blur", sync);
    return () => {
      disposed = true;
      sync();
      unsubscribe?.();
      observer.disconnect();
      document.removeEventListener("focusin", sync);
      document.removeEventListener("focusout", afterFocusOut);
      document.removeEventListener("visibilitychange", sync);
      document.removeEventListener("transitionend", sync);
      window.removeEventListener("focus", sync);
      window.removeEventListener("blur", sync);
      stop?.();
    };
  }, [enabled, inputRef, session, currentStatus, subscribe]);
}
