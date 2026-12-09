// Wire types live in the generated module (C5) and are re-exported here so
// legacy imports keep working. Hand-written types stay in this file.
export type {
  DayClose,
  Sale,
} from "../domain/types.generated.ts";

export type PaymentMode = "cash" | "upi" | "card" | "bank" | "cheque" | "balance";
// The codegen type declares `mode: string` because the Rust side stores it
// as TEXT. Narrow it to the real union so lookups keyed by PaymentMode
// typecheck instead of needing a cast at every use site.
export type PaymentSplit = Omit<
  import("../domain/types.generated.ts").PaymentSplit,
  "mode"
> & { mode: PaymentMode };
export type SaleItem = import("../domain/types.generated.ts").SaleItem & {
  refund_net_paise?: number;
  refunded_paise?: number;
  refund_cap_unknown?: boolean;
};
export type CreateSaleReturnLine = import("../domain/types").CreateSaleReturnPayload["lines"][number] & {
  refund_line_paise?: number;
};
export type SaleReturnLine = import("../domain/types").SaleReturnLine & {
  refund_line_paise?: number;
};

// ---- Reports — handwritten until Rust reports types land in C6. ----

export interface ComparisonMetric {
  change_pct: number;

  current: number;
  previous: number;
}
export interface ComparisonMetricsReport {
  sales: ComparisonMetric;
  bills: ComparisonMetric;
  avg_bill_value: ComparisonMetric;

}
export interface DeadStockRow {
  item_id: number;
  name: string;
  sku_code: string;
  last_sale_ms: number | null;
  current_qty: number;
}
export interface InventoryAgingReport {
  bucket_0_30: number;
  bucket_31_60: number;
  bucket_61_90: number;
  bucket_91_plus: number;
}
export interface InventoryTurnoverReport {
  stock_value_paise: number;
}
export interface PaymentSummary {
  received_paise: number;
  paid_paise: number;
}
export interface ReceivableAgingReport {
  bucket_0_30: number;
  bucket_31_60: number;
  bucket_61_90: number;
  bucket_91_plus: number;
  /** Owed by customers with no unpaid bill: only their opening balance is left. */
  bucket_opening: number;
}


export interface StockHealthSummary {
  total_active_items: number;
  healthy_count: number;
  low_count: number;
  zero_count: number;
  negative_count: number;
  retail_value_paise: number;
}
export interface TopCustomerRow {
  /** null for walk-in bills. */
  customer_id: number | null;
  name: string;
  total_value: number;
  bill_count: number;
}

// ---- Customer + category analytics (R31–R36) — mirrors analytics.rs ----
export interface CustomerSpendRow {
  customer_id: number | null;
  name: string;
  net_spend_paise: number;
  bill_count: number;
  last_purchase_date: string | null;
  outstanding_paise: number;
  khata_received_paise: number;
}
export interface CategoryMixRow {
  category: string;
  total_qty: number;
  total_value: number;
}
export interface CustomerHistoryLine {
  date: string;
  sale_no: string;
  item_name: string;
  qty: number;
  price_paise: number;
  line_value_paise: number;
  shade_note: string | null;
  unit_type: string;
}

export interface CartLine {
  kind: "item" | "formula";
  item_id: number | null;
  formula_id: number | null;
  item_name?: string;
  display_name?: string | null;
  in_stock_at_add?: boolean;
  current_qty_at_add?: number;
  min_stock_at_add?: number;
  qty: number;
  price: number;
  unit_type: string;
  line_discount: number;
  shade_note?: string | null;
}

/** A khata payment recorded against one bill (cmd_list_sale_payments). */
export interface SalePayment {
  id: number;
  mode: string;
  amount_paise: number;
  reference: string | null;
  note: string | null;
  created_at: number;
  created_by_name: string | null;
}

export interface NewSale {
  customer_id: number | null;
  kind: "quotation" | "final" | "fbill" | "held";
  date?: string | null;
  bill_discount: number;
  paid_amount: number;
  payment_modes: PaymentSplit[];
  validity_days?: number | null;
  acknowledge_flag: boolean;
  lines: CartLine[];
}

export interface ConvertQuotation {
  quotation_id: number;
  paid_amount: number;
  payment_modes: PaymentSplit[];
  acknowledge_flag: boolean;
}

export type ConvertHeldBill = { held_id: number } & (
  | { sale: NewSale & { kind: "final" } }
  | { paid_amount: number; payment_modes: PaymentSplit[]; acknowledge_flag: boolean }
);

// ---- Inward / purchases ----

export interface InwardLine {
  item_id: number;
  qty: number;
  unit_type: string;
  unit_price_paise: number;
  location_id: number;
  purchase_unit_id?: number | null;
  qty_per_purchase_unit?: number | null;
  /** New MRP for the item, written with the inward. Owner only; omit when unchanged. */
  retail_price_paise?: number | null;
}

export interface NewPurchase {
  vendor_id: number | null;
  date?: string | null;
  notes?: string | null;
  bill_number?: string | null;
  /** Save even though this vendor's bill number is already on another inward. */
  allow_duplicate_bill?: boolean;
  lines: InwardLine[];
}

export interface PurchaseCreated {
  id: number;
  purchase_number: string;
}

export type ReceiptKind = "purchase" | "free" | "opening";
export type InwardStatus = "received" | "finalized" | "cancelled";
export type InwardEntryMode = "pieces" | "sqft" | "dimensions";
export type InwardDimensions = { length: number; width: number; unit_id: number };
export type VendorInwardPreference = { entry_mode: InwardEntryMode; dim_unit_id?: number | null };

export interface ReceiveInwardLine {
  item_id: number;
  qty: number;
  entered_unit_id: number;
  dimensions?: InwardDimensions;
}

export interface ReceiveInward {
  vendor_id?: number | null;
  location_id: number;
  receipt_kind: ReceiptKind;
  date?: string | null;
  notes?: string | null;
  bill_number?: string | null;
  vendor_preference?: VendorInwardPreference;
  lines: ReceiveInwardLine[];
}

export interface InwardRate {
  rate_milli: number;
  rate_basis: "per_piece" | "per_basis";
}

export type InwardPaymentMode = "cash" | "upi" | "card" | "bank" | "cheque";

export interface CompleteInward {
  purchase_id: number;
  lines: Array<{
    line_id: number;
    entered_qty: number;
    cost: InwardRate | null;
    line_discount_paise?: number;
    mrp?: InwardRate;
  }>;
  discount_paise?: number;
  freight_paise?: number;
  tax_paise?: number;
  paid_now?: { amount_paise: number; mode: InwardPaymentMode; reference?: string };
}

export type InwardHeaderPatch = { bill_number?: string | null; date?: string | null; notes?: string | null };
export type InwardVendor = { id: number; name: string };

export interface InwardReceiptItem {
  id: number;
  item_id: number;
  item_name: string;
  brand_id: number | null;
  sku_code: string;
  unit: string;
  qty: number;
  entered_qty: number;
  entered_unit_id: number;
  entered_unit_code: string;
  entered_unit_label: string;
  basis_qty: number;
  basis_unit_id: number;
  basis_unit_code: string;
  basis_unit_label: string;
  piece_qty: number;
  measure: number | null;
  measure_unit_label: string | null;
  cost_known?: boolean;
  cost_rate_milli?: number | null;
  cost_basis?: InwardRate["rate_basis"] | null;
  rate_source?: string | null;
  gross_paise?: number | null;
  line_discount_paise?: number | null;
  tax_paise?: number | null;
  line_total_paise?: number | null;
  unit_price_paise?: number | null;
}

export interface InwardReceiptPayment {
  id: number;
  amount_paise: number;
  mode: InwardPaymentMode;
  reference: string | null;
  created_at: number;
  reversed_at: number | null;
  reversed_by: number | null;
  reversal_reason: string | null;
}

export interface InwardReceipt extends Omit<Purchase, "total" | "items"> {
  status: InwardStatus;
  receipt_kind: ReceiptKind;
  location_id: number;
  items: InwardReceiptItem[];
  subtotal_paise?: number;
  discount_paise?: number;
  freight_paise?: number;
  tax_paise?: number;
  total?: number;
  paid_paise?: number;
  balance_paise?: number;
  payments?: InwardReceiptPayment[];
}

export interface PurchaseItem {
  item_id: number;
  item_name: string;
  brand_id: number | null;
  sku_code: string;
  unit: string;            // sale_units.code: "pcs" | "mtr" | "kg"
  qty: number;             // base units
  unit_price_paise: number; // 0 below owner
  line_total_paise: number; // 0 below owner
  purchase_unit_label: string | null;   // package it came in, e.g. "Box"; null when loose
  qty_per_purchase_unit: number | null; // base units per package
}

export interface Purchase {
  id: number;
  purchase_number: string;
  vendor_id: number | null;
  vendor_name: string | null;
  bill_number: string | null;
  date: string;            // bill date, or entry date when the bill had none
  total: number;
  created_by_name: string | null;
  created_at: number;
  location_name: string | null;
  notes: string | null;
  line_count: number;
  items: PurchaseItem[];   // only getPurchase fills it; lists carry line_count
}

// ---- Day close (preview/totals live in generated module) ----

export interface CashSalesSummary {
  date: string;
  /** Net cash into the drawer: sales cash + khata cash − cash refunds. */
  cash_sales_paise: number;
  cash_from_sales_paise: number;
  khata_cash_paise: number;
  cash_refunds_paise: number;
  card_sales_paise: number;
  upi_sales_paise: number;
  non_cash_sales_paise: number;
  total_sales_paise: number;
}

export interface BackupGate {
  needs_prompt: boolean;
  age_hours: number | null;
  reason: string;
  last_backup_unix_ms: number | null;
}

export interface NewDayClose {
  date?: string | null;
  opening_cash: number;
  cash_in: number;
  cash_out: number;
  counted_cash: number;
  notes?: string | null;
  backup_decision: "back_up" | "skip" | "fresh";
  /** Typed BACKUP phrase sealing the pre-close archive. Sent only with
   *  `back_up`; omitted otherwise. Never persisted, never logged. */
  backup_passphrase?: string | null;
}

// ---- Reports ----

export interface ModeTotal {
  mode: string;
  amount: number;
}

export interface DailySalesRow {
  date: string;
  bill_count: number;
  grand_total: number;
  total_discount: number;
  /** Unpaid part of the day's net total: by_mode + credit_total = grand_total. */
  credit_total: number;
  by_mode: ModeTotal[];
}

export interface DailySalesReport {
  from_date: string;
  to_date: string;
  rows: DailySalesRow[];
  grand_total: number;
  total_discount: number;
  credit_total: number;
  bill_count: number;
}

export interface StockRow {
  item_id: number;
  sku_code: string;
  name: string;
  location_id: number;
  location_name: string;
  qty: number;
  unit: string;
  reorder_level: number;
}

export interface StockGroupRow {
  group: string;
  total_qty: number;
  total_retail_value: number;
}

export interface StockReport {
  by_location: StockRow[];
  by_group: StockGroupRow[];
}

export interface BrandSalesRow {
  brand: string;
  total_qty: number;
  total_value: number;
}

export interface CustomerTypeSalesRow {
  type_name: string;
  bill_count: number;
  total_value: number;
}

/** Server-side rollups for the Reports page. Replaces the old client-side
 *  aggregation over a capped listSales()/listItems() hydration, which silently
 *  reported a fraction of the range. */
export interface SalesBreakdown {
  by_brand: BrandSalesRow[];
  by_customer_type: CustomerTypeSalesRow[];
}

/** Summary row for the outstanding report — distinct from domain CustomerOutstanding. */
export interface OutstandingReportCustomer {
  customer_id: number;
  name: string;
  phone: string | null;
  outstanding: number;
}

export interface VendorOutstanding {
  vendor_id: number;
  name: string;
  phone: string | null;
  outstanding: number;
}

export interface ItemSearchHit {
  id: number;
  sku_code: string;
  barcode: string | null;
  name: string;
  brand: string | null;
  retail_price_paise: number;
  cost_paise: number;
  unit_code: string;
  unit_label: string;
  sell_unit: string;
  current_qty: number;
  min_stock?: number;
}

export interface OutstandingReport {
  customers: OutstandingReportCustomer[];
  customer_total: number;
  vendors: VendorOutstanding[];
  vendor_total: number;
}

// ---- Dashboard metrics (R20) ----

export interface PurchaseDayRow {
  date: string;
  total: number;
}
export interface PurchaseSummary {
  grand_total: number;
  rows: PurchaseDayRow[];
}
export interface ExpenseSummary {
  grand_total: number;
}
export interface TopItemRow {
  item_id: number;
  name: string;
  total_qty: number;
  total_value: number;
}
export interface DashboardMetrics {
  todays_sales_paise: number;
  todays_bills: number;
  low_stock_count: number;
  outstanding_paise: number;
  top_items: TopItemRow[];
  week_sales_paise: number;
  week_bills: number;
}

export interface HeldBill {
  id: number;
  no: string;
  customer_id: number | null;
  customer_name: string | null;
  updated_at: number;
  total: number;
  line_count: number;
}

export interface HeldBillDetail {
  id: number;
  no: string;
  customer_id: number | null;
  customer_name: string | null;
  created_at: number;
  total: number;
  payment_modes_json: string;
  bill_discount: number;
  validity_days: number | null;
  lines: SaleItem[];
}

export interface PrintReceiptArgs {
  sale_id: number;
  printer?: string | null;
  copies?: number;
}

export interface ReceiptPrintResult {
  pdf_path: string | null;
  sent_to: string | null;
  copies: number;
}

export interface LabelSize {
  id: number;
  name: string;
  width_mm: number;
  height_mm: number;
}

export interface PrinterDevice {
  id: number;
  name: string;
  kind: "receipt" | "label";
  default: boolean;
}

export interface ScanEvent {
  barcode: string;
  ts_ms: number;
}
