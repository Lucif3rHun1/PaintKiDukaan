import { QueryClient, QueryClientProvider } from "@tanstack/react-query";
import { act, fireEvent, render, renderHook, screen, waitFor, within } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import { toast } from "../../src/lib/feedback/toast";
import { PdeSetupWizard } from "../../src/lib/security/pdeSetup";
import { isUsbAccessSuspended, setUsbAccessSuspended, useSecurity, type Role } from "../../src/lib/security/state";
import { UsbGateContext, usbAdmissionOpen, useUsbGateMonitor, type UsbGate, type UsbGateStatus } from "../../src/lib/security/usb";
import { UsersSettings } from "../../src/shell/routes/settings/TeamSettings";
import { UsbTrustPanel } from "../../src/shell/routes/settings/UsbTrustPanel";

vi.mock("@tauri-apps/api/event", () => ({ listen: async () => vi.fn() }));

const owner = { id: 1, name: "Owner", role: "owner", is_active: true } as const;
const cashier = { id: 8, name: "Cashier A", role: "cashier", is_active: false } as const;
const stocker = { id: 9, name: "Stocker B", role: "stocker", is_active: true } as const;
const resetCommand = "cmd_reset_staff_pin";
const calls = (name: string) => __tauriInvokeMock.mock.calls.filter(([command]) => command === name);
const resetReply = vi.fn();
let staff = [owner, cashier, stocker].map((user) => ({ ...user, is_active: Boolean(user.is_active) }));

function signIn(role: Role = "owner", pinRole: "real" | "decoy" | "duress" = "real", generation = "42") {
  useSecurity.getState().setSession({ user: { id: role === "owner" ? 1 : 9, name: "Fixture", role }, pinRole, locked: false, generation });
  useSecurity.getState().setPhase("unlocked");
}

function renderUsers(gate: UsbGate | null = null) {
  const client = new QueryClient({ defaultOptions: { queries: { retry: false } } });
  return render(<QueryClientProvider client={client}>
    <UsbGateContext.Provider value={gate}><UsersSettings /></UsbGateContext.Provider>
  </QueryClientProvider>);
}

const ready: UsbGateStatus = { state: "ready", revision: "A", fault: null, incident_review_required: false, pending: [] };

function usbFixture() {
  let current: UsbGate["status"] = ready;
  const listeners = new Set<(status: UsbGate["status"]) => void>();
  const gate = {
    status: ready,
    current: () => current,
    refresh: async () => ready,
    subscribe: (listener: (status: UsbGate["status"]) => void) => {
      listeners.add(listener);
      return () => { listeners.delete(listener); };
    },
  };
  return {
    gate, listeners,
    publish(status: UsbGate["status"]) {
      current = status;
      setUsbAccessSuspended(!usbAdmissionOpen(status));
      listeners.forEach((listener) => listener(status));
    },
  };
}

beforeEach(() => {
  useSecurity.getState().reset();
  signIn();
  staff = [owner, cashier, stocker].map((user) => ({ ...user, is_active: Boolean(user.is_active) }));
  resetReply.mockReset().mockImplementation(async (id) => {
    staff = staff.map((row) => row.id === id ? { ...row, is_active: true } : row);
    return staff.find((row) => row.id === id);
  });
  __tauriInvokeMock.mockImplementation(async (command, args) => {
    if (command === "list_users") return staff;
    if (command === resetCommand) return resetReply(args.user_id);
    if (command === "cmd_usb_gate_status") return ready;
    if (command === "cmd_usb_trust_list") return [];
    if (command !== "log_frontend" && command !== "provision_decoy_db") throw new Error(`Unexpected IPC: ${command}`);
  });
});

afterEach(() => {
  setUsbAccessSuspended(false);
  vi.restoreAllMocks();
});

async function enterPins(user: ReturnType<typeof userEvent.setup>, dialog: HTMLElement, confirmation = "234567") {
  const modal = within(dialog);
  await user.type(modal.getByLabelText("Current owner PIN"), "123456");
  await user.type(modal.getByLabelText("New staff PIN"), "234567");
  await user.type(modal.getByLabelText("Confirm new staff PIN"), confirmation);
}

describe("Settings → Team → Users PIN changes", () => {
  it.each([
    { target: cashier, button: "Reactivate Cashier A", action: "Reactivate" },
    { target: stocker, button: "Reset PIN for Stocker B", action: "Reset PIN" },
  ])("$action preserves the staff ID and reloads users after server proof", async ({ target, button, action }) => {
    const user = userEvent.setup();
    renderUsers();
    await user.click(await screen.findByRole("button", { name: button }));
    const dialog = screen.getByRole("dialog", { name: `${action}: ${target.name}` });
    const modal = within(dialog);
    expect(modal.getByLabelText("Current owner PIN")).toHaveFocus();
    for (const label of ["Current owner PIN", "New staff PIN", "Confirm new staff PIN"]) {
      expect(modal.getByLabelText(label)).toHaveAttribute("type", "password");
    }
    await enterPins(user, dialog);
    await user.click(modal.getByRole("button", { name: action, exact: true }));
    expect(await screen.findByRole("button", { name: `Reset PIN for ${target.name}` })).toBeVisible();
    expect(calls(resetCommand)).toEqual([[
      resetCommand, { user_id: target.id, new_pin: "234567", owner_pin: "123456", _cid: expect.any(String) }, undefined,
    ]]);
    await waitFor(() => expect(calls("list_users")).toHaveLength(2));
    expect(staff.find((row) => row.id === target.id)).toEqual({ ...target, is_active: true });
    expect(screen.queryByRole("button", { name: /Reset PIN for Owner|Reactivate Owner/ })).not.toBeInTheDocument();
  });

  it("blocks mismatched PINs, restores trigger focus on cancel, and does not retain credentials", async () => {
    const user = userEvent.setup();
    renderUsers();
    const trigger = await screen.findByRole("button", { name: "Reset PIN for Stocker B" });
    await user.click(trigger);
    let dialog = screen.getByRole("dialog", { name: "Reset PIN: Stocker B" });
    await enterPins(user, dialog, "333333");
    expect(within(dialog).getByText("PINs do not match.")).toBeVisible();
    expect(within(dialog).getByRole("button", { name: "Reset PIN", exact: true })).toBeDisabled();
    await user.click(within(dialog).getByRole("button", { name: "Cancel" }));
    expect(trigger).toHaveFocus();
    expect(calls(resetCommand)).toHaveLength(0);
    await user.click(trigger);
    dialog = screen.getByRole("dialog", { name: "Reset PIN: Stocker B" });
    expect(within(dialog).getByLabelText("Current owner PIN")).toHaveValue("");
    expect(within(dialog).getByLabelText("New staff PIN")).toHaveValue("");
    expect(within(dialog).getByLabelText("Confirm new staff PIN")).toHaveValue("");
  });

  it.each([
    { code: "wrong_pin", user_message: "Incorrect PIN" },
    { code: "conflict", user_message: "Another active account already uses this name." },
  ])("shows $code without refreshing or enabling staff", async (failure) => {
    resetReply.mockRejectedValueOnce({ ...failure, message: "Internal detail" });
    const user = userEvent.setup();
    renderUsers();
    await user.click(await screen.findByRole("button", { name: "Reactivate Cashier A" }));
    const dialog = screen.getByRole("dialog", { name: "Reactivate: Cashier A" });
    await enterPins(user, dialog);
    await user.click(within(dialog).getByRole("button", { name: "Reactivate", exact: true }));
    expect(await within(dialog).findByText(failure.user_message)).toBeVisible();
    expect(within(dialog).queryByText("Internal detail")).not.toBeInTheDocument();
    expect(within(dialog).getByLabelText("Current owner PIN")).toHaveValue("");
    expect(within(dialog).getByLabelText("New staff PIN")).toHaveValue("");
    expect(within(dialog).getByLabelText("Confirm new staff PIN")).toHaveValue("");
    expect(calls("list_users")).toHaveLength(1);
    expect(staff.find((row) => row.id === cashier.id)?.is_active).toBe(false);
  });

  it("drops unsent PINs on owner generation change and ignores a late result after lock", async () => {
    const user = userEvent.setup();
    renderUsers();
    const action = await screen.findByRole("button", { name: "Reset PIN for Stocker B" });
    await user.click(action);
    const previous = screen.getByRole("dialog", { name: "Reset PIN: Stocker B" });
    await enterPins(user, previous);
    act(() => signIn("owner", "real", "43"));
    expect(previous).not.toBeInTheDocument();
    fireEvent.submit(previous.querySelector("form")!);
    expect(calls(resetCommand)).toHaveLength(0);
    await user.click(action);
    const current = screen.getByRole("dialog", { name: "Reset PIN: Stocker B" });
    expect(within(current).getByLabelText("Current owner PIN")).toHaveValue("");
    let finish!: (value: typeof stocker) => void;
    resetReply.mockReturnValueOnce(new Promise((resolve) => { finish = resolve; }));
    await enterPins(user, current);
    await user.click(within(current).getByRole("button", { name: "Reset PIN", exact: true }));
    expect(calls(resetCommand)[0]?.[1]).toMatchObject({ user_id: stocker.id });
    act(() => useSecurity.getState().setLocked());
    await act(async () => finish(stocker));
    expect(current).not.toBeInTheDocument();
    expect(calls("list_users")).toHaveLength(1);
  });

  it.each([
    { name: "closes and reopens with the identical ready object", statuses: [undefined, ready] },
    { name: "changes ready revision", statuses: [{ ...ready, revision: "B" }] },
  ])("invalidates the USB snapshot when it $name before a React commit", async ({ statuses }) => {
    const usb = usbFixture();
    const user = userEvent.setup();
    renderUsers(usb.gate);
    const trigger = await screen.findByRole("button", { name: "Reset PIN for Stocker B" });
    await user.click(trigger);
    const old = screen.getByRole("dialog", { name: "Reset PIN: Stocker B" });
    await enterPins(user, old);
    await act(async () => {
      statuses.forEach(usb.publish);
      expect(old).toBeInTheDocument();
      fireEvent.submit(old.querySelector("form")!);
    });
    expect(calls(resetCommand)).toHaveLength(0);
    expect(calls("list_users")).toHaveLength(1);
    expect(old).not.toBeInTheDocument();
    expect(usb.listeners.size).toBe(0);
    await user.click(trigger);
    const fresh = within(screen.getByRole("dialog", { name: "Reset PIN: Stocker B" }));
    for (const label of ["Current owner PIN", "New staff PIN", "Confirm new staff PIN"]) {
      expect(fresh.getByLabelText(label)).toHaveValue("");
    }
  });

  it("starts with blank PINs when the same staff dialog reopens in the invalidation batch", async () => {
    const usb = usbFixture();
    const user = userEvent.setup();
    renderUsers(usb.gate);
    const trigger = await screen.findByRole("button", { name: "Reactivate Cashier A" });
    await user.click(trigger);
    const old = screen.getByRole("dialog", { name: "Reactivate: Cashier A" });
    await enterPins(user, old);
    act(() => {
      usb.publish(undefined);
      usb.publish(ready);
      expect(old).toBeInTheDocument();
      fireEvent.click(trigger);
    });
    expect(old).not.toBeInTheDocument();
    const fresh = within(screen.getByRole("dialog", { name: "Reactivate: Cashier A" }));
    for (const label of ["Current owner PIN", "New staff PIN", "Confirm new staff PIN"]) {
      expect(fresh.getByLabelText(label)).toHaveValue("");
    }
    expect(usb.listeners.size).toBe(1);
    expect(calls(resetCommand)).toHaveLength(0);
  });

  it("keeps PINs on an unchanged USB snapshot and unsubscribes on cancel, reopen and unmount", async () => {
    const usb = usbFixture();
    const user = userEvent.setup();
    const view = renderUsers(usb.gate);
    const trigger = await screen.findByRole("button", { name: "Reset PIN for Stocker B" });
    await user.click(trigger);
    const dialog = screen.getByRole("dialog", { name: "Reset PIN: Stocker B" });
    await enterPins(user, dialog);
    act(() => usb.publish({ ...ready }));
    expect(within(dialog).getByLabelText("Current owner PIN")).toHaveValue("123456");
    expect(usb.listeners.size).toBe(1);
    await user.click(within(dialog).getByRole("button", { name: "Cancel" }));
    expect(usb.listeners.size).toBe(0);
    expect(trigger).toHaveFocus();
    await user.click(trigger);
    expect(usb.listeners.size).toBe(1);
    view.unmount();
    expect(usb.listeners.size).toBe(0);
    expect(calls(resetCommand)).toHaveLength(0);
  });

  it("ignores in-flight staff success after a USB snapshot pulse before a React commit", async () => {
    const success = vi.spyOn(toast, "success");
    let finish!: (value: typeof stocker) => void;
    resetReply.mockReturnValueOnce(new Promise((resolve) => { finish = resolve; }));
    const usb = usbFixture();
    const user = userEvent.setup();
    renderUsers(usb.gate);
    await user.click(await screen.findByRole("button", { name: "Reset PIN for Stocker B" }));
    const dialog = screen.getByRole("dialog", { name: "Reset PIN: Stocker B" });
    await enterPins(user, dialog);
    await user.click(within(dialog).getByRole("button", { name: "Reset PIN", exact: true }));
    expect(calls(resetCommand)).toHaveLength(1);
    await act(async () => {
      usb.publish(undefined);
      usb.publish(ready);
      expect(dialog).toBeInTheDocument();
      finish(stocker);
    });
    expect(dialog).not.toBeInTheDocument();
    expect(success).not.toHaveBeenCalled();
    expect(calls("list_users")).toHaveLength(1);
    expect(usb.listeners.size).toBe(0);
  });

  it("does not offer PIN changes to staff", async () => {
    signIn("cashier", "real");
    renderUsers();
    expect(await screen.findByText("Cashier A")).toBeVisible();
    expect(screen.queryByRole("button", { name: /Reset PIN|Reactivate/ })).not.toBeInTheDocument();
  });

  it("renders the same users table and wrong-PIN failure in real, decoy and duress sessions", async () => {
    const seen: string[] = [];
    for (const pinRole of ["real", "decoy", "duress"] as const) {
      signIn("owner", pinRole);
      resetReply.mockRejectedValueOnce(pinRole === "real"
        ? { code: "wrong_pin", message: "wrong pin", user_message: "Incorrect PIN" }
        : { code: "unauthorized", message: "owner verification failed", user_message: "Session expired. Please sign in again." });
      const user = userEvent.setup();
      const view = renderUsers();
      await user.click(await screen.findByRole("button", { name: "Reactivate Cashier A" }));
      const dialog = screen.getByRole("dialog", { name: "Reactivate: Cashier A" });
      await enterPins(user, dialog);
      await user.click(within(dialog).getByRole("button", { name: "Reactivate", exact: true }));
      expect(await within(dialog).findByText("Incorrect PIN")).toBeVisible();
      seen.push((view.container.innerHTML + dialog.innerHTML).replace(/_r_[0-9a-z]+_/g, "useId"));
      view.unmount();
    }
    expect(seen[1]).toBe(seen[0]);
    expect(seen[2]).toBe(seen[0]);
  });

  it("renders the same USB trust panel in real, decoy and duress sessions", async () => {
    const seen: string[] = [];
    for (const pinRole of ["real", "decoy", "duress"] as const) {
      signIn("owner", pinRole);
      const client = new QueryClient({ defaultOptions: { queries: { retry: false } } });
      const view = render(<QueryClientProvider client={client}>
        <UsbGateContext.Provider value={usbFixture().gate}><UsbTrustPanel /></UsbGateContext.Provider>
      </QueryClientProvider>);
      expect(await screen.findByText("No remembered USB approvals")).toBeVisible();
      seen.push(view.container.innerHTML);
      view.unmount();
    }
    expect(seen).toEqual([seen[0], seen[0], seen[0]]);
    expect(calls("cmd_usb_trust_list")).toHaveLength(1);
  });
});

it("publishes actual USB monitor refresh and cleanup synchronously despite a throwing subscriber", async () => {
  const { result, unmount } = renderHook(useUsbGateMonitor);
  await waitFor(() => expect(result.current.status).toEqual(ready));
  const gate = result.current;
  const throwing = vi.fn(() => { throw new Error("Subscriber test failure"); });
  const stop = gate.subscribe(throwing);
  const seen = vi.fn((status: UsbGate["status"]) => [status, gate.current(), isUsbAccessSuspended()]);
  gate.subscribe(seen);
  await act(async () => {
    const refresh = gate.refresh();
    expect(seen.mock.results[0]?.value).toEqual([undefined, undefined, true]);
    expect(await refresh).toEqual(ready);
    expect(seen.mock.results[1]?.value).toEqual([ready, ready, false]);
  });
  expect(throwing).toHaveBeenCalledTimes(2);
  stop();
  unmount();
  expect(throwing).toHaveBeenCalledTimes(2);
  expect(seen.mock.results[2]?.value).toEqual([undefined, undefined, false]);
});

it("describes both Fake Shop PINs accurately without changing the provisioning payload", async () => {
  const user = userEvent.setup();
  const onComplete = vi.fn();
  const continueStep = () => user.click(screen.getByRole("button", { name: "Continue" }));
  const { container } = render(<PdeSetupWizard onComplete={onComplete} onCancel={vi.fn()} />);
  expect(container).toHaveTextContent(/Neither PIN deletes real shop data, security keys, or backups/);
  await continueStep();
  await user.type(screen.getByLabelText(/^Fake PIN/), "283461");
  await user.type(screen.getByLabelText(/^Confirm fake PIN/), "283461");
  await continueStep();
  expect(screen.getByText("Emergency PIN does not erase data")).toBeVisible();
  expect(container).toHaveTextContent(/opens the same Fake Shop as the fake PIN/);
  await user.type(screen.getByLabelText(/^Emergency PIN \*/), "715304");
  await user.type(screen.getByLabelText(/^Confirm emergency PIN/), "715304");
  await continueStep();
  await continueStep();
  expect(container).toHaveTextContent(/fake PIN and emergency PIN open the same Fake Shop/);
  expect(container).not.toHaveTextContent(/permanently deletes|cannot distinguish/);
  await user.click(screen.getByRole("button", { name: "Set up fake shop" }));
  await waitFor(() => expect(onComplete).toHaveBeenCalledOnce());
  expect(calls("provision_decoy_db")[0]?.[1]).toEqual({
    decoy_pin: "283461", duress_pin: "715304", fake_shop_name: "Sunrise Paints", _cid: expect.any(String),
  });
});
