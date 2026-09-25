import { computeLineValue } from "../../lib/cartMath";
import { formatRupeesFromPaise } from "../../lib/money";
import type { PaymentMode, PaymentSplit, Sale, SaleItem } from "../types";

/** What is left to return on a bill line. Formula lines take no returns (ADR-013). */
export function returnableQty(item: SaleItem): number {
  if (item.kind === "formula") return 0;
  return Math.max(0, Math.round((item.qty - item.returned_qty) * 1000) / 1000);
}

/**
 * The most a return may refund per unit: the line's value after its own
 * discount, per unit, in whole paise. Rounding down keeps qty × rate within
 * the backend's per-line cap.
 */
export function netUnitRate(item: SaleItem): number {
  return item.qty > 0 ? Math.floor(computeLineValue(item.qty, item.price, item.line_discount) / item.qty) : 0;
}

/**
 * The tenders filled in for the cashier: `mode` up to what is still paid on
 * the bill, and the rest against the customer's Dues. A walk-in bill has no
 * Dues, so any rest stays unassigned and blocks the save.
 */
export function autoRefundSplits(
  total: number,
  sale: Pick<Sale, "paid_amount" | "customer_id">,
  mode: Exclude<PaymentMode, "balance">,
): PaymentSplit[] {
  if (total <= 0) return [];
  const paidOut = Math.min(total, Math.max(0, sale.paid_amount));
  const splits: PaymentSplit[] = paidOut > 0 ? [{ mode, amount: paidOut }] : [];
  if (total > paidOut && sale.customer_id != null) splits.push({ mode: "balance", amount: total - paidOut });
  return splits;
}

/** Why the return can't be saved yet, in the order the cashier fixes things; null when it can. */
export function returnBlockReason(r: {
  total: number;
  splits: PaymentSplit[];
  /** What is still paid on the bill: the most that can be paid back out. */
  paid: number;
  billTotal: number;
  pinMissing: boolean;
}): string | null {
  if (r.total <= 0) return "Enter a quantity to return";
  const assigned = r.splits.reduce((sum, s) => sum + s.amount, 0);
  if (assigned < r.total) return `${formatRupeesFromPaise(r.total - assigned)} not assigned to a tender`;
  if (assigned > r.total) return `Tenders are ${formatRupeesFromPaise(assigned - r.total)} more than the refund`;
  const paidOut = r.splits.filter((s) => s.mode !== "balance").reduce((sum, s) => sum + s.amount, 0);
  if (paidOut > r.paid) return `Only ${formatRupeesFromPaise(r.paid)} is paid on this bill, so no more can be paid back`;
  if (r.total > r.billTotal) return `Refund is more than the bill total ${formatRupeesFromPaise(r.billTotal)}`;
  if (r.pinMissing) return "Enter owner PIN";
  return null;
}
