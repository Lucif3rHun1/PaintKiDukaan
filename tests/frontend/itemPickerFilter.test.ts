// The bulk-labels item search: which fields a query is allowed to match.
import { describe, it, expect } from "vitest";
import { filterItems } from "../../src/barcodes/ItemPicker";
import type { Item } from "../../src/domain/types";

const item = (over: Partial<Item>): Item =>
  ({ id: 1, name: "Emulsion", sku_code: "SKU-1", barcode: "890111", brand_id: 1, ...over }) as Item;

const items = [
  item({ id: 1, name: "Emulsion", sku_code: "EM-1", barcode: "8901", brand_id: 1 }),
  item({ id: 2, name: "Primer", sku_code: "PR-9", barcode: "8902", brand_id: 2 }),
  item({ id: 3, name: "Thinner", sku_code: "TH-3", barcode: null, brand_id: null }),
];
const brandMap = new Map([[1, "Asian Paints"], [2, "Berger"]]);

describe("filterItems", () => {
  it("returns everything for a blank query", () => {
    expect(filterItems(items, "   ", brandMap)).toHaveLength(3);
  });

  it("matches on item name, case-insensitively", () => {
    expect(filterItems(items, "PRIM", brandMap).map((i) => i.id)).toEqual([2]);
  });

  it("matches on SKU and barcode", () => {
    expect(filterItems(items, "TH-3", brandMap).map((i) => i.id)).toEqual([3]);
    expect(filterItems(items, "8902", brandMap).map((i) => i.id)).toEqual([2]);
  });

  it("matches on brand name, which is not a field of the item itself", () => {
    expect(filterItems(items, "asian", brandMap).map((i) => i.id)).toEqual([1]);
  });

  it("finds nothing rather than throwing when an item has no barcode or brand", () => {
    expect(filterItems(items, "zzz", brandMap)).toEqual([]);
  });

  it("stops matching a brand once that brand is gone from the map", () => {
    expect(filterItems(items, "berger", new Map())).toEqual([]);
  });
});
