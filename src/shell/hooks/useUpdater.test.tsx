import { act, cleanup, renderHook, waitFor } from "@testing-library/react";
import { afterEach, beforeEach, expect, it, vi } from "vitest";

import type { UpdatePromptKind } from "@/domain/types";
import { setUsbAccessSuspended, useSecurity } from "@/lib/security/state";
import * as updaterIpc from "@/shell/lib/ipc";
import { useUpdater } from "./useUpdater";

vi.mock("@tauri-apps/api/app", () => ({ getVersion: vi.fn(async () => "0.5.3") }));
vi.mock("@/shell/lib/ipc", () => ({
  cmdUpdateApply: vi.fn(), cmdUpdateCheck: vi.fn(), cmdUpdateCancel: vi.fn(),
}));

const check = vi.mocked(updaterIpc.cmdUpdateCheck);
const apply = vi.mocked(updaterIpc.cmdUpdateApply);
const cancel = vi.mocked(updaterIpc.cmdUpdateCancel);
const offer = { kind: "updateAvailable", offerId: "offer", version: "0.5.4", notes: null } as const;
const attempt = { offerId: offer.offerId, mode: "restartNow", quitGeneration: null } as const;

function deferred<T>() {
  let finish!: (value: T) => void;
  const pending = new Promise<T>((resolve) => { finish = resolve; });
  return { pending, finish };
}

function unlock(id = 1, generation = "101") {
  useSecurity.getState().acceptSession({ user: { id, name: "Cashier", role: "cashier" }, locked: false, pinRole: "real", generation });
}

beforeEach(() => {
  vi.resetAllMocks();
  useSecurity.getState().reset();
  setUsbAccessSuspended(false);
  unlock();
  check.mockResolvedValue(offer);
  apply.mockResolvedValue({ kind: "cancelled" });
  cancel.mockResolvedValue(undefined);
});

afterEach(() => {
  cleanup();
  setUsbAccessSuspended(false);
  useSecurity.getState().reset();
});

it("starts one authorized check and never claims current before its result", async () => {
  const response = deferred<UpdatePromptKind>();
  check.mockReturnValue(response.pending);
  const { result, rerender } = renderHook(({ enabled }) => useUpdater(enabled), { initialProps: { enabled: false } });
  expect(check).not.toHaveBeenCalled();
  expect(result.current.pending).toEqual({ kind: "checking" });
  rerender({ enabled: true });
  rerender({ enabled: true });
  act(() => { void result.current.check(); });
  expect(check).toHaveBeenCalledOnce();
  expect(result.current.pending).toEqual({ kind: "checking" });
  await act(async () => response.finish({ kind: "upToDate" }));
  expect(result.current.pending.kind).toBe("upToDate");
  expect(result.current.currentVersion).toBe("0.5.3");
});

it.each(["failure", "no offer"] as const)("a completed recheck invalidates old consent on %s", async (outcome) => {
  const { result } = renderHook(() => useUpdater(true));
  await waitFor(() => expect(result.current.pending).toEqual(offer));
  act(() => result.current.arm());
  expect(result.current.getArmedOffer()).toEqual(offer);
  expect(apply).not.toHaveBeenCalled();
  if (outcome === "failure") check.mockRejectedValueOnce(new Error("Network unavailable"));
  else check.mockResolvedValueOnce({ kind: "upToDate" });
  await act(() => result.current.check());
  expect(result.current.pending.kind).toBe(outcome === "failure" ? "checkFailed" : "upToDate");
  expect(result.current.getArmedOffer()).toBeNull();
  expect(await result.current.start(attempt)).toBe("stale");
  expect(apply).not.toHaveBeenCalled();
});

it("ignores stale progress and forbids cancellation after install commits", async () => {
  const response = deferred<{ kind: "cancelled" }>();
  apply.mockReturnValue(response.pending);
  const { result } = renderHook(() => useUpdater(true));
  await waitFor(() => expect(result.current.pending).toEqual(offer));
  act(() => { void result.current.start(attempt); });
  await waitFor(() => expect(apply).toHaveBeenCalledOnce());
  const [sent, id, onProgress] = apply.mock.calls[0];
  expect(sent).toEqual(attempt);
  expect(typeof id).toBe("string");
  act(() => onProgress({ operationId: "older-operation", phase: "installing" }));
  expect(result.current.operation?.progress.phase).toBe("downloading");
  act(() => onProgress({ operationId: id, phase: "installing" }));
  act(() => onProgress({ operationId: id, phase: "verifying" }));
  expect(result.current.operation?.progress.phase).toBe("installing");
  await act(() => result.current.cancel());
  expect(cancel).not.toHaveBeenCalled();
  await act(async () => response.finish({ kind: "cancelled" }));
});

it("cancels a transfer on session change, drains before rechecking, and drops stale results", async () => {
  const response = deferred<{ kind: "cancelled" }>();
  apply.mockReturnValue(response.pending);
  const { result } = renderHook(() => useUpdater(true));
  await waitFor(() => expect(result.current.pending).toEqual(offer));
  act(() => { void result.current.start(attempt); });
  await waitFor(() => expect(apply).toHaveBeenCalledOnce());
  const [, id, onProgress] = apply.mock.calls[0];
  act(() => unlock(2, "102"));
  expect(cancel).toHaveBeenCalledExactlyOnceWith(id);
  expect(result.current.operation).toBeNull();
  expect(result.current.draining).toBe(true);
  expect(check).toHaveBeenCalledOnce();
  act(() => onProgress({ operationId: id, phase: "installing" }));
  expect(result.current.operation).toBeNull();
  check.mockResolvedValueOnce({ kind: "unavailable" });
  await act(async () => response.finish({ kind: "cancelled" }));
  expect(result.current.draining).toBe(false);
  expect(result.current.pending).toEqual({ kind: "unavailable" });
  expect(result.current.failure).toBeNull();
});

it("serializes checks across an interrupted USB lease and ignores the old offer", async () => {
  const response = deferred<UpdatePromptKind>();
  check.mockReturnValueOnce(response.pending).mockResolvedValueOnce({ kind: "upToDate" });
  const { result, rerender } = renderHook(({ enabled }) => useUpdater(enabled), { initialProps: { enabled: true } });
  setUsbAccessSuspended(true);
  rerender({ enabled: false });
  setUsbAccessSuspended(false);
  rerender({ enabled: true });
  expect(check).toHaveBeenCalledOnce();
  await act(async () => response.finish(offer));
  expect(check).toHaveBeenCalledTimes(2);
  expect(result.current.pending).toEqual({ kind: "upToDate" });
  expect(result.current.getArmedOffer()).toBeNull();
});

it("rechecks hourly only without an offer, recovers from a failed check, stops on lock", async () => {
  vi.useFakeTimers();
  try {
    check.mockResolvedValue({ kind: "checkFailed", reason: "offline" });
    const { result, rerender } = renderHook(({ enabled }) => useUpdater(enabled), { initialProps: { enabled: true } });
    await act(async () => { await vi.advanceTimersByTimeAsync(0); });
    expect(check).toHaveBeenCalledOnce();
    await act(async () => { await vi.advanceTimersByTimeAsync(59 * 60 * 1000); });
    expect(check).toHaveBeenCalledOnce();
    check.mockResolvedValue({ kind: "upToDate" });
    await act(async () => { await vi.advanceTimersByTimeAsync(60 * 1000); });
    expect(check).toHaveBeenCalledTimes(2);
    expect(result.current.pending).toEqual({ kind: "upToDate" });
    check.mockResolvedValue(offer);
    await act(async () => { await vi.advanceTimersByTimeAsync(60 * 60 * 1000); });
    expect(result.current.pending).toEqual(offer);
    check.mockClear();
    await act(async () => { await vi.advanceTimersByTimeAsync(5 * 60 * 60 * 1000); });
    expect(check).not.toHaveBeenCalled();
    rerender({ enabled: false });
    await act(async () => { await vi.advanceTimersByTimeAsync(3 * 60 * 60 * 1000); });
    expect(check).not.toHaveBeenCalled();
  } finally {
    vi.useRealTimers();
  }
});

const HOUR = 60 * 60 * 1000;
const newer = { kind: "updateAvailable", offerId: "offer-2", version: "0.5.5", notes: null } as const;

async function dismissed() {
  const hook = renderHook(() => useUpdater(true));
  await act(async () => { await vi.advanceTimersByTimeAsync(0); });
  act(() => hook.result.current.later());
  check.mockClear();
  return hook;
}

it("never rechecks a shown or armed offer in the background", async () => {
  vi.useFakeTimers();
  try {
    const { result } = renderHook(() => useUpdater(true));
    await act(async () => { await vi.advanceTimersByTimeAsync(0); });
    check.mockClear();
    await act(async () => { await vi.advanceTimersByTimeAsync(3 * HOUR); });
    act(() => result.current.arm());
    await act(async () => { await vi.advanceTimersByTimeAsync(3 * HOUR); });
    expect(check).not.toHaveBeenCalled();
    expect(result.current.getArmedOffer()).toEqual(offer);
  } finally {
    vi.useRealTimers();
  }
});

it("refreshes a dismissed offer with its id: same or failed keeps Later, newer resets and notifies", async () => {
  vi.useFakeTimers();
  try {
    const { result } = await dismissed();
    check.mockResolvedValueOnce(offer);
    await act(async () => { await vi.advanceTimersByTimeAsync(HOUR); });
    expect(check).toHaveBeenLastCalledWith("offer");
    expect(result.current.dismissed).toBe(true);
    check.mockRejectedValueOnce(new Error("offline"));
    await act(async () => { await vi.advanceTimersByTimeAsync(HOUR); });
    expect(result.current.pending).toEqual(offer);
    expect(result.current.dismissed).toBe(true);
    check.mockResolvedValueOnce({ kind: "upToDate" });
    await act(async () => { await vi.advanceTimersByTimeAsync(HOUR); });
    expect(result.current.pending).toEqual(offer);
    check.mockResolvedValueOnce(newer);
    await act(async () => { await vi.advanceTimersByTimeAsync(HOUR); });
    expect(result.current.pending).toEqual(newer);
    expect(result.current.dismissed).toBe(false);
    expect(result.current.getOffer()).toEqual(newer);
  } finally {
    vi.useRealTimers();
  }
});

it.each(["arm", "start", "lock"] as const)("drops a newer refresh result after %s during the check", async (action) => {
  vi.useFakeTimers();
  try {
    const { result } = await dismissed();
    const response = deferred<UpdatePromptKind>();
    check.mockReturnValueOnce(response.pending);
    apply.mockReturnValue(deferred<{ kind: "cancelled" }>().pending);
    await act(async () => { await vi.advanceTimersByTimeAsync(HOUR); });
    expect(check).toHaveBeenCalledWith("offer");
    if (action === "arm") act(() => result.current.arm());
    else if (action === "start") act(() => { void result.current.start(attempt); });
    else act(() => useSecurity.getState().reset());
    await act(async () => response.finish(newer));
    expect(result.current.pending).not.toEqual(newer);
    if (action === "arm") expect(result.current.getArmedOffer()).toEqual(offer);
  } finally {
    vi.useRealTimers();
  }
});

it("a manual check waits out a refresh then runs its own check", async () => {
  vi.useFakeTimers();
  try {
    const { result } = await dismissed();
    const response = deferred<UpdatePromptKind>();
    check.mockReturnValueOnce(response.pending).mockResolvedValueOnce({ kind: "upToDate" });
    await act(async () => { await vi.advanceTimersByTimeAsync(HOUR); });
    let manual!: Promise<void>;
    act(() => { manual = result.current.check(); });
    await act(async () => response.finish(offer));
    await act(async () => { await manual; });
    expect(check).toHaveBeenCalledTimes(2);
    expect(check).toHaveBeenLastCalledWith(undefined);
    expect(result.current.pending).toEqual({ kind: "upToDate" });
  } finally {
    vi.useRealTimers();
  }
});

it("skips the hourly check while an operation is active", async () => {
  vi.useFakeTimers();
  try {
    const response = deferred<{ kind: "cancelled" }>();
    apply.mockReturnValue(response.pending);
    const { result } = renderHook(() => useUpdater(true));
    await act(async () => { await vi.advanceTimersByTimeAsync(0); });
    act(() => { void result.current.start(attempt); });
    await act(async () => { await vi.advanceTimersByTimeAsync(0); });
    check.mockClear();
    await act(async () => { await vi.advanceTimersByTimeAsync(60 * 60 * 1000); });
    expect(check).not.toHaveBeenCalled();
    await act(async () => response.finish({ kind: "cancelled" }));
  } finally {
    vi.useRealTimers();
  }
});
