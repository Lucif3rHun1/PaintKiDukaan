import { useMemo, useState, type ReactNode } from "react";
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
import { hasGroupedProjection } from "../../../domain/items/groupedApi";
import type { Brand, Item } from "../../../domain/types";
import type { StockGroupRow } from "../../../pos/types";
import { formatDateForDisplay, todayLocalYyyymmdd, shiftDaysLocal } from "../../../lib/date";
import { formatQty, formatQtyNumber } from "../../../lib/format/qty";
import { useMediaQuery } from "../../../lib/hooks/useMediaQuery";
import { routes } from "../../../lib/routes";
import { useSecurity } from "../../../lib/security/state";
import { roleCanReadInventoryAnalytics } from "./access";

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
          <span key="qty" className={i.current_qty < 0 ? "text-destructive" : undefined}>
            {formatQty(i.current_qty, hasGroupedProjection(i) ? i.stock_unit_code : i.sell_unit || "pcs")}
          </span>,
          hasGroupedProjection(i) ? formatQty(i.min_stock, i.sell_unit) : formatQtyNumber(i.min_stock),
          <Badge key="status" variant={i.current_qty <= 0 ? "danger" : "warning"} size="sm">
            {reorderStatus(i.current_qty, i.min_stock * (hasGroupedProjection(i) ? i.measure ?? 1 : 1))}
          </Badge>,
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
  const brands = useQuery({ queryKey: ["brands"], queryFn: listBrands });
  const reorder = useQuery({
    queryKey: ["dashboard", "reorder"],
    queryFn: async () => sortReorder((await listItems({ low_stock_only: true })).map((item) => ({
      item, current_qty: item.current_qty,
      min_stock: item.min_stock * (hasGroupedProjection(item) ? item.measure ?? 1 : 1),
    }))).map(({ item }) => item),
    ...DASH_QUERY_OPTS,
  });

  if (!roleCanReadInventoryAnalytics(role)) {
    return (
      <section aria-labelledby="inventory-attention-title" className="min-w-0 space-y-3">
        <div className="rounded-lg bg-surface-panel px-3 py-2 ring-1 ring-foreground/10">
          <h2 id="inventory-attention-title" className="text-sm font-semibold text-foreground text-balance">
            Inventory attention
          </h2>
          <p className="mt-0.5 max-w-3xl text-xs leading-5 text-muted-foreground text-pretty">
            Review items at or below their minimum stock, then open the catalog to update stock details.
          </p>
        </div>
        <ReorderCard
          query={reorder}
          brands={brands.data ?? []}
          rows={15}
          headerAction={<a href={routes.items} className={HEADER_LINK_CLASS}>Open inventory</a>}
        />
      </section>
    );
  }

  return <InventoryAnalytics reorder={reorder} brands={brands.data ?? []} />;
}

function InventoryAnalytics({ reorder, brands }: { reorder: UseQueryResult<Item[]>; brands: Brand[] }) {
  const [byGroupMode, setByGroupMode] = useState<"value" | "qty">("value");
  const [showAllGroups, setShowAllGroups] = useState(false);
  const [period, setPeriod] = useState(() => ({ from: shiftDaysLocal(6), to: todayLocalYyyymmdd() }));
  const { from, to } = resolvePeriod(period);
  const label = periodLabel(period);

  const stockHealth = useQuery({ queryKey: ["dashboard", "stockHealth"], queryFn: () => stockHealthSummary(), ...DASH_QUERY_OPTS });
  const agingQuery = useQuery({ queryKey: ["dashboard", "inventoryAging"], queryFn: () => inventoryAging(), ...DASH_QUERY_OPTS });
  const turnoverQuery = useQuery({
    queryKey: ["dashboard", "inventoryTurnover"],
    queryFn: () => inventoryTurnover(),
    ...DASH_QUERY_OPTS,
  });
  // Keys carry the resolved range, shared with the Business tab's entries.
  const periodSales = useQuery({ queryKey: ["dashboard", "dailySales", from, to], queryFn: () => dailySales(from, to), ...DASH_QUERY_OPTS });
  const deadStockQuery = useQuery({ queryKey: ["dashboard", "deadStock", 60], queryFn: () => deadStock(60), ...DASH_QUERY_OPTS });
  const topSold = useQuery({ queryKey: ["dashboard", "topItemsSold", from, to], queryFn: () => topItemsSold(from, to, 5), ...DASH_QUERY_OPTS });
  const topPurchased = useQuery({
    queryKey: ["dashboard", "topItemsPurchased", from, to],
    queryFn: () => topItemsPurchased(from, to, 5),
    ...DASH_QUERY_OPTS,
  });
  // Only the brand/category rollup: `stockReport` also carries one row per
  // (item, location) with no LIMIT, far too much to parse twice a minute.
  const stockGroupsQuery = useQuery({ queryKey: ["dashboard", "stockGroups"], queryFn: () => stockGroupSummary(), ...DASH_QUERY_OPTS });

  const isMobile = useMediaQuery("(max-width: 767px)");
  const [showAll, setShowAll] = useState(false);
  const condensed = isMobile && !showAll;

  const health = stockHealth.data;
  const attention = health ? health.low_count + health.zero_count + health.negative_count : 0;
  const groupValue = (g: StockGroupRow) => (byGroupMode === "value" ? g.total_retail_value : g.total_qty);
  // Sorted once per data/mode change, not on every render (brand list is small but this runs inside a polling dashboard).
  const byGroup = useMemo(() => [...(stockGroupsQuery.data ?? [])].sort((a, b) => groupValue(b) - groupValue(a)), [stockGroupsQuery.data, byGroupMode]);
  const maxGroup = useMemo(() => Math.max(...byGroup.map(groupValue), 1), [byGroup, byGroupMode]);

  const metrics: TopMetric[] = [
    {
      id: "inventory-active-items",
      label: "Active items",
      icon: PackageOpen,
      tone: "info",
      ...regionState(stockHealth),
      value: health ? <span className="font-semibold tabular-nums">{health.total_active_items}</span> : null,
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
      value: health ? <Money paise={health.retail_value_paise} className="font-semibold" /> : null,
    },
    {
      id: "inventory-attention",
      label: "Needs attention",
      icon: AlertTriangle,
      tone: "warning",
      ...regionState(stockHealth),
      value: health ? <span className="font-semibold tabular-nums">{attention}</span> : null,
      footer: health ? (
        <div className="space-y-1 text-xs">
          <Row label="Low" value={health.low_count} />
          <Row label="Out of stock" value={health.zero_count} />
          <Row label="Negative" value={<span className={health.negative_count > 0 ? "text-destructive" : undefined}>{health.negative_count}</span>} />
          <Row label="Healthy" value={health.healthy_count} />
        </div>
      ) : undefined,
    },
    {
      id: "inventory-turnover",
      label: `Turnover · ${label}`,
      icon: TrendingUp,
      tone: "primary",
      ...regionState(turnoverQuery, periodSales),
      value: turnoverQuery.data && periodSales.data ? (
        <span className="font-semibold tabular-nums">
          {turnoverQuery.data.stock_value_paise > 0
            ? `${(periodSales.data.grand_total / turnoverQuery.data.stock_value_paise).toFixed(1)}×`
            : "—"}
        </span>
      ) : null,
      footer: <p className="text-xs text-muted-foreground">Period sales ÷ stock at cost</p>,
    },
  ];

  return (
    <div className="w-full min-w-0 space-y-3">
      <div className="flex items-center justify-end gap-2">
        <a href={routes.needsItemPrice} className={HEADER_LINK_CLASS}>Needs price</a>
        <PeriodDropdown value={period} onChange={(f, t) => setPeriod({ from: f, to: t })} />
      </div>

      <TopMetricsRow
        label="Stock metrics"
        gridClassName="grid min-w-0 grid-cols-1 gap-3 sm:grid-cols-2 lg:grid-cols-4"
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
          brands={brands}
          rows={10}
          headerAction={<a href={`${routes.itemVariations}?stock=reorder`} className={HEADER_LINK_CLASS}>View all</a>}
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
            <div className="flex gap-1 rounded-md border border-border bg-muted p-0.5 text-xs">
              {(["value", "qty"] as const).map((mode) => (
                <Button
                  key={mode}
                  variant="ghost"
                  size="xs"
                  onClick={() => setByGroupMode(mode)}
                  aria-pressed={byGroupMode === mode}
                  className={byGroupMode === mode ? "bg-primary text-primary-foreground shadow-sm hover:bg-primary/80" : "text-muted-foreground hover:text-foreground"}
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
