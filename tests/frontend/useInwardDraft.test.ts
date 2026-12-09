import { QueryClient, QueryClientProvider } from "@tanstack/react-query";
import { act, renderHook, waitFor } from "@testing-library/react";
import { createElement, type ReactNode } from "react";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import { parseReceiptDraft, useReceiptDraft } from "../../src/pos/purchases/useReceiptDraft";
import {
  captureIdleCheckpoint, clearIdleCheckpoint, readIdleCheckpoint, releaseIdleCheckpoint,
  type InwardPhysicalLine,
} from "../../src/lib/security/idleCheckpoint";
import { useSecurity, type Session } from "../../src/lib/security/state";

const invoke = globalThis.__tauriInvokeMock;
const calls = (command: string) => invoke.mock.calls.filter(([cmd]) => cmd === command);
const line: InwardPhysicalLine = {
  rowId: "r1", itemId: 11, groupId: 6, name: "8 × 4", qty: 2.375, mode: "dimensions",
  dimensions: { length: 1219, width: 2438, unit_id: 7 },
};
const session: Session = {
  user: { id: 1, name: "Stocker", role: "stocker" }, locked: false, pinRole: "real", generation: "101",
};

function setup(saved: unknown = null, restore = false) {
  window.location.hash = `#/inward/new${restore ? "?restore=1" : ""}`;
  invoke.mockImplementation(async (cmd: string) => cmd === "cmd_get_draft" && saved != null
    ? { data_json: typeof saved === "string" ? saved : JSON.stringify(saved) } : null);
  const client = new QueryClient({ defaultOptions: { queries: { retry: false } } });
  const wrapper = ({ children }: { children: ReactNode }) => createElement(QueryClientProvider, { client }, children);
  return renderHook(() => useReceiptDraft(() => null), { wrapper });
}

beforeEach(() => {
  localStorage.clear();
  useSecurity.getState().setSession(session);
});
afterEach(clearIdleCheckpoint);

describe("physical inward draft", () => {
  it("parses legacy quantities without applying the former package factor or importing vendor prices", () => {
    const saved = parseReceiptDraft(JSON.stringify({
      draftLines: [{ row_id: "old", item_id: 11, item_name: "Tape", qty: 2.375, unit_type: "m", qty_per_purchase_unit: 6, cost_price: 700 }],
    }));
    expect(saved.draftLines).toEqual([{
      rowId: "old", itemId: 11, groupId: null, name: "Tape", qty: 2.375, mode: "pieces",
      legacyUnit: "m", legacyPackageFactor: 6,
    }]);
  });

  it("rejects an unreadable line rather than silently dropping it from the saved draft", () => {
    expect(() => parseReceiptDraft(JSON.stringify({ draftLines: [line, { ...line, qty: "bad" }] })))
      .toThrow("A draft line is unreadable.");
  });

  it("only restores the saved draft when opened deliberately", async () => {
    const { result } = setup({ draftLines: [line], vendorId: 9 });
    await waitFor(() => expect(calls("cmd_get_draft")).toHaveLength(1));
    expect(result.current.lines).toEqual([]);
    expect(result.current.vendorId).toBeUndefined();
  });

  it("restores staged and committed quantities, entry modes, location and vendor preference", async () => {
    const { result } = setup({
      draftLines: [line], entry: { ...line, rowId: "r2", itemId: 12, qty: 1 }, kind: "free",
      vendorId: 9, locationId: 4, billNumber: "BX/7", billDate: "2026-02-03", notes: "Retain notes",
      preference: { entry_mode: "dimensions", dim_unit_id: 7 },
    }, true);
    await waitFor(() => expect(result.current.isRestored).toBe(true));
    expect(result.current).toMatchObject({
      lines: [line], entry: expect.objectContaining({ qty: 1, mode: "dimensions" }),
      kind: "free", vendorId: 9, locationId: 4, billNumber: "BX/7", billDate: "2026-02-03", notes: "Retain notes",
      preference: { entry_mode: "dimensions", dim_unit_id: 7 },
    });
    expect(window.location.hash).toBe("#/inward/new");
  });

  it("keeps the original unreadable draft and exposes the error", async () => {
    const { result } = setup("{bad draft", true);
    await waitFor(() => expect(result.current.draftError).toBeTruthy());
    expect(calls("cmd_delete_draft")).toHaveLength(0);
    expect(calls("cmd_save_draft")).toHaveLength(0);
  });

  it("keeps the committed row while cancelling an edit, then updates it by stable row id", () => {
    const { result } = setup();
    act(() => result.current.stage(line));
    act(() => result.current.commit());
    act(() => result.current.edit(line));
    act(() => result.current.stage({ ...line, qty: 4 }));
    act(() => result.current.cancel());
    expect(result.current.lines).toEqual([line]);
    act(() => result.current.edit(line));
    act(() => result.current.stage({ ...line, qty: 3 }));
    act(() => result.current.commit());
    expect(result.current.lines).toEqual([{ ...line, qty: 3 }]);
    expect(result.current.entry).toBeNull();
    act(() => result.current.remove(line.rowId));
    expect(result.current.lines).toEqual([]);
  });

  it("persists an invalid staged line on explicit Hold instead of rounding it or dropping it", async () => {
    const { result } = setup();
    act(() => result.current.stage(line));
    await act(async () => { await result.current.saveDraftNow(); });
    const [, args] = calls("cmd_save_draft")[0];
    expect(JSON.parse(args.payload.data_json)).toMatchObject({ entry: line, draftLines: [] });
  });

  it("captures only physical data with unchanged quantity and dimensions across same-session relock", () => {
    const { result } = setup();
    act(() => {
      result.current.updateHeader({ vendorId: 9, locationId: 4, notes: "Receiver note" });
      result.current.setPreference({ entry_mode: "dimensions", dim_unit_id: 7 });
      result.current.setKind("free");
      result.current.stage(line);
    });
    const operation = result.current.write.begin();
    captureIdleCheckpoint(session);
    releaseIdleCheckpoint(session.generation, { ...session, generation: "102" });
    const saved = readIdleCheckpoint("inward", "purchase");
    expect(saved?.fields).toMatchObject({
      interruptedWrite: true, vendorId: 9, locationId: 4, notes: "Receiver note",
      physical: { entry: line, kind: "free", preference: { entry_mode: "dimensions", dim_unit_id: 7 } },
      lines: [], raw: {},
    });
    expect(saved?.fields.physical?.entry).not.toHaveProperty("cost_price");
    operation?.finish();
  });
});
