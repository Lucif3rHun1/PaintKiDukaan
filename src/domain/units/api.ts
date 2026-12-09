import { invoke } from "../../lib/ipc";
import type { ItemPurchasePackaging } from "../types";

export type DimensionClass = "count" | "length" | "area" | "volume" | "mass";

export interface UnitData {
  code: string;
  label: string;
  dimension_class: DimensionClass;
  base_code: string | null;
  factor_to_base: number | null;
  quantity_precision: 0 | 3;
  is_sellable: boolean;
  is_purchase_packaging?: boolean;
  is_active?: boolean;
}

export interface Unit extends UnitData {
  id: number;
  dimension: DimensionClass;
  is_purchase_packaging: boolean;
  is_active: boolean;
  is_preset: boolean;
  created_at: number;
  updated_at: number;
}

function isUnit(value: unknown): value is Unit {
  if (typeof value !== "object" || value === null) return false;
  const unit = value as Record<string, unknown>;
  const dimension = unit.dimension_class;
  return Number.isSafeInteger(unit.id)
    && typeof unit.code === "string" && unit.code.trim() !== ""
    && typeof unit.label === "string" && unit.label.trim() !== ""
    && (dimension === "count" || dimension === "length" || dimension === "area" || dimension === "volume" || dimension === "mass")
    && unit.dimension === dimension
    && (unit.quantity_precision === 0 || unit.quantity_precision === 3)
    && typeof unit.is_sellable === "boolean"
    && typeof unit.is_purchase_packaging === "boolean"
    && typeof unit.is_active === "boolean"
    && typeof unit.is_preset === "boolean"
    && Number.isSafeInteger(unit.created_at) && Number.isSafeInteger(unit.updated_at)
    && (unit.is_purchase_packaging
      ? dimension === "count" && unit.base_code === null && unit.factor_to_base === null
        && unit.quantity_precision === 0 && !unit.is_sellable
      : typeof unit.base_code === "string" && unit.base_code.trim() !== ""
        && typeof unit.factor_to_base === "number" && Number.isFinite(unit.factor_to_base) && unit.factor_to_base > 0);
}

export async function listUnits(includeInactive = false): Promise<Unit[]> {
  const units = await invoke<unknown>("list_units", { include_inactive: includeInactive });
  if (!Array.isArray(units) || !units.every(isUnit)) {
    throw new Error("Invalid unit registry response.");
  }
  return units;
}

// Use the existing unit invalidation prefix until the legacy picker queries migrate.
export const unitRegistryQuery = {
  queryKey: ["sale-units", "registry"] as const,
  queryFn: () => listUnits(true),
};

export function createUnit(data: UnitData): Promise<Unit> {
  return invoke<Unit>("create_unit", { data });
}

export function updateUnit(id: number, data: UnitData): Promise<Unit> {
  return invoke<Unit>("update_unit", { id, data });
}

export function deactivateUnit(id: number): Promise<void> {
  return invoke<void>("deactivate_unit", { id });
}

export async function listSaleUnits(includeInactive = false): Promise<Unit[]> {
  return (await listUnits(includeInactive)).filter((unit) => unit.is_sellable);
}

export async function listPurchaseUnits(includeInactive = false): Promise<Unit[]> {
  return (await listUnits(includeInactive)).filter((unit) => unit.is_purchase_packaging);
}

export interface ItemPackaging extends ItemPurchasePackaging {
  basis_qty_per_package: number;
}

export function getItemPackaging(itemId: number): Promise<ItemPackaging[]> {
  return invoke<ItemPackaging[]>("get_item_packaging", { item_id: itemId });
}

export function setItemPackaging(
  itemId: number,
  purchaseUnitId: number,
  basisQtyPerPackage: number,
): Promise<void> {
  return invoke<void>("set_item_packaging", {
    item_id: itemId,
    purchase_unit_id: purchaseUnitId,
    qty: basisQtyPerPackage,
  });
}
