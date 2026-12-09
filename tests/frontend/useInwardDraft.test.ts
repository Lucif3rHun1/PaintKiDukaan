// Behaviour tests for the inward (stock receiving) state machine. The money
// contract these assert mirrors Rust `purchase_total` in
// src-tauri/src/commands/purchases.rs: sum(round(qty * unit_price)) over lines
// whose qty is already expanded to base units. All amounts are paise.
import { describe, it, expect, vi, beforeEach } from "vitest";
import { renderHook, act } from "@testing-library/react";
import { QueryClient, QueryClientProvider } from "@tanstack/react-query";
import { createElement, type ReactNode } from "react";

// Mock at the IPC boundary, not component level.
vi.mock("../../src/pos/api", () => ({
  saveDraft: vi.fn().mockResolvedValue(null),
  getDraft: vi.fn().mockResolvedValue(null),
  deleteDraft: vi.fn().mockResolvedValue(undefined),
  lastCost: vi.fn().mockResolvedValue(null),
}));
vi.mock("../../src/domain/units/api", () => ({
  getItemPackaging: vi.fn().mockResolvedValue([]),
  setItemPackaging: vi.fn().mockResolvedValue(undefined),
  listSaleUnits: vi.fn().mockResolvedValue([]),
}));
vi.mock("../../src/lib/feedback/toast", () => ({
  toast: { error: vi.fn(), success: vi.fn(), warning: vi.fn() },
}));

import {
  baseQty,
  lineTotalPaise,
  mrpChanged,
  parsePurchaseDraft,
  toInwardLines,
  useInwardDraft,
  type DraftLine,
} from "../../src/pos/purchases/useInwardDraft";
import { getDraft, lastCost } from "../../src/pos/api";
import { getItemPackaging, setItemPackaging } from "../../src/domain/units/api";
import { toast } from "../../src/lib/feedback/toast";
import type { PurchaseUnit } from "../../src/domain/types";
import type { ItemSearchHit } from "../../src/pos/types";

function hit(over: Partial<ItemSearchHit> = {}): ItemSearchHit {
  return {
    id: 1,
    sku_code: "SKU1",
    barcode: null,
    name: "Emulsion 1L",
    brand: null,
    retail_price_paise: 25000,
    cost_paise: 20000,
    unit_code: "pcs",
    unit_label: "Pieces",
    sell_unit: "pcs",
    current_qty: 0,
    ...over,
  };
}

const units: PurchaseUnit[] = [
  { id: 1, label: "Box", is_active: true },
  { id: 2, label: "Carton", is_active: true },
] as unknown as PurchaseUnit[];

function line(over: Partial<DraftLine> = {}): DraftLine {
  return {
    row_id: "r1",
    item_id: 1,
    item_name: "Emulsion 1L",
    sku_code: "SKU1",
    qty: 1,
    unit_type: "pcs",
    unit_code: "pcs",
    cost_price: 0,
    retail_price: 0,
    last_retail: null,
    purchase_unit_id: null,
    qty_per_purchase_unit: 1,
    ...over,
  };
}

function setup(isOwner = true) {
  const client = new QueryClient({ defaultOptions: { queries: { retry: false } } });
  const wrapper = ({ children }: { children: ReactNode }) =>
    createElement(QueryClientProvider, { client }, children);
  return renderHook(() => useInwardDraft({ purchaseUnits: units, isOwner }), { wrapper });
}

/** Bring the pad to a committable state: item picked, qty, cost, MRP. */
async function fillEntry(
  result: { current: ReturnType<typeof useInwardDraft> },
  { qty = 1, cost = 10000, retail = 25000, itemId = 1 } = {},
) {
  await act(async () => { await result.current.selectItem(hit({ id: itemId })); });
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
  vi.mocked(getItemPackaging).mockResolvedValue([]);
  vi.mocked(setItemPackaging).mockResolvedValue(undefined);
  document.body.innerHTML = "";
  localStorage.clear();
});

describe("lineTotalPaise", () => {
  it("multiplies purchase-unit qty by the package factor and the per-unit cost", () => {
    expect(lineTotalPaise(line({ qty: 3, qty_per_purchase_unit: 12, cost_price: 15000 })))
      .toBe(540000);
  });

  it("rounds a fractional base value to whole paise", () => {
    // 1.5 x 3333 = 4999.5 → 5000 (Math.round rounds half up).
    expect(lineTotalPaise(line({ qty: 1.5, cost_price: 3333 }))).toBe(5000);
  });
});

describe("toInwardLines", () => {
  it("expands quantity to base units so the server total matches the shown one", () => {
    const l = line({ qty: 2, qty_per_purchase_unit: 6, cost_price: 5000, purchase_unit_id: 2 });
    const [wire] = toInwardLines([l], 3);

    expect(wire.qty).toBe(12);
    expect(wire.unit_price_paise).toBe(5000);
    expect(Math.round(wire.qty * wire.unit_price_paise)).toBe(lineTotalPaise(l));
    // The package goes along so the inward can show "2 Cartons of 6".
    expect(wire.purchase_unit_id).toBe(2);
    expect(wire.qty_per_purchase_unit).toBe(6);
  });

  it("sends no package factor for a line received loose", () => {
    expect(toInwardLines([line()], 3)[0].qty_per_purchase_unit).toBeNull();
  });

  it("puts every line at the delivery's one location and keeps decimal units", () => {
    const wire = toInwardLines([line({ unit_type: "kg" }), line({ row_id: "r2" })], 9);
    expect(wire.map((w) => w.location_id)).toEqual([9, 9]);
    expect(wire[0].unit_type).toBe("kg");
  });

  it("drops rows with no item so an empty draft produces no request", () => {
    expect(toInwardLines([line({ item_id: 0 })], 3)).toEqual([]);
  });

  it("sends an MRP only for lines where it was changed", () => {
    const [changed, same] = toInwardLines(
      [
        line({ retail_price: 30000, last_retail: 25000 }),
        line({ row_id: "r2", retail_price: 25000, last_retail: 25000 }),
      ],
      3,
    );
    expect(changed.retail_price_paise).toBe(30000);
    expect(same).not.toHaveProperty("retail_price_paise");
  });
});

describe("mrpChanged", () => {
  it("is a first-ever price when the item had none", () => {
    expect(mrpChanged({ retail_price: 25000, last_retail: null })).toBe(true);
    expect(mrpChanged({ retail_price: 25000, last_retail: 0 })).toBe(true);
  });

  it("never writes a zero price back to the item", () => {
    expect(mrpChanged({ retail_price: 0, last_retail: 25000 })).toBe(false);
  });
});

describe("useInwardDraft — entry pad money", () => {
  it("shows the running entry total as qty x factor x cost", async () => {
    const { result } = setup();
    await fillEntry(result, { qty: 3, cost: 15000 });
    act(() => result.current.setEntryQtyPerPkg(12));

    expect(result.current.entryAmountPaise).toBe(540000);
  });

  it("seeds the owner's cost from the last purchase cost, falling back to the item cost", async () => {
    vi.mocked(lastCost).mockResolvedValue(18000);
    const { result } = setup();
    await act(async () => { await result.current.selectItem(hit()); });
    expect(result.current.entry.cost_price).toBe(18000);

    vi.mocked(lastCost).mockResolvedValue(null);
    const second = setup();
    await act(async () => { await second.result.current.selectItem(hit()); });
    expect(second.result.current.entry.cost_price).toBe(20000);
  });

  it("never asks for the last cost as a cashier (owner-only command)", async () => {
    const { result } = setup(false);
    await act(async () => { await result.current.selectItem(hit({ cost_paise: 0 })); });
    expect(lastCost).not.toHaveBeenCalled();
    expect(result.current.entry.cost_price).toBe(0);
  });

  it("prefills MRP and the name from the search hit", async () => {
    const { result } = setup();
    await act(async () => {
      await result.current.selectItem(hit({ id: 512, name: "wall putty", brand: "Birla", retail_price_paise: 65000 }));
    });
    expect(result.current.entry.item_id).toBe(512);
    expect(result.current.entry.item_name).toBe("Birla · Wall Putty");
    expect(result.current.entry.retail_price).toBe(65000);
    expect(mrpChanged(result.current.entry)).toBe(false);
  });

  it("sums committed lines into the draft total", async () => {
    const { result } = setup();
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
    await act(async () => { await result.current.selectItem(hit()); });

    act(() => result.current.setEntryQty(-5));
    expect(result.current.entry.qty).toBe(0);
  });

  it("receives any catalogue item in kg, however far down the list it is", async () => {
    const { result } = setup();
    await act(async () => { await result.current.selectItem(hit({ id: 512, sell_unit: "kg", unit_code: "kg" })); });

    expect(result.current.entry.unit_type).toBe("kg");
    act(() => result.current.setEntryQty(1.25));
    expect(result.current.entry.qty).toBe(1.25);
    expect(toInwardLines([result.current.entry], 1)[0]).toMatchObject({ item_id: 512, qty: 1.25, unit_type: "kg" });
  });

  it("derives the entry unit type from the item's sell unit", async () => {
    for (const [sell, expected] of [["mtr", "mtr"], ["kg", "kg"], ["pcs", "pcs"], ["", "pcs"]]) {
      const { result } = setup();
      await act(async () => { await result.current.selectItem(hit({ sell_unit: sell })); });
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
    expect(toast.warning).toHaveBeenCalledWith("MRP must be greater than zero");
  });

  it("lets a cashier receive an item with no MRP (only the owner sets one)", async () => {
    const { result } = setup(false);
    await fillEntry(result, { retail: 0 });
    act(() => { expect(result.current.commitEntry()).toBe(true); });
  });

  it("asks once more before adding a ₹0 cost line", async () => {
    const { result } = setup();
    await fillEntry(result, { cost: 0 });

    act(() => { expect(result.current.commitEntry()).toBe(false); });
    expect(result.current.zeroCostWarned).toBe(true);
    expect(result.current.lines).toHaveLength(0);

    act(() => { expect(result.current.commitEntry()).toBe(true); });
    expect(result.current.lines).toHaveLength(1);
    expect(result.current.zeroCostWarned).toBe(false);
  });

  it("re-arms the ₹0 warning when the cost is retyped", async () => {
    const { result } = setup();
    await fillEntry(result, { cost: 0 });
    act(() => { result.current.commitEntry(); });
    act(() => result.current.setEntryCost(0));

    expect(result.current.zeroCostWarned).toBe(false);
    act(() => { expect(result.current.commitEntry()).toBe(false); });
  });

  it("commits a valid entry, clears the pad and highlights the new row", async () => {
    const { result } = setup();
    await fillEntry(result, { qty: 2, cost: 10000, retail: 25000 });
    act(() => { expect(result.current.commitEntry()).toBe(true); });

    expect(result.current.lines).toHaveLength(1);
    expect(result.current.lines[0].qty).toBe(2);
    expect(result.current.lines[0].cost_price).toBe(10000);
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
    await act(async () => { await result.current.selectItem(hit()); });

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
    const { result } = setup();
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
    const { result } = setup();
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
  it("clearLines empties the draft but keeps the bill header", async () => {
    const { result } = setup();
    await fillEntry(result);
    act(() => { result.current.commitEntry(); });
    act(() => {
      result.current.setVendorId(7);
      result.current.setNotes("bill 22");
      result.current.setBillNumber("AP/22");
    });

    act(() => result.current.clearLines());

    expect(result.current.lines).toHaveLength(0);
    expect(result.current.total).toBe(0);
    expect(result.current.vendorId).toBe(7);
    expect(result.current.notes).toBe("bill 22");
    expect(result.current.billNumber).toBe("AP/22");
  });
});

describe("parsePurchaseDraft", () => {
  it("restores lines, vendor and notes", () => {
    const data = parsePurchaseDraft(
      JSON.stringify({
        draftLines: [line({ qty: 2, cost_price: 100 })],
        vendorId: 4,
        billNumber: "AP/1",
        billDate: "2026-09-20",
        notes: "x",
      }),
    );
    expect(data?.draftLines).toHaveLength(1);
    expect(data?.vendorId).toBe(4);
    expect(data).toMatchObject({ billNumber: "AP/1", billDate: "2026-09-20", notes: "x" });
  });

  it("drops malformed rows rather than restoring a line with no money on it", () => {
    const data = parsePurchaseDraft(
      JSON.stringify({ draftLines: [line(), { row_id: "bad" }, { ...line(), cost_price: "12" }] }),
    );
    expect(data?.draftLines).toHaveLength(1);
  });

  it("backfills fields missing from drafts saved by older versions", () => {
    const { purchase_unit_id: _p, qty_per_purchase_unit: _q, item_name: _n, sku_code: _s, ...legacy } = line({ item_id: 7 });
    const data = parsePurchaseDraft(JSON.stringify({ draftLines: [legacy] }));

    expect(data?.draftLines?.[0].item_name).toBe("Item #7");
    expect(data?.draftLines?.[0].purchase_unit_id).toBeNull();
    expect(data?.draftLines?.[0].qty_per_purchase_unit).toBe(1);
    expect(lineTotalPaise(data!.draftLines![0])).toBe(0);
  });

  it("does not flag an old draft's untouched MRP as changed", () => {
    const old = (over: object) => ({ ...line({ retail_price: 50000 }), last_retail: null, ...over });
    const data = parsePurchaseDraft(
      JSON.stringify({ draftLines: [old({ retail_overridden: false }), old({ row_id: "r2", retail_overridden: true })] }),
    );

    expect(data?.draftLines?.map(mrpChanged)).toEqual([false, true]);
  });

  it("returns null for a payload that is not an object", () => {
    expect(parsePurchaseDraft("42")).toBeNull();
  });
});

describe("useInwardDraft — draft restore", () => {
  beforeEach(() => {
    window.location.hash = "#/inward/new?restore=1";
  });

  it("leaves the draft alone on plain New inward", async () => {
    window.location.hash = "#/inward/new";
    vi.mocked(getDraft).mockResolvedValue({ data_json: JSON.stringify({ draftLines: [line()], vendorId: 5 }) } as never);

    const { result } = setup();
    await act(async () => { await Promise.resolve(); });

    expect(result.current.lines).toHaveLength(0);
    expect(result.current.restored).toBe(false);
  });

  it("picks the vendor from a vendor page's New inward link over the remembered one", async () => {
    localStorage.setItem("inward:lastVendor", "3");
    window.location.hash = "#/inward/new?vendor=7";

    const { result } = setup();
    await act(async () => { await Promise.resolve(); });

    expect(result.current.vendorId).toBe(7);
    expect(window.location.hash).toBe("#/inward/new");
  });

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
    expect(window.location.hash).toBe("#/inward/new");
  });

  it("discardRestored throws the restored draft away", async () => {
    vi.mocked(getDraft).mockResolvedValue({
      data_json: JSON.stringify({ draftLines: [line({ cost_price: 1000 })], vendorId: 5 }),
    } as never);

    const { result } = setup();
    await act(async () => { await Promise.resolve(); });
    act(() => result.current.discardRestored());

    expect(result.current.lines).toHaveLength(0);
    expect(result.current.vendorId).toBeUndefined();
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

});
