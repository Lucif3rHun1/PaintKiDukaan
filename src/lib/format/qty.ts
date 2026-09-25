/** A quantity alone: up to 3 decimals, so stored float products like 3 × 0.9
 *  read "2.7", and whole counts read "24". */
export function formatQtyNumber(qty: number): string {
  return String(Number(qty.toFixed(3)));
}

/** A quantity with its unit, e.g. "2.7 L" or "24 pcs". */
export function formatQty(qty: number, unit: string): string {
  return `${formatQtyNumber(qty)} ${unit}`;
}
