import { computeLineValue } from "../../lib/cartMath";
import type { SaleCartLine, SaleLineSnapshot, SaleQuantity } from "./rates";

const SCALE = 1000n;
const PAISA = SCALE * SCALE;

const milliQty = (qty: number) => BigInt(Math.round(qty * Number(SCALE)));
const rounded = (n: bigint, d: bigint) => (n + d / 2n) / d;

export function quantityForms(line: SaleQuantity, qty: number, unit: string) {
  if (line.measure == null || line.measure <= 0) return { pieces: qty, basis: qty };
  const measure = milliQty(line.measure);
  const entered = milliQty(qty);
  if (unit === line.basis_unit_code && unit !== line.sell_unit_code) {
    const pieces = rounded(entered * (line.whole_units_only ? 1n : SCALE), measure);
    return { pieces: Number(pieces) / (line.whole_units_only ? 1 : Number(SCALE)), basis: qty };
  }
  return { pieces: qty, basis: Number(rounded(entered * measure, SCALE)) / Number(SCALE) };
}

export function wholeQuantityError(line: SaleQuantity, qty: number, unit: string) {
  if (!line.whole_units_only || !(qty > 0)) return null;
  if (line.measure != null && unit === line.basis_unit_code && unit !== line.sell_unit_code) {
    return milliQty(qty) % milliQty(line.measure) !== 0n
      ? `Enter a whole number of pieces (${line.measure} ${unit} each).` : null;
  }
  return Number.isInteger(qty) ? null : "Quantity must be a whole number.";
}

export function cartLineGross(line: SaleCartLine) {
  if (line.rate_milli_paise == null) return line.require_resolved_rate ? 0 : computeLineValue(line.qty, line.price, 0);
  const { pieces, basis } = quantityForms(line, line.qty, line.unit_type);
  return Number(rounded(milliQty(line.rate_basis === "per_piece" ? pieces : basis) * BigInt(line.rate_milli_paise), PAISA));
}

export function cartLineSubtotal(line: SaleCartLine) {
  return Math.max(0, cartLineGross(line) - line.line_discount);
}

export function convertedRate(milli: number, measure: number, fromPiece: boolean) {
  const rate = BigInt(milli);
  const factor = milliQty(measure);
  const [n, d] = fromPiece ? [rate * SCALE, factor] : [rate * factor, SCALE];
  return { milli: Number(rounded(n, d)), approximate: n % d !== 0n };
}

export function storedLineSubtotal(line: SaleLineSnapshot & { qty: number; price: number; line_discount: number }) {
  if (line.gross_paise != null) return Math.max(0, line.gross_paise - (line.line_discount_paise ?? line.line_discount));
  return computeLineValue(line.qty, line.price, line.line_discount);
}
