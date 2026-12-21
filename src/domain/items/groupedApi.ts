import type { QueryClient } from "@tanstack/react-query";
import { invoke } from "../../lib/ipc";
import { invalidateList, invalidateStockViews } from "../../lib/query";
import type { Item } from "../types";
import type { PriceBasis } from "./groupedDraft";

export type { PriceBasis };
export type Dimensions = { length: number; width: number; unit_id: number };
export type AxisPair = [axisId: number, valueId: number];
export type AxisData = { name: string; position: number };
export type PriceData = { retail_rate_milli?: number | null; cost_rate_milli?: number | null };
export type GroupData = {
  name: string;
  brand_id: number | null;
  category_id: number | null;
  stock_unit_id: number;
  sell_unit_id: number;
  price_basis: PriceBasis;
  whole_units_only: boolean;
};
export type ItemGroup = GroupData & {
  id: number;
  is_active: boolean;
  retail_rate_milli: number | null;
  cost_rate_milli?: number;
};
export type AxisValue = { id: number; value: string; position: number; retail_rate_milli: number | null };
export type Axis = AxisData & { id: number; values: AxisValue[] };
export type Variation = Item & {
  group_id: number;
  stock_unit_code: string;
  variation_label: string;
  is_default_variation: boolean;
  dimensions: Dimensions | null;
  axis_values: AxisPair[];
  measure: number | null;
  is_unpriced: boolean;
  has_catalogue_rate: boolean;
  catalogue_rate_milli: number | null;
  rate_source: "variation" | "axis" | "group" | null;
  cost_rate_override_milli?: number;
};
export type GroupDetail = ItemGroup & { axes: Axis[]; variations: Variation[] };
export type VariationData = {
  variation_label?: string;
  axis_values?: AxisPair[];
  dimensions?: Dimensions;
  min_stock?: number;
  primary_location_id?: number | null;
  sub_location_id?: number | null;
  position?: string | null;
  label_line1?: string | null;
  label_line2?: string | null;
  quick_create?: boolean;
};
type PresetKind = "sheet_size" | "thickness" | "paint_pack" | "carton";
export type GroupTemplate = Pick<GroupData, "name" | "price_basis" | "whole_units_only"> & {
  id: number;
  code: string;
  stock_unit_id: number | null;
  sell_unit_id: number | null;
  rate_placement: "group" | "axis" | "variation";
  axes: Array<AxisData & { preset_kind: PresetKind | null }>;
};
export type UnitPreset = {
  id: number;
  kind: PresetKind;
  label: string;
  dim_length: number | null;
  dim_width: number | null;
  dim_unit_id: number | null;
};

export const GROUP_PAGE_SIZE = 100;
export const groupListKey = ["list", "list_item_groups"] as const;
export const groupDetailKey = (id: number) => ["list", "get_item_group", id] as const;
export const needsPriceKey = ["list", "cmd_list_needs_price"] as const;

export const listGroups = (include_inactive: boolean, offset: number) =>
  invoke<ItemGroup[]>("list_item_groups", { include_inactive, limit: GROUP_PAGE_SIZE, offset });
export const getGroup = (id: number) => invoke<GroupDetail>("get_item_group", { id });
export const createGroup = (data: GroupData, axes: AxisData[], default_variation?: VariationData) =>
  invoke<GroupDetail>("create_item_group", { data, axes, ...(default_variation && { default_variation }) });
export const updateGroup = (id: number, data: Partial<GroupData>) =>
  invoke<GroupDetail>("update_item_group", { id, data });
export const archiveGroup = (id: number) => invoke<void>("archive_item_group", { id });

export const createAxis = (group_id: number, data: AxisData) =>
  invoke<number>("create_item_axis", { group_id, data });
export const updateAxis = (id: number, data: AxisData) =>
  invoke<void>("update_item_axis", { id, data });
export const createAxisValue = (axis_id: number, data: { value: string; position?: number }) =>
  invoke<number>("create_item_axis_value", { axis_id, data });
export const updateAxisValue = (id: number, data: { value: string }) =>
  invoke<void>("update_item_axis_value", { id, data });

export const createVariation = (group_id: number, data: VariationData) =>
  invoke<Variation>("create_variation", { group_id, data });
export const bulkCreateVariations = (group_id: number, variations: VariationData[]) =>
  invoke<Variation[]>("create_variations_bulk", { group_id, variations });
export const updateVariation = (id: number, data: VariationData) =>
  invoke<Variation>("update_variation", { id, data });
export const archiveVariation = (id: number) => invoke<void>("archive_variation", { id });

export const setGroupPrice = (id: number, data: PriceData) =>
  invoke<GroupDetail>("set_group_price", { id, data });
export const setAxisPrice = (id: number, retail_rate_milli: number | null) =>
  invoke<void>("set_axis_value_price", { id, retail_rate_milli });
export const setVariationPrice = (id: number, data: PriceData) =>
  invoke<Variation>("set_variation_price", { id, data });
export const listNeedsPrice = (offset: number) =>
  invoke<Variation[]>("cmd_list_needs_price", { limit: GROUP_PAGE_SIZE, offset });

export const templateQuery = {
  queryKey: ["list", "list_item_group_templates"] as const,
  queryFn: () => invoke<GroupTemplate[]>("list_item_group_templates"),
};
export const presetQuery = {
  queryKey: ["list", "list_unit_presets"] as const,
  queryFn: () => invoke<UnitPreset[]>("list_unit_presets", { include_inactive: false }),
};

export function invalidateGroupedInventory(client: QueryClient) {
  return Promise.all([
    invalidateList(client, "list_item_groups"),
    invalidateList(client, "get_item_group"),
    invalidateList(client, "cmd_list_needs_price"),
    invalidateStockViews(client),
  ]);
}

export function hasGroupedProjection(item: Item): item is Variation {
  return "group_id" in item && typeof item.group_id === "number";
}

export function rateInput(rate: number | null | undefined): string {
  if (rate == null) return "";
  const digits = BigInt(rate).toString().padStart(6, "0");
  const fraction = digits.slice(-5).replace(/0+$/, "").padEnd(2, "0");
  return `${digits.slice(0, -5)}.${fraction}`;
}

export function parseRateInput(value: string): number | null {
  const text = value.trim();
  if (!text) return null;
  const match = /^(\d*)(?:\.(\d{0,5}))?$/.exec(text);
  if (!match || (!match[1] && !match[2])) {
    throw new Error("Enter a non-negative amount with up to five decimal places, or leave it blank.");
  }
  const rate = BigInt(`${match[1]}${(match[2] ?? "").padEnd(5, "0")}`);
  if (rate > 9_007_199_254_740_992n) throw new Error("Rate is out of range.");
  return Number(rate);
}
