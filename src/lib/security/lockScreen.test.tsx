import { act, fireEvent, render, screen, waitFor } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";

import { LockScreen } from "./lockScreen";
import { useSecurity } from "./state";
import type { LockoutStatus } from "./ipc";

const openStatus = () => ({ locked_until: null, server_now: Date.now() });
const status = vi.fn<() => LockoutStatus | Promise<LockoutStatus> | null>();
const authenticate = vi.fn();
const count = (name: string) => __tauriInvokeMock.mock.calls.filter(([command]) => command === name).length;

beforeEach(() => {
  useSecurity.getState().reset();
  useSecurity.getState().setPhase("locked");
  useSecurity.getState().setLoginUsers([
    { id: 1, name: "Owner", role: "owner" },
    { id: 2, name: "Asha", role: "cashier" },
  ]);
  status.mockReset().mockImplementation(openStatus);
  authenticate.mockReset();
  __tauriInvokeMock.mockImplementation(async (command, args) => {
    if (command === "get_lockout_status") return status();
    if (command === "unlock" || command === "login_user") return authenticate(command, args);
    return undefined;
  });
});

describe("LockScreen account switcher", () => {
  it("focuses the PIN after status verifies and submits it with Enter", async () => {
    authenticate.mockResolvedValue({
      user: { id: 1, name: "Owner", role: "owner" },
      locked: false,
      pin_role: "real",
      generation: "2",
    });

    render(<LockScreen />);

    const pin = screen.getByLabelText("Six digit PIN");
    await waitFor(() => expect(pin).toHaveFocus());

    await userEvent.type(pin, "123456{Enter}");

    await waitFor(() => {
      expect(globalThis.__tauriInvokeMock).toHaveBeenCalledWith(
        "unlock",
        expect.objectContaining({ pin: "123456" }),
        undefined,
      );
    });
  });

  it("logs in the selected staff account when multiple users are available", async () => {
    authenticate.mockResolvedValue({
      user: { id: 2, name: "Asha", role: "cashier" },
      locked: false,
      pin_role: "real",
      generation: "2",
    });

    render(<LockScreen />);

    expect(screen.queryByRole("combobox", { name: "Account" })).not.toBeInTheDocument();
    await userEvent.click(screen.getByRole("radio", { name: "Asha — cashier" }));
    expect(screen.getByLabelText("Asha PIN")).toBeInTheDocument();

    await userEvent.type(screen.getByLabelText("Six digit PIN"), "123456");
    await userEvent.click(screen.getByRole("button", { name: "Unlock" }));

    await waitFor(() => {
      expect(globalThis.__tauriInvokeMock).toHaveBeenCalledWith(
        "login_user",
        expect.objectContaining({ name: "Asha", pin: "123456" }),
        undefined,
      );
    });
    expect(useSecurity.getState().session.user?.name).toBe("Asha");
  });

  it("does not count infrastructure failures as wrong PIN attempts", async () => {
    authenticate.mockRejectedValue(new Error("Tauri IPC bridge is unavailable"));
    render(<LockScreen />);
    await waitFor(() => expect(screen.getByLabelText("Six digit PIN")).toBeEnabled());

    await userEvent.type(screen.getByLabelText("Six digit PIN"), "123456{Enter}");

    expect(await screen.findByText("Tauri IPC bridge is unavailable")).toBeInTheDocument();
    expect(screen.queryByText(/Failed attempts:/)).not.toBeInTheDocument();
  });

  it("counts a wrong PIN response", async () => {
    authenticate.mockRejectedValue({
      code: "wrong_pin",
      message: "Incorrect PIN",
      user_message: "Incorrect PIN",
    });
    render(<LockScreen />);
    await waitFor(() => expect(screen.getByLabelText("Six digit PIN")).toBeEnabled());

    await userEvent.type(screen.getByLabelText("Six digit PIN"), "123456{Enter}");

    expect(await screen.findByText("Incorrect PIN")).toBeInTheDocument();
    const attempts = screen.getAllByRole("alert").find((element) => element.textContent?.includes("Failed attempts: 1/5"));
    expect(attempts).toBeDefined();
  });
});

describe("LockScreen lockout lifecycle", () => {
  beforeEach(() => {
    vi.useFakeTimers({ toFake: ["Date", "setInterval", "clearInterval"] });
    vi.setSystemTime(new Date("2026-01-01T00:00:00Z"));
  });

  afterEach(() => {
    vi.useRealTimers();
  });

  async function advance(ms: number) {
    await act(async () => { await vi.advanceTimersByTimeAsync(ms); });
  }

  async function mount() {
    const mounted = render(<LockScreen />);
    await act(async () => {});
    return mounted;
  }

  it("counts down against server time, confirms expiry once, and never retries a PIN", async () => {
    const serverNow = Date.now() + 60_000;
    const persistedUntil = serverNow + 900_000;
    status.mockReturnValueOnce({ locked_until: persistedUntil, server_now: serverNow });
    await mount();
    expect(screen.getByText("15m 0s remaining")).toBeInTheDocument();
    const pin = screen.getByLabelText("Six digit PIN");
    expect(pin).toBeDisabled();
    fireEvent.change(pin, { target: { value: "123456" } });
    await act(async () => { fireEvent.submit(pin.closest("form")!); });
    expect(count("unlock")).toBe(0);
    await advance(10_000);
    expect(screen.getByText("14m 50s remaining")).toBeInTheDocument();
    expect(status).toHaveBeenCalledTimes(1);

    let confirmExpiry!: (value: LockoutStatus) => void;
    status.mockReturnValueOnce(new Promise((resolve) => { confirmExpiry = resolve; }));
    await advance(890_000);
    expect(pin).toBeDisabled();
    expect(screen.getByText("Checking PIN lockout…")).toBeInTheDocument();
    expect(status).toHaveBeenCalledTimes(2);
    await act(async () => confirmExpiry(openStatus()));
    expect(pin).toBeEnabled();
    expect(pin).toHaveValue("");
    expect(screen.getByRole("button", { name: "Unlock" })).toBeDisabled();
    await advance(5_000);
    expect(status).toHaveBeenCalledTimes(2);
    expect(authenticate).not.toHaveBeenCalled();
  });

  it("restores a persisted deadline on mount and remount, without a PIN attempt", async () => {
    const persistedUntil = Date.now() + 900_000;
    status.mockImplementation(() => ({ locked_until: persistedUntil, server_now: Date.now() }));
    const first = await mount();
    expect(screen.getByText("15m 0s remaining")).toBeInTheDocument();
    expect(vi.getTimerCount()).toBe(1);
    first.unmount();
    expect(vi.getTimerCount()).toBe(0);
    await advance(300_000);
    await mount();
    expect(screen.getByText("10m 0s remaining")).toBeInTheDocument();
    expect(screen.getByLabelText("Six digit PIN")).toBeDisabled();
    expect(status).toHaveBeenCalledTimes(2);
    expect(authenticate).not.toHaveBeenCalled();
  });

  it("refreshes after foregrounding from sleep and coalesces concurrent foreground events", async () => {
    const persistedUntil = Date.now() + 900_000;
    status.mockImplementation(() => ({ locked_until: persistedUntil, server_now: Date.now() }));
    await mount();
    vi.setSystemTime(Date.now() + 695_000);
    await act(async () => {
      window.dispatchEvent(new Event("focus"));
      document.dispatchEvent(new Event("visibilitychange"));
    });
    expect(screen.getByText("3m 25s remaining")).toBeInTheDocument();
    expect(status).toHaveBeenCalledTimes(2);
  });

  it("fails closed on an invalid status or IPC failure and retries only the read", async () => {
    status.mockReturnValueOnce(null).mockRejectedValueOnce(new Error("sidecar unreadable"));
    await mount();
    const pin = screen.getByLabelText("Six digit PIN");
    expect(screen.getByText("Could not check PIN lockout")).toBeInTheDocument();
    expect(pin).toBeDisabled();
    await act(async () => { fireEvent.click(screen.getByRole("button", { name: "Retry PIN status" })); });
    expect(screen.getByText("Could not check PIN lockout")).toBeInTheDocument();
    await act(async () => { fireEvent.submit(pin.closest("form")!); });
    expect(authenticate).not.toHaveBeenCalled();
    await act(async () => { fireEvent.click(screen.getByRole("button", { name: "Retry PIN status" })); });
    expect(pin).toBeEnabled();
    expect(status).toHaveBeenCalledTimes(3);
    expect(authenticate).not.toHaveBeenCalled();
  });

  it("does not apply a delayed readiness reply from an unmounted screen or an old actor", async () => {
    let firstReply!: (value: LockoutStatus) => void;
    status.mockReturnValueOnce(new Promise((resolve) => { firstReply = resolve; }));
    const first = await mount();
    first.unmount();

    let currentReply!: (value: LockoutStatus) => void;
    status.mockReturnValueOnce(new Promise((resolve) => { currentReply = resolve; }));
    await mount();
    await act(async () => firstReply(openStatus()));
    expect(screen.getByText("Checking PIN lockout…")).toBeInTheDocument();
    await act(async () => {
      useSecurity.getState().setPhase("restore-recovery");
      currentReply(openStatus());
    });
    expect(screen.getByLabelText("Six digit PIN")).toBeDisabled();
    expect(authenticate).not.toHaveBeenCalled();
  });

  it("refreshes status after a locked_out reply and clears the submitted PIN", async () => {
    authenticate.mockRejectedValue({ code: "locked_out", message: "Locked out", locked_until: Date.now() + 900_000 });
    await mount();
    status.mockReturnValueOnce({ locked_until: Date.now() + 900_000, server_now: Date.now() });
    const pin = screen.getByLabelText("Six digit PIN");
    await act(async () => { fireEvent.change(pin, { target: { value: "123456" } }); });
    await act(async () => { fireEvent.submit(pin.closest("form")!); });
    expect(screen.getByText("15m 0s remaining")).toBeInTheDocument();
    expect(pin).toBeDisabled();
    expect(pin).toHaveValue("");
    expect(count("unlock")).toBe(1);
    expect(status).toHaveBeenCalledTimes(2);
  });
});
