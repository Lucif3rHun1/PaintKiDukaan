/** A quantity with its unit: up to 3 decimals, so stored float products like
 *  3 × 0.9 read "2.7 L", and whole counts read "24 pcs". */
export function formatQty(qty: number, unit: string): string {
  return `${Number(qty.toFixed(3))} ${unit}`;
}
