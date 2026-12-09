// Item detail — template D: header with the item's actions, a stock and price
// strip, the item's details, then two tabs: its stock ledger (every in and out,
// newest first, with the on-hand balance after each row) and its label prints.
// Each block loads and fails on its own.

import { useMemo, useState } from "react";
import { useQuery } from "@tanstack/react-query";
import { Archive, Boxes, IndianRupee, PackagePlus, PackageX, Pencil, Printer, Scale, Tag } from "lucide-react";

import {
  ActionMenu,
  Alert,
  Badge,
  BarcodeThumb,
  Button,
  DataList,
  EmptyState,
  LoadError,
  MetricCard,
  Money,
  PageHeader,
  Select,
  Skeleton,
  StockStatusBadge,
  TabsLegacy,
  recordLinkClass,
  type ColumnDef,
} from "../../components/ui";
import { formatQty } from "../../lib/format/qty";
import { formatDateTime, formatDateTimeFull } from "../../lib/date";
import { useHashQuery, withLastQuery } from "../../lib/hooks/useHashQuery";
import { setHash } from "../../lib/navigate";
import { recordHref, reportBack, routes } from "../../lib/routes";
import { useShortcut } from "../../lib/shortcuts";
import type { Role } from "../../lib/security/state";
import { seedLabels } from "../../barcodes/seed";
import { listLocations, listSubLocations } from "../locations/api";
import type { LabelPrintRecord } from "../types";
import { ITEM_LEDGER_PAGE, getItem, itemLedgerQuery, listBrands, listLabelPrints, type ItemLedgerRow } from "./api";
import { brandDisplayName, formatItemName } from "./display";
import { StockAdjustDialog } from "./StockAdjustDialog";
import { ArchiveItemDialog } from "./ArchiveItemDialog";
import { hasGroupedProjection } from "./groupedApi";

interface Props {
  id: number;
  role: Role;
}

const KIND_LABEL: Record<string, string> = { sale: "Sale", return: "Return", purchase: "Inward", adjustment: "Adjustment" };

export function ItemDetailPage({ id, role }: Props) {
  const isOwner = role === "owner";
  const canEdit = role !== "cashier";
  const [query, setQuery] = useHashQuery({ loc: "", opening: "", ref: "" });
  const locationId = query.loc ? Number(query.loc) : null;
  const [page, setPage] = useState(0);
  const [adjusting, setAdjusting] = useState(false);
  const [archiving, setArchiving] = useState(false);
  const [tab, setTab] = useState<"ledger" | "prints">("ledger");

  const itemQ = useQuery({ queryKey: ["item", id], queryFn: () => getItem(id) });
  const ledgerQ = useQuery(itemLedgerQuery(id, locationId, page));
  const printsQ = useQuery({
    queryKey: ["label-prints", id],
    queryFn: () => listLabelPrints({ itemId: id, limit: 50 }),
  });
  const brands = useQuery({ queryKey: ["brands"], queryFn: listBrands }).data ?? [];
  const locations = useQuery({ queryKey: ["locations"], queryFn: () => listLocations(false) }).data ?? [];
  const item = itemQ.data;
  const primaryId = item?.primary_location_id ?? null;
  const subLocations = useQuery({
    queryKey: ["sub-locations", primaryId],
    queryFn: () => listSubLocations(primaryId!),
    enabled: primaryId !== null,
  }).data ?? [];

  const variation = item && hasGroupedProjection(item) ? item : null;
  const sellUnit = item?.sell_unit || "pcs";
  const unit = variation?.stock_unit_code ?? sellUnit;
  const back = reportBack(query.ref, variation
    ? { label: "Product group", href: routes.itemGroup(variation.group_id) }
    : { label: "Items", href: withLastQuery(routes.items) });
  const printLabels = (line: { qty: number; line1?: string | null; line2?: string | null } = { qty: 1 }) => {
    if (item) void seedLabels([{ item_id: id, ...line }], `Item ${item.sku_code ?? item.name}`);
  };
  // Sales, returns and inward are cashier pages; a stocker sees the number only.
  const hrefOf = (r: ItemLedgerRow) =>
    r.ref_kind && r.ref_id !== null && role !== "stocker" ? recordHref(r.ref_kind, r.ref_id) : null;

  useShortcut({ key: "F4", scope: "page", description: variation ? "Open product group" : "Edit item", onMatch: () => {
    if (variation) setHash(routes.itemGroup(variation.group_id));
    else if (canEdit) setHash(routes.editItem(id));
  } });
  useShortcut({ key: "F7", scope: "page", description: "Adjust stock", onMatch: () => { if (item && isOwner) setAdjusting(true); } });
  useShortcut({ key: "p", ctrl: true, description: "Print labels", onMatch: () => printLabels() });

  const ledgerColumns = useMemo<ColumnDef<ItemLedgerRow>[]>(() => {
    const qtyCell = (q: number) => (q ? <span className="tabular-nums">{formatQty(q, unit)}</span> : null);
    return [
      { id: "date", header: "Date", width: "7.5rem", cell: (r) => formatDateTime(r.created_at) },
      { id: "loc", header: "Loc", width: "6.5rem", cell: (r) => <span className="truncate">{r.location_name}</span> },
      { id: "kind", header: "Kind", width: "6.5rem", cell: (r) => KIND_LABEL[r.kind] ?? r.kind },
      {
        id: "ref",
        header: "Ref",
        width: "7.5rem",
        cell: (r) => {
          const href = hrefOf(r);
          return href ? (
            <a href={href} onClick={(e) => e.stopPropagation()} className={recordLinkClass}>
              {r.ref_no ?? `#${r.ref_id}`}
            </a>
          ) : (
            <span className="font-mono tabular-nums text-muted-foreground">{r.ref_no}</span>
          );
        },
      },
      {
        id: "party",
        header: "Party / note",
        flex: true,
        minWidth: "10rem",
        cell: (r) => {
          const text = [r.party_name, r.note].filter(Boolean).join(" · ");
          return <span className="truncate text-muted-foreground" title={text || undefined}>{text}</span>;
        },
      },
      { id: "in", header: "In", width: "6rem", align: "right", cell: (r) => qtyCell(r.qty > 0 ? r.qty : 0) },
      { id: "out", header: "Out", width: "6rem", align: "right", cell: (r) => qtyCell(r.qty < 0 ? -r.qty : 0) },
      {
        id: "balance",
        header: "Balance",
        width: "6.5rem",
        align: "right",
        cell: (r) => <span className="font-medium tabular-nums">{formatQty(r.balance_after, unit)}</span>,
      },
      { id: "by", header: "By", width: "6rem", cell: (r) => <span className="truncate">{r.user_name}</span> },
    ];
  }, [role, unit]);

  const printColumns = useMemo<ColumnDef<LabelPrintRecord>[]>(
    () => [
      { id: "date", header: "Date", width: "7.5rem", cell: (p) => formatDateTime(p.createdAt) },
      { id: "user", header: "User", width: "7rem", cell: (p) => <span className="truncate">{p.userName}</span> },
      { id: "qty", header: "Qty", width: "4rem", align: "right", cell: (p) => <span className="tabular-nums">{p.qty}</span> },
      {
        id: "printer",
        header: "Printer · size",
        width: "11rem",
        cell: (p) => <span className="truncate">{[p.printer, p.labelSize].filter(Boolean).join(" · ")}</span>,
      },
      {
        id: "lines",
        header: "Line 1 / Line 2",
        flex: true,
        minWidth: "10rem",
        cell: (p) => <span className="truncate text-muted-foreground">{[p.line1, p.line2].filter(Boolean).join(" / ")}</span>,
      },
      {
        id: "reprint",
        header: "",
        width: "6rem",
        align: "right",
        cell: (p) => (
          <Button type="button" size="xs" variant="outline" icon={Printer} onClick={(e) => { e.stopPropagation(); printLabels({ qty: p.qty, line1: p.line1, line2: p.line2 }); }}>
            Reprint
          </Button>
        ),
      },
    ],
    [item],
  );

  if (itemQ.isLoading) {
    return (
      <div className="flex min-h-0 flex-1 flex-col gap-3">
        <PageHeader back={back} title="Item" />
        <div className="grid grid-cols-2 gap-3 lg:grid-cols-4">
          {[0, 1, 2, 3].map((i) => <Skeleton key={i} variant="card" className="h-24" />)}
        </div>
        <Skeleton variant="card" className="h-64" />
      </div>
    );
  }

  if (!item) {
    return (
      <div className="flex min-h-0 flex-1 flex-col gap-3">
        <PageHeader back={back} title="Item" />
        {itemQ.error ? (
          <LoadError error={itemQ.error} title="Couldn't load this item" onRetry={() => void itemQ.refetch()} />
        ) : (
          <EmptyState
            icon={PackageX}
            title="Item not found"
            description={`Item #${id} doesn't exist.`}
            primary={<Button type="button" variant="outline" onClick={() => setHash(back.href)}>Back to items</Button>}
          />
        )}
      </div>
    );
  }

  const name = formatItemName(item, brands);
  const balances = ledgerQ.data?.balances;
  const total = ledgerQ.data?.total ?? 0;
  const reorderLevel = item.min_stock * (variation?.measure ?? 1);
  const onHandTone = item.current_qty <= 0 ? "destructive" : item.current_qty <= reorderLevel ? "warning" : "success";
  const locationName = locations.find((l) => l.id === item.primary_location_id)?.name;
  const subName = subLocations.find((s) => s.id === item.sub_location_id)?.name;
  const locationPath = [locationName, subName, item.position].filter(Boolean).join(" › ");
  const margin =
    item.retail_price_paise > 0 && item.cost_paise > 0
      ? `${(((item.retail_price_paise - item.cost_paise) / item.retail_price_paise) * 100).toFixed(1)}% margin`
      : undefined;
  const details: [string, React.ReactNode][] = [
    ["Brand", brandDisplayName(item, brands)],
    ["Category", item.category || "—"],
    ["Unit", item.units_per_pack ? `${sellUnit} · ${item.units_per_pack} per pack` : sellUnit],
    ["Location", locationPath || "—"],
    ["Label", [item.label_line1, item.label_line2].filter(Boolean).join(" / ") || "Shop name / item name"],
    ["Min stock", formatQty(item.min_stock, sellUnit)],
    ["Created", formatDateTimeFull(item.created_at)],
    ["Updated", formatDateTimeFull(item.updated_at)],
  ];

  return (
    <div className="flex min-h-0 flex-1 flex-col gap-3 overflow-auto">
      <PageHeader
        back={back}
        title={name}
        titleAddon={<Badge variant={item.is_active ? "success" : "muted"} size="sm">{item.is_active ? "Active" : variation ? "Archived · sell-through" : "Archived"}</Badge>}
        description={item.sku_code ?? undefined}
        actions={
          <>
            {variation ? (
              <Button type="button" size="sm" variant="outline" shortcut="F4" onClick={() => setHash(routes.itemGroup(variation.group_id))}>
                Open product group
              </Button>
            ) : canEdit ? (
              <Button type="button" size="sm" variant="outline" icon={Pencil} shortcut="F4" onClick={() => setHash(routes.editItem(id))}>
                Edit
              </Button>
            ) : null}
            <Button type="button" size="sm" variant="outline" icon={Printer} shortcut="Ctrl+P" onClick={() => printLabels()}>
              Print labels
            </Button>
            {isOwner ? (
              <>
                <Button type="button" size="sm" icon={Scale} shortcut="F7" onClick={() => setAdjusting(true)}>
                  Adjust stock
                </Button>
                {!variation && <ActionMenu
                  label="More actions"
                  items={[
                    {
                      label: item.is_active ? "Archive" : "Restore",
                      icon: Archive,
                      danger: item.is_active,
                      onSelect: () => setArchiving(true),
                    },
                  ]}
                />}
              </>
            ) : null}
          </>
        }
      />

      {query.opening ? (
        <Alert variant="warning" onDismiss={() => setQuery({ opening: "" })}>
          Item saved, opening stock not recorded: {query.opening}
          {isOwner ? (
            <Button type="button" size="xs" variant="outline" className="ml-2" onClick={() => setAdjusting(true)}>
              Adjust stock
            </Button>
          ) : null}
        </Alert>
      ) : null}

      {itemQ.error ? (
        <LoadError compact error={itemQ.error} title="Couldn't refresh" onRetry={() => void itemQ.refetch()} />
      ) : null}

      <div className={`grid grid-cols-2 gap-3 ${isOwner ? "lg:grid-cols-3" : ""}`}>
        <MetricCard
          icon={Boxes}
          label="On hand"
          tone={onHandTone}
          footer={balances ? balances.map((b) => `${b.location_name} ${formatQty(b.qty, unit)}`).join(" · ") || "No stock anywhere" : undefined}
        >
          <span className="flex items-center gap-2">
            {formatQty(item.current_qty, unit)}
            {item.current_qty <= reorderLevel ? <StockStatusBadge qty={item.current_qty} reorderLevel={reorderLevel} unit={unit} /> : null}
          </span>
        </MetricCard>
        <MetricCard icon={Tag} label="Retail" footer={item.promo_price_paise ? <>Promo <Money paise={item.promo_price_paise} /></> : undefined}>
          {(variation?.has_catalogue_rate ?? Boolean(item.retail_price_paise))
            ? <Money paise={item.retail_price_paise} /> : <Badge variant="warning">{variation ? "Price at sale" : "Unpriced"}</Badge>}
        </MetricCard>
        {isOwner ? (
          <MetricCard icon={IndianRupee} label="Cost" tone="info" footer={margin}>
            <Money paise={item.cost_paise} />
          </MetricCard>
        ) : null}
      </div>

      <section aria-label="Details" className="flex gap-6 rounded-md border border-border p-4">
        <div className="shrink-0">
          <BarcodeThumb value={item.barcode ?? ""} containerWidth={160} containerHeight={56} />
          <p className="mt-1 font-mono text-xs text-muted-foreground">
            {item.barcode ?? "No barcode"}
            {item.barcode_format ? ` · ${item.barcode_format}` : ""}
          </p>
        </div>
        <dl className="grid flex-1 grid-cols-2 gap-x-6 gap-y-1 text-sm lg:grid-cols-4">
          {details.map(([label, value]) => (
            <div key={label} className="min-w-0">
              <dt className="text-xs text-muted-foreground">{label}</dt>
              <dd className="truncate text-foreground">{value}</dd>
            </div>
          ))}
        </dl>
      </section>

      <section aria-label={tab === "ledger" ? "Stock ledger" : "Label prints"} className="flex min-h-[20rem] flex-1 flex-col gap-2">
        <TabsLegacy
          ariaLabel="Item records"
          items={[{ id: "ledger", label: "Stock ledger" }, { id: "prints", label: "Label prints" }]}
          value={tab}
          onChange={setTab}
        />
        {tab === "ledger" ? (
          <DataList<ItemLedgerRow>
            source={{
              data: ledgerQ.data?.rows ?? [],
              loading: ledgerQ.isLoading,
              error: ledgerQ.error,
              refetch: () => void ledgerQ.refetch(),
              page: page + 1,
              totalItems: total,
              totalPages: Math.ceil(total / ITEM_LEDGER_PAGE),
              onPageChange: (p) => setPage(p - 1),
            }}
            columns={ledgerColumns}
            keyExtractor={(r) => String(r.id)}
            pageSize={ITEM_LEDGER_PAGE}
            caption={`Stock ledger for ${name}`}
            toolbar={
              <Select
                aria-label="Location"
                value={query.loc}
                onChange={(e) => {
                  setQuery({ loc: e.target.value });
                  setPage(0);
                }}
                options={[
                  { value: "", label: "All locations" },
                  ...(balances ?? []).map((b) => ({ value: String(b.location_id), label: b.location_name })),
                ]}
              />
            }
            onRowClick={(r) => {
              const href = hrefOf(r);
              if (href) setHash(href);
            }}
            emptyState={() => (
              <div className="flex items-center justify-center gap-3 p-4 text-sm text-muted-foreground">
                No stock movements for this item yet
                {role !== "stocker" ? (
                  <Button type="button" size="sm" variant="outline" icon={PackagePlus} onClick={() => setHash(routes.newInward)}>
                    New inward
                  </Button>
                ) : null}
              </div>
            )}
            fill
          />
        ) : (
          <DataList<LabelPrintRecord>
            source={{ data: printsQ.data ?? [], loading: printsQ.isLoading, error: printsQ.error, refetch: () => void printsQ.refetch() }}
            columns={printColumns}
            keyExtractor={(p) => String(p.id)}
            caption={`Label prints for ${name}`}
            emptyState={() => <p className="p-4 text-center text-sm text-muted-foreground">No labels printed for this item yet</p>}
            fill
          />
        )}
      </section>

      <StockAdjustDialog item={adjusting ? item : null} onClose={() => setAdjusting(false)} />
      <ArchiveItemDialog item={archiving ? item : null} onClose={() => setArchiving(false)} />
    </div>
  );
}
