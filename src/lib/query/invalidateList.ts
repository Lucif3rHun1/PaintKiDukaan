import type { QueryClient } from "@tanstack/react-query";

export function invalidateList(qc: QueryClient, endpoint: string): Promise<void> {
  return qc.invalidateQueries({ queryKey: ["list", endpoint] });
}

export function invalidateListMetrics(qc: QueryClient, metricEndpoint: string): Promise<void> {
  return qc.invalidateQueries({ queryKey: ["list-metrics", metricEndpoint] });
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
    qc.invalidateQueries({ queryKey: ["dashboard"] }),
  ]);
}
