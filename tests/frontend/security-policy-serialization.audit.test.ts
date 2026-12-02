import { afterEach, describe, expect, it, vi } from "vitest";

import { ipc } from "../../src/shell/lib/ipc";
import { loadBool, loadNumber } from "../../src/shell/routes/settings/components/SettingsFields";

// Contract under test (frontend only):
//   Backend src-tauri/src/commands/settings.rs get_setting (lines 118-129) returns
//   serde_json::to_string(value) for a stored key and Ok("") for an absent key.
//   So an absent key reaches the frontend as "" (not null), and a stored bool false as "false".
// Mock boundary: the ipc.getSetting / ipc.setSetting methods of the real ipc object.
// getSecurityPolicy and updateSecurityPolicy run unmodified.
//
// Release safety policy (owner approved): automatic data deletion stays off and the
// destructive emergency response is not offered. The effective policy therefore never
// arms wipe_on_duress, whatever a legacy stored value says, and the emergency response
// decodes to "warn" or "lock" only.
//
// These cases are regressions, not pins: they were failing before the strict decode
// landed (Boolean("false") was true, Number("") was 0, '"warn"' compared as "lock").

afterEach(() => {
  vi.restoreAllMocks();
});

// Mirrors backend get_setting: stored keys return their JSON encoding, absent keys return "".
function backendGet(stored: Record<string, string>) {
  return (key: string) => Promise.resolve(stored[key] ?? "");
}

function useBackendGet(stored: Record<string, string>) {
  return vi.spyOn(ipc, "getSetting").mockImplementation(backendGet(stored));
}

describe("getSecurityPolicy: absent keys (backend returns empty string)", () => {
  it("loads safe defaults, never 0 minutes and never an armed deletion", async () => {
    // "" is not nullish, so the old `?? true` and `?? 5` defaults never applied:
    // Boolean("") was false and Number("") was 0, so the slider showed "0 min"
    // while its own range started at 1.
    useBackendGet({});

    await expect(ipc.getSecurityPolicy()).resolves.toEqual({
      wipe_on_duress: false,
      wipe_timeout_minutes: 1,
      hostile_response: "lock",
    });
  });

  it("null from IPC (not a backend shape) loads the same safe defaults", async () => {
    vi.spyOn(ipc, "getSetting").mockResolvedValue(null);

    await expect(ipc.getSecurityPolicy()).resolves.toEqual({
      wipe_on_duress: false,
      wipe_timeout_minutes: 1,
      hostile_response: "lock",
    });
  });
});

describe("getSecurityPolicy: stored values", () => {
  it("reads a stored numeric timeout", async () => {
    useBackendGet({ "security.wipe_timeout_minutes": "10" });

    await expect(ipc.getSecurityPolicy()).resolves.toMatchObject({
      wipe_timeout_minutes: 10,
    });
  });

  it("keeps automatic deletion off even when a legacy value armed it", async () => {
    // Release safety policy: the effective policy never arms wipe_on_duress. A stored
    // legacy "true" is not honoured, and the save path rewrites the key to false.
    useBackendGet({ "security.wipe_on_duress": "true" });

    await expect(ipc.getSecurityPolicy()).resolves.toMatchObject({ wipe_on_duress: false });
  });

  it("keeps automatic deletion off when it was stored as off", async () => {
    useBackendGet({ "security.wipe_on_duress": "false" });

    await expect(ipc.getSecurityPolicy()).resolves.toMatchObject({ wipe_on_duress: false });
  });

  it.each(["warn", "lock"] as const)(
    "reads the JSON-encoded emergency response %s",
    async (mode) => {
      // Backend sends the JSON encoding '"<mode>"' (with quotes). Comparing the raw
      // string against "warn" / "lock" failed, so every stored value showed "lock".
      useBackendGet({ "security.hostile_response": `"${mode}"` });

      await expect(ipc.getSecurityPolicy()).resolves.toMatchObject({ hostile_response: mode });
    },
  );

  it("does not offer the destructive emergency response for a stored wipe value", async () => {
    useBackendGet({ "security.hostile_response": '"wipe"' });

    await expect(ipc.getSecurityPolicy()).resolves.toMatchObject({ hostile_response: "lock" });
  });

  it("maps an unknown emergency response to lock", async () => {
    useBackendGet({ "security.hostile_response": '"bogus"' });

    await expect(ipc.getSecurityPolicy()).resolves.toMatchObject({ hostile_response: "lock" });
  });
});

describe("getSecurityPolicy: malformed and out-of-range values", () => {
  it.each([
    ["a malformed JSON timeout", { "security.wipe_timeout_minutes": "not json" }],
    ["a JSON string timeout", { "security.wipe_timeout_minutes": '"10"' }],
    ["a fractional timeout", { "security.wipe_timeout_minutes": "10.5" }],
    ["a zero timeout", { "security.wipe_timeout_minutes": "0" }],
    ["a negative timeout", { "security.wipe_timeout_minutes": "-5" }],
    ["a timeout above the slider range", { "security.wipe_timeout_minutes": "45" }],
  ])("falls back to a valid timeout for %s", async (_label, stored) => {
    useBackendGet(stored);

    await expect(ipc.getSecurityPolicy()).resolves.toMatchObject({
      wipe_timeout_minutes: 1,
    });
  });

  it.each([
    ["a malformed JSON emergency response", { "security.hostile_response": "warn" }],
    ["a JSON boolean emergency response", { "security.hostile_response": "true" }],
  ])("falls back to lock for %s", async (_label, stored) => {
    useBackendGet(stored);

    await expect(ipc.getSecurityPolicy()).resolves.toMatchObject({ hostile_response: "lock" });
  });
});

describe("updateSecurityPolicy: outbound values (mocked setSetting)", () => {
  it("sends the requested values to set_setting", async () => {
    // Outbound check only: the JS boolean false and number reach set_setting as-is.
    const setSetting = vi.spyOn(ipc, "setSetting").mockResolvedValue(undefined);

    await ipc.updateSecurityPolicy({
      wipe_on_duress: false,
      wipe_timeout_minutes: 5,
      hostile_response: "warn",
    });

    expect(setSetting).toHaveBeenCalledWith("security.wipe_on_duress", false);
    expect(setSetting).toHaveBeenCalledWith("security.wipe_timeout_minutes", 5);
    expect(setSetting).toHaveBeenCalledWith("security.hostile_response", "warn");
  });

  it("refuses to arm automatic deletion", async () => {
    const setSetting = vi.spyOn(ipc, "setSetting").mockResolvedValue(undefined);

    await expect(
      ipc.updateSecurityPolicy({
        wipe_on_duress: true,
        wipe_timeout_minutes: 5,
        hostile_response: "lock",
      }),
    ).rejects.toThrow(/automatic deletion/i);
    expect(setSetting).not.toHaveBeenCalled();
  });

  it("refuses an out-of-range timeout", async () => {
    const setSetting = vi.spyOn(ipc, "setSetting").mockResolvedValue(undefined);

    await expect(
      ipc.updateSecurityPolicy({
        wipe_on_duress: false,
        wipe_timeout_minutes: 0,
        hostile_response: "lock",
      }),
    ).rejects.toThrow(/timeout/i);
    expect(setSetting).not.toHaveBeenCalled();
  });

  it("refuses the destructive emergency response", async () => {
    const setSetting = vi.spyOn(ipc, "setSetting").mockResolvedValue(undefined);

    await expect(
      ipc.updateSecurityPolicy({
        wipe_on_duress: false,
        wipe_timeout_minutes: 5,
        hostile_response: "wipe",
      }),
    ).rejects.toThrow(/emergency response/i);
    expect(setSetting).not.toHaveBeenCalled();
  });

  it("round trip returns the saved policy unchanged", async () => {
    // The fake backend stores each value as JSON, as set_setting plus get_setting do.
    const stored: Record<string, string> = {};
    vi.spyOn(ipc, "setSetting").mockImplementation(async (key, value) => {
      stored[key] = JSON.stringify(value);
    });
    vi.spyOn(ipc, "getSetting").mockImplementation(backendGet(stored));

    await ipc.updateSecurityPolicy({
      wipe_on_duress: false,
      wipe_timeout_minutes: 7,
      hostile_response: "warn",
    });

    await expect(ipc.getSecurityPolicy()).resolves.toEqual({
      wipe_on_duress: false,
      wipe_timeout_minutes: 7,
      hostile_response: "warn",
    });
  });
});

describe("SettingsFields helpers: fallback and JSON decoding (correct, not the bug)", () => {
  it("loadBool decodes a stored JSON false and returns fallback only for absent values", async () => {
    // These helpers parse JSON, so "false" stays false. The bug lived in ipc.ts, not here.
    const read = (raw: string | null) => vi.fn().mockResolvedValue(raw);

    await expect(loadBool(read("false"), "k", true)).resolves.toBe(false);
    await expect(loadBool(read("true"), "k", false)).resolves.toBe(true);
    await expect(loadBool(read(null), "k", true)).resolves.toBe(true);
    await expect(loadBool(read(""), "k", true)).resolves.toBe(true);
  });

  it("loadNumber returns fallback for empty backend value and decodes numeric JSON", async () => {
    const read = (raw: string | null) => vi.fn().mockResolvedValue(raw);

    await expect(loadNumber(read(""), "k", 5)).resolves.toBe(5);
    await expect(loadNumber(read("7"), "k", 5)).resolves.toBe(7);
    await expect(loadNumber(read("0"), "k", 5)).resolves.toBe(0);
  });
});
