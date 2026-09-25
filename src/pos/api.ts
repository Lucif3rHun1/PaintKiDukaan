// Typed Tauri IPC client for Slice C commands.
// Falls back to a no-op in browser-only mode (vite dev without Tauri) so the
// UI can still be exercised during development.

import { tauriInvoke } from "../lib/security/tauri";
import type { Draft, ImportResult, ListQuery, ListPage, SaleReturn } from "../domain/types";
import type {
  BackupGate,
  CashSalesSummary,
  ComparisonMetricsReport,
  ConvertQuotation,
  InventoryTurnoverReport,
  ReceivableAgingReport,
  DailySalesReport,
  DayClose,
  DayClosePreview,
  DayCloseTotals,
  DeadStockRow,
  ExpenseSummary,
  InventoryAgingReport,
  NewDayClose,
  NewPurchase,
  NewSale,
  OutstandingReport,
  PaymentSummary,
  Purchase,
  PurchaseCreated,
  PurchaseSummary,
  Sale,
  SalePayment,
  SalesBreakdown,
  StockGroupRow,
  StockHealthSummary,
  StockReport,
  TopCustomerRow,
  TopItemRow,
} from "./types";

const isTauri = (): boolean =>
  typeof window !== "undefined" && "__TAURI_INTERNALS__" in window;

// ----- Sales -----
export const createSale = (req: NewSale): Promise<number> =>
  isTauri() ? tauriInvoke<number>("cmd_create_sale", { sale: req }) : Promise.resolve(0);
export const convertQuotation = (req: ConvertQuotation): Promise<number> =>
  isTauri() ? tauriInvoke<number>("cmd_convert_quotation", { req }) : Promise.resolve(0);
export const convertToFbill = (sourceId: number): Promise<number> =>
  isTauri() ? tauriInvoke<number>("cmd_convert_to_fbill", { source_id: sourceId }) : Promise.resolve(0);
export const getSale = (id: number): Promise<Sale | null> =>
  isTauri() ? tauriInvoke<Sale | null>("cmd_get_sale", { id }) : Promise.resolve(null);
export const listSalePayments = (saleId: number): Promise<SalePayment[]> =>
  isTauri() ? tauriInvoke<SalePayment[]>("cmd_list_sale_payments", { sale_id: saleId }) : Promise.resolve([]);
export const listSales = (fromDate?: string, toDate?: string, limit = 100): Promise<Sale[]> =>
  isTauri()
    ? tauriInvoke<Sale[]>("cmd_list_sales", { from_date: fromDate, to_date: toDate, limit })
    : Promise.resolve([]);
// ----- Inward / purchases -----
export const createInward = (req: NewPurchase): Promise<PurchaseCreated> =>
  isTauri() ? tauriInvoke<PurchaseCreated>("cmd_create_inward", { req }) : Promise.resolve({ id: 0 });
export const lastCost = (itemId: number): Promise<number | null> =>
  isTauri() ? tauriInvoke<number | null>("cmd_last_cost", { item_id: itemId }) : Promise.resolve(null);
export const lastRetail = (itemId: number): Promise<number | null> =>
  isTauri() ? tauriInvoke<number | null>("cmd_last_retail", { item_id: itemId }) : Promise.resolve(null);
export const importInwardCsv = (csvText: string): Promise<ImportResult> =>
  isTauri()
    ? tauriInvoke<ImportResult>("cmd_import_inward_csv", { csv_text: csvText })
    : Promise.resolve({ total_rows: 0, created: 0, skipped: 0, errors: [] });
export const listPurchases = (fromDate?: string, toDate?: string, limit = 100): Promise<Purchase[]> =>
  isTauri()
    ? tauriInvoke<Purchase[]>("cmd_list_purchases", { from_date: fromDate, to_date: toDate, limit })
    : Promise.resolve([]);
export const getPurchase = (id: number): Promise<Purchase | null> =>
  isTauri() ? tauriInvoke<Purchase | null>("cmd_get_purchase", { id }) : Promise.resolve(null);
export const saveDraft = (formType: string, dataJson: string): Promise<Draft> =>
  isTauri() ? tauriInvoke<Draft>("cmd_save_draft", { payload: { form_type: formType, data_json: dataJson } }) : Promise.resolve({ id: 0, user_id: 0, form_type: formType, data_json: dataJson, created_at: 0, updated_at: 0 });
export const getDraft = (formType: string): Promise<Draft | null> =>
  isTauri() ? tauriInvoke<Draft | null>("cmd_get_draft", { form_type: formType }) : Promise.resolve(null);
export const deleteDraft = (formType: string): Promise<void> =>
  isTauri() ? tauriInvoke<void>("cmd_delete_draft", { form_type: formType }) : Promise.resolve();

// ----- Day close -----
export const cashSalesFor = (userId: number, date: string): Promise<CashSalesSummary> =>
  isTauri()
    ? tauriInvoke<CashSalesSummary>("cmd_cash_sales_for", { user_id: userId, date })
    : Promise.resolve({ date, user_id: userId, cash_sales_paise: 0, card_sales_paise: 0, upi_sales_paise: 0, non_cash_sales_paise: 0, total_sales_paise: 0 });
export const lastOpeningFor = (userId: number, date: string): Promise<number> =>
  isTauri()
    ? tauriInvoke<number>("cmd_last_opening_for", { user_id: userId, date })
    : Promise.resolve(0);
export const backupGateCheck = (): Promise<BackupGate> =>
  isTauri() ? tauriInvoke<BackupGate>("cmd_backup_gate_check", {}) : Promise.resolve({ needs_prompt: false, age_hours: null, reason: "browser", last_backup_unix_ms: null });
export const triggerDayClose = (req: NewDayClose): Promise<DayClosePreview> =>
  isTauri() ? tauriInvoke<DayClosePreview>("cmd_trigger_day_close", { req }) : Promise.resolve(emptyDayClosePreview(req));
export const countActiveCashiers = (): Promise<number> =>
  isTauri() ? tauriInvoke<number>("cmd_count_active_cashiers", {}) : Promise.resolve(1);
export const listDayClose = (limit = 60): Promise<DayClose[]> =>
  isTauri() ? tauriInvoke<DayClose[]>("cmd_list_day_close", { limit }) : Promise.resolve([]);

function emptyDayClosePreview(req: NewDayClose): DayClosePreview {
  // Browser-mode fallback so vite dev (no Tauri) can still render the page.
  const totals: DayCloseTotals = {
    user_id: null,
    user_name: "Shop",
    opening_cash_paise: 0,
    cash_sales_paise: 0,
    card_sales_paise: 0,
    upi_sales_paise: 0,
    cash_in_paise: req.cash_in,
    cash_out_paise: req.cash_out,
    closing_cash_paise: 0,
    actual_cash_paise: req.counted_cash,
    variance_paise: 0,
  };
  return { mode: "shop", day: req.date ?? "", location_id: 0, shop_total: totals, per_cashier: [] };
}
// ----- Reports -----
export const dailySales = (fromDate: string, toDate: string): Promise<DailySalesReport> =>
  isTauri()
    ? tauriInvoke<DailySalesReport>("cmd_daily_sales", { from_date: fromDate, to_date: toDate })
    : Promise.resolve({ from_date: fromDate, to_date: toDate, rows: [], grand_total: 0, total_discount: 0, bill_count: 0 });
export const stockReport = (): Promise<StockReport> =>
  isTauri()
    ? tauriInvoke<StockReport>("cmd_stock_report")
    : Promise.resolve({ by_location: [], low_stock: [], by_group: [] });
export const stockGroupSummary = (): Promise<StockGroupRow[]> =>
  isTauri() ? tauriInvoke<StockGroupRow[]>("cmd_stock_group_summary") : Promise.resolve([]);
export const salesBreakdown = (fromDate: string, toDate: string): Promise<SalesBreakdown> =>
  isTauri()
    ? tauriInvoke<SalesBreakdown>("cmd_sales_breakdown", { from_date: fromDate, to_date: toDate })
    : Promise.resolve({ by_brand: [], by_customer_type: [] });
export const outstandingReport = (): Promise<OutstandingReport> =>
  isTauri()
    ? tauriInvoke<OutstandingReport>("cmd_outstanding_report")
    : Promise.resolve({ customers: [], customer_total: 0, vendors: [], vendor_total: 0 });

// ----- Dashboard metrics (R20) -----
export const purchaseSummary = (fromDate: string, toDate: string): Promise<PurchaseSummary> =>
  isTauri()
    ? tauriInvoke<PurchaseSummary>("cmd_purchase_summary", { from_date: fromDate, to_date: toDate })
    : Promise.resolve({ grand_total: 0, rows: [] });
export const expenseSummary = (fromDate: string, toDate: string): Promise<ExpenseSummary> =>
  isTauri()
    ? tauriInvoke<ExpenseSummary>("cmd_expense_summary", { from_date: fromDate, to_date: toDate })
    : Promise.resolve({ grand_total: 0 });
export const topItemsSold = (fromDate?: string, toDate?: string, limit = 5): Promise<TopItemRow[]> =>
  isTauri()
    ? tauriInvoke<TopItemRow[]>("cmd_top_items_sold", { from_date: fromDate, to_date: toDate, limit })
    : Promise.resolve([]);
export const topCustomers = (fromDate: string, toDate: string, limit = 5): Promise<TopCustomerRow[]> =>
  isTauri()
    ? tauriInvoke<TopCustomerRow[]>("cmd_top_customers", { from_date: fromDate, to_date: toDate, limit })
    : Promise.resolve([]);
export const topItemsPurchased = (fromDate?: string, toDate?: string, limit = 5): Promise<TopItemRow[]> =>
  isTauri()
    ? tauriInvoke<TopItemRow[]>("cmd_top_items_purchased", { from_date: fromDate, to_date: toDate, limit })
    : Promise.resolve([]);
export const stockHealthSummary = (): Promise<StockHealthSummary> =>
  isTauri()
    ? tauriInvoke<StockHealthSummary>("cmd_stock_health_summary")
    : Promise.resolve({
        total_active_items: 0,
        healthy_count: 0,
        low_count: 0,
        zero_count: 0,
        negative_count: 0,
        retail_value_paise: 0,
      });
export const deadStock = (daysIdle = 60): Promise<DeadStockRow[]> =>
  isTauri()
    ? tauriInvoke<DeadStockRow[]>("cmd_dead_stock", { days_idle: daysIdle })
    : Promise.resolve([]);
export const inventoryAging = (): Promise<InventoryAgingReport> =>
  isTauri()
    ? tauriInvoke<InventoryAgingReport>("cmd_inventory_aging")
    : Promise.resolve({ bucket_0_30: 0, bucket_31_60: 0, bucket_61_90: 0, bucket_91_plus: 0 });
export const paymentSummary = (fromDate: string, toDate: string): Promise<PaymentSummary> =>
  isTauri()
    ? tauriInvoke<PaymentSummary>("cmd_payment_summary", { from_date: fromDate, to_date: toDate })
    : Promise.resolve({ received_paise: 0, paid_paise: 0 });
export const comparisonMetrics = (refDate: string): Promise<ComparisonMetricsReport> =>
  isTauri()
    ? tauriInvoke<ComparisonMetricsReport>("cmd_comparison_metrics", { ref_date: refDate })
    : Promise.resolve({ sales: { current: 0, previous: 0, change_pct: 0 }, bills: { current: 0, previous: 0, change_pct: 0 }, avg_bill_value: { current: 0, previous: 0, change_pct: 0 } });
export const inventoryTurnover = (): Promise<InventoryTurnoverReport> =>
  isTauri()
    ? tauriInvoke<InventoryTurnoverReport>("cmd_inventory_turnover")
    : Promise.resolve({ stock_value_paise: 0 });
export const receivableAging = (): Promise<ReceivableAgingReport> =>
  isTauri()
    ? tauriInvoke<ReceivableAgingReport>("cmd_receivable_aging")
    : Promise.resolve({ bucket_0_30: 0, bucket_31_60: 0, bucket_61_90: 0, bucket_91_plus: 0 });

// ── PR-5: paged list + summary wrappers ──────────────────────────────────

export interface SalesPeriodSummary { count: number; total_paise: number; avg_paise: number; paid_paise: number }
export interface PurchasePeriodSummary { count: number; total_paise: number; avg_paise: number }
export interface ReturnsPeriodSummary { count: number; total_refund_paise: number }

export async function listSalesPaged(query: ListQuery): Promise<ListPage<Sale>> {
  return tauriInvoke<ListPage<Sale>>("cmd_list_sales_paged", { query });
}
export async function salesPeriodSummary(fromDate?: string, toDate?: string): Promise<SalesPeriodSummary> {
  return tauriInvoke<SalesPeriodSummary>("cmd_sales_period_summary", { from_date: fromDate, to_date: toDate });
}

export async function listPurchasesPaged(query: ListQuery): Promise<ListPage<Purchase>> {
  return tauriInvoke<ListPage<Purchase>>("cmd_list_purchases_paged", { query });
}
export async function purchasePeriodSummary(fromDate?: string, toDate?: string): Promise<PurchasePeriodSummary> {
  return tauriInvoke<PurchasePeriodSummary>("cmd_purchase_period_summary", { from_date: fromDate, to_date: toDate });
}

export async function listReturnsPaged(query: ListQuery): Promise<ListPage<SaleReturn>> {
  return tauriInvoke<ListPage<SaleReturn>>("cmd_list_sale_returns_paged", { query });
}
export async function returnsPeriodSummary(fromDate?: string, toDate?: string): Promise<ReturnsPeriodSummary> {
  return tauriInvoke<ReturnsPeriodSummary>("cmd_sale_returns_period_summary", { from_date: fromDate, to_date: toDate });
}

export async function listDayClosePaged(query: ListQuery): Promise<ListPage<DayClose>> {
  return tauriInvoke<ListPage<DayClose>>("cmd_list_day_close_paged", { query });
}
