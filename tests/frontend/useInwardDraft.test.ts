// Behaviour tests for the inward (stock receiving) state machine. The money
// contract these assert mirrors Rust `purchase_total` in
// src-tauri/src/commands/purchases.rs: sum(round(qty * unit_price)) over lines
// whose qty is already expanded to base units. All amounts are paise.
import { describe, it, expect, vi, beforeEach } from "vitest";
import { renderHook, act } from "@testing-library/react";

// Mock at the IPC boundary, not component level.
vi.mock("../../src/pos/api", () => ({
  saveDraft: vi.fn().mockResolvedValue(null),
  getDraft: vi.fn().mockResolvedValue(null),
  deleteDraft: vi.fn().mockResolvedValue(undefined),
  lastCost: vi.fn().mockResolvedValue(null),
  lastRetail: vi.fn().mockResolvedValue(null),
}));
vi.mock("../../src/domain/units/api", () => ({
  getItemPackaging: vi.fn().mockResolvedValue([]),
  setItemPackaging: vi.fn().mockResolvedValue(undefined),
}));
vi.mock("../../src/lib/feedback/toast", () => ({
  toast: { error: vi.fn(), success: vi.fn(), warning: vi.fn() },
}));

import {
  baseQty,
  lineTotalPaise,
  parsePurchaseDraft,
  retailOverrides,
  toInwardLines,
  useInwardDraft,
  type DraftLine,
} from "../../src/pos/purchases/useInwardDraft";
import { getDraft, lastCost, lastRetail } from "../../src/pos/api";
import { getItemPackaging, setItemPackaging } from "../../src/domain/units/api";
import { toast } from "../../src/lib/feedback/toast";
import type { Item, PurchaseUnit } from "../../src/domain/types";

function item(over: Record<string, unknown> = {}): Item {
  return {
    id: 1,
    sku_code: "SKU1",
    barcode: null,
    name: "Emulsion 1L",
    brand_id: null,
    unit_code: "pcs",
    sell_unit: "pcs",
    cost_paise: 20000,
    retail_price_paise: 25000,
    ...over,
  } as unknown as Item;
}

const units: PurchaseUnit[] = [
  { id: 1, label: "Box", is_active: true },
  { id: 2, label: "Carton", is_active: true },
] as unknown as PurchaseUnit[];

function line(over: Partial<DraftLine> = {}): DraftLine {
  return {
    row_id: "r1",
    item_id: 1,
    qty: 1,
    unit_type: "pcs",
    unit_code: "pcs",
    cost_price: 0,
    retail_price: 0,
    last_retail: null,
    retail_overridden: false,
    location_id: 3,
    item_query: "",
    purchase_unit_id: null,
    qty_per_purchase_unit: 1,
    ...over,
  };
}

function setup(items: Item[] = [item()]) {
  return renderHook(() =>
    useInwardDraft({ items, brands: [], purchaseUnits: units, defaultLocationId: 3 }),
  );
}

/** Bring the pad to a committable state: item picked, qty, cost, MRP. */
async function fillEntry(
  result: { current: ReturnType<typeof useInwardDraft> },
  { qty = 1, cost = 10000, retail = 25000, itemId = 1 } = {},
) {
  await act(async () => { await result.current.selectItem(itemId); });
  act(() => {
    result.current.setEntryQty(qty);
    result.current.setEntryCost(cost);
    result.current.setEntryRetail(retail);
  });
}

beforeEach(() => {
  vi.clearAllMocks();
  vi.mocked(getDraft).mockResolvedValue(null);
  vi.mocked(lastCost).mockResolvedValue(null);
  vi.mocked(lastRetail).mockResolvedValue(null);
  vi.mocked(getItemPackaging).mockResolvedValue([]);
  vi.mocked(setItemPackaging).mockResolvedValue(undefined);
  document.body.innerHTML = "";
});

describe("lineTotalPaise", () => {
  it("multiplies purchase-unit qty by the package factor and the per-unit cost", () => {
    expect(lineTotalPaise(line({ qty: 3, qty_per_purchase_unit: 12, cost_price: 15000 })))
      .toBe(540000);
  });

  it("is qty x cost when the package factor is 1", () => {
    expect(lineTotalPaise(line({ qty: 4, cost_price: 12550 }))).toBe(50200);
  });

  it("rounds a fractional base value to whole paise", () => {
    // 1.5 x 3333 = 4999.5 → 5000 (Math.round rounds half up).
    expect(lineTotalPaise(line({ qty: 1.5, cost_price: 3333 }))).toBe(5000);
  });

  it("is zero for a zero cost, not NaN", () => {
    expect(lineTotalPaise(line({ qty: 7, cost_price: 0 }))).toBe(0);
  });
});

describe("toInwardLines", () => {
  it("expands quantity to base units so the server total matches the shown one", () => {
    const l = line({ qty: 2, qty_per_purchase_unit: 6, cost_price: 5000 });
    const [wire] = toInwardLines([l]);

    expect(wire.qty).toBe(12);
    expect(wire.unit_price_paise).toBe(5000);
    // Rust purchase_total: round(qty * unit_price) — same number the UI shows.
    expect(Math.round(wire.qty * wire.unit_price_paise)).toBe(lineTotalPaise(l));
  });

  it("keeps decimal unit types and coerces anything else to pcs", () => {
    expect(toInwardLines([line({ unit_type: "kg" })])[0].unit_type).toBe("kg");
    expect(toInwardLines([line({ unit_type: "mtr" })])[0].unit_type).toBe("mtr");
    expect(toInwardLines([line({ unit_type: "pcs" })])[0].unit_type).toBe("pcs");
  });

  it("drops rows with no item so an empty draft produces no request", () => {
    expect(toInwardLines([line({ item_id: 0 })])).toEqual([]);
  });

  it("carries the per-line location", () => {
    expect(toInwardLines([line({ location_id: 9 })])[0].location_id).toBe(9);
  });
});

describe("retailOverrides", () => {
  it("selects only lines the cashier actually retyped", () => {
    const rows = [
      line({ row_id: "a", retail_overridden: true, retail_price: 30000, last_retail: 25000 }),
      line({ row_id: "b", retail_overridden: false, retail_price: 30000, last_retail: 25000 }),
    ];
    expect(retailOverrides(rows).map((l) => l.row_id)).toEqual(["a"]);
  });

  it("skips an override retyped to the value the item already had", () => {
    const rows = [line({ retail_overridden: true, retail_price: 25000, last_retail: 25000 })];
    expect(retailOverrides(rows)).toEqual([]);
  });

  it("includes a first-ever price when the item had no previous retail", () => {
    const rows = [line({ retail_overridden: true, retail_price: 25000, last_retail: null })];
    expect(retailOverrides(rows)).toHaveLength(1);
  });

  it("never writes a zero price back to the item master", () => {
    const rows = [line({ retail_overridden: true, retail_price: 0, last_retail: 25000 })];
    expect(retailOverrides(rows)).toEqual([]);
  });
});

describe("useInwardDraft — entry pad money", () => {
  it("shows the running entry total as qty x factor x cost", async () => {
    const { result } = setup();
    await fillEntry(result, { qty: 3, cost: 15000 });
    act(() => result.current.setEntryQtyPerPkg(12));

    expect(result.current.entryAmountPaise).toBe(540000);
  });

  it("seeds the cost from the last purchase cost, falling back to the item cost", async () => {
    vi.mocked(lastCost).mockResolvedValue(18000);
    const { result } = setup();
    await act(async () => { await result.current.selectItem(1); });
    expect(result.current.entry.cost_price).toBe(18000);

    vi.mocked(lastCost).mockResolvedValue(null);
    const second = setup();
    await act(async () => { await second.result.current.selectItem(1); });
    expect(second.result.current.entry.cost_price).toBe(20000);
  });

  it("seeds MRP from the last retail and records it so an unchanged MRP is not rewritten", async () => {
    vi.mocked(lastRetail).mockResolvedValue(27000);
    const { result } = setup();
    await act(async () => { await result.current.selectItem(1); });

    expect(result.current.entry.retail_price).toBe(27000);
    expect(result.current.entry.last_retail).toBe(27000);
    expect(result.current.entry.retail_overridden).toBe(false);
  });

  it("marks MRP as overridden once it is typed", async () => {
    const { result } = setup();
    await act(async () => { await result.current.selectItem(1); });
    act(() => result.current.setEntryRetail(31000));

    expect(result.current.entry.retail_overridden).toBe(true);
  });

  it("sums committed lines into the draft total", async () => {
    const { result } = setup([item({ id: 1 }), item({ id: 2 })]);
    await fillEntry(result, { qty: 2, cost: 10000, itemId: 1 });
    act(() => { result.current.commitEntry(); });
    await fillEntry(result, { qty: 3, cost: 5000, itemId: 2 });
    act(() => { result.current.commitEntry(); });

    expect(result.current.lines).toHaveLength(2);
    expect(result.current.total).toBe(35000);
  });
});

describe("useInwardDraft — quantity clamping", () => {
  it("floors quantity at zero rather than letting it go negative", async () => {
    const { result } = setup();
    await act(async () => { await result.current.selectItem(1); });

    act(() => result.current.setEntryQty(-5));
    expect(result.current.entry.qty).toBe(0);
  });

  it("keeps fractional quantities for decimal units", async () => {
    const { result } = setup([item({ sell_unit: "kg" })]);
    await act(async () => { await result.current.selectItem(1); });

    expect(result.current.entry.unit_type).toBe("kg");
    act(() => result.current.setEntryQty(1.25));
    expect(result.current.entry.qty).toBe(1.25);
  });

  it("derives the entry unit type from the item's sell unit", async () => {
    for (const [sell, expected] of [["mtr", "mtr"], ["kg", "kg"], ["pcs", "pcs"], ["", "pcs"]]) {
      const { result } = setup([item({ sell_unit: sell })]);
      await act(async () => { await result.current.selectItem(1); });
      expect(result.current.entry.unit_type).toBe(expected);
    }
  });

  it("clamps the package factor to at least one so a line can never total zero by mistake", async () => {
    const { result } = setup();
    await fillEntry(result, { cost: 10000 });

    act(() => result.current.setEntryQtyPerPkg(0));
    expect(result.current.entry.qty_per_purchase_unit).toBe(1);

    act(() => result.current.setEntryQtyPerPkg(-3));
    expect(result.current.entry.qty_per_purchase_unit).toBe(1);

    act(() => result.current.setEntryQtyPerPkg(Number.NaN));
    expect(result.current.entry.qty_per_purchase_unit).toBe(1);
    expect(result.current.entryAmountPaise).toBe(10000);
  });
});

describe("useInwardDraft — commit validation", () => {
  it("refuses to commit with no item picked", () => {
    const { result } = setup();
    act(() => { expect(result.current.commitEntry()).toBe(false); });

    expect(result.current.lines).toHaveLength(0);
    expect(toast.warning).toHaveBeenCalledWith("Pick an item first");
  });

  it("refuses a zero quantity", async () => {
    const { result } = setup();
    await fillEntry(result, { qty: 0 });
    act(() => { expect(result.current.commitEntry()).toBe(false); });

    expect(result.current.lines).toHaveLength(0);
    expect(toast.warning).toHaveBeenCalledWith("Quantity must be positive");
  });

  it("refuses a zero MRP — an item with no retail price cannot be sold", async () => {
    const { result } = setup();
    await fillEntry(result, { retail: 0 });
    act(() => { expect(result.current.commitEntry()).toBe(false); });

    expect(result.current.lines).toHaveLength(0);
    expect(toast.warning).toHaveBeenCalledWith("Retail price must be greater than zero");
  });

  it("commits a valid entry, clears the pad and highlights the new row", async () => {
    const { result } = setup();
    await fillEntry(result, { qty: 2, cost: 10000, retail: 25000 });
    act(() => { expect(result.current.commitEntry()).toBe(true); });

    expect(result.current.lines).toHaveLength(1);
    expect(result.current.lines[0].qty).toBe(2);
    expect(result.current.lines[0].cost_price).toBe(10000);
    expect(result.current.lines[0].location_id).toBe(3);
    expect(result.current.highlightedRowId).toBe(result.current.lines[0].row_id);
    // Pad is empty again, so the entry form closes.
    expect(result.current.entry.item_id).toBe(0);
  });

  it("returns focus to the scan input so the next line needs no mouse", async () => {
    const scan = document.createElement("input");
    scan.setAttribute("data-shortcut", "scan");
    document.body.appendChild(scan);

    const { result } = setup();
    await fillEntry(result);
    act(() => { result.current.commitEntry(); });

    expect(document.activeElement).toBe(scan);
  });

  it("gives each committed line a distinct row id", async () => {
    const { result } = setup();
    await fillEntry(result);
    act(() => { result.current.commitEntry(); });
    await fillEntry(result);
    act(() => { result.current.commitEntry(); });

    expect(result.current.lines[0].row_id).not.toBe(result.current.lines[1].row_id);
  });
});

describe("useInwardDraft — packaging", () => {
  it("does not write packaging to the server while the Select is being arrowed through", async () => {
    vi.mocked(getItemPackaging).mockResolvedValue([]);
    const { result } = setup();
    await fillEntry(result);

    act(() => result.current.setEntryPackaging(1));
    act(() => result.current.setEntryPackaging(2));

    expect(setItemPackaging).not.toHaveBeenCalled();
    expect(result.current.entry.purchase_unit_id).toBe(2);
  });

  it("persists the chosen packaging only once the line is committed", async () => {
    const { result } = setup();
    await fillEntry(result);
    act(() => result.current.setEntryPackaging(1));
    act(() => { result.current.commitEntry(); });

    expect(setItemPackaging).toHaveBeenCalledTimes(1);
    expect(setItemPackaging).toHaveBeenCalledWith(1, 1, 1);
  });

  it("adopts the configured package factor when a package is chosen", async () => {
    vi.mocked(getItemPackaging).mockResolvedValue([
      { purchase_unit_id: 2, qty_per_purchase_unit: 24, purchase_unit_label: "Carton" },
    ] as never);
    const { result } = setup();
    await fillEntry(result, { qty: 2, cost: 5000 });

    // First configured packaging is the default.
    expect(result.current.entry.qty_per_purchase_unit).toBe(24);
    expect(result.current.entryAmountPaise).toBe(2 * 24 * 5000);
  });

  it("offers every active purchase unit at factor 1 when the item has none configured", async () => {
    const { result } = setup();
    await act(async () => { await result.current.selectItem(1); });

    expect(result.current.entryPkgOptions).toEqual([
      { purchase_unit_id: 1, qty_per_purchase_unit: 1, label: "Box" },
      { purchase_unit_id: 2, qty_per_purchase_unit: 1, label: "Carton" },
    ]);
  });

  it("labels a committed line by its purchase unit, falling back to the base unit code", () => {
    const { result } = setup();
    expect(result.current.pkgLabelForLine(line({ purchase_unit_id: 2 }))).toBe("Carton");
    expect(result.current.pkgLabelForLine(line({ unit_code: "ltr" }))).toBe("ltr");
    expect(result.current.pkgLabelForLine(line({ unit_code: "" }))).toBe("pcs");
  });
});

describe("useInwardDraft — editing committed lines", () => {
  it("updates the edited row in place instead of appending", async () => {
    const { result } = setup();
    await fillEntry(result, { qty: 2, cost: 10000 });
    act(() => { result.current.commitEntry(); });
    const rowId = result.current.lines[0].row_id;

    act(() => result.current.startEdit(0));
    expect(result.current.editingIndex).toBe(0);

    act(() => result.current.setEntryQty(5));
    act(() => { result.current.commitEntry(); });

    expect(result.current.lines).toHaveLength(1);
    expect(result.current.lines[0].row_id).toBe(rowId);
    expect(result.current.lines[0].qty).toBe(5);
    expect(result.current.total).toBe(50000);
    expect(result.current.editingIndex).toBeNull();
  });

  it("cancelEdit drops the edit without touching the committed line", async () => {
    const { result } = setup();
    await fillEntry(result, { qty: 2, cost: 10000 });
    act(() => { result.current.commitEntry(); });

    act(() => result.current.startEdit(0));
    act(() => result.current.setEntryQty(99));
    act(() => result.current.cancelEdit());

    expect(result.current.editingIndex).toBeNull();
    expect(result.current.lines[0].qty).toBe(2);
    expect(result.current.entry.item_id).toBe(0);
  });

  it("ignores startEdit for a row that does not exist", () => {
    const { result } = setup();
    act(() => result.current.startEdit(4));
    expect(result.current.editingIndex).toBeNull();
  });
});

describe("useInwardDraft — removing lines", () => {
  it("removes by row id and drops the total with it", async () => {
    const { result } = setup([item({ id: 1 }), item({ id: 2 })]);
    await fillEntry(result, { qty: 1, cost: 10000, itemId: 1 });
    act(() => { result.current.commitEntry(); });
    await fillEntry(result, { qty: 1, cost: 5000, itemId: 2 });
    act(() => { result.current.commitEntry(); });

    const first = result.current.lines[0].row_id;
    act(() => result.current.removeLine(first));

    expect(result.current.lines).toHaveLength(1);
    expect(result.current.total).toBe(5000);
  });

  it("shifts the editing index down when an earlier row is removed", async () => {
    const { result } = setup([item({ id: 1 }), item({ id: 2 })]);
    await fillEntry(result, { itemId: 1 });
    act(() => { result.current.commitEntry(); });
    await fillEntry(result, { itemId: 2 });
    act(() => { result.current.commitEntry(); });

    act(() => result.current.startEdit(1));
    act(() => result.current.removeLine(result.current.lines[0].row_id));

    expect(result.current.editingIndex).toBe(0);
  });

  it("clears the editing index when the edited row itself is removed", async () => {
    const { result } = setup();
    await fillEntry(result);
    act(() => { result.current.commitEntry(); });

    act(() => result.current.startEdit(0));
    act(() => result.current.removeLine(result.current.lines[0].row_id));

    expect(result.current.editingIndex).toBeNull();
    expect(result.current.lines).toHaveLength(0);
  });

  it("is a no-op for an unknown row id", async () => {
    const { result } = setup();
    await fillEntry(result);
    act(() => { result.current.commitEntry(); });

    act(() => result.current.removeLine("nope"));
    expect(result.current.lines).toHaveLength(1);
  });
});

describe("useInwardDraft — bulk resets", () => {
  it("clearLines empties the draft but keeps the vendor and notes", async () => {
    const { result } = setup();
    await fillEntry(result);
    act(() => { result.current.commitEntry(); });
    act(() => {
      result.current.setVendorId(7);
      result.current.setNotes("bill 22");
    });

    act(() => result.current.clearLines());

    expect(result.current.lines).toHaveLength(0);
    expect(result.current.total).toBe(0);
    expect(result.current.vendorId).toBe(7);
    expect(result.current.notes).toBe("bill 22");
  });

  it("clearAfterSave empties the lines and the notes", async () => {
    const { result } = setup();
    await fillEntry(result);
    act(() => { result.current.commitEntry(); });
    act(() => result.current.setNotes("bill 22"));

    act(() => result.current.clearAfterSave());

    expect(result.current.lines).toHaveLength(0);
    expect(result.current.notes).toBe("");
  });
});

describe("parsePurchaseDraft", () => {
  it("restores lines, vendor and notes", () => {
    const data = parsePurchaseDraft(
      JSON.stringify({ draftLines: [line({ qty: 2, cost_price: 100 })], vendorId: 4, notes: "x" }),
    );
    expect(data?.draftLines).toHaveLength(1);
    expect(data?.vendorId).toBe(4);
    expect(data?.notes).toBe("x");
  });

  it("drops malformed rows rather than restoring a line with no money on it", () => {
    const data = parsePurchaseDraft(
      JSON.stringify({ draftLines: [line(), { row_id: "bad" }, { ...line(), cost_price: "12" }] }),
    );
    expect(data?.draftLines).toHaveLength(1);
  });

  it("backfills packaging fields on drafts saved before packaging existed", () => {
    const { purchase_unit_id: _p, qty_per_purchase_unit: _q, ...legacy } = line();
    const data = parsePurchaseDraft(JSON.stringify({ draftLines: [legacy] }));

    expect(data?.draftLines?.[0].purchase_unit_id).toBeNull();
    expect(data?.draftLines?.[0].qty_per_purchase_unit).toBe(1);
    expect(lineTotalPaise(data!.draftLines![0])).toBe(0);
  });

  it("returns null for a payload that is not an object", () => {
    expect(parsePurchaseDraft("42")).toBeNull();
  });
});

describe("useInwardDraft — draft restore", () => {
  it("restores a saved draft and flags the banner", async () => {
    vi.mocked(getDraft).mockResolvedValue({
      data_json: JSON.stringify({
        draftLines: [line({ qty: 2, qty_per_purchase_unit: 3, cost_price: 1000 })],
        vendorId: 5,
        notes: "carried over",
      }),
    } as never);

    const { result } = setup();
    await act(async () => { await Promise.resolve(); });

    expect(result.current.lines).toHaveLength(1);
    expect(result.current.total).toBe(6000);
    expect(result.current.vendorId).toBe(5);
    expect(result.current.notes).toBe("carried over");
    expect(result.current.restored).toBe(true);
  });

  it("discardRestored throws the restored draft away", async () => {
    vi.mocked(getDraft).mockResolvedValue({
      data_json: JSON.stringify({ draftLines: [line({ cost_price: 1000 })], vendorId: 5 }),
    } as never);

    const { result } = setup();
    await act(async () => { await Promise.resolve(); });
    act(() => result.current.discardRestored());

    expect(result.current.lines).toHaveLength(0);
    expect(result.current.vendorId).toBeNull();
    expect(result.current.restored).toBe(false);
  });
});

describe("useInwardDraft — baseQty", () => {
  it("is the quantity actually added to stock", () => {
    expect(baseQty({ qty: 3, qty_per_purchase_unit: 12 })).toBe(36);
  });
});

describe("useInwardDraft — quantity and MRP integrity", () => {
  it("rounds fractional quantities for whole units", async () => {
    const { result } = setup();
    await fillEntry(result, { qty: 2.5 });
    expect(result.current.entry.unit_type).toBe("pcs");
    expect(result.current.entry.qty).toBe(3);
  });

  it("still allows clearing the quantity field to zero", async () => {
    const { result } = setup();
    await fillEntry(result, { qty: 4 });
    act(() => result.current.setEntryQty(0));
    expect(result.current.entry.qty).toBe(0);
  });

  it("keeps a typed MRP selected for write when the item is re-picked", async () => {
    const { result } = setup();
    await fillEntry(result, { retail: 99900 });
    expect(result.current.entry.retail_overridden).toBe(true);

    await act(async () => { await result.current.selectItem(1); });

    expect(result.current.entry.retail_price).toBe(99900);
    expect(result.current.entry.retail_overridden).toBe(true);
  });
});
