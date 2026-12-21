import type { GroupDetail } from "../../domain/items/groupedApi";
import type { Unit } from "../../domain/units/api";
import type { InwardPhysicalLine } from "../../lib/security/idleCheckpoint";
import type { ReceiveInwardLine } from "../types";
import { quantityForms } from "../sales/cartMath";
import { quantityPrecisionError } from "../sales/useSaleDraft";

export const dimensionsUnits = (units: Unit[]) => units.filter((unit) =>
  unit.is_active && (unit.code === "ft" || unit.code === "in" || unit.code === "mm"));

export function receiptQuantity(line: InwardPhysicalLine, group: GroupDetail | undefined, units: Unit[] | undefined) {
  if (line.groupId == null) return { error: "Select a current variation and verify the entered quantity for this older draft line." };
  const item = group?.variations.find((candidate) => candidate.id === line.itemId);
  if (!group || !item) return { error: "Variation unavailable. Select it again or remove the line." };
  if (!group.is_active || !item.is_active) return { error: "Archived variations cannot be received." };
  const sell = units?.find((unit) => unit.id === group.sell_unit_id);
  const stock = units?.find((unit) => unit.id === group.stock_unit_id);
  if (!sell || !stock) return { error: "Unit precision unavailable for this variation." };
  const sheet = group.price_basis === "sqft" && sell.code === "pc" && stock.code === "sqft";
  const measure = item.measure;
  if (!Number.isFinite(line.qty) || line.qty <= 0 || line.qty > 1_000_000_000) return { error: "Enter a positive quantity within range." };
  if (line.mode !== "pieces" && !sheet) return { error: "Choose pieces for this variation." };
  if (sheet && !(measure != null && measure > 0)) return { error: "Sheet measure unavailable. Check the variation." };

  const entered = line.mode === "sqft" ? stock : sell;
  if (!entered.is_active) return { error: "The entered unit is no longer active." };
  if (line.legacyPackageFactor != null && line.legacyPackageFactor !== 1) return { error: "Re-enter the verified loose quantity for this older draft line." };
  const precisionError = quantityPrecisionError(line.qty, entered.quantity_precision);
  if (precisionError) return { error: precisionError };
  let pieces = line.qty;
  if (line.mode === "sqft" && measure != null) {
    pieces = line.qty / measure;
    if (Math.abs(line.qty - Math.round(pieces) * measure) > 0.0005) {
      return { error: `Quantity does not match whole sheets of ${measure} sqft. Correct the quantity or vendor bill.` };
    }
    pieces = Math.round(pieces);
    if (pieces < 1) return { error: "Enter at least one whole sheet." };
  }
  if ((sheet || group.price_basis === "per_unit" || group.whole_units_only) && !Number.isInteger(pieces)) {
    return { error: "Quantity must match whole pieces. Correct the quantity or vendor bill." };
  }
  const factor = measure ?? 1;
  const basisQty = factor > 0 && Number.isFinite(factor) && Math.round(factor * 1000) / 1000 === factor
    && Math.round(pieces * 1000) / 1000 === pieces
    ? quantityForms({ measure: factor, sell_unit_code: sell.code }, pieces, sell.code).basis
    : Math.round(pieces * factor * 1000) / 1000;
  if (!(basisQty > 0 && basisQty <= 1_000_000_000) || quantityPrecisionError(basisQty, stock.quantity_precision)) {
    return { error: "Quantity cannot be stored at the variation’s stock precision." };
  }

  const dimensions = line.mode === "dimensions" ? line.dimensions : undefined;
  if (line.mode === "dimensions") {
    const actual = units?.find((unit) => unit.id === dimensions?.unit_id);
    const expected = units?.find((unit) => unit.id === item.dimensions?.unit_id);
    if (!dimensions || !(dimensions.length > 0 && dimensions.width > 0) || !actual?.is_active || !actual.factor_to_base) {
      return { error: "Enter length and width with an active dimension unit." };
    }
    if (!item.dimensions || !expected?.factor_to_base) return { error: "Variation dimensions unavailable." };
    const a = [dimensions.length, dimensions.width].sort((l, r) => l - r);
    const b = [item.dimensions.length, item.dimensions.width].sort((l, r) => l - r);
    if (a.some((side, index) => Math.abs(side * (actual.factor_to_base ?? 0) - b[index] * (expected.factor_to_base ?? 0)) > 0.0005 + 1e-12)) {
      return { error: "Dimensions do not match this variation. Correct them or create the missing size." };
    }
  }
  const wire: ReceiveInwardLine = { item_id: line.itemId, qty: line.qty, entered_unit_id: entered.id, ...(dimensions && { dimensions }) };
  return { wire, pieces, basisQty, basisCode: stock.code };
}
