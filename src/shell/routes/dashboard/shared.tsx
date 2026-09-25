import { type ReactNode } from "react";

import { LoadError, Skeleton, SkeletonRow, periodLabel, type PeriodRange } from "../../../components/ui";
import { localYyyymmdd, shiftDaysLocal } from "../../../lib/date";
import { INLINE_ERROR_META } from "../../../lib/query";
import type { DailySalesRow } from "../../../pos/types";

/** A card header's "All" / "View all" link. */
export const HEADER_LINK_CLASS = "text-xs font-medium text-primary hover:underline";

/** Every dashboard query: refreshed every 32s, errors shown in the card. */
export const DASH_QUERY_OPTS = { refetchInterval: 32_000, meta: INLINE_ERROR_META };

export function Row({ label, value }: { label: ReactNode; value: ReactNode }) {
  return (
    <div className="flex items-center justify-between gap-3">
      <span className="text-muted-foreground">{label}</span>
      <span className="font-medium tabular-nums">{value}</span>
    </div>
  );
}

interface RegionQuery {
  isLoading: boolean;
  error: unknown;
  data: unknown;
  refetch: () => unknown;
}

/** loading / error / onRetry for a region fed by `queries`: any failed input fails the region. */
export function regionState(...queries: RegionQuery[]) {
  return {
    loading: queries.some((q) => q.isLoading),
    error: queries.find((q) => q.error)?.error,
    onRetry: () => queries.forEach((q) => void q.refetch()),
  };
}

/** Loading, then error with Retry, then `children`. Cached content stays, with a "Couldn't refresh" note. */
export function QueryRegion({
  queries,
  name,
  skeleton = <SkeletonRow count={3} />,
  children,
}: {
  queries: RegionQuery[];
  name: string;
  skeleton?: ReactNode;
  children: ReactNode;
}) {
  const { loading, error, onRetry } = regionState(...queries);
  if (loading) return skeleton;
  if (error && queries.some((q) => q.data === undefined)) {
    return <LoadError compact error={error} title={`Couldn't load ${name}`} onRetry={onRetry} className="justify-center py-6" />;
  }
  return (
    <>
      {children}
      {error ? <LoadError compact error={error} title="Couldn't refresh" onRetry={onRetry} className="pt-1" /> : null}
    </>
  );
}

/** A KPI footer figure fed by its own queries: a failed input shows "—" and Retry on this line only. */
export function lineValue(queries: RegionQuery[], render: () => ReactNode): ReactNode {
  const { loading, error, onRetry } = regionState(...queries);
  if (loading) return <Skeleton className="h-3.5 w-14" />;
  if (queries.some((q) => q.data === undefined)) {
    return error ? (
      <span>
        —{" "}
        <button type="button" onClick={onRetry} className="text-xs font-normal text-destructive hover:underline">
          Retry
        </button>
      </span>
    ) : (
      "—"
    );
  }
  return render();
}

/** The chart's days: the period itself, except Today widens to the last 7 days and All time shows the last 30. */
export function chartRange(period: PeriodRange, today: string): PeriodRange & { label: string } {
  if (period.from === today && period.to === today) return { from: shiftDaysLocal(6), to: today, label: "last 7 days" };
  if (!period.from && !period.to) return { from: shiftDaysLocal(29), to: today, label: "last 30 days" };
  return { ...period, label: periodLabel(period) };
}

/** Every local calendar day from `from` to `to`, inclusive, as YYYY-MM-DD. */
export function datesBetween(from: string, to: string): string[] {
  const [y, m, d] = from.split("-").map(Number);
  const dates: string[] = [];
  for (const day = new Date(y, m - 1, d); ; day.setDate(day.getDate() + 1)) {
    const ymd = localYyyymmdd(day);
    if (ymd > to) return dates;
    dates.push(ymd);
  }
}

/** Money taken at the counter: every bill payment mode except "balance", which goes on the customer's khata. */
export function counterCollected(rows: readonly DailySalesRow[]): number {
  return rows.reduce((sum, row) => sum + row.by_mode.reduce((s, m) => (m.mode === "balance" ? s : s + m.amount), 0), 0);
}

/** Reorder order: negative stock, then out of stock, then the lowest quantity against its minimum. */
export function sortReorder<T extends { current_qty: number; min_stock: number }>(items: readonly T[]): T[] {
  const rank = (i: T) => (i.current_qty < 0 ? 0 : i.current_qty === 0 ? 1 : 2);
  const ratio = (i: T) => (i.min_stock > 0 ? i.current_qty / i.min_stock : i.current_qty);
  return [...items].sort((a, b) => rank(a) - rank(b) || ratio(a) - ratio(b));
}
