import type { QueryClient } from "@tanstack/react-query";

import { ALERTS_QUERY_KEY } from "../../domain/alerts";

export function invalidateList(qc: QueryClient, endpoint: string): Promise<void> {
  return qc.invalidateQueries({ queryKey: ["list", endpoint] });
}

export function invalidateListMetrics(qc: QueryClient, metricEndpoint: string): Promise<void> {
  return qc.invalidateQueries({ queryKey: ["list-metrics", metricEndpoint] });
}

/** Every dashboard tile and metric. Call after any mutation that changes a
 *  figure the dashboard shows (a sale, a conversion, a day close). */
export function invalidateDashboard(qc: QueryClient): Promise<void> {
  return qc.invalidateQueries({ queryKey: ["dashboard"] });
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
  ]);
}
