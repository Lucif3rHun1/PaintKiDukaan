import { createContext, useCallback, useEffect, useRef, useState } from "react";
import { z } from "zod";
import { invoke } from "../ipc";
import { setUsbAccessSuspended } from "./state";
import { listen } from "./tauri";

const scope = z.enum(["device", "port"]);
const opaqueId = z.string().min(1).max(128);
const label = z.string().min(1).max(160);
const statusSchema = z.object({
  state: z.enum(["unsupported", "checking", "ready", "approval_required", "unavailable"]),
  revision: opaqueId,
  fault: z.enum(["monitor", "keystore", "inventory_limit"]).nullable(),
  incident_review_required: z.boolean(),
  pending: z.array(z.object({
    attachment_id: opaqueId,
    label,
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
}

export const UsbGateContext = createContext<UsbGate | null>(null);

export function useUsbGateMonitor(): UsbGate {
  const [status, setStatus] = useState<UsbGate["status"]>();
  const current = useRef<UsbGate["status"]>(undefined);
  const read = useRef<Promise<UsbGateStatus | null> | null>(null);
  const subscription = useRef<boolean | undefined>(undefined);
  const write = useCallback((next: UsbGate["status"]) => {
    current.current = next;
    setUsbAccessSuspended(!usbAdmissionOpen(next));
    setStatus(next);
  }, []);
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
      unlisten?.();
      subscription.current = undefined;
      read.current = null;
      setUsbAccessSuspended(false);
    };
  }, [refresh, write]);

  return { status, current: useCallback(() => current.current, []), refresh };
}
