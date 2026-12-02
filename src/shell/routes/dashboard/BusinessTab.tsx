import { useState } from "react";
import { ArrowDownToLine, Banknote, Users, Wallet } from "lucide-react";
import { useQuery } from "@tanstack/react-query";
import { Badge, Button, Card, Money, PeriodDropdown, periodLabel, resolvePeriod, Skeleton, SkeletonRow, TopItemsCard, TrendChartCard } from "../../../components/ui";
import {
  comparisonMetrics,
  dailySales,
  expenseSummary,
  outstandingReport,
  paymentSummary,
  purchaseSummary,
  receivableAging,
  topCustomers,
} from "../../../pos/api";
import type { ComparisonMetric } from "../../../pos/types";
import { todayLocalYyyymmdd } from "../../../lib/date";
import { useMediaQuery } from "../../../lib/hooks/useMediaQuery";
import { routes } from "../../../lib/routes";
import { useSecurity } from "../../../lib/security/state";
import { roleCanOpenHref } from "../../access";
import { DASH_QUERY_OPTS, HEADER_LINK_CLASS, QueryRegion, Row, chartRange, datesBetween, lineValue, regionState } from "./shared";
import { TopMetricsRow, type TopMetric } from "./TopMetricsRow";

function valuesByDate<T>(rows: readonly T[], dates: readonly string[], dateOf: (row: T) => string, valueOf: (row: T) => number) {
  const map = new Map<string, number>();
  for (const row of rows) map.set(dateOf(row), valueOf(row));
  return dates.map((date) => map.get(date) ?? 0);
}

function Delta({ metric, prefix = "" }: { metric: ComparisonMetric; prefix?: string }) {
  const up = metric.change_pct >= 0;
  return (
    <Badge variant={up ? "success" : "danger"} size="sm">
      {prefix}{up ? "▲" : "▼"} {Math.abs(metric.change_pct)}% vs yesterday
    </Badge>
  );
}

export function BusinessTab() {
  const role = useSecurity((s) => s.session.user?.role ?? "stocker");
  const today = todayLocalYyyymmdd();
  const [period, setPeriod] = useState({ from: today, to: today });
  const { from, to } = resolvePeriod(period);
  const label = periodLabel(period);
  const isToday = period.from === today && period.to === today;
  const chart = chartRange(period, today);

  // Keys carry the resolved range, so the Stock tab and the chart share one entry per range.
  const sales = useQuery({ queryKey: ["dashboard", "dailySales", from, to], queryFn: () => dailySales(from, to), ...DASH_QUERY_OPTS });
  const purchases = useQuery({ queryKey: ["dashboard", "purchaseSummary", from, to], queryFn: () => purchaseSummary(from, to), ...DASH_QUERY_OPTS });
  const expenses = useQuery({ queryKey: ["dashboard", "expenseSummary", from, to], queryFn: () => expenseSummary(from, to), ...DASH_QUERY_OPTS });
  const payments = useQuery({ queryKey: ["dashboard", "paymentSummary", from, to], queryFn: () => paymentSummary(from, to), ...DASH_QUERY_OPTS });
  const comp = useQuery({
    queryKey: ["dashboard", "comparisonMetrics", today],
    queryFn: () => comparisonMetrics(today),
    enabled: isToday,
    ...DASH_QUERY_OPTS,
  });
  const chartSales = useQuery({
    queryKey: ["dashboard", "dailySales", chart.from, chart.to],
    queryFn: () => dailySales(chart.from, chart.to),
    ...DASH_QUERY_OPTS,
  });
  const chartPurchases = useQuery({
    queryKey: ["dashboard", "purchaseSummary", chart.from, chart.to],
    queryFn: () => purchaseSummary(chart.from, chart.to),
    ...DASH_QUERY_OPTS,
  });
  const topCustomersQuery = useQuery({ queryKey: ["dashboard", "topCustomers", from, to], queryFn: () => topCustomers(from, to, 5), ...DASH_QUERY_OPTS });
  const outstanding = useQuery({ queryKey: ["dashboard", "outstanding"], queryFn: () => outstandingReport(), ...DASH_QUERY_OPTS });
  const aging = useQuery({ queryKey: ["dashboard", "receivableAging"], queryFn: () => receivableAging(), ...DASH_QUERY_OPTS });

  const s = sales.data;
  const margin = (s?.grand_total ?? 0) - (purchases.data?.grand_total ?? 0) - (expenses.data?.grand_total ?? 0);
  const marginPct = s && s.grand_total > 0 ? Math.round((margin / s.grand_total) * 100) : 0;
  const pay = payments.data;
  const netKhata = (pay?.received_paise ?? 0) - (pay?.paid_paise ?? 0);
  const o = outstanding.data;
  const netPosition = (o?.customer_total ?? 0) - (o?.vendor_total ?? 0);
  const a = aging.data;

  const chartDates = datesBetween(chart.from, chart.to);
  const salesByDay = valuesByDate(chartSales.data?.rows ?? [], chartDates, (r) => r.date, (r) => r.grand_total);
  const purchasesByDay = valuesByDate(chartPurchases.data?.rows ?? [], chartDates, (r) => r.date, (r) => r.total);

  const isMobile = useMediaQuery("(max-width: 767px)");
  const [showAll, setShowAll] = useState(false);
  const condensed = isMobile && !showAll;

  const metrics: TopMetric[] = [
    {
      id: "business-sales",
      label: `Sales · ${label}`,
      icon: Banknote,
      tone: "primary",
      ...regionState(sales),
      value: s ? <Money paise={s.grand_total} className="font-semibold" /> : null,
      footer: s ? (
        <div className="space-y-1 text-xs">
          <Row label="Bills" value={s.bill_count} />
          <Row label="Avg bill" value={<Money paise={s.bill_count > 0 ? Math.round(s.grand_total / s.bill_count) : 0} />} />
          {isToday && comp.data ? (
            <div className="flex flex-wrap gap-1 pt-1">
              {comp.data.sales.previous > 0 ? <Delta metric={comp.data.sales} /> : null}
              {comp.data.avg_bill_value.previous > 0 ? <Delta metric={comp.data.avg_bill_value} prefix="Avg " /> : null}
            </div>
          ) : null}
        </div>
      ) : undefined,
    },
    {
      id: "business-collections",
      // Net sales less what went on credit: the money taken at the counter.
      label: `Counter collected · ${label}`,
      icon: Wallet,
      tone: "primary",
      ...regionState(sales),
      value: s ? <Money paise={s.grand_total - s.credit_total} className="font-semibold" /> : null,
      footer: (
        <div className="space-y-1 text-xs">
          <Row label="Khata collected" value={lineValue([payments], () => <Money paise={pay?.received_paise ?? 0} />)} />
          <Row label="Paid to vendors" value={lineValue([payments], () => <Money paise={pay?.paid_paise ?? 0} />)} />
          <Row
            label="Net (khata − vendors)"
            value={lineValue([payments], () => <Money paise={netKhata} className={netKhata >= 0 ? "text-success" : undefined} />)}
          />
        </div>
      ),
    },
    {
      id: "business-costs",
      label: `Purchases · ${label}`,
      icon: ArrowDownToLine,
      tone: "info",
      ...regionState(purchases),
      value: purchases.data ? <Money paise={purchases.data.grand_total} className="font-semibold" /> : null,
      footer: (
        <div className="space-y-1 text-xs">
          <Row label="Expenses (closed days only)" value={lineValue([expenses], () => <Money paise={expenses.data?.grand_total ?? 0} />)} />
          <Row
            label="Cash margin (sales − purchases − expenses)"
            value={lineValue([sales, purchases, expenses], () => (
              <span className="inline-flex items-center gap-1.5">
                <Money paise={margin} className={margin >= 0 ? "text-success" : undefined} />
                <Badge variant={marginPct >= 0 ? "success" : "danger"} size="sm">{marginPct}%</Badge>
              </span>
            ))}
          />
        </div>
      ),
    },
    {
      id: "business-parties",
      label: "Receivable · as of now",
      icon: Users,
      tone: (o?.customer_total ?? 0) > 0 ? "destructive" : "primary",
      ...regionState(outstanding),
      value: o ? <Money paise={o.customer_total} className={`font-semibold ${o.customer_total > 0 ? "text-destructive" : ""}`} /> : null,
      footer: o ? (
        <div className="space-y-1 text-xs">
          <Row label="Payable" value={<Money paise={o.vendor_total} />} />
          <Row label="Net position" value={<Money paise={netPosition} className={netPosition > 0 ? "text-success" : undefined} />} />
        </div>
      ) : undefined,
    },
  ];

  return (
    <div className="w-full min-w-0 space-y-3">
      <div className="flex items-center justify-end gap-2">
        <PeriodDropdown value={period} onChange={(f, t) => setPeriod({ from: f, to: t })} />
      </div>

      <TopMetricsRow
        label="Business metrics"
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
        <Card size="sm" className="lg:col-span-2">
          <Card.Header>
            <h3 className="text-sm font-semibold">Sales vs Purchases — {chart.label}</h3>
          </Card.Header>
          <Card.Body>
            <QueryRegion queries={[chartSales, chartPurchases]} name="sales trend" skeleton={<Skeleton className="h-48 w-full rounded-lg" />}>
              {salesByDay.every((v) => v === 0) && purchasesByDay.every((v) => v === 0) ? (
                <p className="py-6 text-center text-xs text-muted-foreground">No sales or purchases in {chart.label}.</p>
              ) : (
                <>
                  <TrendChartCard sales={salesByDay} purchases={purchasesByDay} labels={chartDates} height={200} />
                  {salesByDay.every((v) => v === 0) ? (
                    <p className="pt-1 text-center text-xs text-muted-foreground">No sales in {chart.label} yet. Purchases only.</p>
                  ) : null}
                </>
              )}
            </QueryRegion>
          </Card.Body>
        </Card>

        <TopItemsCard
          title="Top customers"
          subtitle={label}
          columns={[{ label: "Customer" }, { label: "Bills", width: "w-12" }, { label: "Value" }]}
          items={(topCustomersQuery.data ?? []).map((c) => ({
            id: c.customer_id ?? "walk-in",
            name: c.name,
            cells: [c.bill_count, <Money key="value" paise={c.total_value} compact />],
            // Walk-in has no ledger.
            href: c.customer_id != null ? routes.customer(c.customer_id) : undefined,
          }))}
          {...regionState(topCustomersQuery)}
          badgeTone="info"
          emptyState={{
            icon: <Users />,
            title: `No sales in ${label}`,
            primary: <a href={routes.newSale} className={HEADER_LINK_CLASS}>New Sale</a>,
          }}
        />
      </section>

      <section className={`grid min-w-0 grid-cols-1 gap-3 lg:grid-cols-3 ${condensed ? "hidden" : ""}`}>
        <Card size="sm">
          <Card.Header>
            <h3 className="text-sm font-semibold">Receivable aging</h3>
            <p className="text-xs text-muted-foreground">as of now</p>
          </Card.Header>
          <Card.Body className="space-y-2 text-sm">
            <QueryRegion queries={[aging]} name="receivable aging" skeleton={<SkeletonRow count={5} />}>
              {a ? (
                <>
                  <Row label="0–30 days" value={<Money paise={a.bucket_0_30} compact />} />
                  <Row label="31–60 days" value={<Money paise={a.bucket_31_60} compact />} />
                  <Row label="61–90 days" value={<Money paise={a.bucket_61_90} compact />} />
                  <Row
                    label="90+ days"
                    value={<Money paise={a.bucket_91_plus} compact className={a.bucket_91_plus > 0 ? "text-destructive" : undefined} />}
                  />
                  <Row label="Opening balance only" value={<Money paise={a.bucket_opening} compact />} />
                </>
              ) : null}
            </QueryRegion>
          </Card.Body>
        </Card>

        <TopItemsCard
          title="Who owes us"
          subtitle="Top 5 · as of now"
          columns={[{ label: "Customer" }, { label: "Phone", width: "w-24" }, { label: "Outstanding" }]}
          items={o?.customers.slice(0, 5).map((c) => ({
            id: c.customer_id,
            name: c.name,
            cells: [c.phone || "—", <Money key="due" paise={c.outstanding} compact balance="receivable" />],
            href: routes.customer(c.customer_id),
          }))}
          {...regionState(outstanding)}
          badgeTone="danger"
          // The outstanding report is owner-only; the cashier sees this tab too.
          headerAction={roleCanOpenHref(role, routes.reports("customers")) ? <a href={routes.reports("customers")} className={HEADER_LINK_CLASS}>All</a> : undefined}
          emptyState={{ icon: <Users />, title: "Nobody owes you" }}
        />

        <TopItemsCard
          title="Whom we owe"
          subtitle="Top 5 · as of now"
          columns={[{ label: "Vendor" }, { label: "Outstanding" }]}
          items={o?.vendors.slice(0, 5).map((v) => ({
            id: v.vendor_id,
            name: v.name,
            cells: [<Money key="due" paise={v.outstanding} compact balance="payable" />],
            href: routes.vendor(v.vendor_id),
          }))}
          {...regionState(outstanding)}
          badgeTone="warning"
          headerAction={<a href={routes.vendors} className={HEADER_LINK_CLASS}>All</a>}
          emptyState={{ icon: <ArrowDownToLine />, title: "Nothing owed to vendors" }}
        />
      </section>
    </div>
  );
}
