// Day close history (template A): today's status strip over every close.

import { useEffect, useMemo } from "react";
import { useQuery } from "@tanstack/react-query";
import { ClipboardCheck, Plus } from "lucide-react";

import {
  Alert,
  Badge,
  Button,
  DataList,
  EmptyState,
  Money,
  PageHeader,
  Skeleton,
  type ColumnDef,
} from "../../components/ui";
import { formatDateTime, formatYyyymmdd, todayLocalYyyymmdd } from "../../lib/date";
import { useHashQuery } from "../../lib/hooks/useHashQuery";
import { setHash } from "../../lib/navigate";
import { INLINE_ERROR_META, useServerListQuery } from "../../lib/query";
import { routes } from "../../lib/routes";
import { useShortcut } from "../../lib/shortcuts";
import { useFocusShortcut } from "../../lib/shortcuts/useFocusShortcut";
import { backupGateCheck, listDayClose, listDayClosePaged } from "../api";
import type { DayClose } from "../types";
import { VarianceBadge, cashierName, useCashierNames } from "./shared";

export function DayCloseListPage() {
  const today = todayLocalYyyymmdd();
  const [query, setQuery] = useHashQuery({ q: "" });

  const latest = useQuery({
    queryKey: ["list", "cmd_list_day_close_paged", "latest"],
    queryFn: async () => (await listDayClose(1))[0] ?? null,
    meta: INLINE_ERROR_META,
  });
  const gate = useQuery({ queryKey: ["day-close", "backup-gate"], queryFn: backupGateCheck, meta: INLINE_ERROR_META });

  const list = useServerListQuery<DayClose>({
    endpoint: "cmd_list_day_close_paged",
    pageSize: 25,
    initialSort: { field: "day", dir: "desc" },
    initialSearch: query.q,
    clientFn: listDayClosePaged,
  });
  useEffect(() => setQuery({ q: list.debouncedSearch }), [list.debouncedSearch, setQuery]);
  const names = useCashierNames(list.rows);

  const closedToday = latest.data?.day === today;
  const onCreate = () => setHash(routes.newDayClose());

  useFocusShortcut({ key: "F2", selector: '[data-shortcut="search"]', description: "Focus search" });
  useShortcut({
    key: "F5",
    scope: "page",
    description: "Refresh list",
    onMatch: () => {
      void list.refetch();
      void latest.refetch();
    },
  });
  useShortcut({ key: "F6", scope: "page", description: "Close a day", onMatch: onCreate });

  const columns = useMemo<ColumnDef<DayClose>[]>(
    () => [
      {
        id: "day",
        header: "Date",
        width: "11rem",
        sortable: true,
        sortField: "day",
        cell: (d) => (
          <span className="whitespace-nowrap">
            {formatYyyymmdd(d.day)}
            {d.user_id !== null ? <span className="text-muted-foreground"> · {cashierName(names, d.user_id)}</span> : null}
          </span>
        ),
      },
      {
        id: "cash",
        header: <span title="Net cash: sales + khata cash − cash refunds">Cash*</span>,
        width: "7rem",
        align: "right",
        cell: (d) => <Money paise={d.cash_sales_paise} />,
      },
      { id: "card", header: "Card", width: "7rem", align: "right", cell: (d) => <Money paise={d.card_sales_paise} /> },
      { id: "upi", header: "UPI", width: "7rem", align: "right", cell: (d) => <Money paise={d.upi_sales_paise} /> },
      {
        id: "expected",
        header: "Expected",
        width: "8rem",
        align: "right",
        sortable: true,
        sortField: "closing_cash_paise",
        cell: (d) => <Money paise={d.closing_cash_paise} />,
      },
      { id: "counted", header: "Counted", width: "8rem", align: "right", cell: (d) => <Money paise={d.actual_cash_paise} /> },
      {
        id: "variance",
        header: "Variance",
        width: "8rem",
        sortable: true,
        sortField: "variance_paise",
        cell: (d) => <VarianceBadge paise={d.variance_paise} />,
      },
      {
        id: "note",
        header: "Note",
        flex: true,
        minWidth: "10rem",
        cell: (d) => (
          <span className="block truncate text-muted-foreground" title={d.note ?? undefined}>
            {d.note}
          </span>
        ),
      },
    ],
    [names],
  );

  return (
    <div className="flex min-h-0 flex-1 flex-col gap-3">
      <PageHeader
        title="Day Close"
        description="Cash reconciliation history. Open a day to see its sales and count."
        titleAddon={list.isLoading || list.error ? null : <Badge variant="muted" size="sm">{list.total}</Badge>}
        actions={
          <Button type="button" size="sm" icon={Plus} onClick={onCreate} shortcut="F6">
            Close Day
          </Button>
        }
      />

      {gate.data?.needs_prompt ? (
        <Alert variant="warning">
          Backup overdue{gate.data.age_hours !== null ? ` (${Math.round(gate.data.age_hours)} h)` : ""}: Close Day will offer
          “Back up &amp; close”.
        </Alert>
      ) : gate.isError ? (
        <p className="text-xs text-muted-foreground">Couldn’t check backup age.</p>
      ) : null}

      <div className="flex min-h-9 flex-wrap items-center gap-x-3 gap-y-1 text-sm" aria-live="polite">
        <span className="font-medium text-foreground">Today</span>
        {latest.isPending ? (
          <Skeleton className="h-5 w-72" />
        ) : latest.isError ? (
          <span className="text-muted-foreground">
            Couldn’t load today’s status ·{" "}
            <button type="button" className="underline" onClick={() => void latest.refetch()}>
              Retry
            </button>
          </span>
        ) : closedToday && latest.data ? (
          <>
            <span className="text-muted-foreground">Closed {formatDateTime(latest.data.created_at)}</span>
            <span>
              Expected <Money paise={latest.data.closing_cash_paise} />
            </span>
            <span>
              Counted <Money paise={latest.data.actual_cash_paise} />
            </span>
            <VarianceBadge paise={latest.data.variance_paise} />
            <Button type="button" size="xs" variant="outline" onClick={() => setHash(routes.dayCloseDay(today))}>
              Open
            </Button>
            <Button type="button" size="xs" variant="outline" onClick={onCreate}>
              Close another day
            </Button>
          </>
        ) : (
          <>
            <span className="text-muted-foreground">
              Not closed{latest.data ? ` · last close ${formatYyyymmdd(latest.data.day)}` : ""}
            </span>
            <Button type="button" size="xs" onClick={onCreate}>
              Close Day
            </Button>
          </>
        )}
      </div>

      <DataList
        source={list}
        columns={columns}
        keyExtractor={(d) => d.id}
        searchPlaceholder="Search date (2026-09) or note…"
        fill
        onRowClick={(d) => setHash(routes.dayCloseDay(d.day))}
        emptyState={({ hasActiveFilter }) =>
          hasActiveFilter ? (
            <EmptyState
              title="No closes match"
              description="Try clearing your search."
              primary={
                <Button type="button" variant="outline" onClick={() => list.setSearch("")}>
                  Clear search
                </Button>
              }
            />
          ) : (
            <EmptyState
              icon={ClipboardCheck}
              title="No days closed yet"
              description="Count the drawer at the end of the day to start the history."
              primary={
                <Button type="button" icon={Plus} onClick={onCreate}>
                  Close Day
                </Button>
              }
            />
          )
        }
      />
    </div>
  );
}
