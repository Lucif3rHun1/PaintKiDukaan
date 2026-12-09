import { useQuery } from "@tanstack/react-query";
import { Banknote } from "lucide-react";
import { useEffect, useState } from "react";
import { EmptyState, MetricCard, Money, Section, Skeleton } from "../../../components/ui";
import { todayLocalYyyymmdd } from "../../../lib/date";
import { salesPeriodSummary } from "../../../pos/api";
import { DASH_QUERY_OPTS, QueryRegion, Row } from "./shared";

export function CashierTodayTab() {
  const [today, setToday] = useState(todayLocalYyyymmdd);
  useEffect(() => {
    const midnight = new Date();
    midnight.setHours(24, 0, 0, 0);
    const rollover = window.setTimeout(() => setToday(todayLocalYyyymmdd()), midnight.getTime() - Date.now());
    return () => window.clearTimeout(rollover);
  }, [today]);

  const sales = useQuery({
    queryKey: ["dashboard", "cashierSalesToday", today],
    queryFn: () => salesPeriodSummary(today, today),
    ...DASH_QUERY_OPTS,
  });

  return (
    <Section title="Today's sales" description="Final bills only. Returns are not deducted." className="min-w-0 max-w-md">
      <QueryRegion
        queries={[sales]}
        name="today's sales"
        skeleton={
          <div role="status">
            <span className="sr-only">Loading today's sales</span>
            <Skeleton variant="card" />
          </div>
        }
      >
        {sales.data && (sales.data.count > 0 ? (
          <MetricCard
            icon={Banknote}
            label="Final bill total"
            neutralValue
            footer={
              <div className="space-y-1 text-xs">
                <Row label="Bills" value={sales.data.count} />
                <Row label="Avg bill" value={<Money paise={sales.data.avg_paise} className="break-all" />} />
              </div>
            }
          >
            <Money paise={sales.data.total_paise} className="break-all" />
          </MetricCard>
        ) : <EmptyState title="No final bills today" />)}
      </QueryRegion>
    </Section>
  );
}
