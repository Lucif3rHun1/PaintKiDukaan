// Sales list — template A: header with count, one line of period totals, then
// the bills table with search, period, kind and unpaid filters. Filters live
// in the hash query so Back from a bill keeps them.

import { useEffect, useMemo, useState } from "react";
import { useQuery } from "@tanstack/react-query";
import { Download, Eye, FilePenLine, Plus, Printer, Receipt, RotateCcw, Share2 } from "lucide-react";

import {
  ActionMenu,
  Badge,
  Button,
  DataList,
  EmptyState,
  Money,
  PageHeader,
  PeriodDropdown,
  SummaryLine,
  periodLabel,
} from "../../components/ui";
import type { ColumnDef } from "../../components/ui";
import { ConvertToFbillDialog } from "./ConvertDialogs";
import { INLINE_ERROR_META, useServerListQuery } from "../../lib/query";
import { getDraft, listSalesPaged, salesPeriodSummary } from "../api";
import { useShortcut } from "../../lib/shortcuts";
import { useFocusShortcut } from "../../lib/shortcuts/useFocusShortcut";
import { useHashQuery } from "../../lib/hooks/useHashQuery";
import { formatDateTime, shiftDaysLocal, todayLocalYyyymmdd } from "../../lib/date";
import type { Sale } from "../types";
import type { Draft } from "../../domain/types";
import { setHash } from "../../lib/navigate";
import { routes } from "../../lib/routes";
import {
  safeDownloadSalePdfById,
  safePrintSaleById,
  safeShareSalePdfById,
} from "./printOrDownload";
import { KIND_LABEL, saleStatus } from "./saleStatus";

interface Props {
  onCreate: () => void;
}

const PAGE_SIZE = 25;

const KINDS = [["", "All"], ...Object.entries(KIND_LABEL)] as const;

function draftItemCount(draft: Draft): number {
  try {
    const data: unknown = JSON.parse(draft.data_json);
    if (typeof data !== "object" || data === null || !("lines" in data)) return 0;
    return Array.isArray(data.lines) ? data.lines.length : 0;
  } catch {
    return 0;
  }
}

export function SalesListPage({ onCreate }: Props) {
  const [query, setQuery] = useHashQuery({
    from: shiftDaysLocal(6),
    to: todayLocalYyyymmdd(),
    kind: "",
    unpaid: "",
    q: "",
  });
  const [draftItems, setDraftItems] = useState(0);
  const [convertTarget, setConvertTarget] = useState<Sale | null>(null);

  useEffect(() => {
    let cancelled = false;
    void getDraft("sale").then((draft) => {
      if (!cancelled) setDraftItems(draft ? draftItemCount(draft) : 0);
    });
    return () => { cancelled = true; };
  }, []);

  // Bills only: FBills and quotations stay out of the totals.
  const summary = useQuery({
    queryKey: ["list-metrics", "cmd_sales_period_summary", query.from, query.to],
    queryFn: () => salesPeriodSummary(query.from, query.to),
    meta: INLINE_ERROR_META,
  });

  const filters = useMemo(() => ({
    from_date: query.from,
    to_date: query.to,
    ...(query.kind ? { status: query.kind } : {}),
    ...(query.unpaid ? { unpaid: true } : {}),
  }), [query.from, query.to, query.kind, query.unpaid]);

  const list = useServerListQuery<Sale>({
    endpoint: "cmd_list_sales_paged",
    pageSize: PAGE_SIZE,
    initialSort: { field: "created_at", dir: "desc" },
    initialSearch: query.q,
    filters,
    clientFn: listSalesPaged,
  });

  useEffect(() => {
    setQuery({ q: list.debouncedSearch });
  }, [list.debouncedSearch, setQuery]);

  const columns = useMemo<ColumnDef<Sale>[]>(
    () => [
      {
        id: "date",
        header: "Date",
        width: "9rem",
        sortable: true,
        sortField: "created_at",
        cell: (s) => (
          <span className="text-foreground tabular-nums whitespace-nowrap">{formatDateTime(s.created_at)}</span>
        ),
      },
      {
        id: "no",
        header: "Invoice",
        width: "11rem",
        cell: (s) => (
          <a
            href={routes.sale(s.id)}
            onClick={(e) => e.stopPropagation()}
            className="block max-w-full font-mono tabular-nums text-foreground underline-offset-2 hover:underline focus-visible:underline focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-ring focus-visible:ring-offset-2 focus-visible:ring-offset-card rounded whitespace-nowrap"
            aria-label={`Open invoice ${s.no}`}
            title={s.no}
          >
            {s.no}
          </a>
        ),
      },
      {
        id: "kind",
        header: "Kind",
        width: "6rem",
        cell: (s) => (
          <Badge variant="muted" size="sm">
            {KIND_LABEL[s.status]}
          </Badge>
        ),
      },
      {
        id: "customer",
        header: "Customer",
        flex: true,
        minWidth: "8rem",
        sortable: true,
        sortField: "customer_name",
        cell: (s) =>
          s.customer_name ? (
            <span className="truncate text-foreground" title={s.customer_name}>{s.customer_name}</span>
          ) : (
            <span className="text-muted-foreground">Walk-in</span>
          ),
      },
      {
        id: "total",
        header: "Total",
        width: "7rem",
        align: "right",
        sortable: true,
        sortField: "total",
        cell: (s) => <Money paise={s.total} />,
      },
      {
        id: "paid",
        header: "Paid",
        width: "7rem",
        align: "right",
        cell: (s) => <Money paise={s.effective_paid} />,
      },
      {
        id: "balance",
        header: "Balance",
        width: "7rem",
        align: "right",
        // Only a bill is owed; FBills and quotations render "—".
        cell: (s) => <Money paise={s.status === "final" ? s.total - s.effective_paid : 0} balance="receivable" />,
      },
      {
        id: "status",
        header: "Status",
        width: "10rem",
        cell: (s) => {
          const { text, variant } = saleStatus(s);
          return (
            <Badge variant={variant} size="sm">
              {text}
            </Badge>
          );
        },
      },
    ],
    [],
  );

  const rowActions = (s: Sale) => (
    <ActionMenu
      label={`Actions for ${s.no}`}
      items={[
        { label: "Open", icon: Eye, onSelect: () => setHash(routes.sale(s.id)) },
        { label: "Print", icon: Printer, onSelect: () => void safePrintSaleById(s.id) },
        { label: "Download PDF", icon: Download, onSelect: () => void safeDownloadSalePdfById(s.id) },
        { label: "Share", icon: Share2, onSelect: () => void safeShareSalePdfById(s.id) },
        ...(s.status === "final"
          ? [
              { label: "Convert to FBill", icon: FilePenLine, onSelect: () => setConvertTarget(s) },
              {
                label: "Return items",
                icon: RotateCcw,
                onSelect: () => setHash(`${routes.newReturn}?preLink=${s.id}`),
              },
            ]
          : []),
      ]}
    />
  );

  useFocusShortcut({
    key: "F2",
    selector: '[data-shortcut="search"]',
    description: "Focus search",
  });
  useShortcut({
    key: "F5",
    scope: "page",
    description: "Refresh list",
    onMatch: () => {
      void list.refetch();
      void summary.refetch();
    },
  });
  useShortcut({
    key: "F6",
    scope: "page",
    description: "New sale",
    onMatch: onCreate,
  });

  const sm = summary.data;
  const billed = Math.max(0, sm?.total_paise ?? 0);
  const collected = Math.min(billed, Math.max(0, sm?.paid_paise ?? 0));
  const collectedPercent = billed > 0 ? Math.round((collected / billed) * 100) : 0;
  const narrowed = query.kind !== "" || query.unpaid !== "";
  const clearFilters = () => {
    list.setSearch("");
    setQuery({ kind: "", unpaid: "", q: "" });
  };

  return (
    <div className="flex min-h-0 flex-1 flex-col gap-3">
      <PageHeader
        title="Sales"
        titleAddon={list.isLoading || list.error ? null : <Badge variant="muted" size="sm">{list.total}</Badge>}
        actions={
          <>
            {draftItems > 0 && (
              <Button type="button" variant="outline" size="sm" onClick={() => setHash(`${routes.newSale}?restore=1`)}>
                <Badge variant="warning" size="sm">Draft</Badge>
                Open ({draftItems} item{draftItems !== 1 ? "s" : ""})
              </Button>
            )}
            <Button type="button" size="sm" icon={Plus} onClick={onCreate} shortcut="F6">
              New sale
            </Button>
          </>
        }
      />

      <SummaryLine
        loading={summary.isLoading}
        error={summary.error}
        onRetry={() => void summary.refetch()}
        segments={sm ? [
          { label: `Bills, ${periodLabel({ from: query.from, to: query.to })}:`, value: sm.count },
          { value: <Money paise={sm.total_paise} /> },
          { label: "collected", value: <><Money paise={collected} /> ({collectedPercent}%)</> },
          { label: "credit", value: <Money paise={billed - collected} /> },
          { label: "avg", value: <Money paise={sm.avg_paise} /> },
        ] : []}
      />

      <DataList
        source={list}
        columns={columns}
        keyExtractor={(s) => s.id}
        searchPlaceholder="Search bill no, customer, phone…"
        fill
        onRowClick={(s) => setHash(routes.sale(s.id))}
        emptyState={({ hasActiveFilter }) =>
          hasActiveFilter || narrowed ? (
            <EmptyState
              title="No bills match"
              description="Try clearing your search or filters."
              primary={<Button type="button" variant="outline" onClick={clearFilters}>Clear filters</Button>}
            />
          ) : (
            <EmptyState
              icon={Receipt}
              title="No bills in this period"
              primary={
                <Button type="button" variant="outline" onClick={onCreate} icon={Plus}>
                  New sale
                </Button>
              }
            />
          )
        }
        toolbar={
          <>
            <PeriodDropdown value={{ from: query.from, to: query.to }} onChange={(from, to) => setQuery({ from, to })} allowCustom />
            <div role="group" aria-label="Kind" className="inline-flex gap-0.5 rounded-md border border-border p-0.5">
              {KINDS.map(([kind, label]) => (
                <Button
                  key={kind}
                  type="button"
                  size="xs"
                  variant={query.kind === kind ? "secondary" : "ghost"}
                  aria-pressed={query.kind === kind}
                  onClick={() => setQuery({ kind })}
                >
                  {label}
                </Button>
              ))}
            </div>
            <Button
              type="button"
              size="sm"
              variant={query.unpaid ? "secondary" : "outline"}
              aria-pressed={query.unpaid === "1"}
              onClick={() => setQuery({ unpaid: query.unpaid ? "" : "1" })}
            >
              Unpaid
            </Button>
          </>
        }
        rowActions={rowActions}
      />

      <ConvertToFbillDialog sale={convertTarget} onClose={() => setConvertTarget(null)} />
    </div>
  );
}
