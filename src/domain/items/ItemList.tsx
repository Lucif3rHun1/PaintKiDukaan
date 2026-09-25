// Items list — template A: header with count, one stock summary line, then the
// table with search and filters kept in the hash query. A row opens the item's
// page; creating and editing happen on their own routes.

import { useEffect, useMemo, useState } from "react";
import { useQuery, useQueryClient } from "@tanstack/react-query";
import { Archive, ArrowDownToLine, Eye, FileUp, Package, Pencil, Plus, Printer, Scale, Sparkles } from "lucide-react";

import {
  ActionMenu,
  Badge,
  Button,
  DataList,
  DownloadMenu,
  EmptyState,
  Money,
  PageHeader,
  Select,
  StockStatusBadge,
  SummaryLine,
  type ColumnDef,
} from "../../components/ui";
import { ConfirmDialog } from "../../shell/components/ConfirmDialog";
import { toast } from "../../lib/feedback/toast";
import { extractError } from "../../lib/extractError";
import { INLINE_ERROR_META, invalidateStockViews, useServerListQuery } from "../../lib/query";
import { useHashQuery } from "../../lib/hooks/useHashQuery";
import { setHash } from "../../lib/navigate";
import { routes } from "../../lib/routes";
import { useShortcut } from "../../lib/shortcuts";
import { useFocusShortcut } from "../../lib/shortcuts/useFocusShortcut";
import type { Role } from "../../lib/security/state";
import { seedLabels } from "../../barcodes/seed";
import { listLocations, listSubLocations } from "../locations/api";
import { listCategories } from "../categories/api";
import type { Item } from "../types";
import { listBrands, listItemsPaged, listStockHealthSummary, normalizeItemNames, updateItem } from "./api";
import { formatItemName } from "./display";
import { CsvImportDialog } from "./CsvImportDialog";
import { StockAdjustDialog } from "./StockAdjustDialog";
import { ArchiveItemDialog } from "./ArchiveItemDialog";

interface Props {
  role: Role;
}

const PAGE_SIZE = 100;

// "reorder" is at or below the minimum (the dashboard's Reorder now list and the low-stock alerts).
const STOCK_STATES: [string, string][] = [["", "All"], ["reorder", "Reorder"], ["low", "Low"], ["out", "Out"], ["negative", "Negative"]];

export function ItemList({ role }: Props) {
  const isOwner = role === "owner";
  const canEdit = role !== "cashier";
  const queryClient = useQueryClient();
  const [query, setQuery] = useHashQuery({ q: "", brand: "", category: "", stock: "", status: "" });
  const [selected, setSelected] = useState<Set<number>>(new Set());
  const [confirm, setConfirm] = useState<"bulk" | "normalise" | null>(null);
  const [archiveItem, setArchiveItem] = useState<Item | null>(null);
  const [adjustItem, setAdjustItem] = useState<Item | null>(null);
  const [importOpen, setImportOpen] = useState(false);

  const metrics = useQuery({
    queryKey: ["list-metrics", "stock_health_summary"],
    queryFn: listStockHealthSummary,
    meta: INLINE_ERROR_META,
  });
  const brands = useQuery({ queryKey: ["brands"], queryFn: listBrands, meta: INLINE_ERROR_META }).data ?? [];
  const categories = useQuery({ queryKey: ["categories"], queryFn: listCategories, meta: INLINE_ERROR_META }).data ?? [];
  const locations = useQuery({ queryKey: ["locations"], queryFn: () => listLocations(false), meta: INLINE_ERROR_META }).data ?? [];
  const subLocations = useQuery({ queryKey: ["sub-locations", null], queryFn: () => listSubLocations(), meta: INLINE_ERROR_META }).data ?? [];

  const filters = useMemo(() => ({
    ...(query.brand ? { brand: query.brand } : {}),
    ...(query.category ? { category: query.category } : {}),
    ...(query.stock ? { stock_state: query.stock } : {}),
    ...(query.status === "archived" ? { archived_only: true } : query.status === "all" ? { include_inactive: true } : {}),
  }), [query.brand, query.category, query.stock, query.status]);

  const list = useServerListQuery<Item>({
    endpoint: "cmd_list_items_paged",
    pageSize: PAGE_SIZE,
    initialSort: { field: "name", dir: "asc" },
    initialSearch: query.q,
    filters,
    clientFn: listItemsPaged,
  });

  useEffect(() => {
    setQuery({ q: list.debouncedSearch });
  }, [list.debouncedSearch, setQuery]);

  const locationName = useMemo(() => new Map(locations.map((l) => [l.id, l.name])), [locations]);
  const subLocationName = useMemo(() => new Map(subLocations.map((s) => [s.id, s.name])), [subLocations]);
  const brandById = useMemo(() => new Map(brands.map((b) => [b.id, b])), [brands]);

  const columns = useMemo<ColumnDef<Item>[]>(() => {
    const location = (i: Item) =>
      [
        i.primary_location_id != null ? locationName.get(i.primary_location_id) : null,
        i.sub_location_id != null ? subLocationName.get(i.sub_location_id) : null,
        i.position?.trim(),
      ].filter(Boolean).join(" › ");
    return [
      {
        id: "sku",
        header: "SKU",
        width: "7.5rem",
        sortField: "sku_code",
        sortable: true,
        cell: (i) => <span className="font-mono text-xs text-muted-foreground">{i.sku_code}</span>,
      },
      {
        id: "name",
        header: "Item",
        flex: true,
        minWidth: "14rem",
        sortField: "name",
        sortable: true,
        cell: (i) => {
          const name = formatItemName(i, brands, { style: "prefix" });
          return (
            <div className="flex min-w-0 items-center gap-2">
              <span className="truncate font-medium text-foreground" title={name}>{name}</span>
              {!i.is_active ? <Badge variant="muted" size="sm">Archived</Badge> : null}
            </div>
          );
        },
      },
      {
        id: "location",
        header: "Location",
        width: "11rem",
        cell: (i) => <span className="truncate text-muted-foreground">{location(i)}</span>,
      },
      ...(isOwner
        ? [{
            id: "cost",
            header: "Cost",
            width: "7rem",
            align: "right" as const,
            sortField: "cost_paise",
            sortable: true,
            cell: (i: Item) => <Money paise={i.cost_paise} />,
          }]
        : []),
      {
        id: "retail",
        header: "Retail",
        width: "7rem",
        align: "right",
        sortField: "retail_price_paise",
        sortable: true,
        cell: (i) => (i.retail_price_paise ? <Money paise={i.retail_price_paise} /> : <Badge variant="warning" size="sm">Unpriced</Badge>),
      },
      { id: "min", header: "Min", width: "4.5rem", align: "right", cell: (i) => <span className="tabular-nums">{i.min_stock}</span> },
      {
        id: "stock",
        header: "Stock",
        width: "9rem",
        align: "right",
        sortField: "current_qty",
        sortable: true,
        cell: (i) => <StockStatusBadge qty={i.current_qty} reorderLevel={i.min_stock} unit={i.sell_unit || "pcs"} />,
      },
    ];
  }, [brands, isOwner, locationName, subLocationName]);

  const printLabels = (i: Item) => void seedLabels([{ item_id: i.id, qty: 1 }], `Item ${i.sku_code ?? i.name}`);

  const rowActions = (i: Item) => (
    <ActionMenu
      label={`Actions for ${i.name}`}
      items={[
        { label: "Open", icon: Eye, onSelect: () => setHash(routes.item(i.id)) },
        ...(canEdit ? [{ label: "Edit", icon: Pencil, onSelect: () => setHash(routes.editItem(i.id)) }] : []),
        ...(isOwner ? [{ label: "Adjust stock", icon: Scale, onSelect: () => setAdjustItem(i) }] : []),
        { label: "Print labels", icon: Printer, onSelect: () => printLabels(i) },
        ...(isOwner
          ? [{ label: i.is_active ? "Archive" : "Restore", icon: Archive, danger: i.is_active, onSelect: () => setArchiveItem(i) }]
          : []),
      ]}
    />
  );

  async function bulkArchive() {
    const targets = list.rows.filter((i) => selected.has(i.id));
    const failures: string[] = [];
    for (const i of targets) {
      try {
        await updateItem(i.id, { is_active: false });
      } catch (e) {
        failures.push(`${i.sku_code ?? i.name} failed: ${extractError(e)}`);
      }
    }
    const done = targets.length - failures.length;
    const summary = `${done} of ${targets.length} archived`;
    if (failures.length) toast.error(`${summary}; ${failures.join("; ")}`);
    else toast.success(summary);
    setSelected(new Set());
    void invalidateStockViews(queryClient);
  }

  async function normalise() {
    try {
      const res = await normalizeItemNames();
      toast.success(`Normalised ${res.updated} item name${res.updated === 1 ? "" : "s"}`);
      void invalidateStockViews(queryClient);
    } catch (e) {
      toast.error(extractError(e));
    }
  }

  const exportHeaders = [
    "SKU", "Barcode", "Name", "Brand", "Brand Prefix", "Category", "Sell Unit", "Units/Pack", "Retail (₹)",
    ...(isOwner ? ["Cost (₹)"] : []),
    "Promo (₹)", "Min Stock", "Location", "Sub Location", "Position", "Stock", "Active",
  ];

  async function loadExportRows(): Promise<(string | number)[][]> {
    // Page the server list so a large catalogue isn't silently truncated.
    const all: Item[] = [];
    for (let offset = 0; ; offset += PAGE_SIZE) {
      const page = await listItemsPaged({ limit: PAGE_SIZE, offset, filters });
      all.push(...page.rows);
      if (page.rows.length < PAGE_SIZE || all.length >= page.total) break;
    }
    return all.map((i) => {
      const brand = i.brand_id != null ? brandById.get(i.brand_id) : undefined;
      return [
        i.sku_code,
        i.barcode ?? "",
        i.name,
        brand?.name ?? i.brand ?? "",
        brand?.prefix ?? "",
        i.category ?? "",
        i.sell_unit ?? "",
        i.units_per_pack ?? 1,
        (i.retail_price_paise / 100).toFixed(2),
        ...(isOwner ? [(i.cost_paise / 100).toFixed(2)] : []),
        i.promo_price_paise != null ? (i.promo_price_paise / 100).toFixed(2) : "",
        i.min_stock,
        i.primary_location_id != null ? (locationName.get(i.primary_location_id) ?? "") : "",
        i.sub_location_id != null ? (subLocationName.get(i.sub_location_id) ?? "") : "",
        i.position ?? "",
        i.current_qty,
        i.is_active ? "Yes" : "No",
      ];
    });
  }

  useFocusShortcut({ key: "F2", selector: '[data-shortcut="search"]', description: "Focus search" });
  useShortcut({
    key: "F5",
    scope: "page",
    description: "Refresh list",
    onMatch: () => {
      void list.refetch();
      void metrics.refetch();
    },
  });
  useShortcut({ key: "F6", scope: "page", description: "New item", onMatch: () => { if (canEdit) setHash(routes.newItem); } });

  const m = metrics.data;
  const narrowed = query.brand !== "" || query.category !== "" || query.stock !== "" || query.status !== "";
  const clearFilters = () => {
    list.setSearch("");
    setQuery({ q: "", brand: "", category: "", stock: "", status: "" });
  };
  // Out and Low always show (an all-clear reads "Out 0"); a zero isn't a filter to click.
  const chip = (state: string, label: string, n: number, tone: string) => ({
    value:
      n > 0 ? (
        <button type="button" className={`font-medium hover:underline ${tone}`} onClick={() => setQuery({ stock: state })}>
          {label} {n}
        </button>
      ) : (
        `${label} 0`
      ),
  });

  const moreItems = [
    ...(isOwner ? [{ label: "Import", icon: FileUp, onSelect: () => setImportOpen(true) }] : []),
    ...(isOwner ? [{ label: "Normalise names", icon: Sparkles, onSelect: () => setConfirm("normalise") }] : []),
  ];

  return (
    <div className="flex min-h-0 flex-1 flex-col gap-3">
      <PageHeader
        title="Items"
        titleAddon={list.isLoading || list.error ? null : <Badge variant="muted" size="sm">{list.total}</Badge>}
        actions={
          <>
            {canEdit ? (
              <DownloadMenu
                headers={exportHeaders}
                rows={[]}
                loadRows={loadExportRows}
                onError={(e) => toast.error(extractError(e))}
                filename="items-export"
                title="Items Export"
                label="Export"
              />
            ) : null}
            {moreItems.length ? <ActionMenu label="More" items={moreItems} /> : null}
            {role !== "stocker" ? (
              <Button type="button" size="sm" variant="outline" icon={ArrowDownToLine} onClick={() => setHash(routes.newInward)}>
                Receive stock
              </Button>
            ) : null}
            {canEdit ? (
              <Button type="button" size="sm" icon={Plus} shortcut="F6" onClick={() => setHash(routes.newItem)}>
                New item
              </Button>
            ) : null}
          </>
        }
      />

      <SummaryLine
        loading={metrics.isLoading}
        error={metrics.error}
        onRetry={() => void metrics.refetch()}
        segments={m ? [
          { label: "Active", value: m.total_active_items },
          chip("out", "Out", m.zero_count, "text-destructive"),
          chip("low", "Low", m.low_count, "text-warning"),
          ...(m.negative_count > 0 ? [chip("negative", "Negative", m.negative_count, "text-destructive")] : []),
          { label: "Retail value", value: <Money paise={m.retail_value_paise} /> },
        ] : []}
      />

      <DataList
        source={list}
        columns={columns}
        keyExtractor={(i) => i.id}
        searchPlaceholder="Search name, SKU or barcode…"
        fill
        onRowClick={(i) => setHash(routes.item(i.id))}
        rowClassName={(i) => (i.is_active ? "" : "opacity-60")}
        rowActions={rowActions}
        selection={isOwner ? {
          selected: selected as Set<string | number>,
          onChange: (next) => setSelected(new Set(Array.from(next, Number))),
          keyOf: (i: Item) => i.id,
        } : undefined}
        emptyState={({ hasActiveFilter }) =>
          hasActiveFilter || narrowed ? (
            <EmptyState
              title="No items match"
              description="Try clearing your search or filters."
              primary={<Button type="button" variant="outline" onClick={clearFilters}>Clear filters</Button>}
            />
          ) : (
            <EmptyState
              icon={Package}
              title="No items yet"
              description={canEdit ? "Add the paints and hardware the shop sells." : "Ask the owner to add items."}
              primary={canEdit ? <Button type="button" variant="outline" icon={Plus} onClick={() => setHash(routes.newItem)}>New item</Button> : undefined}
              secondary={isOwner ? <Button type="button" variant="ghost" icon={FileUp} onClick={() => setImportOpen(true)}>Import</Button> : undefined}
            />
          )
        }
        toolbar={
          <>
            <div role="group" aria-label="Stock" className="inline-flex gap-0.5 rounded-md border border-border p-0.5">
              {STOCK_STATES.map(([state, label]) => (
                <Button
                  key={state}
                  type="button"
                  size="xs"
                  variant={query.stock === state ? "secondary" : "ghost"}
                  aria-pressed={query.stock === state}
                  onClick={() => setQuery({ stock: state })}
                >
                  {label}
                </Button>
              ))}
            </div>
            <Select
              aria-label="Brand"
              size="sm"
              value={query.brand}
              onChange={(e) => setQuery({ brand: e.target.value })}
              options={[{ value: "", label: "All brands" }, ...brands.map((b) => ({ value: b.name, label: b.name }))]}
            />
            <Select
              aria-label="Category"
              size="sm"
              value={query.category}
              onChange={(e) => setQuery({ category: e.target.value })}
              options={[{ value: "", label: "All categories" }, ...categories.map((c) => ({ value: c.name, label: c.name }))]}
            />
            <Select
              aria-label="Status"
              size="sm"
              value={query.status}
              onChange={(e) => setQuery({ status: e.target.value })}
              options={[{ value: "", label: "Active" }, { value: "archived", label: "Archived" }, { value: "all", label: "All" }]}
            />
            {selected.size > 0 ? (
              <Button type="button" size="sm" variant="destructive" icon={Archive} onClick={() => setConfirm("bulk")}>
                Archive {selected.size}
              </Button>
            ) : null}
          </>
        }
      />

      <StockAdjustDialog item={adjustItem} onClose={() => setAdjustItem(null)} />

      <CsvImportDialog
        open={importOpen}
        onClose={() => setImportOpen(false)}
        onImported={() => {
          toast.success("Items imported successfully");
          void invalidateStockViews(queryClient);
        }}
      />

      <ArchiveItemDialog item={archiveItem} onClose={() => setArchiveItem(null)} />

      <ConfirmDialog
        open={confirm !== null}
        title={confirm === "bulk" ? `Archive ${selected.size} item${selected.size === 1 ? "" : "s"}?` : "Normalise item names?"}
        body={
          confirm === "bulk"
            ? "They will be hidden from search and sales. Existing records are kept."
            : "Every item name is rewritten in title case."
        }
        confirmLabel={confirm === "bulk" ? "Archive" : "Normalise"}
        destructive={confirm === "bulk"}
        onConfirm={() => {
          if (confirm === "bulk") void bulkArchive();
          else if (confirm === "normalise") void normalise();
          setConfirm(null);
        }}
        onCancel={() => setConfirm(null)}
      />
    </div>
  );
}
