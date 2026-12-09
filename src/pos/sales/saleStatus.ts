// Single source of truth for sale-status classification. Used by the list
// row badge AND the detail-page header badge so they always agree.

import type { Sale } from "../types";
import { saleNetTotal, type SaleTotals } from "./rates";

export const KIND_LABEL: Record<Sale["status"], string> = { final: "Bill", fbill: "FBill", quotation: "Quotation", held: "Held" };

export type SaleStatusVariant = "success" | "info" | "warning" | "danger" | "muted";

export interface SaleStatus {
  /** Short label for the badge, e.g. "Final", "Due", "Partial", "Quotation". */
  text: string;
  /** Badge variant (color). */
  variant: SaleStatusVariant;
}

/**
 * Compute the badge status for a sale.
 *
 * Rules:
 *  - "quotation"               → "Quotation" (info)
 *  - "held"                    → "Held" (warning)
 *  - final + balance <= 0      → "Paid"         (success)
 *  - final + 0 < paid < total  → "Partial"      (warning)
 *  - final + paid === 0       → "Due"          (danger)
 */
export function saleStatus(s: Pick<SaleTotals, "status" | "total" | "effective_paid" | "refund_total_paise" | "net_total_paise">): SaleStatus {
  if (s.status === "quotation") {
    return { text: "Quotation", variant: "info" };
  }
  if (s.status === "fbill") {
    return { text: "FBill", variant: "info" };
  }
  if (s.status === "held") {
    return { text: "Held", variant: "warning" };
  }
  const balance = saleNetTotal(s) - s.effective_paid;
  if (balance <= 0) {
    return { text: "Paid", variant: "success" };
  }
  if (s.effective_paid > 0) {
    return { text: "Partial", variant: "warning" };
  }
  return { text: "Due", variant: "danger" };
}
