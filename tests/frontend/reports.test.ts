import { describe, expect, it } from "vitest";
import { dayLine, previousPeriod, totalsLine } from "../../src/pos/salesReport/SalesReport";
import { reportBack } from "../../src/lib/routes";

describe("sales report day lines", () => {
  it("splits modes into Cash / UPI / Card / Other, and modes + credit = net total", () => {
    const line = dayLine({
      date: "2026-06-19",
      bill_count: 3,
      grand_total: 10_000,
      total_discount: 200,
      credit_total: 1_500,
      by_mode: [
        { mode: "cash", amount: 4_000 },
        { mode: "upi", amount: 2_500 },
        { mode: "card", amount: 1_000 },
        { mode: "bank", amount: 600 },
        { mode: "cheque", amount: 400 },
      ],
    });
    expect(line).toMatchObject({ cash: 4_000, upi: 2_500, card: 1_000, other: 1_000, credit: 1_500, total: 10_000 });
    expect(line.cash + line.upi + line.card + line.other + line.credit).toBe(line.total);
  });

  it("totals every column", () => {
    const a = dayLine({ date: "2026-06-19", bill_count: 2, grand_total: 2_700, total_discount: 0, credit_total: 1_500, by_mode: [{ mode: "cash", amount: 1_200 }] });
    const b = dayLine({ date: "2026-06-21", bill_count: 0, grand_total: -800, total_discount: 0, credit_total: -600, by_mode: [{ mode: "cash", amount: -200 }] });
    expect(totalsLine([a, b])).toEqual({ date: "", bills: 2, cash: 1_000, upi: 0, card: 0, other: 0, credit: 900, discount: 0, total: 1_900 });
  });
});

describe("previousPeriod", () => {
  it("is the equal-length period just before", () => {
    expect(previousPeriod({ from: "2026-09-20", to: "2026-09-26" })).toEqual({ from: "2026-09-13", to: "2026-09-19" });
    expect(previousPeriod({ from: "2026-03-01", to: "2026-03-01" })).toEqual({ from: "2026-02-28", to: "2026-02-28" });
  });

  it("has none for All time", () => {
    expect(previousPeriod({ from: "", to: "" })).toBeNull();
  });
});

describe("reportBack", () => {
  it("returns to the report a page was opened from, else the fallback", () => {
    const items = { label: "Items", href: "#/items" };
    expect(reportBack("inventory", items)).toEqual({ label: "Reports", href: "#/reports/inventory" });
    expect(reportBack("", items)).toBe(items);
    expect(reportBack("elsewhere", undefined)).toBeUndefined();
  });
});
