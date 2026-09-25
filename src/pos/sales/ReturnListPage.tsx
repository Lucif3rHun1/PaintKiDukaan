// Returns list — template A: header with count, one line of period totals, then
// the returns table with search and period. Filters live in the hash query so
// Back from a return keeps them.

import { useEffect, useMemo } from "react";
import { useQuery } from "@tanstack/react-query";
import { Plus, RotateCcw } from "lucide-react";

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
import { INLINE_ERROR_META, useServerListQuery } from "../../lib/query";
import { listReturnsPaged, returnsPeriodSummary } from "../api";
import { useDraftItemCount } from "../hooks/useDraftItemCount";
import type { SaleReturn } from "../../domain/types";
import { useShortcut } from "../../lib/shortcuts";
import { useFocusShortcut } from "../../lib/shortcuts/useFocusShortcut";
import { useHashQuery } from "../../lib/hooks/useHashQuery";
import { formatDateTime, shiftDaysLocal, todayLocalYyyymmdd } from "../../lib/date";
import { setHash } from "../../lib/navigate";
import { routes } from "../../lib/routes";
import { paymentModeLabel } from "./SplitPayment";

interface Props {
  onCreate: () => void;
}

const PAGE_SIZE = 25;

const LINK =
  "block max-w-full truncate text-foreground underline-offset-2 hover:underline focus-visible:underline focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-ring focus-visible:ring-offset-2 focus-visible:ring-offset-card rounded";

export function ReturnListPage({ onCreate }: Props) {
  const [query, setQuery] = useHashQuery({
    from: shiftDaysLocal(6),
    to: todayLocalYyyymmdd(),
    q: "",
  });
  const draftItems = useDraftItemCount("return");

  const summary = useQuery({
    queryKey: ["list-metrics", "cmd_sale_returns_period_summary", query.from, query.to],
    queryFn: () => returnsPeriodSummary(query.from, query.to),
    meta: INLINE_ERROR_META,
  });

  const filters = useMemo(() => ({ from_date: query.from, to_date: query.to }), [query.from, query.to]);

  const list = useServerListQuery<SaleReturn>({
    endpoint: "cmd_list_sale_returns_paged",
    pageSize: PAGE_SIZE,
    initialSort: { field: "created_at", dir: "desc" },
    initialSearch: query.q,
    filters,
    clientFn: listReturnsPaged,
  });

  useEffect(() => {
    setQuery({ q: list.debouncedSearch });
  }, [list.debouncedSearch, setQuery]);

  const columns = useMemo<ColumnDef<SaleReturn>[]>(
    () => [
      {
        id: "date",
        header: "Date",
        width: "9rem",
        sortable: true,
        sortField: "created_at",
        cell: (r) => (
          <span className="text-foreground tabular-nums whitespace-nowrap">{formatDateTime(r.created_at)}</span>
        ),
      },
      {
        id: "no",
        header: "Return",
        width: "11rem",
        sortable: true,
        sortField: "no",
        cell: (r) => (
          <a
            href={routes.saleReturn(r.id)}
            onClick={(e) => e.stopPropagation()}
            className={`${LINK} font-mono tabular-nums whitespace-nowrap`}
            aria-label={`Open return ${r.no}`}
            title={r.no}
          >
            {r.no}
          </a>
        ),
      },
      {
        id: "bill",
        header: "Bill",
        width: "9rem",
        cell: (r) => (
          <a
            href={routes.sale(r.sale_id)}
            onClick={(e) => e.stopPropagation()}
            className={`${LINK} font-mono tabular-nums whitespace-nowrap`}
            aria-label={`Open bill ${r.sale_no}`}
            title={r.sale_no}
          >
            {r.sale_no}
          </a>
        ),
      },
      {
        id: "customer",
        header: "Customer",
        flex: true,
        minWidth: "8rem",
        cell: (r) =>
          r.customer_id !== null && r.customer_name ? (
            <span className="min-w-0">
              <a
                href={routes.customer(r.customer_id)}
                onClick={(e) => e.stopPropagation()}
                className={LINK}
                title={r.customer_name}
              >
                {r.customer_name}
              </a>
              {r.customer_phone ? (
                <span className="block text-xs text-muted-foreground tabular-nums">{r.customer_phone}</span>
              ) : null}
            </span>
          ) : (
            <span className="text-muted-foreground">Walk-in</span>
          ),
      },
      {
        id: "mode",
        header: "Refunded via",
        width: "9rem",
        cell: (r) => (
          <span className="truncate text-foreground">
            {paymentModeLabel(r.payment_modes.map((p) => p.mode).join(",")) || "—"}
          </span>
        ),
      },
      {
        id: "reason",
        header: "Reason",
        width: "12rem",
        cell: (r) =>
          r.reason ? (
            <span className="truncate text-muted-foreground" title={r.reason}>{r.reason}</span>
          ) : null,
      },
      {
        id: "refund",
        header: "Refund",
        width: "7rem",
        align: "right",
        sortable: true,
        sortField: "refund_total",
        cell: (r) => <Money paise={r.refund_total} />,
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
    description: "New return",
    onMatch: onCreate,
  });

  const sm = summary.data;

  return (
    <div className="flex min-h-0 flex-1 flex-col gap-3">
      <PageHeader
        title="Returns"
        titleAddon={list.isLoading || list.error ? null : <Badge variant="muted" size="sm">{list.total}</Badge>}
        actions={
          <>
            {draftItems > 0 && (
              <Button type="button" variant="outline" size="sm" onClick={() => setHash(`${routes.newReturn}?restore=1`)}>
                <Badge variant="warning" size="sm">Draft</Badge>
                Open ({draftItems} item{draftItems !== 1 ? "s" : ""})
              </Button>
            )}
            <Button type="button" size="sm" icon={Plus} onClick={onCreate} shortcut="F6">
              New return
            </Button>
          </>
        }
      />

      <SummaryLine
        loading={summary.isLoading}
        error={summary.error}
        onRetry={() => void summary.refetch()}
        segments={sm ? [
          { label: `Returns, ${periodLabel({ from: query.from, to: query.to })}:`, value: sm.count },
          { label: "refunded", value: <Money paise={sm.total_refund_paise} /> },
        ] : []}
      />

      <DataList
        source={list}
        columns={columns}
        keyExtractor={(r) => r.id}
        searchPlaceholder="Search return or bill no, customer, phone, reason…"
        fill
        onRowClick={(r) => setHash(routes.saleReturn(r.id))}
        emptyState={({ hasActiveFilter }) =>
          hasActiveFilter ? (
            <EmptyState
              title="No returns match"
              description="Try clearing your search."
              primary={
                <Button type="button" variant="outline" onClick={() => list.setSearch("")}>
                  Clear search
                </Button>
              }
            />
          ) : (
            <EmptyState
              icon={RotateCcw}
              title="No returns in this period"
              primary={
                <Button type="button" variant="outline" onClick={onCreate} icon={Plus}>
                  New return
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
