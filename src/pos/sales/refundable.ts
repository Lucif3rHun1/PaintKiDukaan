import { computeLineValue } from "../../lib/cartMath";
import { formatRupeesFromPaise } from "../../lib/money";
import type { PaymentMode, PaymentSplit, Sale, SaleReturnLine } from "../types";
import { quantityForms } from "./cartMath";
import type { SnapshotSaleItem } from "./rates";

const SCALE = 1000n;
const MAX_SAFE = BigInt(Number.MAX_SAFE_INTEGER);
export const RETURN_QTY_EPSILON = 1e-9;

function paise(value: unknown): value is number {
  return typeof value === "number" && Number.isSafeInteger(value) && value >= 0;
}

function toMilli(qty: number) {
  const milli = Math.round(qty * Number(SCALE));
  return paise(milli) && Math.abs(qty - milli / Number(SCALE)) <= RETURN_QTY_EPSILON ? BigInt(milli) : null;
}

function untouchedOriginal(item: SnapshotSaleItem, unit: string) {
  return item.measure != null && item.basis_qty != null && item.returned_basis_qty === 0
    && unit === item.unit_type && item.qty === item.piece_qty;
}

export function returnQuantityForms(item: SnapshotSaleItem, qty: number, unit: string) {
  const forms = quantityForms(item, qty, unit);
  // Match the backend's full reversal of a legacy floating-point stock movement.
  if (untouchedOriginal(item, unit) && qty === item.qty && forms.pieces === item.piece_qty
      && item.measure != null && Math.round(forms.pieces * item.measure * 1000) / 1000 === item.basis_qty) {
    return { ...forms, basis: item.basis_qty };
  }
  return forms;
}

/** What is left to return on a bill line. Formula lines take no returns (ADR-013). */
export function returnableQty(item: SnapshotSaleItem, precision: number, unit = item.unit_type): number {
  if (item.kind === "formula") return 0;
  const factor = 10 ** precision;
  const remaining = item.basis_qty != null && item.returned_basis_qty != null && !untouchedOriginal(item, unit)
    ? (item.basis_qty - item.returned_basis_qty) / (unit === item.basis_unit_code ? 1 : item.measure ?? 1)
    : item.qty - item.returned_qty;
  return Math.max(0, Math.floor((remaining + RETURN_QTY_EPSILON) * factor) / factor);
}

export function refundQuote(item: SnapshotSaleItem, qty: number, billDiscount: number, editedRate?: number, basisQty = qty) {
  const requested = toMilli(qty);
  const requestedBasis = toMilli(basisQty);
  if (requested === null || requestedBasis === null) return null;
  if (item.refund_cap_unknown) return item.basis_qty != null ? null : { rate: 0, maxRate: 0, amount: 0, exact: true };
  const sold = toMilli(item.basis_qty ?? item.qty);
  const returned = toMilli(item.returned_basis_qty ?? item.returned_qty);
  if (sold === null || sold === 0n || returned === null || returned + requestedBasis > sold) return null;

  const { refund_net_paise: net, refunded_paise: refunded } = item;
  if (paise(net) && paise(refunded)) {
    if (requested === 0n) return { rate: 0, maxRate: 0, amount: 0, exact: true };
    const remaining = BigInt(net) * (returned + requestedBasis) / sold - BigInt(refunded);
    const cap = remaining > 0n ? remaining : 0n;
    // The reference rate may round; the default whole-line amount never does.
    const nominalRate = (cap * SCALE + requested - 1n) / requested;
    const maxRate = Number(nominalRate > MAX_SAFE ? MAX_SAFE : nominalRate);
    const rate = paise(editedRate) ? Math.min(editedRate, maxRate) : maxRate;
    const editedAmount = (BigInt(rate) * requested + SCALE / 2n) / SCALE;
    return { rate, maxRate, amount: Number(rate === maxRate || editedAmount > cap ? cap : editedAmount), exact: true };
  }

  // An older backend only accepts a rate. Use it only when there is no
  // bill discount or prior refund to allocate, and don't claim paise accuracy.
  if (item.basis_qty != null || net !== undefined || refunded !== undefined || billDiscount !== 0 || returned !== 0n ||
      !paise(item.price) || !paise(item.line_discount)) return null;
  const gross = computeLineValue(item.qty, item.price, 0);
  if (!paise(gross)) return null;
  const ownNet = BigInt(Math.max(0, gross - item.line_discount));
  const cap = ownNet * requested / sold;
  // Find a whole-paise rate whose rounded legacy amount won't exceed the cap.
  let legacyRate = ownNet * SCALE / sold;
  if (requested > 0n) {
    const capRate = (cap * SCALE + SCALE / 2n - 1n) / requested;
    if (capRate < legacyRate) legacyRate = capRate;
  }
  const maxRate = Number(legacyRate > MAX_SAFE ? MAX_SAFE : legacyRate);
  const rate = paise(editedRate) ? Math.min(editedRate, maxRate) : maxRate;
  const amount = computeLineValue(qty, rate, 0);
  return paise(amount) && BigInt(amount) <= cap ? { rate, maxRate, amount, exact: false } : null;
}

/** Legacy line totals may disagree with the stored refund; never reconstruct them from the rate. */
export function savedRefundAmount({ refund_line_paise: amount }: SaleReturnLine): number | undefined {
  return paise(amount) ? amount : undefined;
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
  hasQty: boolean;
  total: number;
  splits: PaymentSplit[];
  /** What is still paid on the bill: the most that can be paid back out. */
  paid: number;
  billTotal: number;
  pinMissing: boolean;
}): string | null {
  if (!r.hasQty) return "Enter a quantity to return";
  if (![r.total, r.paid, r.billTotal, ...r.splits.map((s) => s.amount)].every(paise)) {
    return "Refund amounts are outside the supported range";
  }
  const assigned = r.splits.reduce((sum, s) => sum + s.amount, 0);
  if (!paise(assigned)) return "Refund amounts are outside the supported range";
  if (assigned < r.total) return `${formatRupeesFromPaise(r.total - assigned)} not assigned to a tender`;
  if (assigned > r.total) return `Tenders are ${formatRupeesFromPaise(assigned - r.total)} more than the refund`;
  const paidOut = r.splits.filter((s) => s.mode !== "balance").reduce((sum, s) => sum + s.amount, 0);
  if (paidOut > r.paid) return `Only ${formatRupeesFromPaise(r.paid)} is paid on this bill, so no more can be paid back`;
  if (r.total > r.billTotal) return `Refund is more than the bill total ${formatRupeesFromPaise(r.billTotal)}`;
  if (r.pinMissing) return "Enter owner PIN";
  return null;
}
