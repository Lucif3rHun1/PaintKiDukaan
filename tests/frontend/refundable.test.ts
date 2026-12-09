import { describe, it, expect } from "vitest";
import { autoRefundSplits, refundQuote, returnableQty, returnBlockReason } from "../../src/pos/sales/refundable";
import type { SaleItem } from "../../src/pos/types";

function item(over: Partial<SaleItem> = {}): SaleItem {
  return {
    id: 1, kind: "item", item_id: 101, formula_id: null, display_name: "Tractor Emulsion", sku_code: null,
    qty: 4, price: 50000, unit_type: "pcs", line_discount: 0, shade_note: null, line_order: 0, returned_qty: 0,
    ...over,
  };
}

describe("returnableQty", () => {
  it("is what was sold less what came back, without float dust", () => {
    expect(returnableQty(item({ qty: 4, returned_qty: 1 }), 0)).toBe(3);
    expect(returnableQty(item({ qty: 0.3, returned_qty: 0.1, unit_type: "kg" }), 3)).toBe(0.2);
    expect(returnableQty(item({ qty: 2, returned_qty: 2 }), 0)).toBe(0);
  });

  it("is zero for a formula line", () => {
    expect(returnableQty(item({ kind: "formula", item_id: null }), 0)).toBe(0);
  });
});

describe("refundQuote", () => {
  it("allocates the discounted line net without losing remainder paise", () => {
    // 4 × ₹500 − ₹20 = ₹1980 → ₹495 a unit
    const line = item({ line_discount: 2000, refund_net_paise: 198000, refunded_paise: 0 });
    expect(refundQuote(line, 1, 0)).toMatchObject({ rate: 49500, amount: 49500, exact: true });
    // 3 × ₹10 − ₹0.01 = 2999 paise. The first unit gets 999; the whole line gets all 2999.
    const remainder = item({ qty: 3, price: 1000, line_discount: 1, refund_net_paise: 2999, refunded_paise: 0 });
    expect(refundQuote(remainder, 1, 0)).toMatchObject({ rate: 999, amount: 999, exact: true });
    expect(refundQuote(remainder, 3, 0)).toMatchObject({ rate: 1000, amount: 2999, exact: true });
  });
});

describe("autoRefundSplits", () => {
  it("pays back up to what is paid on the bill and puts the rest on Dues", () => {
    expect(autoRefundSplits(99000, { paid_amount: 50000, customer_id: 5 }, "upi")).toEqual([
      { mode: "upi", amount: 50000 },
      { mode: "balance", amount: 49000 },
    ]);
    expect(autoRefundSplits(30000, { paid_amount: 50000, customer_id: 5 }, "cash")).toEqual([{ mode: "cash", amount: 30000 }]);
  });

  it("has no Dues for a walk-in bill, and nothing for a zero total", () => {
    expect(autoRefundSplits(99000, { paid_amount: 50000, customer_id: null }, "cash")).toEqual([{ mode: "cash", amount: 50000 }]);
    expect(autoRefundSplits(0, { paid_amount: 50000, customer_id: 5 }, "cash")).toEqual([]);
  });
});

describe("returnBlockReason", () => {
  const ok = { hasQty: true, total: 10000, splits: [{ mode: "cash" as const, amount: 10000 }], paid: 10000, billTotal: 20000, pinMissing: false };

  it("is null when the return can be saved", () => {
    expect(returnBlockReason(ok)).toBeNull();
    expect(returnBlockReason({ ...ok, total: 0, splits: [] })).toBeNull();
  });

  it("names the first thing to fix", () => {
    expect(returnBlockReason({ ...ok, hasQty: false, total: 0, splits: [] })).toBe("Enter a quantity to return");
    expect(returnBlockReason({ ...ok, splits: [{ mode: "cash", amount: 7500 }] })).toBe("₹25.00 not assigned to a tender");
    expect(returnBlockReason({ ...ok, splits: [{ mode: "cash", amount: 12000 }] })).toMatch(/more than the refund/);
    expect(returnBlockReason({ ...ok, paid: 5000 })).toMatch(/Only ₹50.00 is paid on this bill/);
    expect(returnBlockReason({ ...ok, paid: 5000, splits: [{ mode: "cash", amount: 5000 }, { mode: "balance", amount: 5000 }] })).toBeNull();
    expect(returnBlockReason({ ...ok, billTotal: 9000 })).toMatch(/more than the bill total/);
    expect(returnBlockReason({ ...ok, pinMissing: true })).toBe("Enter owner PIN");
  });
});
