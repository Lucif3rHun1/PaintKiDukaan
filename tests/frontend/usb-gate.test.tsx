import { QueryClient, QueryClientProvider } from "@tanstack/react-query";
import { act, fireEvent, render, renderHook, screen, waitFor } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { afterEach, beforeAll, beforeEach, describe, expect, it, vi } from "vitest";
import App from "../../src/App";
import { invoke } from "../../src/lib/ipc";
import { LockScreen } from "../../src/lib/security/lockScreen";
import { recordSessionTeardown, useSecurity } from "../../src/lib/security/state";
import { UsbGateContext, useUsbGateMonitor, type UsbGateStatus } from "../../src/lib/security/usb";
import { ThemeProvider } from "../../src/lib/theme";
import type { AuthSessionResponse, Bootstrap } from "../../src/lib/types";
import { UsbTrustPanel } from "../../src/shell/routes/settings/UsbTrustPanel";

const listeners = vi.hoisted(() => new Map<string, (event: { payload: unknown }) => void>());
vi.mock("@tauri-apps/api/event", () => ({
  emit: vi.fn().mockResolvedValue(undefined),
  listen: async (name: string, listener: (event: { payload: unknown }) => void) => {
    listeners.set(name, listener);
    return () => { if (listeners.get(name) === listener) listeners.delete(name); };
  },
}));

const ready: UsbGateStatus = {
  state: "ready", revision: "current", fault: null, incident_review_required: false, pending: [],
};
const approval: UsbGateStatus = {
  ...ready, state: "approval_required", revision: "approval", incident_review_required: true, pending: [
    { attachment_id: "device-id", label: "Logitech USB Receiver", device_class: "keyboard_and_mouse", remember_scope: "device" },
    { attachment_id: "port-id", label: "SanDisk USB Mass Storage Device", device_class: "storage", remember_scope: "port" },
    { attachment_id: "temporary-id", label: "USB device", device_class: "unknown", remember_scope: null },
  ],
};
const owner = { id: 1, name: "Owner", role: "owner" } as const;
const cashier = { id: 2, name: "Cashier", role: "cashier" } as const;
const grant = (user = owner as typeof owner | typeof cashier) => ({
  user, locked: false, pin_role: "real", generation: "43", resume_from_generation: "41",
});
const lockedIdentity: AuthSessionResponse = { user: null, locked: true, pin_role: null, generation: "0" };
const newIdentityStatus: UsbGateStatus = {
  ...approval, revision: "new-identity",
  pending: [{ ...approval.pending[0], label: "USB connection after identity change" }],
};
const calls = (command: string) => __tauriInvokeMock.mock.calls.filter(([name]) => name === command);

let status: unknown;
let readStatus: () => unknown;
let performUnlock: () => unknown;
let revoke: () => unknown;
let boot: Bootstrap;
let remembered = [{ enrollment_id: "enrollment", scope: "port", label: "Remembered USB port" }];

function notify(name = "app://usb-gate-changed", payload: unknown = ready) {
  act(() => listeners.get(name)?.({ payload }));
}

function Locked() {
  return <LockScreen usbGate={useUsbGateMonitor()} />;
}

function Trust() {
  const gate = useUsbGateMonitor();
  return <UsbGateContext.Provider value={gate}><UsbTrustPanel /></UsbGateContext.Provider>;
}

function queryTest(node: React.ReactNode) {
  const client = new QueryClient({ defaultOptions: { queries: { retry: false }, mutations: { retry: false } } });
  return render(<QueryClientProvider client={client}><ThemeProvider>{node}</ThemeProvider></QueryClientProvider>);
}

beforeAll(async () => {
  await import("../../src/shell/routes/Settings");
});

beforeEach(() => {
  useSecurity.getState().reset();
  window.history.replaceState(null, "", "#/settings/printing/scanner");
  status = approval;
  boot = { kind: "unlocked", user_id: owner.id, role: owner.role, user: owner.name, pin_role: "real", generation: "41" };
  readStatus = () => status;
  performUnlock = () => { status = ready; return grant(); };
  revoke = () => { remembered = []; };
  remembered = [{ enrollment_id: "enrollment", scope: "port", label: "Remembered USB port" }];
  __tauriInvokeMock.mockImplementation(async (command) => {
    switch (command) {
      case "get_lockout_status": return { locked_until: null, server_now: Date.now() };
      case "cmd_usb_gate_status": return readStatus();
      case "cmd_usb_trust_list": return remembered;
      case "cmd_usb_trust_revoke": return revoke();
      case "unlock": return performUnlock();
      case "app_bootstrap": return boot;
      case "first_launch_setup":
      case "restore_from_recovery":
        status = newIdentityStatus;
        return lockedIdentity;
      case "restore_into_first_launch":
        status = newIdentityStatus;
        boot = { kind: "locked" };
        return undefined;
      case "get_setting": return null;
      case "backup_status": return { last_success: null, last_test_restore: null };
      case "cmd_update_check": return { kind: "upToDate" };
      case "plugin:app|version": return "0.5.2";
      default: return undefined;
    }
  });
});

afterEach(() => vi.restoreAllMocks());

describe("USB lock screen and native status", () => {
  it("submits the exact pending inventory and only explicit remember consent", async () => {
    const user = userEvent.setup();
    render(<Locked />);
    const submit = await screen.findByRole("button", { name: "Approve for PaintKiDukaan" });
    expect(submit).toBeDisabled();
    expect(screen.getAllByRole("checkbox")).toHaveLength(2);
    expect(screen.getByRole("checkbox", { name: "Remember device for connection 1" })).not.toBeChecked();
    await user.click(screen.getByRole("checkbox", { name: "Remember port for connection 2" }));
    expect(screen.getByText(/different device using this port/)).toBeVisible();
    const pin = screen.getByLabelText("Owner PIN");
    await user.type(pin, "123456");
    await user.click(submit);
    await waitFor(() => expect(useSecurity.getState().session.user?.role).toBe("owner"));
    expect(calls("unlock").map(([, args]) => args)).toEqual([expect.objectContaining({
      pin: "123456", usb_approval: { revision: approval.revision, devices: [
        { attachment_id: "device-id", remember: false },
        { attachment_id: "port-id", remember: true },
        { attachment_id: "temporary-id", remember: false },
      ] },
    })]);
    expect(pin).toHaveValue("");
    expect(calls("login_user")).toHaveLength(0);
  });

  it("keeps an unplugged incident pending until owner acknowledgement with an empty list", async () => {
    status = { ...approval, pending: [] };
    const user = userEvent.setup();
    render(<Locked />);
    expect(await screen.findByText(/must still acknowledge/)).toBeVisible();
    expect(calls("unlock")).toHaveLength(0);
    await user.type(screen.getByLabelText("Owner PIN"), "123456");
    await user.click(screen.getByRole("button", { name: "Acknowledge and unlock" }));
    expect(calls("unlock")[0][1]).toMatchObject({ usb_approval: { revision: approval.revision, devices: [] } });
  });

  it("ignores event payloads and clears PIN and consent after a stale snapshot", async () => {
    const user = userEvent.setup();
    render(<Locked />);
    await user.click(await screen.findByRole("checkbox", { name: "Remember device for connection 1" }));
    await user.type(screen.getByLabelText("Owner PIN"), "123456");
    performUnlock = () => {
      status = { ...approval, revision: "next", pending: [approval.pending[0]] };
      throw { code: "usb_snapshot_stale", message: "opaque server text" };
    };
    await user.click(screen.getByRole("button", { name: "Approve for PaintKiDukaan" }));
    expect(await screen.findByText(/connections changed/)).toBeVisible();
    expect(screen.getByLabelText("Owner PIN")).toHaveValue("");
    expect(screen.getByRole("checkbox", { name: "Remember device for connection 1" })).not.toBeChecked();
    notify();
    await screen.findByRole("heading", { name: "Review USB connections" });
    expect(calls("unlock")).toHaveLength(1);
    expect(screen.getByRole("button", { name: "Approve for PaintKiDukaan" })).toBeDisabled();
  });

  it("names the device and shows its class in the review list", async () => {
    render(<Locked />);
    expect(await screen.findByText(/Logitech USB Receiver/)).toBeVisible();
    expect(screen.getByText("Keyboard and mouse")).toBeVisible();
    expect(screen.getByText(/SanDisk USB Mass Storage Device/)).toBeVisible();
    expect(screen.getByText("Storage device")).toBeVisible();
  });

  it.each([
    ["usb_snapshot_stale", /connections changed/i],
    ["usb_unavailable", /remembered USB approvals/i],
    ["usb_approval_required", /review the USB connections/i],
    ["usb_checking", /still being checked/i],
  ])("reports %s with its own message", async (code, expected) => {
    const user = userEvent.setup();
    render(<Locked />);
    performUnlock = () => { throw { code, message: "opaque server text" }; };
    await user.type(await screen.findByLabelText("Owner PIN"), "123456");
    await user.click(screen.getByRole("button", { name: "Approve for PaintKiDukaan" }));
    expect(await screen.findByText(expected)).toBeVisible();
  });

  it("keeps the typed PIN when the gate re-checks the same devices", async () => {
    const user = userEvent.setup();
    render(<Locked />);
    await user.type(await screen.findByLabelText("Owner PIN"), "123456");
    await user.click(screen.getByRole("checkbox", { name: "Remember device for connection 1" }));
    // The monitor re-checks the device list: the status goes away and comes
    // back with the same pending devices.
    notify();
    await waitFor(() => expect(calls("cmd_usb_gate_status").length).toBeGreaterThan(1));
    expect(screen.getByLabelText("Owner PIN")).toHaveValue("123456");
    expect(screen.getByRole("checkbox", { name: "Remember device for connection 1" })).toBeChecked();
  });

  it("drops the review list once the gate leaves approval, so a later re-check cannot revive it", async () => {
    render(<Locked />);
    await screen.findByRole("heading", { name: "Review USB connections" });
    status = ready;
    notify();
    await waitFor(() => expect(screen.queryByRole("heading", { name: "Review USB connections" })).toBeNull());
    const reads = calls("cmd_usb_gate_status").length;
    status = { ...ready, state: "checking" };
    notify();
    await waitFor(() => expect(calls("cmd_usb_gate_status").length).toBeGreaterThan(reads));
    await act(async () => {});
    expect(screen.queryByRole("heading", { name: "Review USB connections" })).toBeNull();
  });

  it("uses both credentials for staff resume without accepting an intermediate owner session", async () => {
    const security = useSecurity.getState();
    security.setSession({ user: cashier, locked: false, pinRole: "real", generation: "41" });
    security.setLocked(true);
    const roles: string[] = [];
    const stop = useSecurity.subscribe((state) => { if (state.session.user) roles.push(state.session.user.role); });
    performUnlock = () => { status = ready; return grant(cashier); };
    const user = userEvent.setup();
    try {
      render(<Locked />);
      await user.type(await screen.findByLabelText("Owner PIN"), "123456");
      await user.type(screen.getByLabelText("Staff PIN"), "234567");
      await user.click(screen.getByRole("button", { name: "Approve for PaintKiDukaan" }));
      await waitFor(() => expect(roles).toEqual(["cashier"]));
      expect(calls("unlock")[0][1]).toMatchObject({ pin: "123456", staff_pin: "234567", usb_approval: { revision: approval.revision } });
    } finally {
      stop();
    }
  });

  it("never promotes a staff resume if its approval reply unexpectedly claims owner", async () => {
    const security = useSecurity.getState();
    security.setSession({ user: cashier, locked: false, pinRole: "real", generation: "41" });
    security.setLocked(true);
    const user = userEvent.setup();
    render(<Locked />);
    await user.type(await screen.findByLabelText("Owner PIN"), "123456");
    await user.type(screen.getByLabelText("Staff PIN"), "234567");
    await user.click(screen.getByRole("button", { name: "Approve for PaintKiDukaan" }));
    expect(await screen.findByText(/Could not verify the staff session/)).toBeVisible();
    expect(useSecurity.getState().session.user).toBeNull();
    expect(screen.getByLabelText("Staff PIN")).toHaveValue("");
  });

  it("does not accept a delayed unlock from a torn-down generation", async () => {
    let resolve!: (value: ReturnType<typeof grant>) => void;
    performUnlock = () => new Promise((done) => { resolve = done; });
    const user = userEvent.setup();
    render(<Locked />);
    await user.type(await screen.findByLabelText("Owner PIN"), "123456");
    await user.click(screen.getByRole("button", { name: "Approve for PaintKiDukaan" }));
    act(() => { recordSessionTeardown("43"); });
    status = ready;
    await act(async () => resolve(grant()));
    expect(await screen.findByText(/locked during sign-in/)).toBeVisible();
    expect(useSecurity.getState().session.user).toBeNull();
    expect(screen.getByLabelText("Six digit PIN")).toHaveValue("");
  });

  it("rejects a late ready response when a newer read says unavailable", async () => {
    let finishOld!: (value: UsbGateStatus) => void;
    readStatus = () => new Promise((resolve) => { finishOld = resolve; });
    const { result } = renderHook(useUsbGateMonitor);
    await waitFor(() => expect(calls("cmd_usb_gate_status")).toHaveLength(1));
    readStatus = () => ({ ...ready, state: "unavailable", fault: "monitor" });
    notify();
    await waitFor(() => expect(result.current.status?.state).toBe("unavailable"));
    await act(async () => finishOld(ready));
    expect(result.current.status?.state).toBe("unavailable");
  });

  it("fails closed at startup, retries only the status, and hides active work on an event", async () => {
    status = null;
    queryTest(<App />);
    expect(await screen.findByText("USB checks unavailable")).toBeVisible();
    expect(screen.queryByText("Scanner behaviour")).not.toBeInTheDocument();
    expect(calls("cmd_usb_trust_list")).toHaveLength(0);
    const checkedBoot = calls("app_bootstrap").length;
    status = ready;
    fireEvent.click(screen.getByRole("button", { name: "Retry USB status" }));
    expect(await screen.findByRole("heading", { name: "USB trust" })).toBeVisible();
    expect(calls("app_bootstrap")).toHaveLength(checkedBoot);

    const input = await screen.findByLabelText(/Min length/);
    fireEvent.change(input, { target: { value: "9" } });
    let finish!: (value: UsbGateStatus) => void;
    readStatus = () => new Promise((resolve) => { finish = resolve; });
    notify();
    expect(screen.getByRole("heading", { name: "Checking USB connections…" })).toBeVisible();
    expect(screen.queryByRole("heading", { name: "USB trust" })).not.toBeInTheDocument();
    await expect(invoke("cmd_save_draft", {})).rejects.toMatchObject({ code: "usb_checking" });
    expect(calls("cmd_save_draft")).toHaveLength(0);
    await act(async () => finish(ready));
    expect(screen.getByLabelText(/Min length/)).toBe(input);
    expect(input).toHaveValue(9);
    status = approval;
    readStatus = () => status;
    notify("app://session-locked", { source_generation: "41" });
    notify();
    expect(useSecurity.getState().session.user).toBeNull();
    expect(await screen.findByRole("heading", { name: "Review USB connections" })).toBeVisible();
  });
});

describe("authority establishment with USB approval pending", () => {
  const passphrase = "fixture recovery phrase";
  const pin = "234567";

  async function expectApprovalWithoutShop(command: string) {
    expect(await screen.findByRole("heading", { name: "Review USB connections" })).toBeVisible();
    expect(screen.getByText(/USB connection after identity change/)).toBeVisible();
    expect(screen.getByLabelText("Owner PIN")).toHaveValue("");
    expect(screen.queryByRole("navigation", { name: "Primary" })).not.toBeInTheDocument();
    expect(useSecurity.getState()).toMatchObject({ phase: "locked", session: { locked: true, user: null } });
    expect(calls(command)).toHaveLength(1);
    expect(calls("unlock")).toHaveLength(0);
    expect(calls("cmd_usb_trust_list")).toHaveLength(0);
    await expect(invoke("cmd_save_draft", {})).rejects.toMatchObject({ code: "usb_checking" });
    expect(calls("cmd_save_draft")).toHaveLength(0);
  }

  it("sets up a new shop without publishing a session before USB approval", async () => {
    boot = { kind: "first_launch" };
    const ui = userEvent.setup();
    queryTest(<App />);
    await ui.click(await screen.findByRole("button", { name: /Set up a new shop/ }));
    await ui.type(screen.getByLabelText("Shop name"), "Fixture shop");
    await ui.type(screen.getByLabelText("Address"), "Fixture address");
    await ui.type(screen.getByLabelText("Phone number"), "9999999999");
    await ui.click(screen.getByRole("button", { name: "Continue" }));
    await ui.type(screen.getByLabelText("Create owner PIN"), pin);
    await ui.type(screen.getByLabelText("Confirm PIN"), pin);
    await ui.click(screen.getByRole("button", { name: "Continue" }));
    await ui.type(screen.getByLabelText("Recovery password"), passphrase);
    await ui.type(screen.getByLabelText("Confirm recovery password"), passphrase);
    await ui.click(screen.getByRole("button", { name: "Continue" }));
    await ui.click(screen.getByRole("button", { name: "Continue" }));
    await expectApprovalWithoutShop("first_launch_setup");
    expect(screen.queryByText("Emergency Protection")).not.toBeInTheDocument();
    expect(calls("first_launch_setup")[0][1]).toMatchObject({ pin, passphrase, shop_name: "Fixture shop" });
  });

  it("resets an existing owner's PIN but remains locked when USB review is pending", async () => {
    boot = { kind: "locked" };
    const ui = userEvent.setup();
    queryTest(<App />);
    await screen.findByRole("heading", { name: "Review USB connections" });
    await ui.click(await screen.findByRole("button", { name: /Forgot PIN/ }));
    await ui.type(screen.getByLabelText("Recovery password"), passphrase);
    await ui.click(screen.getByRole("button", { name: "Next" }));
    await ui.type(screen.getByLabelText("New owner PIN"), pin);
    await ui.type(screen.getByLabelText("Confirm new owner PIN"), pin);
    await ui.click(screen.getByRole("button", { name: "Reset owner PIN" }));
    await expectApprovalWithoutShop("restore_from_recovery");
    expect(calls("restore_from_recovery")[0][1]).toMatchObject({ app: "master", passphrase, new_pin: pin });
    expect(screen.queryByLabelText("Recovery password")).not.toBeInTheDocument();
  });

  it("restores a portable backup on first launch and uses the locked bootstrap response", async () => {
    boot = { kind: "first_launch" };
    const ui = userEvent.setup();
    queryTest(<App />);
    await ui.click(await screen.findByRole("button", { name: /Restore from a backup/ }));
    await ui.type(screen.getByLabelText("Backup file path"), "/fixture/shop.pkb2");
    await ui.click(screen.getByRole("button", { name: "Continue" }));
    await ui.type(screen.getByLabelText("Backup password"), passphrase);
    await ui.click(screen.getByRole("button", { name: "Continue" }));
    await ui.type(screen.getByLabelText("New owner PIN"), pin);
    await ui.type(screen.getByLabelText("Confirm new owner PIN"), pin);
    await ui.click(screen.getByRole("button", { name: "Restore and continue" }));
    await expectApprovalWithoutShop("restore_into_first_launch");
    expect(calls("app_bootstrap")).toHaveLength(2);
    expect(calls("restore_into_first_launch")[0][1]).toMatchObject({ path: "/fixture/shop.pkb2", passphrase, new_pin: pin });
  });

  it("keeps local-store guidance available while USB is unavailable without offering erase", async () => {
    boot = { kind: "keystore_error", reason: "The local security store could not be read." };
    status = { ...ready, state: "unavailable", fault: "keystore" };
    queryTest(<App />);
    expect(await screen.findByRole("heading", { name: "Security Store Unavailable" })).toBeVisible();
    expect(screen.getByText(boot.reason)).toBeVisible();
    expect(screen.getByRole("button", { name: "Erase & Start Fresh" })).toBeDisabled();
    expect(calls("wipe_and_reset")).toHaveLength(0);
    expect(screen.queryByRole("navigation", { name: "Primary" })).not.toBeInTheDocument();
  });

  it("requires a readable recovery wrap even when recovery is reached from the unavailable USB screen", async () => {
    status = { ...ready, state: "unavailable", fault: "keystore" };
    boot = { kind: "locked" };
    const original = __tauriInvokeMock.getMockImplementation();
    __tauriInvokeMock.mockImplementation(async (command, args) => {
      if (command === "restore_from_recovery") {
        throw { code: "no_keywrap", message: "The local recovery wrap could not be read." };
      }
      return original?.(command, args);
    });
    const ui = userEvent.setup();
    queryTest(<App />);
    await screen.findByText("USB checks unavailable");
    expect(screen.queryByRole("button", { name: "Unlock" })).not.toBeInTheDocument();
    await ui.click(screen.getByRole("button", { name: /Forgot PIN/ }));
    await ui.type(await screen.findByLabelText("Recovery password"), passphrase);
    await ui.click(screen.getByRole("button", { name: "Next" }));
    await ui.type(screen.getByLabelText("New owner PIN"), pin);
    await ui.type(screen.getByLabelText("Confirm new owner PIN"), pin);
    await ui.click(screen.getByRole("button", { name: "Reset owner PIN" }));
    expect(await screen.findByText("The local recovery wrap could not be read.")).toBeVisible();
    expect(useSecurity.getState()).toMatchObject({ phase: "restore-recovery", session: { locked: true, user: null } });
    for (const command of ["first_launch_setup", "restore_into_first_launch", "wipe_and_reset", "unlock"]) {
      expect(calls(command)).toHaveLength(0);
    }
  });
});

describe("remembered USB trust", () => {
  it("never calls trust IPC for cashier", async () => {
    status = ready;
    useSecurity.getState().setSession({ user: cashier, locked: false, pinRole: "real", generation: "41" });
    useSecurity.getState().setPhase("unlocked");
    queryTest(<Trust />);
    await waitFor(() => expect(calls("cmd_usb_gate_status")).toHaveLength(1));
    expect(screen.queryByText("USB trust")).not.toBeInTheDocument();
    expect(calls("cmd_usb_trust_list")).toHaveLength(0);
  });

  it.each(["decoy", "duress"] as const)("shows an empty panel without trust IPC for %s", async (pinRole) => {
    status = ready;
    useSecurity.getState().setSession({ user: owner, locked: false, pinRole, generation: "41" });
    useSecurity.getState().setPhase("unlocked");
    queryTest(<Trust />);
    expect(await screen.findByText("No remembered USB approvals")).toBeVisible();
    expect(calls("cmd_usb_trust_list")).toHaveLength(0);
  });

  it("shows unsupported platforms without making a trust list call", async () => {
    status = { ...ready, state: "unsupported" };
    useSecurity.getState().setSession({ user: owner, locked: false, pinRole: "real", generation: "41" });
    useSecurity.getState().setPhase("unlocked");
    queryTest(<Trust />);
    expect(await screen.findByText(/available on Windows only/)).toBeVisible();
    expect(calls("cmd_usb_trust_list")).toHaveLength(0);
  });

  it("requires a fresh owner PIN for revocation and clears it on cancel and wrong PIN", async () => {
    status = ready;
    useSecurity.getState().setSession({ user: owner, locked: false, pinRole: "real", generation: "41" });
    useSecurity.getState().setPhase("unlocked");
    const user = userEvent.setup();
    queryTest(<Trust />);
    const open = await screen.findByRole("button", { name: /Revoke approval 1/ });
    await user.click(open);
    await user.type(screen.getByLabelText(/Current owner PIN/), "123456");
    await user.click(screen.getByRole("button", { name: "Cancel" }));
    expect(open).toHaveFocus();
    expect(calls("cmd_usb_trust_revoke")).toHaveLength(0);

    await user.click(open);
    expect(screen.getByLabelText(/Current owner PIN/)).toHaveValue("");
    const submit = screen.getByRole("button", { name: "Revoke approval" });
    expect(submit).toBeDisabled();
    revoke = () => { throw { code: "wrong_pin", message: "Incorrect PIN" }; };
    await user.type(screen.getByLabelText(/Current owner PIN/), "123456");
    await user.click(submit);
    expect(await screen.findByText("Incorrect PIN")).toBeVisible();
    expect(screen.getByLabelText(/Current owner PIN/)).toHaveValue("");
    revoke = () => { remembered = []; };
    await user.type(screen.getByLabelText(/Current owner PIN/), "234567");
    await user.click(submit);
    expect(await screen.findByText("No remembered USB approvals")).toBeVisible();
    expect(calls("cmd_usb_trust_revoke").map(([, args]) => args)).toEqual([
      expect.objectContaining({ enrollment_id: "enrollment", owner_pin: "123456" }),
      expect.objectContaining({ enrollment_id: "enrollment", owner_pin: "234567" }),
    ]);
  });
});

it("does not persist customer PII from an IPC rejection or change the caller's error", async () => {
  const error = {
    code: "conflict", message: "Private Customer already uses 9876543210",
    user_message: "A customer with 9876543210 already exists", existing_id: 78,
  };
  __tauriInvokeMock.mockRejectedValueOnce(error);
  await expect(invoke("create_customer", { phone: "9876543210" })).rejects.toBe(error);
  const logged = calls("log_frontend")[0][1];
  expect(logged).toEqual({
    level: "error", correlation_id: expect.any(String),
    message: `[IPC:ERR] cmd=create_customer cid=${logged.correlation_id} code=conflict`,
  });
});
