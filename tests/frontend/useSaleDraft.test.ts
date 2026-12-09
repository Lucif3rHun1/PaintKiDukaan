// Behaviour tests for the sale cart state machine. The money contract these
// assert mirrors Rust `line_value` / `cart_subtotal` / `cart_total` in
// src-tauri/src/commands/sales/helpers.rs. All amounts are paise.
import { describe, it, expect, vi, beforeEach } from "vitest";
import { renderHook, act } from "@testing-library/react";
import { QueryClient, QueryClientProvider } from "@tanstack/react-query";
import { createElement, type ReactNode } from "react";

// Mock at the IPC boundary, not component level.
vi.mock("../../src/pos/api", () => ({
  saveDraft: vi.fn().mockResolvedValue(null),
  getDraft: vi.fn().mockResolvedValue(null),
  deleteDraft: vi.fn().mockResolvedValue(undefined),
  getSale: vi.fn().mockResolvedValue(null),
}));
vi.mock("../../src/domain/ipc", () => ({
  getCustomer: vi.fn().mockResolvedValue(null),
}));
vi.mock("../../src/lib/feedback/toast", () => ({
  toast: { error: vi.fn(), success: vi.fn(), warning: vi.fn() },
}));

import { useSaleDraft } from "../../src/pos/sales/useSaleDraft";
import { toast } from "../../src/lib/feedback/toast";
import type { ItemSearchHit } from "../../src/pos/types";
import type { FormulaSearchHit } from "../../src/domain/types";
import { unitRegistryQuery } from "../../src/domain/units/api";

function hit(over: Partial<ItemSearchHit> = {}): ItemSearchHit {
  return {
    id: 1,
    sku_code: "SKU1",
    barcode: null,
    name: "Emulsion 1L",
    brand: "Asian",
    retail_price_paise: 25000,
    cost_paise: 20000,
    unit_code: "pcs",
    unit_label: "pcs",
    sell_unit: "pcs",
    current_qty: 10,
    ...over,
  };
}

function setup() {
  const client = new QueryClient({ defaultOptions: { queries: { retry: false, staleTime: Infinity } } });
  client.setQueryData(unitRegistryQuery.queryKey, [
    { code: "pc", quantity_precision: 0 },
    { code: "m", quantity_precision: 3 },
    { code: "kg", quantity_precision: 3 },
  ]);
  const wrapper = ({ children }: { children: ReactNode }) =>
    createElement(QueryClientProvider, { client }, children);
  return renderHook(() => useSaleDraft({}), { wrapper });
}

beforeEach(() => {
  vi.clearAllMocks();
  window.location.hash = "";
});

describe("useSaleDraft — line totals", () => {
  it("computes the line subtotal as qty x price", () => {
    const { result } = setup();
    act(() => result.current.handleItemPick(hit({ retail_price_paise: 25000 })));
    act(() => result.current.handleQtyChange(0, 3));

    expect(result.current.subtotal).toBe(75000);
    expect(result.current.total).toBe(75000);
  });

  it("subtracts a per-line discount from that line only", () => {
    const { result } = setup();
    act(() => result.current.handleItemPick(hit({ id: 1, retail_price_paise: 25000 })));
    act(() => result.current.handleItemPick(hit({ id: 2, retail_price_paise: 10000 })));
    act(() => result.current.updateLine(0, { line_discount: 5000 }));

    // (25000 - 5000) + 10000
    expect(result.current.subtotal).toBe(30000);
    expect(result.current.lineDiscountTotal).toBe(5000);
  });

  it("clamps a line discount larger than the line value to zero, never negative", () => {
    const { result } = setup();
    act(() => result.current.handleItemPick(hit({ retail_price_paise: 25000 })));
    act(() => result.current.updateLine(0, { line_discount: 99999 }));

    expect(result.current.subtotal).toBe(0);
    expect(result.current.total).toBe(0);
  });

  it("rounds fractional line values before applying the discount", () => {
    const { result } = setup();
    // 0.333 mtr x 10000 = 3330 exactly; use a price that forces rounding.
    act(() => result.current.handleItemPick(hit({ sell_unit: "mtr", retail_price_paise: 3333 })));
    act(() => result.current.handleQtyChange(0, 1.5));

    // round(1.5 * 3333) = 5000 (Math.round rounds half up)
    expect(result.current.subtotal).toBe(5000);
  });
});

describe("useSaleDraft — bill discount", () => {
  it("subtracts the bill discount from the subtotal", () => {
    const { result } = setup();
    act(() => result.current.handleItemPick(hit({ retail_price_paise: 25000 })));
    act(() => result.current.setBillDiscount(4000));

    expect(result.current.subtotal).toBe(25000);
    expect(result.current.total).toBe(21000);
  });

  it("clamps a bill discount larger than the subtotal to zero", () => {
    const { result } = setup();
    act(() => result.current.handleItemPick(hit({ retail_price_paise: 25000 })));
    act(() => result.current.setBillDiscount(90000));

    expect(result.current.total).toBe(0);
  });

  it("applies line discounts before the bill discount", () => {
    const { result } = setup();
    act(() => result.current.handleItemPick(hit({ retail_price_paise: 25000 })));
    act(() => result.current.updateLine(0, { line_discount: 5000 }));
    act(() => result.current.setBillDiscount(1000));

    expect(result.current.total).toBe(19000);
  });
});

describe("useSaleDraft — balance", () => {
  it("tracks paid and balance against the total", () => {
    const { result } = setup();
    act(() => result.current.handleItemPick(hit({ retail_price_paise: 25000 })));
    act(() => result.current.setSplits([{ mode: "cash", amount: 10000 }]));

    expect(result.current.paid).toBe(10000);
    expect(result.current.balance).toBe(15000);
  });
});

describe("useSaleDraft — adding lines", () => {
  it("increments quantity instead of appending when the same item is picked twice", () => {
    const { result } = setup();
    act(() => result.current.handleItemPick(hit({ id: 7 })));
    act(() => result.current.handleItemPick(hit({ id: 7 })));

    expect(result.current.lines).toHaveLength(1);
    expect(result.current.lines[0].qty).toBe(2);
    expect(result.current.subtotal).toBe(50000);
  });

  it("appends a separate row for a different item", () => {
    const { result } = setup();
    act(() => result.current.handleItemPick(hit({ id: 7 })));
    act(() => result.current.handleItemPick(hit({ id: 8 })));

    expect(result.current.lines).toHaveLength(2);
  });

  it("always appends formula lines — they are not deduplicated", () => {
    const formula: FormulaSearchHit = {
      kind: "formula",
      id: 3,
      id_code: "F-100",
      name: "Sky Blue",
      retail_price_paise: 12000,
      with_base: false,
      base_item_name: null,
    };
    const { result } = setup();
    act(() => result.current.handleItemPick(formula));
    act(() => result.current.handleItemPick(formula));

    expect(result.current.lines).toHaveLength(2);
    expect(result.current.lines[0].item_name).toBe("F-100 — Sky Blue");
    expect(result.current.subtotal).toBe(24000);
  });

  it.each(["fbill", "final"] as const)("rejects a zero-priced pick on a %s bill and leaves the cart untouched", (kind) => {
    const { result } = setup();
    act(() => result.current.setKind(kind));
    act(() => result.current.handleItemPick(hit({ retail_price_paise: 0 })));

    expect(result.current.lines).toHaveLength(0);
    expect(toast.warning).toHaveBeenCalledWith(
      "No retail price yet: the owner must price this item before it can be sold",
    );
  });

  it("adds a zero-priced formula on a normal bill but rejects it on an FBill", () => {
    const formula: FormulaSearchHit = {
      kind: "formula",
      id: 4,
      id_code: "F-0",
      name: null,
      retail_price_paise: 0,
      with_base: false,
      base_item_name: null,
    };
    const { result } = setup();
    act(() => result.current.handleItemPick(formula));
    expect(result.current.lines).toHaveLength(1);

    act(() => result.current.setKind("fbill"));
    act(() => result.current.handleItemPick(formula));
    expect(result.current.lines).toHaveLength(1);
    expect(toast.warning).toHaveBeenCalledWith("Price must be greater than zero");
  });
});

describe("useSaleDraft — quantity clamping", () => {
  it("clamps whole-unit quantities to a minimum of 1 and rounds", () => {
    const { result } = setup();
    act(() => result.current.handleItemPick(hit({ sell_unit: "pcs" })));

    act(() => result.current.handleQtyChange(0, 0));
    expect(result.current.lines[0].qty).toBe(1);

    act(() => result.current.handleQtyChange(0, 2.6));
    expect(result.current.lines[0].qty).toBe(3);
  });

  it("keeps three decimals for decimal units", () => {
    const { result } = setup();
    act(() => result.current.handleItemPick(hit({ sell_unit: "kg" })));

    act(() => result.current.handleQtyChange(0, 1.23456));
    expect(result.current.lines[0].qty).toBe(1.235);

    act(() => result.current.handleQtyChange(0, 0));
    expect(result.current.lines[0].qty).toBe(0.001);
  });

  it("derives quantity from an amount for decimal units", () => {
    const { result } = setup();
    act(() => result.current.handleItemPick(hit({ sell_unit: "mtr", retail_price_paise: 10000 })));
    act(() => result.current.handleAmountChange(0, 25000));

    expect(result.current.lines[0].qty).toBe(2.5);
    expect(result.current.subtotal).toBe(25000);
  });

  it("ignores amount entry for whole-unit lines", () => {
    const { result } = setup();
    act(() => result.current.handleItemPick(hit({ sell_unit: "pcs", retail_price_paise: 10000 })));
    act(() => result.current.handleAmountChange(0, 25000));

    expect(result.current.lines[0].qty).toBe(1);
  });
});

describe("useSaleDraft — removing and resetting", () => {
  it("removes a line by index", () => {
    const { result } = setup();
    act(() => result.current.handleItemPick(hit({ id: 1 })));
    act(() => result.current.handleItemPick(hit({ id: 2, retail_price_paise: 10000 })));
    act(() => result.current.removeLine(0));

    expect(result.current.lines).toHaveLength(1);
    expect(result.current.lines[0].item_id).toBe(2);
    expect(result.current.subtotal).toBe(10000);
  });

  it("resetCart empties the cart and returns to walk-in", () => {
    const { result } = setup();
    act(() => result.current.handleItemPick(hit()));
    act(() => {
      result.current.setBillDiscount(500);
      result.current.setAckFlag(true);
      result.current.setWalkIn(false);
    });

    act(() => result.current.resetCart());

    expect(result.current.lines).toHaveLength(0);
    expect(result.current.billDiscount).toBe(0);
    expect(result.current.splits).toEqual([]);
    expect(result.current.ackFlag).toBe(false);
    expect(result.current.walkIn).toBe(true);
    expect(result.current.total).toBe(0);
  });

  it("dropCustomLines keeps catalogue lines and drops unlinked ones", () => {
    const { result } = setup();
    act(() => result.current.setKind("fbill"));
    act(() => result.current.handleItemPick(hit({ id: 5 })));
    act(() => result.current.addCustomLine());
    expect(result.current.lines).toHaveLength(2);

    act(() => result.current.dropCustomLines());

    expect(result.current.lines).toHaveLength(1);
    expect(result.current.lines[0].item_id).toBe(5);
  });

  it("clearLines drops the cart and splits but keeps the customer", () => {
    const { result } = setup();
    act(() => result.current.handleItemPick(hit()));
    act(() => result.current.setSplits([{ mode: "cash", amount: 100 }]));
    act(() => result.current.setWalkIn(false));

    act(() => result.current.clearLines());

    expect(result.current.lines).toHaveLength(0);
    expect(result.current.splits).toEqual([]);
    expect(result.current.walkIn).toBe(false);
  });

  it("clearLines drops the bill discount so it cannot reach the next cart", () => {
    const { result } = setup();
    act(() => result.current.handleItemPick(hit()));
    act(() => result.current.setBillDiscount(50000));
    expect(result.current.billDiscount).toBe(50000);

    act(() => result.current.clearLines());

    expect(result.current.billDiscount).toBe(0);
    act(() => result.current.handleItemPick(hit()));
    expect(result.current.total).toBe(result.current.subtotal);
  });
});
