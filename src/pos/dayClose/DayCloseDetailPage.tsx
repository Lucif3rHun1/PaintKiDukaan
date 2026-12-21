// Day close detail (template B): one closed day's reconciliation, later changes, its bills and returns.

import { useMemo, useRef, useState } from "react";
import { useQuery, useQueryClient } from "@tanstack/react-query";

import {
  Alert,
  Badge,
  Button,
  Card,
  DataList,
  EmptyState,
  Field,
  InlineDialog,
  LoadError,
  Money,
  PageHeader,
  Skeleton,
  TabsLegacy,
} from "../../components/ui";
import type { SaleReturn } from "../../domain/types";
import { formatDateTimeFull, formatYyyymmdd } from "../../lib/date";
import { extractError } from "../../lib/extractError";
import { toast } from "../../lib/feedback/toast";
import { withLastQuery } from "../../lib/hooks/useHashQuery";
import { setHash } from "../../lib/navigate";
import { useServerListQuery } from "../../lib/query";
import { invalidateDashboard, invalidateList } from "../../lib/query/invalidateList";
import { routes } from "../../lib/routes";
import { useDialogWrite } from "../../lib/useWriteIntent";
import { useClaimedWrite } from "../../lib/useClaimedWrite";
import { cashSalesFor, listReturnsPaged, listSalesPaged, reopenDay } from "../api";
import { RETURN_COLUMNS } from "../sales/ReturnListPage";
import { SALE_COLUMNS } from "../sales/SalesListPage";
import type { DayClose, Sale } from "../types";
import {
  CashBreakdown,
  FigureRow,
  VarianceBadge,
  cashierName,
  laterChanges,
  useCashierNames,
  useDayCloseRows,
} from "./shared";

type Back = { label: string; href: string };

const SUMMED = [
  "opening_cash_paise",
  "cash_sales_paise",
  "card_sales_paise",
  "upi_sales_paise",
  "cash_in_paise",
  "cash_out_paise",
  "closing_cash_paise",
  "actual_cash_paise",
  "variance_paise",
] as const;

/** Shop totals: the one shop row, or the per-cashier rows older builds wrote, added up. */
function sumRows(rows: readonly DayClose[]): Record<(typeof SUMMED)[number], number> {
  const t = Object.fromEntries(SUMMED.map((k) => [k, 0])) as Record<(typeof SUMMED)[number], number>;
  for (const r of rows) for (const k of SUMMED) t[k] += r[k];
  return t;
}

export function DayCloseDetailPage({ day }: { day: string }) {
  const back = { label: "Day Close", href: withLastQuery(routes.dayClose) };
  const rows = useDayCloseRows(day);
  const title = `Day close · ${formatYyyymmdd(day)}`;

  if (rows.data && rows.data.length > 0) return <DayCloseDetail day={day} rows={rows.data} back={back} title={title} />;

  const backButton = (
    <Button type="button" variant="outline" onClick={() => setHash(back.href)}>
      Back
    </Button>
  );
  return (
    <div>
      <PageHeader back={back} title={title} />
      {rows.isPending ? (
        <div className="grid gap-4 p-4 lg:grid-cols-2" role="status" aria-label="Loading day close">
          <Skeleton variant="card" className="h-64" />
          <Skeleton variant="card" className="h-64" />
        </div>
      ) : rows.isError ? (
        <div className="space-y-3 p-4">
          <LoadError error={rows.error} title="Couldn't load this day close" onRetry={() => void rows.refetch()} />
          {backButton}
        </div>
      ) : (
        <EmptyState
          title={`${formatYyyymmdd(day)} hasn't been closed`}
          primary={
            <Button type="button" onClick={() => setHash(routes.newDayClose(day))}>
              Close this day
            </Button>
          }
          secondary={backButton}
        />
      )}
    </div>
  );
}

function DayCloseDetail({ day, rows, back, title }: { day: string; rows: DayClose[]; back: Back; title: string }) {
  const t = sumRows(rows);
  const perCashier = rows.some((r) => r.user_id !== null);
  const names = useCashierNames(rows);
  const closedAt = Math.max(...rows.map((r) => r.created_at));
  const notes = rows.map((r) => r.note?.trim()).filter(Boolean);
  const [reopening, setReopening] = useState(false);
  const write = useDialogWrite();

  // Later bills on a closed day are allowed (Q19); say when they moved the totals. Old per-cashier rows
  // stored one user's takings, so they can't be compared with today's whole-shop figures.
  const live = useQuery({
    queryKey: ["day-close", "cash", day],
    queryFn: () => cashSalesFor(day),
    enabled: !perCashier,
    staleTime: 0,
  });
  const changes = live.data
    ? laterChanges({ cash: t.cash_sales_paise, card: t.card_sales_paise, upi: t.upi_sales_paise }, live.data)
    : [];

  const [tab, setTab] = useState<"bills" | "returns">("bills");
  const filters = useMemo(() => ({ from_date: day, to_date: day }), [day]);
  const bills = useServerListQuery<Sale>({
    endpoint: "cmd_list_sales_paged",
    initialSort: { field: "created_at", dir: "desc" },
    filters: { ...filters, status: "final" },
    clientFn: listSalesPaged,
  });
  const returns = useServerListQuery<SaleReturn>({
    endpoint: "cmd_list_sale_returns_paged",
    initialSort: { field: "created_at", dir: "desc" },
    filters,
    clientFn: listReturnsPaged,
  });
  const count = (label: string, list: { isLoading: boolean; total: number }) =>
    list.isLoading ? label : `${label} (${list.total})`;

  return (
    <div className="flex min-h-0 flex-1 flex-col gap-3 overflow-auto">
      <PageHeader
        back={back}
        title={title}
        titleAddon={
          <span className="inline-flex items-center gap-2">
            <Badge variant="muted" size="sm">
              Closed
            </Badge>
            <VarianceBadge paise={t.variance_paise} />
          </span>
        }
        description={`Closed ${formatDateTimeFull(closedAt)} · ${perCashier ? "Per cashier" : "Shop"}`}
        actions={
          <Button type="button" variant="outline" onClick={() => setReopening(true)}>
            Reopen day
          </Button>
        }
      />

      <div className="space-y-4 px-4">
        {changes.length > 0 ? (
          <Alert variant="warning">Figures changed after close: {changes.join(", ")}</Alert>
        ) : live.isError ? (
          <p className="text-sm text-muted-foreground">
            Couldn't check for later changes ·{" "}
            <button type="button" className="underline" onClick={() => void live.refetch()}>
              Retry
            </button>
          </p>
        ) : null}

        <div className="grid items-start gap-4 lg:grid-cols-2">
          <Card as="section" depth="raised" className="space-y-2 bg-surface-raised p-4 text-sm">
            <h2 className="text-sm font-semibold text-foreground">Reconciliation</h2>
            <FigureRow label="Opening" value={<Money paise={t.opening_cash_paise} />} />
            <FigureRow label="+ Cash (net)" value={<Money paise={t.cash_sales_paise} />} />
            {live.data && changes.length === 0 ? <CashBreakdown summary={live.data} /> : null}
            <FigureRow label="+ Cash in" value={<Money paise={t.cash_in_paise} />} />
            <FigureRow label="− Cash out" value={<Money paise={t.cash_out_paise} />} />
            <div className="space-y-2 border-t border-border pt-2 font-medium">
              <FigureRow label="Expected" value={<Money paise={t.closing_cash_paise} />} />
              <FigureRow label="Counted" value={<Money paise={t.actual_cash_paise} />} />
              <FigureRow label="Variance" value={<VarianceBadge paise={t.variance_paise} />} />
            </div>
          </Card>

          <div className="space-y-4">
            <Card as="section" depth="flat" className="space-y-2 p-4 text-sm">
              <h2 className="text-sm font-semibold text-foreground">Collected by mode</h2>
              <FigureRow label="Cash (net)" value={<Money paise={t.cash_sales_paise} />} />
              <FigureRow label="Card" value={<Money paise={t.card_sales_paise} />} />
              <FigureRow label="UPI" value={<Money paise={t.upi_sales_paise} />} />
              <div className="border-t border-border pt-2 font-medium">
                <FigureRow
                  label="Total"
                  value={<Money paise={t.cash_sales_paise + t.card_sales_paise + t.upi_sales_paise} />}
                />
              </div>
            </Card>
            {notes.length > 0 ? (
              <Card as="section" depth="flat" className="space-y-1 p-4 text-sm">
                <h2 className="text-sm font-semibold text-foreground">Note</h2>
                {notes.map((n, i) => (
                  <p key={i} className="whitespace-pre-wrap text-foreground">
                    {n}
                  </p>
                ))}
              </Card>
            ) : null}
          </div>
        </div>

        {perCashier ? (
          <Card as="section" depth="flat" className="space-y-2 overflow-x-auto p-4">
            <h2 className="text-sm font-semibold text-foreground">Per cashier</h2>
            <table className="w-full text-sm tabular-nums">
              <thead>
                <tr className="text-xs text-muted-foreground">
                  {["Cashier", "Cash", "Card", "UPI", "In/Out", "Expected", "Counted", "Variance"].map((h, i) => (
                    <th key={h} scope="col" className={i === 0 ? "py-1 text-left font-medium" : "py-1 text-right font-medium"}>
                      {h}
                    </th>
                  ))}
                </tr>
              </thead>
              <tbody className="divide-y divide-border">
                {rows.map((r) => (
                  <tr key={r.id}>
                    <td className="py-2 pr-3">
                      {cashierName(names, r.user_id)}{" "}
                      <span className="text-xs text-muted-foreground">
                        {r.cash_sales_paise + r.card_sales_paise + r.upi_sales_paise === 0 ? "no sales" : "closed"}
                      </span>
                    </td>
                    {[r.cash_sales_paise, r.card_sales_paise, r.upi_sales_paise, r.cash_in_paise - r.cash_out_paise, r.closing_cash_paise, r.actual_cash_paise].map(
                      (paise, i) => (
                        <td key={i} className="py-2 pr-3 text-right whitespace-nowrap">
                          <Money paise={paise} />
                        </td>
                      ),
                    )}
                    <td className="py-2 pr-3 text-right whitespace-nowrap">
                      <VarianceBadge paise={r.variance_paise} />
                    </td>
                  </tr>
                ))}
              </tbody>
            </table>
          </Card>
        ) : null}
      </div>

      <section aria-label={tab === "bills" ? "Bills" : "Returns"} className="flex min-h-[20rem] flex-1 flex-col gap-2 px-4 pb-4">
        <TabsLegacy
          ariaLabel="Day records"
          items={[
            { id: "bills", label: count("Bills", bills) },
            { id: "returns", label: count("Returns", returns) },
          ]}
          value={tab}
          onChange={setTab}
        />
        {tab === "bills" ? (
          <DataList
            source={bills}
            columns={SALE_COLUMNS}
            keyExtractor={(s) => s.id}
            searchPlaceholder="Search bill no, customer, phone…"
            caption={`Bills on ${formatYyyymmdd(day)}`}
            onRowClick={(s) => setHash(routes.sale(s.id))}
            emptyMessage="No bills on this day"
            fill
          />
        ) : (
          <DataList
            source={returns}
            columns={RETURN_COLUMNS}
            keyExtractor={(r) => r.id}
            searchPlaceholder="Search return no, bill no, customer…"
            caption={`Returns on ${formatYyyymmdd(day)}`}
            onRowClick={(r) => setHash(routes.saleReturn(r.id))}
            emptyMessage="No returns on this day"
            fill
          />
        )}
      </section>

      <InlineDialog
        open={reopening}
        onClose={() => setReopening(false)}
        dismissible={!write.busy}
        title={`Reopen ${formatYyyymmdd(day)}?`}
        description="The counted figures stay in the audit log; the day can be closed again."
        size="md"
      >
        {reopening ? <ReopenForm day={day} ids={rows.map((r) => r.id)} onCancel={() => setReopening(false)} write={write} /> : null}
      </InlineDialog>
    </div>
  );
}

function ReopenForm({ day, ids, onCancel, write }: {
  day: string; ids: number[]; onCancel: () => void; write: ReturnType<typeof useDialogWrite>;
}) {
  const queryClient = useQueryClient();
  const [reason, setReason] = useState("");
  const saving = write.busy;
  const intent = useClaimedWrite(() => invalidateList(queryClient, "cmd_list_day_close_paged"), day);
  const reopened = useRef(new Set<number>());
  const [error, setError] = useState<string | null>(null);

  function reopen() {
    setError(null);
    void write.submit(async (live) => {
      try {
        for (const id of ids) {
          if (!live()) return;
          if (reopened.current.has(id)) continue;
          const result = await intent.run("cmd_admin_reopen_day", id, { id, reason: reason.trim() },
            (req, requestId) => reopenDay(req.id, req.reason, requestId));
          if (!result) return;
          reopened.current.add(id);
        }
      } finally {
        if (live()) {
          invalidateDashboard(queryClient);
          await invalidateList(queryClient, "cmd_list_day_close_paged");
        }
      }
      if (!live()) return;
      toast.success(`${formatYyyymmdd(day)} reopened`);
      setHash(routes.newDayClose(day));
    }, (e) => setError(extractError(e)));
  }

  return (
    <form
      className="space-y-4"
      onSubmit={(e) => {
        e.preventDefault();
        if (reason.trim()) void reopen();
      }}
    >
      {intent.dialog}
      <Field label="Reason" hint="Kept in the audit log">
        <textarea
          data-autofocus
          disabled={saving}
          value={reason}
          onChange={(e) => setReason(e.target.value)}
          placeholder="Why is this day being reopened?"
          className="input min-h-20 w-full resize-y"
        />
      </Field>
      {error ? (
        <Alert variant="destructive" title={reopened.current.size ? "Some rows reopened. Retry the remaining rows." : "Reopen not confirmed"}>
          {error}
        </Alert>
      ) : null}
      <div className="flex flex-wrap justify-end gap-2 border-t border-border pt-4">
        <Button type="submit" loading={saving} disabled={!reason.trim()}>
          Reopen day
        </Button>
        <Button type="button" variant="ghost" disabled={saving} onClick={onCancel}>
          Cancel
        </Button>
      </div>
    </form>
  );
}
