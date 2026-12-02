// Covers the one hash router the app runs (src/shell/routing.ts) and the route builders.

import { describe, it, expect } from "vitest";

import { routes } from "../../src/lib/routes";
import { parseHash, settingsRedirect, type Route } from "../../src/shell/routing";

const cases: ReadonlyArray<readonly [string, Route]> = [
  ["", { tab: "dashboard" }],
  ["#", { tab: "dashboard" }],
  ["#/", { tab: "dashboard" }],
  ["#/sales", { tab: "sales", view: "list" }],
  ["#/sales/", { tab: "sales", view: "list" }],
  ["#/sales/new", { tab: "sales", view: "new" }],
  ["#/sales/new?restore=1", { tab: "sales", view: "new" }],
  ["#/sales/42", { tab: "sales", view: "detail", id: 42 }],
  ["#/sales/edit/42", { tab: "sales", view: "edit", id: 42 }],
  ["#/sales/held", { tab: "sales", view: "held" }],
  ["#/sales/held/42", { tab: "sales", view: "held-resume", id: 42 }],
  ["#/sales/return", { tab: "sales", view: "return-list" }],
  ["#/sales/return/new?preLink=42", { tab: "sales", view: "return-new" }],
  ["#/sales/return/new", { tab: "sales", view: "return-new" }],
  ["#/sales/return/new?restore=1", { tab: "sales", view: "return-new" }],
  ["#/sales/return/7", { tab: "sales", view: "return-detail", id: 7 }],
  ["#/inward", { tab: "inward", view: "list" }],
  ["#/inward/new", { tab: "inward", view: "new" }],
  ["#/inward/new?restore=1", { tab: "inward", view: "new" }],
  ["#/inward/9", { tab: "inward", view: "detail", id: 9 }],
  ["#/formulas", { tab: "formulas", view: "list" }],
  ["#/formulas?filter=unused", { tab: "formulas", view: "list" }],
  ["#/formulas/3", { tab: "formulas", view: "detail", id: 3 }],
  ["#/reports", { tab: "sales-report", section: "sales" }],
  ["#/reports/sales", { tab: "sales-report", section: "sales" }],
  ["#/reports/inventory", { tab: "sales-report", section: "inventory" }],
  ["#/reports/customers", { tab: "sales-report", section: "customers" }],
  ["#/settings", { tab: "settings" }],
  ["#/settings/system/backup", { tab: "settings" }],
  ["#/items", { tab: "items", view: "list" }],
  ["#/items/new", { tab: "items", view: "new" }],
  ["#/items/5", { tab: "items", view: "detail", id: 5 }],
  ["#/items/5/edit", { tab: "items", view: "edit", id: 5 }],
  ["#/items/abc", { tab: "not-found" }],
  ["#/barcodes", { tab: "barcodes" }],
  ["#/customers", { tab: "customers", view: "list" }],
  ["#/customers/7", { tab: "customers", view: "detail", id: 7 }],
  ["#/customers/abc", { tab: "not-found" }],
  ["#/vendors", { tab: "vendors", view: "list" }],
  ["#/vendors/4", { tab: "vendors", view: "detail", id: 4 }],
  ["#/vendors/abc", { tab: "not-found" }],
  ["#/day-close", { tab: "day-close", view: "list" }],
  ["#/day-close/new", { tab: "day-close", view: "new" }],
  ["#/day-close/2026-09-01", { tab: "day-close", view: "detail", day: "2026-09-01" }],
  ["#/day-close/2026-02-30", { tab: "not-found" }],
  ["#/day-close/2999-01-01", { tab: "not-found" }],
  ["#/health", { tab: "health" }],
  ["#/logs", { tab: "logs" }],
  // Legacy links redirect.
  ["#/pos", { tab: "sales", view: "list" }],
  ["#/pos/inward", { tab: "inward", view: "list" }],
  ["#/pos/day-close", { tab: "day-close", view: "list" }],
  ["#/sales-report", { tab: "sales-report", section: "sales" }],
  ["#/items/barcodes", { tab: "barcodes" }],
  // Ids are numeric; a broken deep link is Not found, never a silent fallback.
  ["#/sales/return/RET-001-2025-06-24-001", { tab: "not-found" }],
  ["#/sales/edit/abc", { tab: "not-found" }],
  ["#/sales/edit/-1", { tab: "not-found" }],
  ["#/sales/edit/1e9", { tab: "not-found" }],
  ["#/salesXYZ", { tab: "not-found" }],
  ["#/reports/nope", { tab: "not-found" }],
  ["#/nowhere", { tab: "not-found" }],
];

describe("parseHash", () => {
  it.each(cases)("parses %s", (hash, expected) => {
    expect(parseHash(hash)).toEqual(expected);
  });

  it("round-trips every route builder", () => {
    const built: ReadonlyArray<readonly [string, Route["tab"]]> = [
      [routes.dashboard, "dashboard"],
      [routes.sales, "sales"],
      [routes.newSale, "sales"],
      [routes.sale(1), "sales"],
      [routes.editSale(1), "sales"],
      [routes.returns, "sales"],
      [routes.newReturn, "sales"],
      [routes.saleReturn(1), "sales"],
      [routes.inward, "inward"],
      [routes.newInward, "inward"],
      [routes.inwardEntry(1), "inward"],
      [routes.dayClose, "day-close"],
      [routes.newDayClose(), "day-close"],
      [routes.newDayClose("2026-09-01"), "day-close"],
      [routes.dayCloseDay("2026-09-01"), "day-close"],
      [routes.customers, "customers"],
      [routes.customer(7), "customers"],
      [routes.vendors, "vendors"],
      [routes.items, "items"],
      [routes.item(5), "items"],
      [routes.editItem(5), "items"],
      [routes.newItem, "items"],
      [routes.formulas, "formulas"],
      [routes.labels, "barcodes"],
      [routes.reports("inventory"), "sales-report"],
      [routes.settings("system/backup"), "settings"],
      [routes.health, "health"],
      [routes.logs, "logs"],
    ];
    for (const [hash, tab] of built) expect(parseHash(hash).tab, hash).toBe(tab);
  });
});

describe("settingsRedirect", () => {
  it("keeps real pages and moves everything else onto one", () => {
    expect(settingsRedirect("#/settings/system/backup")).toBeNull();
    expect(settingsRedirect("#/settings/catalog/catalog?tab=units")).toBeNull();
    const moved: ReadonlyArray<readonly [string, string]> = [
      ["#/settings", "#/settings/shop/shop-info"],
      ["#/settings/", "#/settings/shop/shop-info"],
      ["#/settings/printing", "#/settings/printing/printers"],
      ["#/settings/catalog", "#/settings/catalog/catalog"],
      ["#/settings/users", "#/settings/team/users"],
      ["#/settings/security", "#/settings/system/security"],
      ["#/settings/shop/currency", "#/settings/shop/shop-info"],
      ["#/settings/catalog/locations", "#/settings/catalog/catalog?tab=locations"],
      ["#/settings/printing/hardware", "#/settings/printing/printers"],
      ["#/settings/system/master-health", "#/health"],
      ["#/settings/nonsense", "#/settings/shop/shop-info"],
    ];
    for (const [from, to] of moved) expect(settingsRedirect(from), from).toBe(to);
  });
});
