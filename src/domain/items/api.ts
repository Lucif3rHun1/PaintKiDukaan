/**
 * Items domain API — typed wrapper around Tauri commands.
 * `lookup_item` returns a role-aware projection (owner/cashier/stocker).
 */
import { invoke } from "../../lib/ipc";
import { INLINE_ERROR_META } from "../../lib/query/meta";
import type {
  Brand,
  ImportResult,
  Item,
  ItemFilter,
  ItemLookup,
  ItemUpdate,
  LabelPrintRecord,
  ListPage,
  ListQuery,
  NewItem,
} from "../types";

export async function createItem(payload: NewItem): Promise<Item> {
  return invoke<Item>("create_item", { payload });
}

export async function listItemsPaged(query: ListQuery): Promise<ListPage<Item>> {
  return invoke<ListPage<Item>>("cmd_list_items_paged", { query });
}

export interface StockHealthSummary {
  total_active_items: number;
  healthy_count: number;
  low_count: number;
  zero_count: number;
  negative_count: number;
  retail_value_paise: number;
}

export async function listStockHealthSummary(): Promise<StockHealthSummary> {
  return invoke<StockHealthSummary>("cmd_stock_health_summary");
}

export async function updateItem(
  id: number,
  patch: ItemUpdate,
): Promise<Item> {
  return invoke<Item>("update_item", { id, patch });
}

export async function listItems(filter: ItemFilter = {}): Promise<Item[]> {
  return invoke<Item[]>("list_items", { filter });
}

export async function getItem(id: number): Promise<Item | null> {
  return invoke<Item | null>("get_item", { id });
}

export interface ItemLedgerRow {
  id: number;
  created_at: number;
  location_id: number;
  location_name: string | null;
  kind: string;                 // sale | purchase | return | adjustment | …
  qty: number;                  // signed: + in, − out
  ref_kind: string | null;
  ref_id: number | null;
  ref_no: string | null;
  party_name: string | null;    // null for a stocker
  note: string | null;
  user_name: string | null;
  balance_after: number;        // on hand in the filtered scope after this row
}

interface LocationQty {
  location_id: number;
  location_name: string;
  qty: number;
}

interface ItemLedgerPage {
  rows: ItemLedgerRow[];
  total: number;
  balances: LocationQty[];      // every location, whatever the filter
}

export const ITEM_LEDGER_PAGE = 50;

/** Newest first; `page` is 0-based. The detail page and the adjust dialog share this cache entry. */
export function itemLedgerQuery(itemId: number, locationId: number | null, page = 0) {
  return {
    queryKey: ["item-ledger", itemId, locationId, page],
    queryFn: () =>
      invoke<ItemLedgerPage>("cmd_item_ledger_paged", {
        item_id: itemId,
        location_id: locationId,
        limit: ITEM_LEDGER_PAGE,
        offset: page * ITEM_LEDGER_PAGE,
      }),
    meta: INLINE_ERROR_META,
  };
}

export async function lookupItem(code: string): Promise<ItemLookup | null> {
  return invoke<ItemLookup | null>("lookup_item", { code });
}

export async function listBrands(): Promise<Brand[]> {
  return invoke<Brand[]>("list_brands");
}

export async function listBrandsPaged(query: ListQuery): Promise<ListPage<Brand>> {
  return invoke<ListPage<Brand>>("cmd_list_brands_paged", { query });
}

export async function createBrand(name: string, codePrefix: string): Promise<Brand> {
  return invoke<Brand>("create_brand", { prefix: codePrefix, name });
}

export async function deactivateBrand(id: number): Promise<void> {
  return invoke<void>("deactivate_brand", { id });
}

export async function updateBrandCodePrefix(
  id: number,
  codePrefix: string,
): Promise<Brand> {
  return invoke<Brand>("update_brand_code_prefix", { code_prefix: codePrefix, id });
}

export async function previewNextBarcode(
  brandId: number | null,
  itemName: string,
): Promise<string> {
  return invoke<string>("preview_next_barcode", { brand_id: brandId, item_name: itemName });
}

export async function recordLabelPrint(payload: {
  itemId: number;
  barcode: string;
  qty: number;
  format: string;
  line1?: string | null;
  line2?: string | null;
  tsplConfig?: string | null;
  printer?: string | null;
  labelSize?: string | null;
  labelsPerRow?: number | null;
}): Promise<number> {
  return invoke<number>("record_label_print", {
    item_id: payload.itemId,
    barcode: payload.barcode,
    qty: payload.qty,
    format: payload.format,
    line1: payload.line1 ?? null,
    line2: payload.line2 ?? null,
    tspl_config: payload.tsplConfig ?? null,
    printer: payload.printer ?? null,
    label_size: payload.labelSize ?? null,
    labels_per_row: payload.labelsPerRow ?? null,
  });
}

export async function listLabelPrints(args: {
  itemId?: number | null;
  limit?: number | null;
} = {}): Promise<LabelPrintRecord[]> {
  const snake: Record<string, unknown> = {};
  if (args.itemId !== undefined && args.itemId !== null) snake.item_id = args.itemId;
  if (args.limit !== undefined && args.limit !== null) snake.limit = args.limit;
  return invoke<LabelPrintRecord[]>("list_label_prints", snake);
}

export async function getSetting(key: string): Promise<string> {
  return invoke<string>("get_setting", { key });
}

export async function adjustStock(payload: {
  itemId: number;
  qty: number;
  locationId: number;
  notes?: string | null;
}): Promise<{ new_qty: number }> {
  return invoke<{ new_qty: number }>("cmd_adjust_stock", {
    req: {
      item_id: payload.itemId,
      qty: payload.qty,
      location_id: payload.locationId,
      notes: payload.notes ?? null,
    },
  });
}

export async function importItemsCsv(csvData: string): Promise<ImportResult> {
  return invoke<ImportResult>("cmd_import_items_csv", { csv_data: csvData });
}

export async function normalizeItemNames(): Promise<{ updated: number }> {
  return invoke<{ updated: number }>("normalize_item_names");
}
