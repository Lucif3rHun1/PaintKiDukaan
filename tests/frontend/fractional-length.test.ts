import { describe, expect, it } from "vitest";
import type { GroupDetail, Variation } from "../../src/domain/items/groupedApi";
import type { Unit } from "../../src/domain/units/api";
import { receiptQuantity } from "../../src/pos/purchases/receiptQuantity";
import { quantityForms } from "../../src/pos/sales/cartMath";
import { variationQuantity } from "../../src/pos/sales/rates";

const metre: Unit = {
  id: 1, code: "m", label: "Metre", dimension: "length", dimension_class: "length",
  base_code: "m", factor_to_base: 1, quantity_precision: 3, is_sellable: true,
  is_purchase_packaging: false, is_active: true, is_preset: true, created_at: 0, updated_at: 0,
};
const cut: Unit = {
  ...metre, id: 2, code: "cut", label: "1.5 m cut", factor_to_base: 1.5, is_preset: false,
};
const item = {
  id: 3, group_id: 4, name: "Trim", is_active: true, sell_unit_id: cut.id, sell_unit: cut.code,
  unit_label: cut.label, stock_unit_code: metre.code, measure: 1.5,
} as Variation;
const group: GroupDetail = {
  id: item.group_id, name: item.name, brand_id: null, category_id: null, is_active: true,
  stock_unit_id: metre.id, sell_unit_id: cut.id, price_basis: "metre", whole_units_only: false,
  retail_rate_milli: null, axes: [], variations: [item],
};

// 8, 9 and 10 thousandths of a 1500 mm cut measure 12, 13.5 and 15 mm.
describe.each([
  { qty: 0.008, metres: 0.012 },
  { qty: 0.009, metres: 0.014 },
  { qty: 0.010, metres: 0.015 },
])("$qty of a 1.5 m cut", ({ qty, metres }) => {
  it("previews purchased stock in metres without changing the entered quantity", () => {
    const line = { rowId: "1", itemId: item.id, groupId: group.id, name: item.name, qty, mode: "pieces" } as const;
    expect(receiptQuantity(line, group, [metre, cut])).toMatchObject({
      wire: { item_id: item.id, qty, entered_unit_id: cut.id },
      pieces: qty, basisQty: metres, basisCode: "m",
    });
  });

  it("rounds the sale basis to the nearest millimetre, with half ties up", () => {
    const line = variationQuantity({ ...item, stock_unit_id: group.stock_unit_id, whole_units_only: group.whole_units_only });
    expect(quantityForms(line, qty, cut.code)).toEqual({ pieces: qty, basis: metres });
  });
});
