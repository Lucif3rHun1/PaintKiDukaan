// Typed Tauri IPC client for Slice C commands.
// Falls back to a no-op in browser-only mode (vite dev without Tauri) so the
// UI can still be exercised during development.

import { tauriInvoke } from "../lib/security/tauri";
import type { Draft, ListQuery, ListPage, SaleReturn, VendorOutstanding } from "../domain/types";
import type {
  BackupGate,
  CashSalesSummary,
  CategoryMixRow,
  ComparisonMetricsReport,
  ConvertHeldBill,
  ConvertQuotation,
  CustomerHistoryLine,
  CustomerSpendRow,
  HeldBill,
  HeldBillDetail,
  InventoryTurnoverReport,
  ReceivableAgingReport,
  DailySalesReport,
  DayClose,
  DeadStockRow,
  ExpenseSummary,
  InventoryAgingReport,
  NewDayClose,
  CompleteInward,
  InwardHeaderPatch,
  InwardReceipt,
  InwardVendor,
  NewSale,
  OutstandingReport,
  PaymentSummary,
  PurchaseCreated,
  PurchaseSummary,
  ReceiveInward,
  Sale,
  SalePayment,
  SalesBreakdown,
  StockGroupRow,
  StockHealthSummary,
  StockReport,
  TopCustomerRow,
  TopItemRow,
  VendorInwardPreference,
} from "./types";

const isTauri = (): boolean =>
  typeof window !== "undefined" && "__TAURI_INTERNALS__" in window;

// ----- Sales -----
export const createSale = (req: NewSale): Promise<number> =>
  isTauri() ? tauriInvoke<number>("cmd_create_sale", { sale: req }) : Promise.resolve(0);
export const convertQuotation = (req: ConvertQuotation): Promise<number> =>
  isTauri() ? tauriInvoke<number>("cmd_convert_quotation", { req }) : Promise.resolve(0);
// ----- Held (parked) bills -----
export const parkSale = (req: NewSale): Promise<number> =>
  isTauri() ? tauriInvoke<number>("cmd_park_sale", { sale: req }) : Promise.resolve(0);
export const listHeldBills = (): Promise<HeldBill[]> =>
  isTauri() ? tauriInvoke<HeldBill[]>("cmd_list_held_bills", {}) : Promise.resolve([]);
export const getHeldBill = (id: number): Promise<HeldBillDetail | null> =>
  isTauri() ? tauriInvoke<HeldBillDetail | null>("cmd_get_held_bill", { id }) : Promise.resolve(null);
export const convertHeldToFinal = (req: ConvertHeldBill): Promise<number> =>
  isTauri() ? tauriInvoke<number>("cmd_convert_held_to_final", { req }) : Promise.resolve(0);
export const deleteHeldBill = (id: number): Promise<void> =>
  isTauri() ? tauriInvoke<void>("cmd_delete_held_bill", { id }) : Promise.resolve();
export const convertToFbill = (sourceId: number): Promise<number> =>
  isTauri() ? tauriInvoke<number>("cmd_convert_to_fbill", { source_id: sourceId }) : Promise.resolve(0);
export const getSale = (id: number): Promise<Sale | null> =>
  isTauri() ? tauriInvoke<Sale | null>("cmd_get_sale", { id }) : Promise.resolve(null);
export const listSalePayments = (saleId: number): Promise<SalePayment[]> =>
  isTauri() ? tauriInvoke<SalePayment[]>("cmd_list_sale_payments", { sale_id: saleId }) : Promise.resolve([]);
// ----- Inward / purchases -----
export const createInward = (req: ReceiveInward, draft_id: number) =>
  tauriInvoke<PurchaseCreated>("cmd_create_inward", { req, draft_id });
export const completeInward = (req: CompleteInward) =>
  tauriInvoke<InwardReceipt>("cmd_complete_inward", { req });
export const voidInward = (id: number, reason: string) =>
  tauriInvoke<void>("cmd_void_inward", { id, reason });
export const updateInwardHeader = (id: number, patch: InwardHeaderPatch) =>
  tauriInvoke<InwardReceipt>("cmd_update_inward_header", { id, patch });
export const reverseInwardPayment = (payment_id: number, reason: string) =>
  tauriInvoke<VendorOutstanding>("cmd_reverse_vendor_payment", { payment_id, reason });
export const vendorInwardPreference = (vendor_id: number) =>
  tauriInvoke<VendorInwardPreference>("cmd_get_vendor_inward_pref", { vendor_id });
export const listInwardVendors = (query?: string) =>
  tauriInvoke<InwardVendor[]>("cmd_list_inward_vendors", { query: query?.trim() || null });
export const lastCost = (itemId: number): Promise<number | null> =>
  isTauri() ? tauriInvoke<number | null>("cmd_last_cost", { item_id: itemId }) : Promise.resolve(null);
export const getPurchase = (id: number): Promise<InwardReceipt | null> =>
  isTauri() ? tauriInvoke<InwardReceipt | null>("cmd_get_purchase", { id }) : Promise.resolve(null);
export const saveDraft = (formType: string, dataJson: string): Promise<Draft> =>
  isTauri() ? tauriInvoke<Draft>("cmd_save_draft", { payload: { form_type: formType, data_json: dataJson } }) : Promise.resolve({ id: 0, user_id: 0, form_type: formType, data_json: dataJson, created_at: 0, updated_at: 0 });
export const getDraft = (formType: string): Promise<Draft | null> =>
  isTauri() ? tauriInvoke<Draft | null>("cmd_get_draft", { form_type: formType }) : Promise.resolve(null);
export const deleteDraft = (formType: string): Promise<void> =>
  isTauri() ? tauriInvoke<void>("cmd_delete_draft", { form_type: formType }) : Promise.resolve();

// ----- Day close -----
export const cashSalesFor = (date: string): Promise<CashSalesSummary> =>
  isTauri()
    ? tauriInvoke<CashSalesSummary>("cmd_cash_sales_for", { date })
    : Promise.resolve({ date, cash_sales_paise: 0, cash_from_sales_paise: 0, khata_cash_paise: 0, cash_refunds_paise: 0, card_sales_paise: 0, upi_sales_paise: 0, non_cash_sales_paise: 0, total_sales_paise: 0 });
export const lastOpeningFor = (date: string): Promise<number> =>
  isTauri()
    ? tauriInvoke<number>("cmd_last_opening_for", { date })
    : Promise.resolve(0);
export const backupGateCheck = (): Promise<BackupGate> =>
  isTauri() ? tauriInvoke<BackupGate>("cmd_backup_gate_check", {}) : Promise.resolve({ needs_prompt: false, age_hours: null, reason: "browser", last_backup_unix_ms: null });
/** Resolves to the new close's id. */
export const triggerDayClose = (req: NewDayClose): Promise<number> =>
  isTauri() ? tauriInvoke<number>("cmd_trigger_day_close", { req }) : Promise.resolve(0);
export const reopenDay = (id: number, reason: string): Promise<boolean> =>
  isTauri() ? tauriInvoke<boolean>("cmd_admin_reopen_day", { id, reason }) : Promise.resolve(true);
export const listDayClose = (limit = 60): Promise<DayClose[]> =>
  isTauri() ? tauriInvoke<DayClose[]>("cmd_list_day_close", { limit }) : Promise.resolve([]);

// ----- Reports -----
export const dailySales = (fromDate: string, toDate: string): Promise<DailySalesReport> =>
  isTauri()
    ? tauriInvoke<DailySalesReport>("cmd_daily_sales", { from_date: fromDate, to_date: toDate })
    : Promise.resolve({ from_date: fromDate, to_date: toDate, rows: [], grand_total: 0, total_discount: 0, credit_total: 0, bill_count: 0 });
export const stockReport = (): Promise<StockReport> =>
  isTauri()
    ? tauriInvoke<StockReport>("cmd_stock_report")
    : Promise.resolve({ by_location: [], by_group: [] });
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
// ----- Customer + category analytics (R31–R36, see analytics.rs) -----
export const customerSpendRanking = (fromDate: string, toDate: string, limit = 25): Promise<CustomerSpendRow[]> =>
  isTauri()
    ? tauriInvoke<CustomerSpendRow[]>("cmd_customer_spend_ranking", { from_date: fromDate, to_date: toDate, limit })
    : Promise.resolve([]);
export const categoryMix = (fromDate: string, toDate: string): Promise<CategoryMixRow[]> =>
  isTauri()
    ? tauriInvoke<CategoryMixRow[]>("cmd_category_mix", { from_date: fromDate, to_date: toDate })
    : Promise.resolve([]);
export const customerHistory = (customerId: number, fromDate?: string, toDate?: string, limit = 100): Promise<CustomerHistoryLine[]> =>
  isTauri()
    ? tauriInvoke<CustomerHistoryLine[]>("cmd_customer_history", { customer_id: customerId, from_date: fromDate ?? null, to_date: toDate ?? null, limit })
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
    : Promise.resolve({ bucket_0_30: 0, bucket_31_60: 0, bucket_61_90: 0, bucket_91_plus: 0, bucket_opening: 0 });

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

export async function listPurchasesPaged(query: ListQuery): Promise<ListPage<InwardReceipt>> {
  return tauriInvoke<ListPage<InwardReceipt>>("cmd_list_purchases_paged", { query });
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
