import { createContext, useCallback, useEffect, useRef, useState } from "react";
import { z } from "zod";
import { invoke } from "../ipc";
import { setUsbAccessSuspended } from "./state";
import { listen } from "./tauri";

const scope = z.enum(["device", "port"]);
const opaqueId = z.string().min(1).max(128);
const label = z.string().min(1).max(160);
/** Device classes the backend reports for one attached device. */
export const usbDeviceClasses = [
  "keyboard",
  "mouse",
  "keyboard_and_mouse",
  "hid_input",
  "storage",
  "printer",
  "hub",
  "network",
  "video",
  "audio",
  "mixed",
  "unknown",
] as const;
export type UsbDeviceClass = (typeof usbDeviceClasses)[number];

const deviceClassLabels: Record<UsbDeviceClass, string> = {
  keyboard: "Keyboard",
  mouse: "Mouse",
  keyboard_and_mouse: "Keyboard and mouse",
  hid_input: "HID input device",
  storage: "Storage device",
  printer: "Printer",
  hub: "USB hub",
  network: "Network adapter",
  video: "Video device",
  audio: "Audio device",
  mixed: "Mixed device",
  unknown: "USB device",
};

/** Human label for a device class. */
export function usbDeviceClassLabel(value: UsbDeviceClass): string {
  return deviceClassLabels[value] ?? "USB device";
}

const statusSchema = z.object({
  state: z.enum(["unsupported", "checking", "ready", "approval_required", "unavailable"]),
  revision: opaqueId,
  fault: z.enum(["monitor", "keystore", "inventory_limit"]).nullable(),
  incident_review_required: z.boolean(),
  pending: z.array(z.object({
    attachment_id: opaqueId,
    label,
    device_class: z.enum(usbDeviceClasses),
    remember_scope: scope.nullable(),
  })).max(128),
}).refine(({ state, fault, incident_review_required, pending }) => {
  if (new Set(pending.map(({ attachment_id }) => attachment_id)).size !== pending.length) return false;
  if (state === "approval_required") return fault === null && (incident_review_required || pending.length > 0);
  if (pending.length > 0) return false;
  return (state !== "ready" && state !== "unsupported") || (fault === null && !incident_review_required);
});

const trustSchema = z.array(z.object({ enrollment_id: opaqueId, scope, label }));
export type UsbGateStatus = z.infer<typeof statusSchema>;
export type UsbTrustEntry = z.infer<typeof trustSchema>[number];
export interface UsbApproval {
  revision: string;
  devices: { attachment_id: string; remember: boolean }[];
}

export function usbAdmissionOpen(status: UsbGateStatus | null | undefined): boolean {
  return status?.state === "ready" || status?.state === "unsupported";
}

export function isUsbGateError(error: unknown): boolean {
  if (typeof error !== "object" || error === null || !("code" in error)) return false;
  const { code } = error;
  return code === "usb_checking" || code === "usb_approval_required" ||
    code === "usb_snapshot_stale" || code === "usb_unavailable";
}

/**
 * One message per USB gate error code. The backend reports the exact stage
 * that failed; showing one generic "USB access changed" text hid the real
 * cause behind a retry loop.
 */
const usbGateErrorMessages: Record<string, string> = {
  usb_checking: "The USB connections are still being checked. Wait a moment, then enter your PIN again.",
  usb_approval_required: "The owner must review the USB connections before the shop can open.",
  usb_snapshot_stale: "The USB connections changed. Review the current list, then enter your PIN again.",
  usb_unavailable: "The app could not read the remembered USB approvals. Retry, or restart the app if this persists.",
};

/** The message for a USB gate error, or null when the error is not one. */
export function usbGateErrorMessage(error: unknown): string | null {
  if (typeof error !== "object" || error === null || !("code" in error)) return null;
  const code = String((error as { code: unknown }).code);
  return usbGateErrorMessages[code] ?? null;
}

async function readStatus(): Promise<UsbGateStatus | null> {
  try {
    const parsed = statusSchema.safeParse(await invoke<unknown>("cmd_usb_gate_status"));
    return parsed.success ? parsed.data : null;
  } catch {
    return null;
  }
}

export async function listUsbTrust(): Promise<UsbTrustEntry[]> {
  const parsed = trustSchema.safeParse(await invoke<unknown>("cmd_usb_trust_list"));
  if (!parsed.success) throw new Error("Could not read remembered USB devices.");
  return parsed.data;
}

export function revokeUsbTrust(enrollmentId: string, pin: string): Promise<void> {
  return invoke<void>("cmd_usb_trust_revoke", { enrollment_id: enrollmentId, owner_pin: pin });
}

export interface UsbGate {
  status: UsbGateStatus | null | undefined;
  current: () => UsbGateStatus | null | undefined;
  refresh: () => Promise<UsbGateStatus | null>;
  /** Observe future monitor publications, including cleanup, synchronously. */
  subscribe: (listener: UsbStatusListener) => () => void;
}

type UsbStatusListener = (status: UsbGate["status"]) => void;

export const UsbGateContext = createContext<UsbGate | null>(null);

export function useUsbGateMonitor(): UsbGate {
  const [status, setStatus] = useState<UsbGate["status"]>();
  const current = useRef<UsbGate["status"]>(undefined);
  const read = useRef<Promise<UsbGateStatus | null> | null>(null);
  const subscription = useRef<boolean | undefined>(undefined);
  const listeners = useRef(new Set<UsbStatusListener>());
  const subscribe = useCallback((listener: UsbStatusListener) => {
    listeners.current.add(listener);
    return () => { listeners.current.delete(listener); };
  }, []);
  const notify = useCallback((next: UsbGate["status"]) => {
    for (const listener of listeners.current) {
      try {
        listener(next);
      } catch {
        // An optional UI listener must not interrupt gate publication.
      }
    }
  }, []);
  const write = useCallback((next: UsbGate["status"]) => {
    current.current = next;
    setUsbAccessSuspended(!usbAdmissionOpen(next));
    setStatus(next);
    notify(next);
  }, [notify]);
  const refresh = useCallback((): Promise<UsbGateStatus | null> => {
    write(undefined);
    const request: Promise<UsbGateStatus | null> = readStatus().then((next) => {
      // A native event or Retry supersedes an older read, even if it resolves later.
      if (read.current !== request) return read.current;
      const verified = subscription.current || next?.state === "unsupported" ? next : null;
      write(verified);
      return verified;
    });
    read.current = request;
    return request;
  }, [write]);

  useEffect(() => {
    let disposed = false;
    let unlisten: (() => void) | undefined;
    write(undefined);
    void listen<unknown>("app://usb-gate-changed", () => {
      if (!disposed) void refresh();
    }).then((stop) => {
      if (disposed) {
        stop();
        return;
      }
      unlisten = stop;
      subscription.current = true;
      void refresh();
    }).catch(() => {
      if (disposed) return;
      subscription.current = false;
      void refresh();
    });
    return () => {
      disposed = true;
      subscription.current = undefined;
      read.current = null;
      current.current = undefined;
      setUsbAccessSuspended(false);
      notify(undefined);
      listeners.current.clear();
      unlisten?.();
    };
  }, [notify, refresh, write]);

  return { status, current: useCallback(() => current.current, []), refresh, subscribe };
}
