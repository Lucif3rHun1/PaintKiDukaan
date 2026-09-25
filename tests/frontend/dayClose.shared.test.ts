import { describe, it, expect } from "vitest";
import { laterChanges, varianceStatus } from "../../src/pos/dayClose/shared";
import type { CashSalesSummary } from "../../src/pos/types";

describe("varianceStatus", () => {
  it("reads matched, short and over, with ±₹5 counted as within", () => {
    expect(varianceStatus(0)).toMatchObject({ label: "Matched", variant: "success", within: true });
    expect(varianceStatus(-500)).toMatchObject({ variant: "success", within: true });
    // Within tolerance the words say so too, and keep the amount.
    expect(varianceStatus(-300).label).toMatch(/^Matched · short ₹3/);
    expect(varianceStatus(-501)).toMatchObject({ variant: "danger", within: false });
    expect(varianceStatus(-501).label).toMatch(/^Short ₹5\.01$/);
    expect(varianceStatus(12000)).toMatchObject({ variant: "warning", within: false });
    expect(varianceStatus(12000).label).toMatch(/^Over ₹120/);
  });
});

describe("laterChanges", () => {
  const now = (cash: number, card: number, upi: number) =>
    ({ cash_sales_paise: cash, card_sales_paise: card, upi_sales_paise: upi }) as CashSalesSummary;

  it("is empty while the day still matches its close", () => {
    expect(laterChanges({ cash: 100, card: 200, upi: 300 }, now(100, 200, 300))).toEqual([]);
  });

  it("names each mode that moved, now and was", () => {
    const changes = laterChanges({ cash: 10000, card: 0, upi: 300 }, now(15000, 0, 0));
    expect(changes).toHaveLength(2);
    expect(changes[0]).toMatch(/^cash now ₹150.* \(was ₹100.*\)$/);
    expect(changes[1]).toMatch(/^UPI now ₹0.* \(was ₹3.*\)$/);
  });
});
