// Shared by the day-close list, close flow and detail pages.

import type { ReactNode } from "react";
import { useQuery } from "@tanstack/react-query";

import { Badge, Money } from "../../components/ui";
import { formatRupeesFromPaise } from "../../lib/money";
import { INLINE_ERROR_META } from "../../lib/query";
import { ipc } from "../../shell/lib/ipc";
import { listDayClosePaged } from "../api";
import type { CashSalesSummary, DayClose } from "../types";

/** A drawer within ±₹5 of expected counts as matched (Q21: fixed tolerance). */
const VARIANCE_TOLERANCE_PAISE = 500;

/** Counted minus expected, as words and a tone: never colour alone (DESIGN.md), so the words carry the tolerance too. */
export function varianceStatus(paise: number): { label: string; variant: "success" | "warning" | "danger"; within: boolean } {
  if (paise === 0) return { label: "Matched", variant: "success", within: true };
  const amount = formatRupeesFromPaise(Math.abs(paise));
  const side = paise < 0 ? "short" : "over";
  if (Math.abs(paise) <= VARIANCE_TOLERANCE_PAISE) return { label: `Matched · ${side} ${amount}`, variant: "success", within: true };
  if (paise < 0) return { label: `Short ${amount}`, variant: "danger", within: false };
  return { label: `Over ${amount}`, variant: "warning", within: false };
}

export function VarianceBadge({ paise }: { paise: number }) {
  const { label, variant } = varianceStatus(paise);
  return (
    <Badge variant={variant} size="sm">
      {label}
    </Badge>
  );
}

/**
 * The live (not reopened) close rows for one day: one shop row, or the
 * per-cashier rows older builds wrote. Keyed under the paged list so closing
 * or reopening a day refreshes it with the list.
 */
export function useDayCloseRows(day: string) {
  return useQuery({
    queryKey: ["list", "cmd_list_day_close_paged", "day", day],
    queryFn: async () => (await listDayClosePaged({ limit: 100, offset: 0, filters: { day } })).rows,
    meta: INLINE_ERROR_META,
  });
}

/** id → name for the per-cashier rows older builds wrote; only fetched when some row has one. */
export function useCashierNames(rows: readonly DayClose[] | undefined): Map<number, string> {
  const users = useQuery({
    queryKey: ["users"],
    queryFn: () => ipc.listUsers(),
    enabled: rows?.some((r) => r.user_id !== null) ?? false,
    meta: INLINE_ERROR_META,
  });
  return new Map((users.data ?? []).map((u) => [u.id, u.name]));
}

export function cashierName(names: Map<number, string>, userId: number | null): string {
  return userId === null ? "Shop" : (names.get(userId) ?? `Cashier #${userId}`);
}

/** One label/figure line of a reconciliation card. */
export function FigureRow({ label, value }: { label: string; value: ReactNode }) {
  return (
    <div className="flex items-center justify-between gap-3">
      <span className="text-muted-foreground">{label}</span>
      <span className="text-foreground tabular-nums">{value}</span>
    </div>
  );
}

/** The parts of net cash, under the "+ Cash (net)" line. */
export function CashBreakdown({ summary }: { summary: CashSalesSummary }) {
  return (
    <p className="text-right text-xs text-muted-foreground">
      sales <Money paise={summary.cash_from_sales_paise} /> · khata + <Money paise={summary.khata_cash_paise} /> ·
      refunds − <Money paise={summary.cash_refunds_paise} />
    </p>
  );
}

/**
 * Bills, returns or payments dated on a closed day after it was closed (Q19:
 * allowed) move its totals: "cash now ₹X (was ₹Y)" per mode that no longer
 * matches the stored close.
 */
export function laterChanges(
  closed: { cash: number; card: number; upi: number },
  now: CashSalesSummary,
): string[] {
  const modes: [string, number, number][] = [
    ["cash", closed.cash, now.cash_sales_paise],
    ["card", closed.card, now.card_sales_paise],
    ["UPI", closed.upi, now.upi_sales_paise],
  ];
  return modes
    .filter(([, was, is]) => was !== is)
    .map(([mode, was, is]) => `${mode} now ${formatRupeesFromPaise(is)} (was ${formatRupeesFromPaise(was)})`);
}
