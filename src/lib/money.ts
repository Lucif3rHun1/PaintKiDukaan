const compactFormatter = new Intl.NumberFormat("en-IN", {
  notation: "compact",
  maximumFractionDigits: 1,
  style: "currency",
  currency: "INR",
});

export function formatRupeesFromPaise(paise: number): string {
  if (!Number.isFinite(paise)) return "₹0.00";
  const rupees = paise / 100;
  return `₹${rupees.toLocaleString("en-IN", { minimumFractionDigits: 2, maximumFractionDigits: 2 })}`;
}

/**
 * Strict parse. Returns `null` when the text is empty, malformed, negative, or
 * over the ₹1B cap — so callers can tell "bad input" apart from a real zero.
 */
export function tryParseRupeesToPaise(rupees: string): number | null {
  const cleaned = rupees.replace(/[₹,\s]/g, "");
  if (cleaned === "") return null;
  if (!/^\d+(\.\d*)?$|^\.\d+$/.test(cleaned)) return null;
  const num = parseFloat(cleaned);
  if (!Number.isFinite(num) || num < 0) return null;
  const paise = Math.round(num * 100);
  return paise > 100_000_000_000 ? null : paise; // ponytail: ₹1B cap (100 billion paise)
}

/** Lenient parse kept for existing callers — bad input collapses to 0. */
export function parseRupeesToPaise(rupees: string): number {
  return tryParseRupeesToPaise(rupees) ?? 0;
}

export function formatRupeesCompact(paise: number): string {
  if (!Number.isFinite(paise)) return "₹0";
  return compactFormatter.format(paise / 100);
}
