/**
 * Safe Tauri invoke wrapper with correlation ID generation.
 *
 * Every invoke call generates a unique correlation ID that is:
 * 1. Attached to the args as `_cid` for backend tracing (ignored by commands).
 * 2. Included in any error forwarding to `log_frontend`.
 *
 * Design choice: correlation IDs are injected as a reserved `_cid` key in the
 * invoke args. Tauri commands ignore unknown keys (serde `deny_unknown_fields`
 * is NOT enabled on any command), so this is a non-breaking additive change.
 */

import { listen as tauriListen, type Event, type UnlistenFn } from "@tauri-apps/api/event";
import { isUsbAccessSuspended, takeUiLease, type Session, useSecurity } from "./state";
import { ACL } from "./acl.generated";

let cidCounter = 0;
const IPC_ERROR_CODES = new Set([
  "db", "not_found", "validation", "conflict", "unauthorized", "wrong_pin",
  "wrong_recovery_passphrase", "too_many_attempts", "forbidden", "internal", "crypto",
  "no_keywrap", "no_db", "not_unlocked", "invalid_pin_format", "usb_checking",
  "usb_approval_required", "usb_snapshot_stale", "usb_unavailable", "locked_out",
  "wiped", "path_traversal", "log_injection", "io", "cleanup_failed",
]);

function generateCorrelationId(): string {
  cidCounter = (cidCounter + 1) & 0xffff;
  const ts = Date.now().toString(36);
  const rand = Math.random().toString(36).slice(2, 8);
  return `${ts}-${rand}-${cidCounter.toString(16).padStart(4, "0")}`;
}

export async function tauriInvoke<T>(cmd: string, args?: Record<string, unknown>): Promise<T> {
  const role = Object.hasOwn(ACL, cmd) ? ACL[cmd as keyof typeof ACL] : undefined;
  if (isUsbAccessSuspended() && role && role !== "public"
      && cmd !== "unlock" && cmd !== "lock" && cmd !== "cmd_quit_app") {
    throw { code: "usb_checking", message: "USB access is paused. Check the USB status before continuing." };
  }
  const internals = (window as unknown as Record<string, unknown>)["__TAURI_INTERNALS__"] as
    | { invoke: (cmd: string, args: unknown, options?: unknown) => Promise<T> }
    | undefined;

  if (!internals?.invoke) {
    throw new Error(
      "Tauri IPC bridge not available. Make sure you are running inside the Tauri desktop app (npm run tauri dev), not a browser.",
    );
  }

  const cid = generateCorrelationId();
  const argsWithCid = { ...(args ?? {}), _cid: cid };
  const sourceSession = useSecurity.getState().session;
  const live = takeUiLease();

  try {
    return await internals.invoke(cmd, argsWithCid, undefined);
  } catch (e) {
    if (!live()) throw e;
    // Rejection details can contain customer data. The original goes only to the caller.
    if (cmd !== "log_frontend") {
      const code = typeof e === "object" && e !== null && "code" in e ? e.code : undefined;
      const normalized = typeof code === "string" && IPC_ERROR_CODES.has(code) ? code : "internal";
      internals.invoke("log_frontend", {
        level: "error",
        message: `[IPC:ERR] cmd=${role ? cmd : "unknown"} cid=${cid} code=${normalized}`,
        correlation_id: cid,
      }).catch(() => undefined);
    }
    lockIfSessionGone(e, sourceSession);
    throw e;
  }
}

/** Backend messages meaning its session ended under an unlocked UI (idle timeout, e.g. while
 *  the Mac slept) or its database is locked. "denied: insufficient role" is not one of them. */
const SESSION_GONE = /session expired|denied: no session|no user signed in|please unlock first/;

/** Show the lock screen once instead of a denial on every page and query. */
function lockIfSessionGone(e: unknown, sourceSession: Session): void {
  const message = typeof e === "object" && e !== null ? (e as { message?: unknown }).message : e;
  const security = useSecurity.getState();
  if (security.phase !== "unlocked" || security.session !== sourceSession || !SESSION_GONE.test(String(message))) return;
  security.setLocked(true);
}

export { generateCorrelationId };

/**
 * Typed wrapper around the Tauri event listener. The payload type is inferred
 * from the event name at the call site so plugin events (DownloadProgress,
 * UpdateAvailable, etc.) are consumed with the correct shape.
 */
export function listen<T>(
  eventName: string,
  handler: (payload: T) => void,
): Promise<UnlistenFn> {
  return tauriListen(eventName, (event: Event<T>) => handler(event.payload));
}
