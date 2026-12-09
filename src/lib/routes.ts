/** Typed builders for every page's hash. Parse them back with `parseHash` (src/shell/routing.ts). */

import type { ReportSection } from "../shell/routing";
import { withLastQuery } from "./hooks/useHashQuery";

export const routes = {
  dashboard: "#/",
  sales: "#/sales",
  newSale: "#/sales/new",
  sale: (id: number) => `#/sales/${id}`,
  editSale: (id: number) => `#/sales/edit/${id}`,
  returns: "#/sales/return",
  newReturn: "#/sales/return/new",
  saleReturn: (id: number) => `#/sales/return/${id}`,
  heldBills: "#/sales/held",
  heldBill: (id: number) => `#/sales/held/${id}`,
  inward: "#/inward",
  newInward: "#/inward/new",
  inwardEntry: (id: number) => `#/inward/${id}`,
  dayClose: "#/day-close",
  newDayClose: (date?: string) => (date ? `#/day-close/new?date=${date}` : "#/day-close/new"),
  dayCloseDay: (day: string) => `#/day-close/${day}`,
  customers: "#/customers",
  customer: (id: number) => `#/customers/${id}`,
  vendors: "#/vendors",
  vendor: (id: number) => `#/vendors/${id}`,
  items: "#/items",
  newItemGroup: "#/items/groups/new",
  itemGroup: (id: number) => `#/items/groups/${id}`,
  itemVariations: "#/items/variations",
  needsItemPrice: "#/items?needs-price=1",
  item: (id: number) => `#/items/${id}`,
  newItem: "#/items/new",
  editItem: (id: number) => `#/items/${id}/edit`,
  formulas: "#/formulas",
  newFormula: "#/formulas/new",
  formula: (id: number) => `#/formulas/${id}`,
  labels: "#/barcodes",
  reports: (section: ReportSection) => `#/reports/${section}`,
  settings: (path: string) => `#/settings/${path}`,
  health: "#/health",
  logs: "#/logs",
} as const;

/**
 * Back link for a page opened from a report row (`?ref=<section>`): it returns to
 * that report with the period it was showing. Any other page gets `fallback`.
 */
export function reportBack<T>(ref: string, fallback: T): { label: string; href: string } | T {
  return ref === "sales" || ref === "inventory" || ref === "customers"
    ? { label: "Reports", href: withLastQuery(routes.reports(ref)) }
    : fallback;
}

/** The page a ledger row opens, or null when its record has no page (payments, adjustments). */
export function recordHref(kind: string, id: number): string | null {
  switch (kind) {
    case "sale":
      return routes.sale(id);
    case "return":
      return routes.saleReturn(id);
    case "purchase":
      return routes.inwardEntry(id);
    default:
      return null;
  }
}
