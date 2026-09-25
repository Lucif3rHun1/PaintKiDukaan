import { useState, type ReactNode } from "react";
import { AlertTriangle, ArrowDownToLine, Banknote, PackageOpen, ShoppingCart, TrendingUp } from "lucide-react";
import { useQuery, type UseQueryResult } from "@tanstack/react-query";
import { Badge, Button, Card, EmptyState, Money, PeriodDropdown, periodLabel, resolvePeriod, Skeleton, TopItemsCard } from "../../../components/ui";
import { TopMetricsRow, type TopMetric } from "./TopMetricsRow";
import { DASH_QUERY_OPTS, HEADER_LINK_CLASS, QueryRegion, Row, lineValue, regionState, sortReorder } from "./shared";
import {
  dailySales,
  deadStock,
  inventoryAging,
  inventoryTurnover,
  stockGroupSummary,
  stockHealthSummary,
  topItemsPurchased,
  topItemsSold,
} from "../../../pos/api";
import { listBrands, listItems } from "../../../domain/items/api";
import { formatItemName } from "../../../domain/items/display";
import type { Brand, Item } from "../../../domain/types";
import type { StockGroupRow } from "../../../pos/types";
import { formatDateForDisplay, todayLocalYyyymmdd, shiftDaysLocal } from "../../../lib/date";
import { formatQty, formatQtyNumber } from "../../../lib/format/qty";
import { useMediaQuery } from "../../../lib/hooks/useMediaQuery";
import { INLINE_ERROR_META } from "../../../lib/query";
import { routes } from "../../../lib/routes";
import { useSecurity } from "../../../lib/security/state";
import { roleCanReadInventoryAnalytics, roleCanReadInventoryTurnover } from "./access";

/** listItems' row cap (items.rs). */
const LIST_ITEMS_LIMIT = 500;
const GROUP_ROWS = 10;

function reorderStatus(qty: number, min: number): string {
  if (qty < 0) return `Negative (${formatQtyNumber(qty)})`;
  if (qty === 0) return "Out of stock";
  return `${formatQtyNumber(qty)} / min ${formatQtyNumber(min)}`;
}

/** Items at or below their minimum, most urgent first; every row opens the item. */
function ReorderCard({
  query,
  brands,
  rows,
  headerAction,
  className,
}: {
  query: UseQueryResult<Item[]>;
  brands: Brand[];
  rows: number;
  headerAction: ReactNode;
  className?: string;
}) {
  const items = query.data;
  const count = items ? `${items.length}${items.length >= LIST_ITEMS_LIMIT ? "+" : ""}` : null;
  return (
    <TopItemsCard
      title={count ? `Reorder now (${count})` : "Reorder now"}
      columns={[{ label: "Item" }, { label: "On hand" }, { label: "Min", width: "w-12" }, { label: "Status", width: "w-24" }]}
      ranked={false}
      items={items?.slice(0, rows).map((i) => ({
        id: i.id,
        name: formatItemName(i, brands),
        href: routes.item(i.id),
        cells: [
          <span key="qty" className={i.current_qty < 0 ? "text-destructive" : undefined}>{formatQty(i.current_qty, i.sell_unit || "pcs")}</span>,
          formatQtyNumber(i.min_stock),
          <Badge key="status" variant={i.current_qty <= 0 ? "danger" : "warning"} size="sm">{reorderStatus(i.current_qty, i.min_stock)}</Badge>,
        ],
      }))}
      {...regionState(query)}
      headerAction={headerAction}
      emptyState={{ icon: <PackageOpen aria-hidden="true" />, title: "All items are above minimum" }}
      className={className}
    />
  );
}

export function InventoryTab() {
  const role = useSecurity((s) => s.session.user?.role ?? "stocker");
  const canReadAnalytics = roleCanReadInventoryAnalytics(role);
  const canReadTurnover = roleCanReadInventoryTurnover(role);
  const [byGroupMode, setByGroupMode] = useState<"value" | "qty">("value");
  const [showAllGroups, setShowAllGroups] = useState(false);
  const [period, setPeriod] = useState(() => ({ from: shiftDaysLocal(6), to: todayLocalYyyymmdd() }));
  const { from, to } = resolvePeriod(period);
  const label = periodLabel(period);
  const analytics = { ...DASH_QUERY_OPTS, enabled: canReadAnalytics };

  const brands = useQuery({ queryKey: ["brands"], queryFn: listBrands, meta: INLINE_ERROR_META });
  const reorder = useQuery({
    queryKey: ["dashboard", "reorder"],
    queryFn: async () => sortReorder(await listItems({ low_stock_only: true })),
    ...DASH_QUERY_OPTS,
  });
  const stockHealth = useQuery({ queryKey: ["dashboard", "stockHealth"], queryFn: () => stockHealthSummary(), ...analytics });
  const agingQuery = useQuery({ queryKey: ["dashboard", "inventoryAging"], queryFn: () => inventoryAging(), ...analytics });
  const turnoverQuery = useQuery({
    queryKey: ["dashboard", "inventoryTurnover"],
    queryFn: () => inventoryTurnover(),
    ...DASH_QUERY_OPTS,
    enabled: canReadTurnover,
  });
  // Keys carry the resolved range, shared with the Business tab's entries.
  const periodSales = useQuery({ queryKey: ["dashboard", "dailySales", from, to], queryFn: () => dailySales(from, to), ...analytics });
  const deadStockQuery = useQuery({ queryKey: ["dashboard", "deadStock", 60], queryFn: () => deadStock(60), ...analytics });
  const topSold = useQuery({ queryKey: ["dashboard", "topItemsSold", from, to], queryFn: () => topItemsSold(from, to, 5), ...analytics });
  const topPurchased = useQuery({
    queryKey: ["dashboard", "topItemsPurchased", from, to],
    queryFn: () => topItemsPurchased(from, to, 5),
    ...analytics,
  });
  // Only the brand/category rollup: `stockReport` also carries one row per
  // (item, location) with no LIMIT, far too much to parse twice a minute.
  const stockGroupsQuery = useQuery({ queryKey: ["dashboard", "stockGroups"], queryFn: () => stockGroupSummary(), ...analytics });

  const isMobile = useMediaQuery("(max-width: 767px)");
  const [showAll, setShowAll] = useState(false);
  const condensed = isMobile && !showAll;

  if (!canReadAnalytics) {
    return (
      <section aria-labelledby="inventory-attention-title" className="min-w-0 space-y-3">
        <div className="rounded-lg bg-surface-panel px-4 py-3 ring-1 ring-foreground/10">
          <h2 id="inventory-attention-title" className="text-lg font-semibold text-foreground text-balance">
            Inventory attention
          </h2>
          <p className="mt-1 max-w-3xl text-sm leading-5 text-muted-foreground text-pretty">
            Review items at or below their minimum stock, then open the catalog to update stock details.
          </p>
        </div>
        <ReorderCard
          query={reorder}
          brands={brands.data ?? []}
          rows={15}
          headerAction={<a href={routes.items} className={HEADER_LINK_CLASS}>View all items</a>}
        />
      </section>
    );
  }

  const health = stockHealth.data;
  const attention = health ? health.low_count + health.zero_count + health.negative_count : 0;
  const groupValue = (g: StockGroupRow) => (byGroupMode === "value" ? g.total_retail_value : g.total_qty);
  // Largest first in the chosen measure, so the first 10 are the top 10.
  const byGroup = [...(stockGroupsQuery.data ?? [])].sort((a, b) => groupValue(b) - groupValue(a));
  const maxGroup = Math.max(...byGroup.map(groupValue), 1);

  const metrics: TopMetric[] = [
    {
      id: "inventory-active-items",
      label: "Active items",
      icon: PackageOpen,
      tone: "info",
      ...regionState(stockHealth),
      value: health ? <span className="text-xl font-semibold tabular-nums">{health.total_active_items}</span> : null,
      // inventory_aging buckets items by when they were added to the catalogue.
      footer: (
        <p className="text-xs text-muted-foreground">
          Items added:{" "}
          {lineValue([agingQuery], () => {
            const a = agingQuery.data;
            return a ? `≤30d ${a.bucket_0_30} · 31–60d ${a.bucket_31_60} · 61–90d ${a.bucket_61_90} · 90+d ${a.bucket_91_plus}` : null;
          })}
        </p>
      ),
    },
    {
      id: "inventory-stock-value",
      label: "Stock value (retail)",
      icon: Banknote,
      tone: "primary",
      ...regionState(stockHealth),
      value: health ? <Money paise={health.retail_value_paise} className="text-xl font-semibold" /> : null,
    },
    {
      id: "inventory-attention",
      label: "Needs attention",
      icon: AlertTriangle,
      tone: "warning",
      ...regionState(stockHealth),
      value: health ? <span className="text-xl font-semibold tabular-nums">{attention}</span> : null,
      footer: health ? (
        <div className="space-y-1 text-xs">
          <Row label="Low" value={health.low_count} />
          <Row label="Out of stock" value={health.zero_count} />
          <Row label="Negative" value={<span className={health.negative_count > 0 ? "text-destructive" : undefined}>{health.negative_count}</span>} />
          <Row label="Healthy" value={health.healthy_count} />
        </div>
      ) : undefined,
    },
    ...(canReadTurnover
      ? [{
          id: "inventory-turnover",
          label: `Turnover · ${label}`,
          icon: TrendingUp,
          tone: "primary" as const,
          ...regionState(turnoverQuery, periodSales),
          value: turnoverQuery.data && periodSales.data ? (
            <span className="text-xl font-semibold tabular-nums">
              {turnoverQuery.data.stock_value_paise > 0
                ? `${(periodSales.data.grand_total / turnoverQuery.data.stock_value_paise).toFixed(1)}×`
                : "—"}
            </span>
          ) : null,
          footer: <p className="text-xs text-muted-foreground">Period sales ÷ stock at cost</p>,
        }]
      : []),
  ];

  return (
    <div className="w-full min-w-0 space-y-3">
      <div className="flex flex-wrap items-center justify-between gap-2 rounded-lg border-b border-border bg-muted/30 px-3 py-2">
        <h2 className="text-sm font-semibold">
          Stock <span className="font-normal text-muted-foreground">as of now · movement period</span>
        </h2>
        <PeriodDropdown value={period} onChange={(f, t) => setPeriod({ from: f, to: t })} />
      </div>

      <TopMetricsRow
        label="Stock metrics"
        gridClassName={`grid min-w-0 grid-cols-1 gap-3 sm:grid-cols-2 ${canReadTurnover ? "lg:grid-cols-4" : "lg:grid-cols-3"}`}
        metrics={metrics}
      />

      {isMobile && (
        <div className="flex justify-center">
          <Button variant="ghost" size="sm" onClick={() => setShowAll((v) => !v)}>
            {showAll ? "Show less" : "View full dashboard"}
          </Button>
        </div>
      )}

      <section className={`grid min-w-0 grid-cols-1 gap-3 lg:grid-cols-3 ${condensed ? "hidden" : ""}`}>
        <ReorderCard
          query={reorder}
          brands={brands.data ?? []}
          rows={10}
          headerAction={<a href={`${routes.items}?stock=reorder`} className={HEADER_LINK_CLASS}>View all</a>}
          className="lg:col-span-2"
        />

        <TopItemsCard
          title="Dead stock (60+ days idle)"
          columns={[{ label: "Item" }, { label: "Units", width: "w-16" }, { label: "Last sale", width: "w-24" }]}
          ranked={false}
          items={deadStockQuery.data?.slice(0, 8).map((r) => ({
            id: r.item_id,
            name: r.name,
            href: routes.item(r.item_id),
            cells: [formatQtyNumber(r.current_qty), r.last_sale_ms ? formatDateForDisplay(r.last_sale_ms) : "never sold"],
          }))}
          {...regionState(deadStockQuery)}
          emptyState={{ icon: <TrendingUp />, title: "Everything sold in the last 60 days" }}
        />
      </section>

      <section className={`grid min-w-0 grid-cols-1 gap-3 lg:grid-cols-3 ${condensed ? "hidden" : ""}`}>
        <TopItemsCard
          title="Top moving"
          subtitle={label}
          columns={[{ label: "Item" }, { label: "Qty", width: "w-16" }, { label: "Value" }]}
          items={topSold.data?.map((r) => ({
            id: r.item_id,
            name: r.name,
            cells: [formatQtyNumber(r.total_qty), <Money key="value" paise={r.total_value} compact />],
            href: routes.item(r.item_id),
          }))}
          {...regionState(topSold)}
          badgeTone="primary"
          emptyState={{ icon: <ShoppingCart />, title: "No sales in this period" }}
        />

        <TopItemsCard
          title="Top purchased"
          subtitle={label}
          columns={[{ label: "Item" }, { label: "Qty", width: "w-16" }, { label: "Value" }]}
          items={topPurchased.data?.map((r) => ({
            id: r.item_id,
            name: r.name,
            cells: [formatQtyNumber(r.total_qty), <Money key="value" paise={r.total_value} compact />],
            href: routes.item(r.item_id),
          }))}
          {...regionState(topPurchased)}
          badgeTone="warning"
          headerAction={<a href={routes.inward} className={HEADER_LINK_CLASS}>All</a>}
          emptyState={{ icon: <ArrowDownToLine />, title: "No purchases in this period" }}
        />

        <Card size="sm">
          <Card.Header className="flex items-center justify-between">
            <div>
              <h3 className="text-sm font-semibold">Stock by brand</h3>
              <p className="mt-0.5 text-xs text-muted-foreground">{byGroupMode === "qty" ? "Qty in mixed units" : "Retail value"}</p>
            </div>
            <div className="flex gap-1 rounded-md border border-border bg-card p-0.5 text-xs">
              {(["value", "qty"] as const).map((mode) => (
                <Button
                  key={mode}
                  variant="ghost"
                  size="xs"
                  onClick={() => setByGroupMode(mode)}
                  aria-pressed={byGroupMode === mode}
                  className={byGroupMode === mode ? "bg-primary text-primary-foreground hover:bg-primary/80" : "text-muted-foreground"}
                >
                  {mode === "value" ? "Value" : "Qty"}
                </Button>
              ))}
            </div>
          </Card.Header>
          <Card.Body>
            <QueryRegion queries={[stockGroupsQuery]} name="stock by brand" skeleton={<Skeleton className="h-24 w-full rounded-lg" />}>
              {byGroup.length === 0 ? (
                <EmptyState icon={<PackageOpen />} title="No stock recorded yet" />
              ) : (
                <>
                  <ul className="space-y-2">
                    {(showAllGroups ? byGroup : byGroup.slice(0, GROUP_ROWS)).map((g) => {
                      const value = groupValue(g);
                      return (
                        <li key={g.group} className="space-y-1">
                          <div className="flex items-center justify-between text-sm">
                            <span className="truncate font-medium">{g.group}</span>
                            <span className="tabular-nums text-muted-foreground">
                              {byGroupMode === "value" ? <Money paise={value} compact /> : formatQtyNumber(value)}
                            </span>
                          </div>
                          <div className="h-2 w-full overflow-hidden rounded-full bg-muted">
                            <div className="h-full rounded-full bg-primary" style={{ width: `${Math.max(value, 0) / maxGroup * 100}%` }} />
                          </div>
                        </li>
                      );
                    })}
                  </ul>
                  {byGroup.length > GROUP_ROWS ? (
                    <Button variant="ghost" size="xs" className="mt-2" onClick={() => setShowAllGroups((v) => !v)}>
                      {showAllGroups ? "Show top 10" : `Show all ${byGroup.length}`}
                    </Button>
                  ) : null}
                </>
              )}
            </QueryRegion>
          </Card.Body>
        </Card>
      </section>
    </div>
  );
}
