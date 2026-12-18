/**
 * Typed wrappers around the Tauri `invoke` IPC bridge.
 *
 * Each command listed here corresponds to a `#[tauri::command]` in the Rust
 * shell. Types are kept loose (primitives) on purpose so adding fields does
 * not cascade through the frontend.
 *
 * NOTE: This file deliberately does NOT export `invoke`. Slice-D commands
 * route through the unified `invoke` from `../../lib/ipc` for correlation
 * IDs, error forwarding, and AppError typing. Consumers needing raw `invoke`
 * import it directly from `@/lib/ipc` (or `../../lib/ipc`).
 */
import { Channel } from "@tauri-apps/api/core";
import { invoke } from "../../lib/ipc";
import { tauriInvoke } from "../../lib/security/tauri";
import type { Bootstrap } from "../../lib/types";
import type { SecurityPolicy, UpdateAttempt, UpdateProgress, UpdatePromptKind } from "../../domain/types";
import type { NewPrinterInput, PrinterRecord, DiscoveredPrinter } from "../routes/settings/printing-types";
export type { DiscoveredPrinter };

export type Role = "owner" | "cashier" | "stocker";

export interface User {
  id: number;
  name: string;
  role: Role;
  is_active: boolean;
}

export interface Session {
  user: User | null;
  locked: boolean;
}

export type { Bootstrap };

export type ScanTarget = "sales" | "inward" | "stocktake" | "locked" | null;

export interface BackupTarget {
  id: string;
  label: string;
  kind: string;
  path: string;
  available: boolean;
}

export interface BackupMetadata {
  envelope_path: string;
  size_bytes: number;
  created_at_unix_ms: number;
  argon2_m_cost_kib: number;
  argon2_t_cost: number;
  argon2_p_cost: number;
  plaintext_db_len: number;
  ciphertext_sha256_hex: string;
}

export interface TestRestoreResult {
  ok: boolean;
  db_quick_check: string;
  checked_at_unix_ms: number;
  message: string;
}

export interface MasterHealth {
  checked_at: string;
  overall: "ok" | "warn" | "fail" | "error" | string;
  app: {
    version: string;
    webview2: string;
    sqlcipher: string;
    last_backup: string;
    last_test_restore: string;
    tray_status: string;
  };
  system: {
    bitlocker_c_drive: string;
    disk_free_gb: number;
    sleep_prevented: boolean;
    auto_lock_policy: string;
  };
  data: {
    db_integrity: string;
    rows_count: { sales: number; items: number; customers: number };
    backup_age_hours: number;
  };
  network: {
    mdns_active: boolean;
    lan_ip: string;
    connected_devices: number;
  };
  ops: {
    day_close_age_hours: number | null;
    low_stock_count: number | null;
    pending_sales: number | null;
  };
}

export interface Device {
  id: string;
  name: string;
  role: string;
  enrolled_at_unix_ms: number;
  is_active: boolean;
}

export interface LogEntry {
  timestamp: string;
  level: string;
  message: string;
}

export interface BackupStatus {
  last_backup_unix_ms: number | null;
  last_test_restore_unix_ms: number | null;
  backup_age_hours: number;
  targets: BackupTarget[];
  interval_hours: number;
  retention_count: number;
  is_due: boolean;
  last_backup_portable: boolean | null;
}

export const cmdUpdateCheck = (preserveOfferId?: string) =>
  invoke<UpdatePromptKind>("cmd_update_check", preserveOfferId ? { preserve_offer_id: preserveOfferId } : undefined);
export const cmdUpdateApply = ({ offerId, mode, quitGeneration }: UpdateAttempt, operationId: string, onProgress: (progress: UpdateProgress) => void) => {
  const progress = new Channel<UpdateProgress>(onProgress);
  return invoke<{ kind: "cancelled" }>("cmd_update_apply", {
    offer_id: offerId,
    operation_id: operationId,
    mode,
    quit_generation: quitGeneration,
    progress,
  }).finally(() => { progress.onmessage = () => {}; });
};
export const cmdUpdateCancel = (operationId: string) => invoke<void>("cmd_update_cancel", { operation_id: operationId });
export const cmdCurrentTarget = () => invoke<string>("cmd_current_target");
export const cmdQuitApp = (quitGeneration: string) => invoke<void>("cmd_quit_app", { quit_generation: quitGeneration });

/** Bounds for the safety-settings timeout slider; also the bounds a stored value must satisfy. */
const SECURITY_POLICY_TIMEOUT_MIN = 1;
const SECURITY_POLICY_TIMEOUT_MAX = 30;

/**
 * Fail-safe defaults for the safety policy: automatic deletion off, shortest valid
 * delay, and the lock response (the backend's own absent-key fallback).
 */
const SECURITY_POLICY_DEFAULTS = {
  wipe_on_duress: false,
  wipe_timeout_minutes: 1,
  hostile_response: "lock",
} as const;

/**
 * Decode one stored setting value. The backend returns the JSON encoding of the
 * stored value, or "" for an absent key. Absent, blank, or malformed input yields
 * undefined so the caller can fall back to a safe default instead of coercing it.
 */
function decodeStoredValue(raw: string | null): unknown {
  if (typeof raw !== "string") return undefined;
  const text = raw.trim();
  if (text === "") return undefined;
  try {
    return JSON.parse(text);
  } catch {
    return undefined;
  }
}

export const ipc = {
  appBootstrap: () => invoke<Bootstrap>("app_bootstrap"),
  wipeAndReset: () => invoke<void>("wipe_and_reset"),

  getSetting: (key: string) => invoke<string | null>("get_setting", { key }),
  setSetting: (key: string, value: unknown) =>
    invoke<void>("set_setting", { key, value }),

  listUsers: () => invoke<User[]>("list_users"),
  createUser: (name: string, role: string, pin: string) =>
    invoke<User>("create_user", { name, pin, role }),
  deleteUser: (userId: number) =>
    invoke<void>("delete_user", { user_id: userId }),
  listDevices: () => invoke<Device[]>("list_devices"),
  enrollDevice: (name: string, role: string) =>
    invoke<Device>("enroll_device", { name, role }),
  revokeDevice: (deviceId: string) =>
    invoke<void>("revoke_device", { device_id: deviceId }),

  listLocations: () =>
    tauriInvoke<Array<{ id: number; name: string; is_active: boolean }>>("list_locations").then(
      (locs) => locs.map((l) => l.name),
    ),
  addLocation: (location: string) =>
    tauriInvoke("create_location", { payload: { name: location } }).then(() =>
      tauriInvoke<Array<{ id: number; name: string }>>("list_locations").then((locs) =>
        locs.map((l) => l.name),
      ),
    ),
  removeLocation: (location: string) =>
    tauriInvoke<Array<{ id: number; name: string }>>("list_locations").then(async (locs) => {
      const match = locs.find((l) => l.name === location);
      if (match) await tauriInvoke("deactivate_location", { id: match.id });
      return tauriInvoke<Array<{ id: number; name: string }>>("list_locations").then((l2) =>
        l2.map((l) => l.name),
      );
    }),

  // Sub-locations
  createSubLocation: (locationId: number, name: string, position?: string) =>
    tauriInvoke<{ id: number; location_id: number; name: string }>(
      "create_sub_location",
      { location_id: locationId, name, position: position ?? null },
    ),
  deactivateSubLocation: (id: number) =>
    tauriInvoke<void>("deactivate_sub_location", { id }),

  addCustomerType: (customerType: string) =>
    tauriInvoke("add_customer_type", { payload: { name: customerType } }).then(() =>
      tauriInvoke<Array<{ id: number; name: string }>>("list_customer_types").then((types) =>
        types.map((t) => t.name),
      ),
    ),
  removeCustomerType: (customerType: string) =>
    tauriInvoke<Array<{ id: number; name: string }>>("list_customer_types").then(async (types) => {
      const match = types.find((t) => t.name === customerType);
      if (match) await tauriInvoke("deactivate_customer_type", { id: match.id });
      return tauriInvoke<Array<{ id: number; name: string }>>("list_customer_types").then((t2) =>
        t2.map((t) => t.name),
      );
    }),

  listBackupTargets: () => invoke<BackupTarget[]>("list_targets"),
  backupNow: (passphrase: string, ownerPin: string) =>
    invoke<BackupMetadata>("backup_now", { passphrase, owner_pin: ownerPin }),
  restore: async (path: string, passphrase: string, ownerPin: string) => {
    if (!ownerPin?.trim()) throw new Error("Current owner PIN is required.");
    return invoke<void>("restore", { path, passphrase, owner_pin: ownerPin });
  },
  testRestore: (path: string, passphrase: string) =>
    invoke<TestRestoreResult>("test_restore", { path, passphrase }),
  backupStatus: () => invoke<BackupStatus>("backup_status"),
  restoreIntoFirstLaunch: (envelopePath: string, passphrase: string, newPin?: string) =>
    // `new_pin` is EXPECTED (lane B adds it to `restore_into_first_launch`
    // for the fresh-install new-owner-PIN wrap, PLAN §4.1/D3). It is sent
    // today so the call matches once B lands; the current backend refuses
    // before reading it, so nothing is silently dropped on a success path.
    invoke<void>("restore_into_first_launch", {
      path: envelopePath,
      passphrase,
      ...(newPin === undefined ? null : { new_pin: newPin }),
    }),
  /**
   * EXPECTED (lane B): counter-aware owner-PIN check for the
   * existing-install restore (PLAN §4.1: `verify_owner_pin` shares the
   * session lockout budget). Not yet registered on the backend — calls fail
   * clearly until B lands, and the parent reconciles after both lanes.
   */
  verifyOwnerPin: (pin: string) => invoke<void>("verify_owner_pin", { pin }),
  pickBackupFile: () => invoke<string | null>("cmd_pick_backup_file"),
  discoverSystemPrinters: () => invoke<DiscoveredPrinter[]>("discover_system_printers"),
  printEscPosReceipt: (printerName: string, receiptData: Record<string, unknown>) =>
    invoke<void>("cmd_print_receipt", { printer_name: printerName, receipt_data: receiptData }),
  /** Send raw bytes (ZPL, custom ESC/POS) to any printer. */
  printRaw: (printerName: string, data: number[]) =>
    invoke<void>("cmd_print_raw", { printer_name: printerName, data }),
  printReceiptDev: (saleId: number, pdfBase64: string) =>
    invoke<string>("cmd_print_receipt_dev", { sale_id: saleId, pdf_base64: pdfBase64 }),
  listPrinters: (useCase?: "receipt" | "label") =>
    invoke<PrinterRecord[]>("cmd_list_printers", { use_case: useCase ?? null }),
  createPrinter: (input: NewPrinterInput) =>
    invoke<PrinterRecord>("cmd_create_printer", { input }),
  updatePrinter: (id: number, input: NewPrinterInput) =>
    invoke<PrinterRecord>("cmd_update_printer", { id, input }),
  deletePrinter: (id: number) => invoke<void>("cmd_delete_printer", { id }),
  setDefaultPrinter: (id: number) => invoke<void>("cmd_set_default_printer", { id }),
  getDefaultPrinter: (useCase: "receipt" | "label") =>
    invoke<PrinterRecord | null>("cmd_get_default_printer", { use_case: useCase }),

  masterHealth: () => invoke<MasterHealth>("master_health"),
  autostartEnable: () => invoke<boolean>("autostart_enable"),
  autostartDisable: () => invoke<boolean>("autostart_disable"),
  autostartIsEnabled: () => invoke<boolean>("autostart_is_enabled"),
  setPreventSleep: (enabled: boolean) =>
    invoke<boolean>("set_prevent_sleep", { enabled }),

  readSessionLogs: (limit?: number) =>
    invoke<LogEntry[]>("cmd_read_session_logs", { limit: limit ?? null }),

  setScanTarget: (target: ScanTarget | string) =>
    invoke<void>("set_scan_target", { target }),
  scanTarget: () => invoke<string>("scan_target"),

  // Security policy (persisted via get_setting/set_setting)
  //
  // get_setting returns the JSON encoding of the stored value, or "" for an absent
  // key, so every stored value arrives as text. Decode it strictly: absent,
  // malformed, mistyped, or out-of-range values fall back to a safe default
  // instead of being coerced (Boolean("false") was true, Number("") was 0).
  //
  // Release safety policy: automatic deletion is unavailable. The effective policy
  // never arms wipe_on_duress and never reports the destructive "wipe" response,
  // whatever a legacy stored value says. The backend enforces the same rule on its
  // side; this only keeps the settings screen truthful.
  getSecurityPolicy: async (): Promise<SecurityPolicy> => {
    // The stored deletion flag is not read: the effective policy never arms deletion,
    // so a legacy stored "true" cannot leak into the UI or into a save.
    const [wipeTimeoutRaw, hostileRaw] = await Promise.all([
      ipc.getSetting("security.wipe_timeout_minutes"),
      ipc.getSetting("security.hostile_response"),
    ]);
    const timeout = decodeStoredValue(wipeTimeoutRaw);
    const hostile = decodeStoredValue(hostileRaw);
    return {
      wipe_on_duress: SECURITY_POLICY_DEFAULTS.wipe_on_duress,
      wipe_timeout_minutes:
        typeof timeout === "number" &&
        Number.isInteger(timeout) &&
        timeout >= SECURITY_POLICY_TIMEOUT_MIN &&
        timeout <= SECURITY_POLICY_TIMEOUT_MAX
          ? timeout
          : SECURITY_POLICY_DEFAULTS.wipe_timeout_minutes,
      hostile_response:
        hostile === "warn" || hostile === "lock"
          ? hostile
          : SECURITY_POLICY_DEFAULTS.hostile_response,
    };
  },
  updateSecurityPolicy: async (policy: SecurityPolicy): Promise<void> => {
    // Reject invalid input instead of coercing it: this screen may not arm
    // automatic deletion, may not pick the destructive response, and may not
    // store a timeout outside the slider range.
    if (policy.wipe_on_duress) {
      throw new Error("Automatic deletion is unavailable in this release and cannot be enabled.");
    }
    if (policy.hostile_response !== "warn" && policy.hostile_response !== "lock") {
      throw new Error('Emergency response must be "warn" or "lock"; the delete response is unavailable.');
    }
    const timeout = policy.wipe_timeout_minutes;
    if (
      !Number.isInteger(timeout) ||
      timeout < SECURITY_POLICY_TIMEOUT_MIN ||
      timeout > SECURITY_POLICY_TIMEOUT_MAX
    ) {
      throw new Error(
        `Delete timeout must be a whole number between ${SECURITY_POLICY_TIMEOUT_MIN} and ${SECURITY_POLICY_TIMEOUT_MAX} minutes.`,
      );
    }
    await Promise.all([
      // Always false: the stored flag is disarmed even if an older release left it on.
      ipc.setSetting("security.wipe_on_duress", false),
      ipc.setSetting("security.wipe_timeout_minutes", timeout),
      ipc.setSetting("security.hostile_response", policy.hostile_response),
    ]);
  },
};
