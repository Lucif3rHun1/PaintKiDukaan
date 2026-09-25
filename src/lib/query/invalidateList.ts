import type { QueryClient } from "@tanstack/react-query";

import { ALERTS_QUERY_KEY } from "../../domain/alerts";

export function invalidateList(qc: QueryClient, endpoint: string): Promise<void> {
  return qc.invalidateQueries({ queryKey: ["list", endpoint] });
}

export function invalidateListMetrics(qc: QueryClient, metricEndpoint: string): Promise<void> {
  return qc.invalidateQueries({ queryKey: ["list-metrics", metricEndpoint] });
}

/** Every dashboard tile and metric. Call after any mutation that changes a
 *  figure the dashboard shows (a sale, a conversion, a payment, a day close). */
export function invalidateDashboard(qc: QueryClient): Promise<void> {
  return qc.invalidateQueries({ queryKey: ["dashboard"] });
}

/** Sale detail pages (`["sale", id]`). Call after a mutation that changes a
 *  bill's lines, conversion links or returned quantities (edit, convert, return). */
export function invalidateSaleDetails(qc: QueryClient): Promise<void> {
  return qc.invalidateQueries({ queryKey: ["sale"] });
}

/** Everything that shows a customer's balance: detail and ledger pages, the
 *  list and its totals, and bills' paid status (account credit settles the
 *  oldest bills). Call after a payment or an edit to a customer. */
export function invalidateCustomerViews(qc: QueryClient): Promise<unknown> {
  return Promise.all([
    invalidateSaleDetails(qc),
    invalidateList(qc, "cmd_list_sales_paged"),
    qc.invalidateQueries({ queryKey: ["customer"] }),
    qc.invalidateQueries({ queryKey: ["customer-outstanding"] }),
    qc.invalidateQueries({ queryKey: ["customer-ledger"] }),
    invalidateList(qc, "cmd_list_customers_paged"),
    invalidateListMetrics(qc, "cmd_customer_metrics"),
    invalidateDashboard(qc),
  ]);
}

/** Everything that shows a vendor or what the shop owes them: detail and
 *  ledger pages, the list and its totals, the inward picker. Call after an
 *  inward, a vendor payment or an edit to a vendor. */
export function invalidateVendorViews(qc: QueryClient): Promise<unknown> {
  return Promise.all([
    qc.invalidateQueries({ queryKey: ["vendor"] }),
    qc.invalidateQueries({ queryKey: ["vendors"] }),
    qc.invalidateQueries({ queryKey: ["vendor-outstanding"] }),
    qc.invalidateQueries({ queryKey: ["vendor-ledger"] }),
    invalidateList(qc, "cmd_list_vendors_paged"),
    invalidateListMetrics(qc, "cmd_vendor_metrics"),
    invalidateListMetrics(qc, "vendor_outstanding_report"),
    invalidateDashboard(qc),
  ]);
}

/** The formulas list, its counts and formula pages. Call after a formula is
 *  created, edited, archived or restored. */
export function invalidateFormulaViews(qc: QueryClient): Promise<unknown> {
  return Promise.all([
    invalidateList(qc, "cmd_list_formulas_paged"),
    invalidateListMetrics(qc, "cmd_formula_metrics"),
    qc.invalidateQueries({ queryKey: ["formula"] }),
  ]);
}

/** The alert bell and the dashboard alert list. */
export function invalidateAlerts(qc: QueryClient): Promise<void> {
  return qc.invalidateQueries({ queryKey: ALERTS_QUERY_KEY });
}

/**
 * Every cached view that shows stock levels. Call after any mutation that moves
 * stock (sale, return, inward, manual adjustment) so the Items page, the stock
 * health strip and the dashboard stock report all refetch.
 */
export function invalidateStockViews(qc: QueryClient): Promise<unknown> {
  return Promise.all([
    invalidateList(qc, "cmd_list_items_paged"),
    invalidateListMetrics(qc, "stock_health_summary"),
    invalidateDashboard(qc),
    qc.invalidateQueries({ queryKey: ["item"] }),
    qc.invalidateQueries({ queryKey: ["item-ledger"] }),
  ]);
}
