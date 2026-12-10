// Sales section of Reports: one period (kept in the hash), a totals strip with
// deltas vs the previous equal period, the day table (Enter opens that day's
// bills) and the mode / brand / customer-type cards. Each region loads and
// fails on its own.

import { useQuery } from "@tanstack/react-query";
import {
  Badge,
  Button,
  Card,
  DataList,
  DownloadMenu,
  EmptyState,
  LoadError,
  Money,
  PeriodDropdown,
  ShortcutsHint,
  Skeleton,
  TopItemsCard,
  alignClass,
  cellStyle,
  cn,
  periodLabel,
  resolvePeriod,
  type ColumnDef,
  type PeriodRange,
} from "../../components/ui";
import { dailySales, salesBreakdown } from "../api";
import type { DailySalesReport, DailySalesRow, SalesBreakdown, TopItemRow } from "../types";
import { formatDateForDisplay, formatYyyymmdd, localYyyymmdd, shiftDaysLocal, todayLocalYyyymmdd } from "../../lib/date";
import { formatQtyNumber } from "../../lib/format/qty";
import { useHashQuery } from "../../lib/hooks/useHashQuery";
import { setHash } from "../../lib/navigate";
import { routes } from "../../lib/routes";
import { useShortcut } from "../../lib/shortcuts";
import { toast } from "../../lib/feedback/toast";
import { paymentModeLabel } from "../sales/SplitPayment";
import { useSecurity } from "../../lib/security/state";
import { GroupRollup } from "./GroupRollup";

type SalesBreakdownWire = SalesBreakdown & {
  by_group?: {
    group_id: number | null; group: string; unit: string | null; total_qty: number | null;
    total_value: number; variations: TopItemRow[];
  }[];
  margin?: {
    unknown_cost_lines: number; unknown_cost_net_paise: number; known_cost_paise: number; known_cost_net_paise: number;
  };
};

const QUERY_OPTS = { refetchOnMount: "always" } as const;

/** One day of the table: modes split into the fixed columns. The totals row has `date: ""`. */
export interface DayLine {
  date: string;
  bills: number;
  cash: number;
  upi: number;
  card: number;
  other: number;
  credit: number;
  discount: number;
  total: number;
}

export function dayLine(row: DailySalesRow): DayLine {
  const line: DayLine = {
    date: row.date,
    bills: row.bill_count,
    cash: 0,
    upi: 0,
    card: 0,
    other: 0,
    credit: row.credit_total,
    discount: row.total_discount,
    total: row.grand_total,
  };
  for (const { mode, amount } of row.by_mode) {
    if (mode === "cash" || mode === "upi" || mode === "card") line[mode] += amount;
    else line.other += amount;
  }
  return line;
}

export function totalsLine(lines: DayLine[]): DayLine {
  const sum = (key: Exclude<keyof DayLine, "date">) => lines.reduce((acc, l) => acc + l[key], 0);
  return {
    date: "",
    bills: sum("bills"),
    cash: sum("cash"),
    upi: sum("upi"),
    card: sum("card"),
    other: sum("other"),
    credit: sum("credit"),
    discount: sum("discount"),
    total: sum("total"),
  };
}

/** The equal-length period just before `from..to`; null for All time. */
export function previousPeriod({ from, to }: PeriodRange): PeriodRange | null {
  if (!from || !to) return null;
  const start = new Date(`${from}T00:00:00`);
  const days = Math.round((new Date(`${to}T00:00:00`).getTime() - start.getTime()) / 86_400_000) + 1;
  const prevTo = new Date(start);
  prevTo.setDate(prevTo.getDate() - 1);
  const prevFrom = new Date(start);
  prevFrom.setDate(prevFrom.getDate() - days);
  return { from: localYyyymmdd(prevFrom), to: localYyyymmdd(prevTo) };
}

function Delta({ current, previous }: { current: number; previous: number | undefined }) {
  if (!previous || previous <= 0) return null;
  const pct = Math.round(((current - previous) / previous) * 100);
  return (
    <Badge variant={pct >= 0 ? "success" : "danger"} size="sm">
      {pct >= 0 ? "▲" : "▼"} {Math.abs(pct)}%
    </Badge>
  );
}

const avgBill = (r: DailySalesReport) => (r.bill_count > 0 ? Math.round(r.grand_total / r.bill_count) : 0);

const money = (pick: (l: DayLine) => number) => (l: DayLine) => <Money paise={pick(l)} />;

function dayColumns(withOther: boolean): ColumnDef<DayLine>[] {
  const figure = (id: string, header: string, pick: (l: DayLine) => number): ColumnDef<DayLine> => ({
    id,
    header,
    width: "7.5rem",
    align: "right",
    cell: money(pick),
  });
  return [
    {
      id: "date",
      header: "Date",
      flex: true,
      minWidth: "8rem",
      cell: (l) => (l.date ? <span className="whitespace-nowrap">{formatDateForDisplay(l.date)}</span> : "Total"),
    },
    { id: "bills", header: "Bills", width: "4.5rem", align: "right", cell: (l) => l.bills },
    figure("cash", "Cash", (l) => l.cash),
    figure("upi", "UPI", (l) => l.upi),
    figure("card", "Card", (l) => l.card),
    ...(withOther ? [figure("other", "Other", (l) => l.other)] : []),
    figure("credit", "Credit", (l) => l.credit),
    figure("discount", "Discount", (l) => l.discount),
    {
      id: "total",
      header: <span title="Net of returns; a return counts on the day it was made">Net total</span>,
      width: "8rem",
      align: "right",
      cell: (l) => <Money paise={l.total} className="font-medium" />,
    },
  ];
}

/** The day table's totals, laid out on the same column widths as its rows. */
function TotalsRow({ columns, line }: { columns: ColumnDef<DayLine>[]; line: DayLine }) {
  return (
    <div className="flex h-9 items-center rounded-lg border border-border text-sm font-medium">
      {columns.map((col) => (
        <div key={col.id} style={cellStyle(col)} className={cn("flex items-center px-3", alignClass(col.align), col.className)}>
          {col.cell(line, -1)}
        </div>
      ))}
    </div>
  );
}

export function SalesReport() {
  const owner = useSecurity((s) => s.session.user?.role === "owner");
  const [period, setPeriod] = useHashQuery({ from: shiftDaysLocal(6), to: todayLocalYyyymmdd() });
  const { from, to } = resolvePeriod(period);
  const prev = previousPeriod(period);

  const daily = useQuery({ queryKey: ["report", "daily-sales", from, to], queryFn: () => dailySales(from, to), ...QUERY_OPTS });
  const prevDaily = useQuery({
    queryKey: ["report", "daily-sales", prev?.from, prev?.to],
    queryFn: () => dailySales(prev!.from, prev!.to),
    enabled: prev !== null,
    ...QUERY_OPTS,
  });
  const breakdown = useQuery({ queryKey: ["report", "breakdown", from, to], queryFn: () => salesBreakdown(from, to), ...QUERY_OPTS });
  const salesGroups: SalesBreakdownWire | undefined = breakdown.data;

  const choose = (nextFrom: string, nextTo: string) => {
    if (nextFrom && nextTo && nextFrom > nextTo) {
      toast.warning("Start date was after end date — swapped.");
      [nextFrom, nextTo] = [nextTo, nextFrom];
    }
    setPeriod({ from: nextFrom, to: nextTo });
  };
  const today = todayLocalYyyymmdd();
  useShortcut({ key: "t", scope: "page", description: "Period: today", onMatch: () => choose(today, today) });
  useShortcut({ key: "w", scope: "page", description: "Period: last 7 days", onMatch: () => choose(shiftDaysLocal(6), today) });
  useShortcut({ key: "m", scope: "page", description: "Period: this month", onMatch: () => choose(`${today.slice(0, 8)}01`, today) });

  const report = daily.data;
  const lines = (report?.rows ?? []).map(dayLine);
  const totals = totalsLine(lines);
  const columns = dayColumns(lines.some((l) => l.other !== 0));
  const shown = periodLabel(period);

  const modeTotals = new Map<string, number>();
  for (const row of report?.rows ?? []) {
    for (const { mode, amount } of row.by_mode) modeTotals.set(mode, (modeTotals.get(mode) ?? 0) + amount);
  }
  const net = report?.grand_total ?? 0;
  const share = (paise: number) => (net > 0 ? `${Math.round((paise / net) * 100)}%` : "—");

  const pr = prevDaily.data;
  const figures = report
    ? [
        { label: "Net sales", value: <Money paise={report.grand_total} />, delta: <Delta current={report.grand_total} previous={pr?.grand_total} /> },
        { label: "Bills", value: report.bill_count, delta: <Delta current={report.bill_count} previous={pr?.bill_count} /> },
        { label: "Avg bill", value: <Money paise={avgBill(report)} />, delta: <Delta current={avgBill(report)} previous={pr && avgBill(pr)} /> },
        { label: "Discount", value: <Money paise={report.total_discount} /> },
        { label: "On credit", value: <Money paise={report.credit_total} /> },
      ]
    : [];

  return (
    <div className="space-y-4">
      <div className="flex flex-wrap items-center gap-3">
        <PeriodDropdown value={period} onChange={choose} allowCustom />
        <ShortcutsHint
          shortcuts={[
            { key: "t", label: "Today" },
            { key: "w", label: "Last 7 days" },
            { key: "m", label: "This month" },
          ]}
        />
        <DownloadMenu
          className="ml-auto"
          headers={["Date", "Bills", "Cash (₹)", "UPI (₹)", "Card (₹)", "Other (₹)", "Credit (₹)", "Discount (₹)", "Net total (₹)"]}
          numericCsvColumns={["Bills", "Cash (₹)", "UPI (₹)", "Card (₹)", "Other (₹)", "Credit (₹)", "Discount (₹)", "Net total (₹)"]}
          rows={[...lines, ...(lines.length ? [totals] : [])].map((l) => [
            l.date || "Total",
            l.bills,
            ...[l.cash, l.upi, l.card, l.other, l.credit, l.discount, l.total].map((p) => p / 100),
          ])}
          filename={`sales-report-${from}-${to}`}
          title="Sales Report"
          subtitle={`${formatDateForDisplay(from)} — ${formatDateForDisplay(to)}`}
        />
      </div>

      <Card className="p-4">
        {daily.isLoading ? (
          <Skeleton className="h-12 w-full" />
        ) : !report ? (
          <LoadError error={daily.error} title="Couldn't load sales totals" onRetry={() => void daily.refetch()} />
        ) : (
          <div className="space-y-2">
            <div className="grid grid-cols-2 gap-4 sm:grid-cols-3 xl:grid-cols-5">
              {figures.map((f) => (
                <div key={f.label} className="space-y-1">
                  <p className="text-xs text-muted-foreground">{f.label}</p>
                  <p className="text-lg font-semibold tabular-nums">{f.value}</p>
                  {prev && f.delta}
                </div>
              ))}
            </div>
            {prev &&
              (prevDaily.isError ? (
                <LoadError compact error={prevDaily.error} title="Comparison unavailable" onRetry={() => void prevDaily.refetch()} />
              ) : pr ? (
                <p className="text-xs text-muted-foreground">Changes vs {periodLabel(prev)}</p>
              ) : null)}
            {daily.isError && <LoadError compact error={daily.error} title="Couldn't refresh" onRetry={() => void daily.refetch()} />}
          </div>
        )}
      </Card>

      <DataList
        source={{ data: lines, loading: daily.isLoading, error: daily.error, refetch: () => void daily.refetch() }}
        columns={columns}
        keyExtractor={(l) => l.date}
        caption="Sales by day"
        height={Math.min(480, 40 + Math.max(lines.length, 3) * 36)}
        onRowClick={(l) => setHash(`${routes.sales}?from=${l.date}&to=${l.date}&ref=sales`)}
        emptyState={() => (
          <EmptyState
            title={period.from ? `No bills between ${formatYyyymmdd(from)} and ${formatYyyymmdd(to)}` : "No bills yet"}
            primary={
              <Button
                type="button"
                size="sm"
                variant="secondary"
                onClick={() => document.querySelector<HTMLSelectElement>('select[aria-label="Select period"]')?.focus()}
              >
                Change period
              </Button>
            }
          />
        )}
        footer={lines.length > 1 ? <TotalsRow columns={columns} line={totals} /> : null}
      />

      <div className="grid gap-4 lg:grid-cols-3">
        <TopItemsCard
          title="Payment modes"
          ranked={false}
          columns={[{ label: "Mode" }, { label: "Amount", width: "w-24" }, { label: "Share", width: "w-14" }]}
          loading={daily.isLoading}
          error={report ? undefined : daily.error}
          onRetry={() => void daily.refetch()}
          items={
            report && lines.length > 0
              ? [
                  ...[...modeTotals]
                    .sort((a, b) => b[1] - a[1])
                    .map(([mode, amount]) => ({ id: mode, name: paymentModeLabel(mode), cells: [<Money paise={amount} />, share(amount)] })),
                  { id: "credit", name: "Credit (unpaid)", cells: [<Money paise={report.credit_total} />, share(report.credit_total)] },
                  { id: "net", name: "= Net sales", cells: [<Money paise={net} className="font-medium" />, net > 0 ? "100%" : "—"] },
                ]
              : []
          }
          emptyState={{ title: `No sales in ${shown}` }}
        />
        {breakdown.isError && !breakdown.data ? (
          <LoadError
            className="lg:col-span-2"
            error={breakdown.error}
            title="Couldn't load brand and customer-type sales"
            onRetry={() => void breakdown.refetch()}
          />
        ) : (
          <>
            <TopItemsCard
              title="By brand"
              columns={[{ label: "Brand" }, { label: "Qty" }, { label: "Value", width: "w-24" }]}
              loading={breakdown.isLoading}
              items={(breakdown.data?.by_brand ?? []).map((b) => ({
                id: b.brand,
                name: b.brand,
                cells: [b.total_qty == null ? "—" : formatQtyNumber(b.total_qty), <Money paise={b.total_value} />],
              }))}
              emptyState={{ title: `No sales in ${shown}` }}
            />
            <TopItemsCard
              title="By customer type"
              columns={[{ label: "Type" }, { label: "Bills" }, { label: "Value", width: "w-24" }]}
              loading={breakdown.isLoading}
              items={(breakdown.data?.by_customer_type ?? []).map((t) => ({
                id: t.type_name,
                name: t.type_name,
                cells: [t.bill_count, <Money paise={t.total_value} />],
              }))}
              emptyState={{ title: `No sales in ${shown}` }}
            />
          </>
        )}
      </div>
      <GroupRollup
        title="Sales by group"
        subtitle="Net sales after discounts and refunds"
        valueLabel="Net sales"
        loading={breakdown.isLoading}
        error={breakdown.isError ? breakdown.error : undefined}
        onRetry={() => void breakdown.refetch()}
        groups={(salesGroups?.by_group ?? []).map((g) => ({
          id: g.group_id, name: g.group, qty: g.total_qty, unit: g.unit, value: g.total_value,
          variants: g.variations.map((v) => ({ id: v.item_id, name: v.name, qty: v.total_qty, unit: g.unit ?? "", value: v.total_value })),
        }))}
      />
      {owner && salesGroups?.margin && (
        <Card as="section" depth="flat" className="space-y-2 p-4 text-sm">
          <h3 className="font-semibold">Margin on sales with known cost</h3>
          {salesGroups.margin.known_cost_net_paise !== 0 || salesGroups.margin.known_cost_paise !== 0 || !salesGroups.margin.unknown_cost_lines
            ? <Money paise={salesGroups.margin.known_cost_net_paise - salesGroups.margin.known_cost_paise} /> : <span>Unavailable</span>}
          {salesGroups.margin.unknown_cost_lines > 0 && <p className="text-muted-foreground">
            Cost unknown on {salesGroups.margin.unknown_cost_lines} lines (<Money paise={salesGroups.margin.unknown_cost_net_paise} /> net sales). Excluded from margin.
          </p>}
        </Card>
      )}
      {breakdown.isError && breakdown.data && (
        <LoadError compact error={breakdown.error} title="Couldn't refresh brand and customer-type sales" onRetry={() => void breakdown.refetch()} />
      )}
    </div>
  );
}
