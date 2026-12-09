import { QueryClient } from "@tanstack/react-query";
import { describe, expect, it } from "vitest";

import {
  invalidateCatalogLookups,
  invalidateCustomerViews,
  invalidateStockViews,
  invalidateUnitViews,
  invalidateVendorViews,
} from "./invalidateList";

describe("key coverage", () => {
  const hit = async (invalidate: (qc: QueryClient) => Promise<unknown>, keys: string[]) => {
    const qc = new QueryClient();
    keys.forEach((k) => qc.setQueryData([k, "x"], {}));
    await invalidate(qc);
    keys.forEach((k) => expect(qc.getQueryState([k, "x"])?.isInvalidated, k).toBe(true));
  };
  it("unit views", () => hit(invalidateUnitViews, ["sale-units", "purchase-units", "sale", "item"]));
  it("catalog lookups", () =>
    hit(invalidateCatalogLookups, ["brands", "categories", "locations", "sub-locations", "customer-types", "sale-units"]));
  it("customer views", () => hit(invalidateCustomerViews, ["customer-search"]));
  it("stock views", () => hit(invalidateStockViews, ["label-picker"]));
});

describe("party views", () => {
  it.each([
    ["customer", invalidateCustomerViews],
    ["vendor", invalidateVendorViews],
  ] as const)("a %s payment refreshes the dashboard's dues", async (_, invalidate) => {
    const qc = new QueryClient();
    qc.setQueryData(["dashboard", "outstanding"], {});
    await invalidate(qc);
    expect(qc.getQueryState(["dashboard", "outstanding"])?.isInvalidated).toBe(true);
  });
});
