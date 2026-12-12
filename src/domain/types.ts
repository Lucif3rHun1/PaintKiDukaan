export type { Brand, Customer, DayClose, Item, ItemLookup, NewItem, PaymentSplit, Sale, SaleItem, Vendor } from "./types.generated";

export { formatRupeesFromPaise } from "../lib/money";
import type { PaymentMode } from "../pos/types";
import type { Sale } from "../pos/types";

/**
 * Shared types for the Tauri command surface.
 * Mirrors the Rust structs in `src-tauri/src/commands/`.
 */

export type Role = "owner" | "cashier" | "stocker";

export type UpdatePromptKind =
  | { kind: "unavailable" }
  | { kind: "upToDate" }
  | { kind: "updateAvailable"; offerId: string; version: string; notes: string | null }
  | { kind: "checkFailed"; reason: string };

export type UpdateAttempt = { offerId: string } & (
  | { mode: "restartNow"; quitGeneration: null }
  | { mode: "installOnExit"; quitGeneration: string }
);

export type UpdateProgress = { operationId: string } & (
  | { phase: "downloading"; receivedBytes: number; totalBytes: number | null }
  | { phase: "verifying" | "installing" }
);

/**
 * Which PIN was used to unlock the database.
 * - "real": normal owner PIN → full access to real data
 * - "decoy": decoy PIN → opens plausible fake dataset
 * - "duress": duress PIN → opens the decoy shop; automatic deletion is disabled
 */
export type PinRole = "real" | "decoy" | "duress";

export interface UnlockResult {
  user: { id: number; name: string; role: Role } | null;
  locked: boolean;
  pin_role: PinRole;
  /**
   * Legacy compatibility flag, retained for wire compatibility.
   * Always false under the current interim policy: automatic deletion is
   * disabled, so the duress PIN only opens the decoy shop.
   */
  wipe_triggered: boolean;
}

export interface PdeStatus {
  enabled: boolean;
  has_decoy: boolean;
  has_duress: boolean;
}

export interface ProvisionDecoyDbArgs {
  decoy_pin: string;
  duress_pin: string;
  fake_shop_name: string;
}

export interface ChangeDecoyPinArgs {
  current_real_pin: string;
  new_decoy_pin: string;
}

export interface ChangeDuressPinArgs {
  current_real_pin: string;
  new_duress_pin: string;
}

export interface ChangePinArgs {
  old_pin: string;
  new_pin: string;
}

export interface SetRecoveryPassphraseArgs {
  current_pin: string;
  new_passphrase: string;
}

export interface User {
  id: number;
  name: string;
  role: Role;
  is_active: boolean;
}

export interface QtyPerLoc {
  location: string;
  qty: number;
}

export interface ItemFilter {
  query?: string;
  brand?: string;
  category?: string;
  low_stock_only?: boolean;
  include_inactive?: boolean;
  archived_only?: boolean;
  limit?: number;
}

export interface ItemUpdate {
  name?: string | null;
  brand?: string | null;
  brand_id?: number | null;
  category?: string | null;
  /** @deprecated Use sell_unit instead. Kept for migration compat. */
  units_per_pack?: number | null;
  /** Denormalized unit code — optional, backend derives from sell_unit_id */
  sell_unit?: string | null;
  /** Canonical FK — prefer setting this over sell_unit string */
  sell_unit_id?: number | null;
  retail_price_paise?: number | null;
  cost_paise?: number | null;
  promo_price_paise?: number | null;
  label_line1?: string | null;
  label_line2?: string | null;
  primary_location_id?: number | null;
  sub_location_id?: number | null;
  position?: string | null;
  min_stock?: number | null;
  barcode_format?: string | null;
  barcode?: string | null;
  is_active?: boolean | null;
}

export interface LabelPrintRecord {
  id: number;
  itemId: number;
  itemName: string;
  barcode: string;
  qty: number;
  format: string;
  line1: string | null;
  line2: string | null;
  createdAt: number;
  userName: string | null;
  tsplConfig: string | null;
  printer: string | null;
  labelSize: string | null;
  labelsPerRow: number | null;
}

export interface NewCustomer {
  name: string;
  phone: string;
  customer_type_id?: number | null;
  is_flagged?: boolean;
  opening_balance_paise?: number;
  notes?: string | null;
}

/** Only the fields being changed. Flag, opening and archive are owner-only. */
export interface CustomerUpdate {
  name?: string;
  phone?: string;
  customer_type_id?: number | null;
  is_flagged?: boolean;
  opening_balance_paise?: number;
  notes?: string | null;
  is_active?: boolean;
}

export interface VendorOutstanding {
  vendor_id: number;
  opening_balance: number;
  total_purchases: number;
  total_payments: number;
  outstanding: number;
}

export interface NewVendor {
  name: string;
  phone?: string | null;
  opening_balance?: number;
  notes?: string | null;
}

export interface VendorUpdate {
  name?: string;
  phone?: string | null;
  opening_balance?: number;
  notes?: string | null;
  is_active?: boolean;
}

export interface VendorPayment {
  vendor_id: number;
  amount: number;
  mode: string;
  /** Local YYYY-MM-DD, today or earlier. */
  date: string;
  notes?: string | null;
  reference?: string | null;
}

export interface Location {
  id: number;
  name: string;
  rack: string | null;
  zone: string | null;
  is_active: boolean;
  created_at: number;
}

export interface SubLocation {
  id: number;
  location_id: number;
  name: string;
  position: string | null;
  is_active: boolean;
  created_at: number;
}

export interface NewLocation {
  name: string;
  rack?: string | null;
  zone?: string | null;
}

export interface CustomerType {
  id: number;
  name: string;
  is_active: boolean;
  created_at: number;
}

export interface NewCustomerType {
  name: string;
}

export interface Category {
  id: number;
  name: string;
  is_active: boolean;
}

// ── Unit model ──────────────────────────────────────────────────────
// Every item has exactly two independent unit FKs:
//   sell_unit_id     → sale_units table     (what the item is sold as)
//   purchase_unit_id → purchase_units table  (via item_purchase_packaging)
// The denormalized string fields (unit_code, unit_label, unit, sell_unit)
// are returned by the backend for display — never use them for mutations.

export interface SaleUnit {
  id: number;
  code: string;           // 'unit', 'mtr', 'kg'
  label: string;
  quantity_precision: number; // 0 = integer, 3 = decimal
  is_active: boolean;
  created_at: number;
  updated_at: number;
}

export interface PurchaseUnit {
  id: number;
  label: string;
  is_active: boolean;
  created_at: number;
  updated_at: number;
}

export interface ItemPurchasePackaging {
  id: number;
  item_id: number;
  purchase_unit_id: number;
  qty_per_purchase_unit: number;
  purchase_unit_label?: string;
}

export interface Draft {
  id: number;
  user_id: number;
  form_type: string;
  data_json: string;
  updated_at: number;
  created_at: number;
}

export interface AppError {
  code:
    | "db"
    | "not_found"
    | "validation"
    | "conflict"
    | "unauthorized"
    | "wrong_pin"
    | "wrong_recovery_passphrase"
    | "too_many_attempts"
    | "forbidden"
    | "internal"
    | "crypto"
    | "no_keywrap"
    | "no_db"
    | "not_unlocked"
    | "invalid_pin_format"
    | "locked_out"
    | "wiped"
    | "path_traversal"
    | "log_injection"
    | "io";
  message: string;
  /** Human-friendly toast text. Falls back to `message` if absent. */
  user_message?: string;
}

export function isAppError(e: unknown): e is AppError {
  return (
    typeof e === "object" &&
    e !== null &&
    "code" in e &&
    "message" in e &&
    typeof (e as { code: unknown }).code === "string"
  );
}

/** All-time figures for one customer. `outstanding` = opening + billed − counter − khata. */
export interface CustomerOutstanding {
  customer_id: number;
  opening_balance_paise: number;
  /** Final bills, net of returns. */
  billed_total: number;
  /** Paid at the counter on those bills. */
  received_counter: number;
  /** Later payments (khata). */
  received_khata: number;
  outstanding: number;
}

export interface CustomerLedgerRow {
  kind: "sale" | "return" | "payment";
  source_id: number;
  date: string; // local YYYY-MM-DD
  ref_no: string | null;
  particulars: string | null;
  mode: string | null;
  debit_paise: number;
  credit_paise: number;
  balance_paise: number;
  /** Who recorded a payment; null for bills and returns. */
  recorded_by: string | null;
}

export interface CustomerLedger {
  customer_id: number;
  /** Balance brought forward to the start of the period. */
  opening_balance_paise: number;
  closing_balance_paise: number;
  rows: CustomerLedgerRow[];
}

/** A vendor's ledger: inward bills (debit) and payments (credit), balance = payable. */
export interface VendorLedger {
  vendor_id: number;
  opening_balance_paise: number;
  closing_balance_paise: number;
  rows: (Omit<CustomerLedgerRow, "kind"> & { kind: "purchase" | "payment" })[];
}

export interface RecordCustomerPaymentArgs {
  customer_id: number;
  amount: number; // paise
  mode: string;
  date: string; // local YYYY-MM-DD
  note: string | null;
  reference: string | null;
  /** A final bill of this customer the payment settles against. */
  sale_id: number | null;
}

export interface SecurityPolicy {
  wipe_on_duress: boolean;
  wipe_timeout_minutes: number;
  hostile_response: "warn" | "lock" | "wipe";
}

export interface ImportRowError {
  row: number;
  message: string;
}

export interface ImportResult {
  total_rows: number;
  created: number;
  skipped: number;
  errors: ImportRowError[];
}

/**
 * POS Sales Return
 * Exact mirror of backend Rust shapes (src-tauri/src/commands/sales.rs)
 */

export interface CreateCustomerInlinePayload {
  name: string;
  phone: string;
  type_id: number | null;
}

export interface CreateSaleReturnPayload {
  sale_id: number;
  customer_id?: number | null;
  date?: string;                // YYYY-MM-DD
  reason?: string;
  payment_modes: Array<{ mode: string; amount: number }>;
  owner_pin: string;
  lines: Array<{
    sale_item_id: number;
    item_id?: number;
    qty: number;
    refund_paise: number;
    shade_note?: string;
  }>;
}

export interface SaleReturn {
  id: number;
  no: string;                   // "RET/DD-MM-YYYY/NNN"
  sale_id: number;
  date: string;                 // YYYY-MM-DD
  reason: string | null;
  refund_total: number;         // paise
  payment_modes: Array<{ mode: string; amount: number }>;
  lines: SaleReturnLine[];
  created_at: number;
  created_by: number;
  created_by_name: string | null;
  sale_no: string;
  sale_date: string;            // the bill's YYYY-MM-DD
  customer_id: number | null;   // null = walk-in
  customer_name: string | null;
  customer_phone: string | null;
}

export interface SaleReturnLine {
  sale_item_id: number;
  item_id: number | null;       // null for formula/custom lines
  item_name: string;
  qty: number;
  unit_type: string;
  refund_paise: number;         // per unit; the line refunds round(qty × refund_paise)
  shade_note: string | null;
}

export interface Formula {
  id: number;
  id_code: string;
  name: string | null;
  with_base: boolean;
  base_item_id: number | null;
  base_item_name: string | null;
  retail_price_paise: number;
  is_active: boolean;
  created_at: number;
  created_by_user_id: number | null;
  sales_count: number;
  last_sold_at: number | null;
}

/**
 * Cart-preview types — mirror `CartPreviewLine` and `CartPreview` in
 * `src-tauri/src/commands/sales.rs`. Returned by `cmd_preview_cart_total`
 * (registered in the shared invoke_handler).
 */
export interface CartPreviewLine {
  line_value_paise: number;
  line_subtotal_paise: number;
}

export interface CartPreview {
  lines: CartPreviewLine[];
  cart_subtotal_paise: number;
  cart_total_paise: number;
  bill_discount_paise: number;
}

/**
 * Minimal cart-line input for `cmd_preview_cart_total`. Mirrors the
 * `NewCartLine` type in `src-tauri/src/commands/sales.rs`.
 */
export interface NewCartLine {
  qty: number;
  price: number;
  line_discount: number;
}

export interface FormulaFilter {
  query?: string;
  active?: boolean | null;
}

export interface NewFormula {
  id_code: string;
  name?: string | null;
  with_base: boolean;
  base_item_id?: number | null;
  retail_price_paise: number;
}

export interface UpdateFormula {
  name?: string | null;
  with_base?: boolean;
  base_item_id?: number | null;
  retail_price_paise?: number;
}

export interface FormulaSaleRow {
  sale_id: number;
  sale_no: string;
  sale_kind: "quotation" | "final" | "fbill";
  sale_date: string;
  customer_id: number | null;
  customer_name: string | null;
  price: number;
  qty: number;
  line_total: number;
  line_discount: number;
  shade_note: string | null;
  sold_at: number;
  /** The sale line; one sale can carry the same shade twice. */
  line_id: number;
}

export interface FormulaSearchHit {
  kind: "formula";
  id: number;
  id_code: string;
  name: string | null;
  retail_price_paise: number;
  with_base: boolean;
  base_item_name: string | null;
}

export type SortDirection = "asc" | "desc";

export interface ListQuery {
  search?: string;
  sort_field?: string | null;
  sort_dir?: SortDirection | null;
  limit: number;
  offset: number;
  filters?: Record<string, unknown>;
}

export interface ListPage<T> {
  rows: T[];
  total: number;
}
