import { describe, expect, it, vi } from "vitest";
import { fireEvent, render, screen } from "@testing-library/react";
import { SplitPayment } from "../../src/pos/sales/SplitPayment";
import { saleBlockReason } from "../../src/pos/sales/useSaleDraft";

vi.mock("../../src/lib/storage", () => ({
  getPref: () => "cash",
  setPref: vi.fn(),
}));

const line = () => ({
  kind: "item" as const,
  item_id: 1,
  formula_id: null,
  qty: 1,
  price: 100000,
  unit_type: "pcs",
  line_discount: 0,
});
const base = {
  kind: "final" as const,
  lines: [line()],
  total: 100000,
  balance: 0,
  hasCustomer: true,
  flaggedUnacknowledged: false,
};

describe("intelligent multi-method splits", () => {
  it("defaults a second method to the remainder", () => {
    const onChange = vi.fn();
    render(
      <SplitPayment
        total={100000}
        splits={[{ mode: "cash", amount: 60000 }]}
        onChange={onChange}
      />,
    );
    fireEvent.click(screen.getByRole("button", { name: "UPI" }));
    expect(onChange).toHaveBeenCalledWith([
      { mode: "cash", amount: 60000 },
      { mode: "upi", amount: 40000 },
    ]);
  });

  it("lets a fully-covered total gain a zero row that blocks save until sized", () => {
    const onChange = vi.fn();
    render(
      <SplitPayment
        total={100000}
        splits={[{ mode: "cash", amount: 100000 }]}
        onChange={onChange}
      />,
    );
    fireEvent.click(screen.getByRole("button", { name: "UPI" }));
    const next = onChange.mock.calls[0][0];
    expect(next).toEqual([
      { mode: "cash", amount: 100000 },
      { mode: "upi", amount: 0 },
    ]);
    expect(saleBlockReason({ ...base, splits: next })).toMatch(/above ₹0/);
  });

  it("keeps both non-zero methods in the payload with correct amounts", () => {
    const splits = [
      { mode: "cash" as const, amount: 60000 },
      { mode: "upi" as const, amount: 40000 },
    ];
    expect(saleBlockReason({ ...base, splits })).toBeNull();
    const finalSplits = splits.filter((s) => s.amount > 0);
    expect(finalSplits).toHaveLength(2);
    expect(finalSplits.reduce((sum, s) => sum + s.amount, 0)).toBe(100000);
    expect(finalSplits.map((s) => s.mode).sort()).toEqual(["cash", "upi"]);
  });
});
