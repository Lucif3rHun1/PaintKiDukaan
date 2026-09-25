// Stock section of Reports: every item × location as of now, searchable and
// filterable by Low / Out, with the retail value by group. A row opens the item.

import { useQuery } from "@tanstack/react-query";
import {
  Button,
  DataList,
  DownloadMenu,
  EmptyState,
  Money,
  ShortcutsHint,
  StockStatusBadge,
  TopItemsCard,
  type ColumnDef,
} from "../../components/ui";
import { stockReport } from "../api";
import type { StockRow } from "../types";
import { formatDateTime, todayLocalYyyymmdd } from "../../lib/date";
import { formatQtyNumber } from "../../lib/format/qty";
import { useHashQuery } from "../../lib/hooks/useHashQuery";
import { setHash } from "../../lib/navigate";
import { INLINE_ERROR_META } from "../../lib/query";
import { routes } from "../../lib/routes";
import { useFocusShortcut } from "../../lib/shortcuts/useFocusShortcut";

// Same rule as `reports::stock_low_sql` and the Items list, so Low and Out never overlap.
const isLow = (r: StockRow) => r.qty > 0 && r.reorder_level > 0 && r.qty <= r.reorder_level;
const isOut = (r: StockRow) => r.qty <= 0;
const STATES = [
  ["", "All", () => true],
  ["low", "Low", isLow],
  ["out", "Out", isOut],
] as const;

const COLUMNS: ColumnDef<StockRow>[] = [
  { id: "name", header: "Item", sortable: true, sortField: "name", flex: true, minWidth: "12rem", cell: (r) => <span className="truncate">{r.name}</span> },
  { id: "sku", header: "SKU", width: "8rem", cell: (r) => <span className="truncate text-muted-foreground">{r.sku_code}</span> },
  { id: "location", header: "Location", width: "8rem", cell: (r) => <span className="truncate">{r.location_name}</span> },
  {
    id: "qty",
    header: "Qty",
    sortable: true,
    sortField: "qty",
    width: "6rem",
    align: "right",
    cell: (r) => <span className={r.qty < 0 ? "text-destructive" : undefined}>{formatQtyNumber(r.qty)}</span>,
  },
  { id: "unit", header: "Unit", width: "4.5rem", cell: (r) => r.unit },
  { id: "reorder", header: "Reorder", width: "6rem", align: "right", cell: (r) => (r.reorder_level > 0 ? formatQtyNumber(r.reorder_level) : "—") },
  { id: "status", header: "Status", width: "9rem", cell: (r) => <StockStatusBadge qty={r.qty} reorderLevel={r.reorder_level} unit={r.unit} /> },
];

const statusText = (r: StockRow) => (isOut(r) ? "Out of stock" : isLow(r) ? "Low" : "In stock");

export function StockReport() {
  const [query, setQuery] = useHashQuery({ q: "", stock: "", sort: "qty", dir: "asc" });
  const stock = useQuery({ queryKey: ["report", "stock"], queryFn: stockReport, refetchOnMount: "always", meta: INLINE_ERROR_META });
  useFocusShortcut({ key: "F2", selector: '[data-shortcut="search"]', description: "Focus search" });

  const sign = query.dir === "desc" ? -1 : 1;
  const all = [...(stock.data?.by_location ?? [])].sort(
    (a, b) => sign * (query.sort === "name" ? a.name.localeCompare(b.name) : a.qty - b.qty),
  );
  const needle = query.q.trim().toLowerCase();
  const stateTest = (STATES.find(([id]) => id === query.stock) ?? STATES[0])[2];
  const rows = all.filter(
    (r) => stateTest(r) && (!needle || `${r.name} ${r.sku_code} ${r.location_name}`.toLowerCase().includes(needle)),
  );
  const groups = stock.data?.by_group ?? [];

  return (
    <div className="space-y-4">
      <div className="flex flex-wrap items-center gap-3">
        <p className="text-sm text-muted-foreground">
          {stock.data
            ? `As of ${formatDateTime(stock.dataUpdatedAt)} · ${all.length} rows · ${all.filter(isLow).length} low`
            : "As of now"}
        </p>
        <ShortcutsHint shortcuts={[{ key: "F2", label: "Search" }]} />
        <DownloadMenu
          className="ml-auto"
          headers={["Name", "SKU", "Location", "Qty", "Unit", "Reorder Level", "Status"]}
          rows={rows.map((r) => [r.name, r.sku_code, r.location_name, r.qty, r.unit, r.reorder_level, statusText(r)])}
          filename={`inventory-report-${todayLocalYyyymmdd()}`}
          title="Inventory Report"
        />
      </div>

      <div className="grid gap-4 lg:grid-cols-[1fr_22rem]">
        <DataList
          source={{
            data: rows,
            loading: stock.isLoading,
            error: stock.error,
            refetch: () => void stock.refetch(),
            search: query.q,
            onSearchChange: (q) => setQuery({ q }),
            sortField: query.sort,
            sortDir: query.dir === "desc" ? "desc" : "asc",
            onSortChange: (sort, dir) => setQuery({ sort: sort ?? "qty", dir: dir ?? "asc" }),
          }}
          columns={COLUMNS}
          keyExtractor={(r) => `${r.item_id}-${r.location_id}`}
          caption="Stock by item and location"
          searchPlaceholder="Search item, SKU or location"
          height={560}
          onRowClick={(r) => setHash(`${routes.item(r.item_id)}?loc=${r.location_id}&ref=inventory`)}
          toolbar={STATES.map(([id, label, test]) => (
            <Button
              key={id}
              type="button"
              size="xs"
              variant={query.stock === id ? "secondary" : "ghost"}
              aria-pressed={query.stock === id}
              onClick={() => setQuery({ stock: id })}
            >
              {label} {stock.data ? all.filter(test).length : "—"}
            </Button>
          ))}
          emptyState={() =>
            all.length === 0 ? (
              <EmptyState
                title="No stock recorded yet"
                primary={
                  <Button type="button" size="sm" onClick={() => setHash(routes.newInward)}>
                    New inward
                  </Button>
                }
              />
            ) : (
              <EmptyState
                title="No items match"
                primary={
                  <Button type="button" size="sm" variant="secondary" onClick={() => setQuery({ q: "", stock: "" })}>
                    Clear filters
                  </Button>
                }
              />
            )
          }
        />
        <TopItemsCard
          title="By group"
          subtitle="Retail value as of now"
          ranked={false}
          columns={[{ label: "Group" }, { label: "Qty" }, { label: "Retail value", width: "w-28" }]}
          loading={stock.isLoading}
          error={stock.data ? undefined : stock.error}
          onRetry={() => void stock.refetch()}
          items={
            groups.length
              ? [
                  ...groups.map((g) => ({
                    id: g.group,
                    name: g.group,
                    cells: [<span title="mixed units">{formatQtyNumber(g.total_qty)}</span>, <Money paise={g.total_retail_value} />],
                  })),
                  {
                    id: "__total",
                    name: "Total",
                    cells: ["", <Money paise={groups.reduce((sum, g) => sum + g.total_retail_value, 0)} className="font-medium" />],
                  },
                ]
              : []
          }
          emptyState={{ title: "No stock recorded yet" }}
        />
      </div>
    </div>
  );
}
