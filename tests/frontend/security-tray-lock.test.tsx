import { QueryClientProvider } from "@tanstack/react-query";
import { act, fireEvent, render, screen } from "@testing-library/react";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import App from "../../src/App";
import { toast } from "../../src/lib/feedback/toast";
import { queryClient } from "../../src/lib/query/queryClient";
import type { LockAcknowledgement } from "../../src/lib/security/ipc";
import { LOCKED_SESSION, useSecurity } from "../../src/lib/security/state";
import { ThemeProvider } from "../../src/lib/theme";

const { listeners } = vi.hoisted(() => ({
  listeners: new Map<string, (event: { payload: LockAcknowledgement }) => void>(),
}));

vi.mock("@tauri-apps/api/event", () => ({
  emit: vi.fn(),
  listen: async (event: string, callback: (event: { payload: LockAcknowledgement }) => void) => {
    listeners.set(event, callback);
    return () => { if (listeners.get(event) === callback) listeners.delete(event); };
  },
}));

const generation = "9007199254740993";
const nextGeneration = "9007199254740994";
const ack = { source_generation: generation };
const lockIpc = vi.fn<() => Promise<LockAcknowledgement | null>>();
const shopDataKey = ["tray-test", "shop-data"];

beforeEach(() => {
  window.history.replaceState(null, "", "#/missing-page");
  useSecurity.getState().reset();
  lockIpc.mockReset().mockResolvedValue(ack);
  __tauriInvokeMock.mockImplementation(async (command) => {
    switch (command) {
      case "get_lockout_status": return { locked_until: null, server_now: Date.now() };
      case "cmd_usb_gate_status": return { state: "unsupported", revision: "unsupported", fault: null, incident_review_required: false, pending: [] };
      case "app_bootstrap": return { kind: "unlocked", user_id: 7, user: "Cashier", role: "cashier", generation, pin_role: "real" };
      case "lock": return lockIpc();
      case "plugin:app|version": return "0.5.2";
      case "cmd_update_check": return { kind: "upToDate" };
      default: return null;
    }
  });
});

afterEach(() => {
  queryClient.clear();
  vi.useRealTimers();
});

async function openApp() {
  await act(async () => {
    render(
      <QueryClientProvider client={queryClient}>
        <ThemeProvider><App /></ThemeProvider>
      </QueryClientProvider>,
    );
  });
  expect(screen.getByRole("heading", { name: "Page not found" })).toBeInTheDocument();
  expect(useSecurity.getState().phase).toBe("unlocked");
  expect(listeners.has("tray:lock")).toBe(true);
}

function holdLock() {
  let resolve!: (result: LockAcknowledgement | null) => void;
  let reject!: (error: unknown) => void;
  const promise = new Promise<LockAcknowledgement | null>((ok, fail) => { resolve = ok; reject = fail; });
  const attempt = { promise, resolve, reject };
  lockIpc.mockReturnValueOnce(attempt.promise);
  return attempt;
}

function lockEvent(event: "tray:lock" | "app://session-locked", source = generation) {
  listeners.get(event)!({ payload: { source_generation: source } });
}

function expectNoShopAccess() {
  expect(screen.queryByRole("heading", { name: "Page not found" })).not.toBeInTheDocument();
  expect(screen.queryByRole("button", { name: "Unlock" })).not.toBeInTheDocument();
  expect(useSecurity.getState().isUnlocked()).toBe(false);
}

describe("tray app lock", () => {
  it("hides and clears shop data, dedupes events, and clears the session after canonical teardown", async () => {
    vi.useFakeTimers();
    await openApp();
    queryClient.setQueryData(shopDataKey, "Private shop data");
    const attempt = holdLock();
    const manualLock = screen.getAllByRole("button", { name: "Lock app" })[0];

    await act(async () => {
      lockEvent("tray:lock");
      expect(lockIpc).toHaveBeenCalledOnce();
      vi.advanceTimersByTime(15 * 60 * 1_000);
      fireEvent.click(manualLock);
      lockEvent("tray:lock");
    });
    expect(lockIpc).toHaveBeenCalledOnce();
    expect(__tauriInvokeMock).toHaveBeenCalledWith(
      "lock", expect.objectContaining({ source_generation: generation, _cid: expect.any(String) }), undefined,
    );
    expect(screen.getByRole("status")).toHaveTextContent("Locking the app");
    expectNoShopAccess();
    expect(queryClient.getQueryData(shopDataKey)).toBeUndefined();
    expect(useSecurity.getState().session.locked).toBe(false);

    await act(async () => attempt.resolve(ack));

    expect(useSecurity.getState().phase).toBe("locked");
    expect(useSecurity.getState().session).toEqual(LOCKED_SESSION);
    expect(screen.getByRole("button", { name: "Unlock" })).toBeInTheDocument();
    await act(async () => lockEvent("tray:lock"));
    expect(lockIpc).toHaveBeenCalledOnce();
  });

  it.each(["tray", "manual", "idle"])("keeps a failed %s lock private and unconfirmed until a successful retry", async (origin) => {
    vi.useFakeTimers();
    await openApp();
    const attempt = holdLock();

    await act(async () => {
      if (origin === "idle") vi.advanceTimersByTime(15 * 60 * 1_000);
      else if (origin === "manual") fireEvent.click(screen.getAllByRole("button", { name: "Lock app" })[0]);
      else lockEvent("tray:lock");
      expect(lockIpc).toHaveBeenCalledOnce();
      lockEvent("tray:lock");
      lockEvent("app://session-locked", nextGeneration);
    });
    expect(lockIpc).toHaveBeenCalledOnce();
    expect(useSecurity.getState().phase).toBe("locking");
    expectNoShopAccess();

    await act(async () => attempt.reject({ code: "internal", message: "Private database detail" }));
    await act(async () => lockEvent("app://session-locked", nextGeneration));

    const failure = screen.getByRole("alert");
    expect(failure).toHaveTextContent("App lock could not be confirmed");
    expect(failure).toHaveTextContent("quit the app");
    expect(failure).not.toHaveTextContent("Private database detail");
    expectNoShopAccess();
    expect(useSecurity.getState().phase).toBe("lock-failed");
    expect(useSecurity.getState().session.locked).toBe(false);

    await act(async () => fireEvent.click(screen.getByRole("button", { name: "Retry app lock" })));
    expect(lockIpc).toHaveBeenCalledTimes(2);
    expect(useSecurity.getState().session).toEqual(LOCKED_SESSION);
    expect(screen.getByRole("button", { name: "Unlock" })).toBeInTheDocument();
  });

  it("accepts the current native ACK before a null IPC response and ignores it after unlock", async () => {
    await openApp();
    const attempt = holdLock();
    await act(async () => lockEvent("tray:lock"));
    await act(async () => lockEvent("app://session-locked"));
    expect(useSecurity.getState().phase).toBe("locked");
    await act(async () => {
      useSecurity.getState().acceptUnlock({
        user: { id: 7, name: "Cashier", role: "cashier" }, locked: false, pin_role: "real", generation: nextGeneration,
      }, generation);
      attempt.resolve(null);
      lockEvent("app://session-locked");
    });
    expect(useSecurity.getState().phase).toBe("unlocked");
    expect(screen.getByRole("heading", { name: "Page not found" })).toBeInTheDocument();
  });

  it("accepts the current native ACK after an unconfirmed IPC response", async () => {
    await openApp();
    lockIpc.mockResolvedValueOnce(null);
    await act(async () => lockEvent("tray:lock"));
    expect(useSecurity.getState().phase).toBe("lock-failed");
    await act(async () => lockEvent("app://session-locked"));
    expect(useSecurity.getState().phase).toBe("locked");
    expect(screen.getByRole("button", { name: "Unlock" })).toBeInTheDocument();
  });

  it.each([null, { source_generation: nextGeneration }])("does not accept a missing or mismatched acknowledgement (%j)", async (response) => {
    await openApp();
    lockIpc.mockResolvedValueOnce(response);
    await act(async () => lockEvent("tray:lock"));
    expect(useSecurity.getState().phase).toBe("lock-failed");
    expectNoShopAccess();
  });

  it("does not send an unfenced request when the session has no server generation", async () => {
    await openApp();
    await act(async () => {
      const security = useSecurity.getState();
      security.setSession({ ...security.session, generation: undefined });
      lockEvent("tray:lock");
      fireEvent.click(screen.getAllByRole("button", { name: "Lock app" })[0]);
    });
    expect(lockIpc).not.toHaveBeenCalled();
    expect(useSecurity.getState().phase).toBe("lock-failed");
    expectNoShopAccess();
  });

  it.each(["resolved", "rejected"])("ignores a stale %s lock result and stale tray/native events after a new session", async (outcome) => {
    await openApp();
    const attempt = holdLock();
    await act(async () => lockEvent("tray:lock"));
    await act(async () => {
      const security = useSecurity.getState();
      security.setSession({ ...security.session, generation: nextGeneration });
      security.setPhase("unlocked");
      if (outcome === "resolved") attempt.resolve(ack);
      else attempt.reject({ code: "unauthorized", message: "denied: no session" });
      lockEvent("tray:lock");
      lockEvent("app://session-locked");
    });
    expect(lockIpc).toHaveBeenCalledOnce();
    expect(useSecurity.getState().session.generation).toBe(nextGeneration);
    expect(useSecurity.getState().phase).toBe("unlocked");
    expect(screen.getByRole("heading", { name: "Page not found" })).toBeInTheDocument();

    await act(async () => lockEvent("app://session-locked", nextGeneration));
    expect(useSecurity.getState().session).toEqual(LOCKED_SESSION);
    expect(screen.getByRole("button", { name: "Unlock" })).toBeInTheDocument();
  });

  it("keeps protected toasts hidden while pending or locked and does not show them on unlock", async () => {
    await openApp();
    const attempt = holdLock();
    const originalSession = useSecurity.getState().session;
    await act(async () => { toast.error("Protected shop toast"); });
    expect(screen.getByText("Protected shop toast")).toBeInTheDocument();

    await act(async () => lockEvent("tray:lock"));
    expect(screen.queryByText("Protected shop toast")).not.toBeInTheDocument();
    await act(async () => { await Promise.resolve().then(() => toast.error("Late protected shop toast")); });
    expect(screen.queryByText("Late protected shop toast")).not.toBeInTheDocument();

    await act(async () => attempt.resolve(ack));
    await act(async () => { await Promise.resolve().then(() => toast.error("Locked protected shop toast")); });
    expect(screen.queryByText("Locked protected shop toast")).not.toBeInTheDocument();

    await act(async () => {
      const security = useSecurity.getState();
      security.setSession({ ...originalSession, generation: nextGeneration });
      security.setPhase("unlocked");
    });
    expect(screen.getByRole("heading", { name: "Page not found" })).toBeInTheDocument();
    expect(screen.queryByText(/protected shop toast/i)).not.toBeInTheDocument();
  });
});
