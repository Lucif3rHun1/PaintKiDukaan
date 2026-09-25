/** Typed builders for every page's hash. Parse them back with `parseHash` (src/shell/routing.ts). */

import type { ReportSection } from "../shell/routing";

export const routes = {
  dashboard: "#/",
  sales: "#/sales",
  newSale: "#/sales/new",
  sale: (id: number) => `#/sales/${id}`,
  editSale: (id: number) => `#/sales/edit/${id}`,
  returns: "#/sales/return",
  newReturn: "#/sales/return/new",
  saleReturn: (id: number) => `#/sales/return/${id}`,
  inward: "#/inward",
  newInward: "#/inward/new",
  inwardEntry: (id: number) => `#/inward/${id}`,
  dayClose: "#/day-close",
  customers: "#/customers",
  vendors: "#/vendors",
  items: "#/items",
  formulas: "#/formulas",
  labels: "#/barcodes",
  reports: (section: ReportSection) => `#/reports/${section}`,
  settings: (path: string) => `#/settings/${path}`,
  health: "#/health",
  logs: "#/logs",
} as const;
