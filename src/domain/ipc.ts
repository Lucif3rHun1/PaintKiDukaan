/**
 * Slice B (domain) IPC wrappers — customers, returns and formulas.
 * Auth / PDE / recovery wrappers live in
 * lib/security/ipc.ts and lib/security/pin.ts; printer / settings live
 * in lib/printer.ts and lib/settings.ts. Do NOT add auth or shell commands
 * here — keep slice ownership strict.
 *
 * Wrappers route through the unified `invoke` from lib/ipc.ts so they
 * share correlation-ID, error-forwarding and AppError-typing behaviour.
 *
 * Note: this file used to ship its own local `invoke<T>` wrapper that
 * duplicated lib/ipc.ts; that was removed during the IPC-layer
 * consolidation. Callers must now import `invoke` from `../lib/ipc`.
 */
import { invoke } from "../lib/ipc";
import type {
  CreateSaleReturnPayload,
  Customer,
  SaleReturn,
  Formula,
  FormulaFilter,
  NewFormula,
  UpdateFormula,
} from "./types";
import type { SaleCartPreview, SaleWireLine } from "../pos/sales/rates";

// Customer & Sales Return commands
export async function previewCartTotal(
  lines: SaleWireLine[],
  billDiscountPaise: number,
  customerId?: number | null,
): Promise<SaleCartPreview> {
  return invoke<SaleCartPreview>("cmd_preview_cart_total", {
    lines,
    bill_discount: billDiscountPaise,
    customer_id: customerId ?? null,
  });
}

export async function createSalesReturn(
  payload: CreateSaleReturnPayload,
  request_id: string,
): Promise<number> {
  return invoke<number>("cmd_create_sale_return", { payload, request_id });
}

export async function getSaleReturn(id: number): Promise<SaleReturn | null> {
  return invoke<SaleReturn | null>("cmd_get_sale_return", { id });
}

export async function getCustomer(id: number): Promise<Customer | null> {
  return invoke<Customer | null>("get_customer", { id });
}

export async function listFormulas(
  filter: FormulaFilter = {},
): Promise<Formula[]> {
  return invoke<Formula[]>("cmd_list_formulas", { filter });
}

export async function getFormula(id: number): Promise<Formula | null> {
  return invoke<Formula | null>("cmd_get_formula", { id });
}

export async function createFormula(payload: NewFormula): Promise<Formula> {
  return invoke<Formula>("cmd_create_formula", { payload });
}

export async function updateFormula(
  id: number,
  patch: UpdateFormula,
): Promise<Formula> {
  return invoke<Formula>("cmd_update_formula", { payload: { ...patch, id } });
}

export async function deactivateFormula(id: number): Promise<void> {
  return invoke<void>("cmd_deactivate_formula", { id });
}

export async function editSale(payload: {
  sale_id: number;
  lines: Array<{
    kind: string;
    item_id: number | null;
    formula_id: number | null;
    display_name?: string | null;
    qty: number;
    price: number;
    unit_type: string;
    line_discount: number;
    shade_note?: string | null;
  }>;
  bill_discount: number;
  customer_id?: number | null;
  paid_amount?: number;
  payment_modes?: Array<{ mode: string; amount: number }>;
}, request_id: string): Promise<number> {
  return invoke<number>("cmd_edit_sale", { payload, request_id });
}
