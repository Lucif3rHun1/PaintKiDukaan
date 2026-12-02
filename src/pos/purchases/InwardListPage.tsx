// Inward list — template A: header with count, one line of period totals, then
// the inwards table with search and period. Filters live in the hash query so
// Back from an inward keeps them.

import { useEffect, useMemo } from "react";
import { useQuery } from "@tanstack/react-query";
import { Plus, Truck } from "lucide-react";

import {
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
import { useServerListQuery } from "../../lib/query";
import { listPurchasesPaged, purchasePeriodSummary } from "../api";
import { useDraftItemCount } from "../hooks/useDraftItemCount";
import type { Purchase } from "../types";
import { useShortcut } from "../../lib/shortcuts";
import { useFocusShortcut } from "../../lib/shortcuts/useFocusShortcut";
import { useHashQuery } from "../../lib/hooks/useHashQuery";
import { formatYyyymmdd, shiftDaysLocal, todayLocalYyyymmdd } from "../../lib/date";
import { setHash } from "../../lib/navigate";
import { routes } from "../../lib/routes";

interface Props {
  onCreate: () => void;
}

const PAGE_SIZE = 25;

export function InwardListPage({ onCreate }: Props) {
  const [query, setQuery] = useHashQuery({
    from: shiftDaysLocal(6),
    to: todayLocalYyyymmdd(),
    q: "",
  });
  const draftItems = useDraftItemCount("purchase");

  const summary = useQuery({
    queryKey: ["list-metrics", "cmd_purchase_period_summary", query.from, query.to],
    queryFn: () => purchasePeriodSummary(query.from, query.to),
  });

  const filters = useMemo(() => ({ from_date: query.from, to_date: query.to }), [query.from, query.to]);

  const list = useServerListQuery<Purchase>({
    endpoint: "cmd_list_purchases_paged",
    pageSize: PAGE_SIZE,
    initialSort: { field: "bill_date", dir: "desc" },
    initialSearch: query.q,
    filters,
    clientFn: listPurchasesPaged,
  });

  useEffect(() => {
    setQuery({ q: list.debouncedSearch });
  }, [list.debouncedSearch, setQuery]);

  const columns = useMemo<ColumnDef<Purchase>[]>(
    () => [
      {
        id: "no",
        header: "INW No",
        width: "7rem",
        sortable: true,
        sortField: "purchase_number",
        cell: (p) => (
          <a
            href={routes.inwardEntry(p.id)}
            onClick={(e) => e.stopPropagation()}
            className="block max-w-full truncate rounded font-mono tabular-nums whitespace-nowrap text-foreground underline-offset-2 hover:underline focus-visible:underline focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-ring focus-visible:ring-offset-2 focus-visible:ring-offset-card"
            aria-label={`Open inward ${p.purchase_number}`}
            title={p.purchase_number}
          >
            {p.purchase_number}
          </a>
        ),
      },
      {
        id: "date",
        header: "Bill date",
        width: "7rem",
        sortable: true,
        sortField: "bill_date",
        cell: (p) => <span className="text-foreground tabular-nums whitespace-nowrap">{formatYyyymmdd(p.date)}</span>,
      },
      {
        id: "vendor",
        header: "Vendor",
        flex: true,
        minWidth: "8rem",
        cell: (p) =>
          p.vendor_name ? (
            <span className="block truncate text-foreground" title={p.vendor_name}>{p.vendor_name}</span>
          ) : (
            <span className="truncate text-muted-foreground" title={p.notes ?? undefined}>
              No vendor{p.notes ? ` · ${p.notes}` : ""}
            </span>
          ),
      },
      {
        id: "bill",
        header: "Vendor bill",
        width: "10rem",
        cell: (p) =>
          p.bill_number ? (
            <span className="truncate font-mono tabular-nums text-foreground" title={p.bill_number}>{p.bill_number}</span>
          ) : (
            <span className="text-muted-foreground" aria-label="No vendor bill">—</span>
          ),
      },
      {
        id: "lines",
        header: "Lines",
        width: "5rem",
        align: "right",
        cell: (p) => <span className="tabular-nums text-foreground">{p.line_count}</span>,
      },
      {
        id: "total",
        header: "Total",
        width: "7rem",
        align: "right",
        sortable: true,
        sortField: "total_paise",
        cell: (p) => <Money paise={p.total} />,
      },
    ],
    [],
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
    description: "New inward",
    onMatch: onCreate,
  });

  const sm = summary.data;

  return (
    <div className="flex min-h-0 flex-1 flex-col gap-3">
      <PageHeader
        title="Inward"
        titleAddon={list.isLoading || list.error ? null : <Badge variant="muted" size="sm">{list.total}</Badge>}
        actions={
          <>
            {draftItems > 0 && (
              <Button type="button" variant="outline" size="sm" onClick={() => setHash(`${routes.newInward}?restore=1`)}>
                <Badge variant="warning" size="sm">Draft</Badge>
                Open ({draftItems} item{draftItems !== 1 ? "s" : ""})
              </Button>
            )}
            <Button type="button" size="sm" icon={Plus} onClick={onCreate} shortcut="F6">
              New inward
            </Button>
          </>
        }
      />

      <SummaryLine
        loading={summary.isLoading}
        error={summary.error}
        onRetry={() => void summary.refetch()}
        segments={sm ? [
          { label: `Inwards, ${periodLabel({ from: query.from, to: query.to })}:`, value: sm.count },
          { value: <Money paise={sm.total_paise} /> },
          { label: "avg", value: <Money paise={sm.avg_paise} /> },
        ] : []}
      />

      <DataList
        source={list}
        columns={columns}
        keyExtractor={(p) => p.id}
        searchPlaceholder="Search INW no, vendor bill no, vendor, notes…"
        fill
        onRowClick={(p) => setHash(routes.inwardEntry(p.id))}
        emptyState={({ hasActiveFilter }) =>
          hasActiveFilter ? (
            <EmptyState
              title="No inwards match"
              description="Try clearing your search."
              primary={
                <Button type="button" variant="outline" onClick={() => list.setSearch("")}>
                  Clear search
                </Button>
              }
            />
          ) : (
            <EmptyState
              icon={Truck}
              title="No inwards in this period"
              primary={
                <Button type="button" variant="outline" onClick={onCreate} icon={Plus}>
                  New inward
                </Button>
              }
            />
          )
        }
        toolbar={
          <PeriodDropdown value={{ from: query.from, to: query.to }} onChange={(from, to) => setQuery({ from, to })} allowCustom />
        }
      />
    </div>
  );
}
