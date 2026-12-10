import { invoke } from "../../lib/ipc";
import { rateInput, type Variation } from "../../domain/items/groupedApi";
import { formatQtyNumber } from "../../lib/format/qty";
import type { CartLine, Sale, SaleItem } from "../types";

export type RateBasis = "per_piece" | "per_basis";
export type RateSource = "variation" | "axis" | "group" | "counter_edit" | "formula" | "custom";
export type SaleVariation = Variation & { whole_units_only?: boolean; stock_unit_id?: number };

export type SaleLineRate = {
  has_catalogue_rate: boolean;
  catalogue_rate_milli: number | null;
  rate_milli_paise: number | null;
  rate_basis: "per_basis";
  rate_source: RateSource | null;
  reference_sale_item_id: number | null;
  basis_unit_id: number;
  basis_unit_code: string;
  basis_unit_label: string;
  measure: number | null;
};

export const resolveSaleLineRate = (item_id: number, customer_id: number | null) =>
  invoke<SaleLineRate>("cmd_resolve_sale_line_rate", { item_id, customer_id });

export type SaleQuantity = {
  sell_unit_id?: number | null;
  sell_unit_code?: string;
  sell_unit_label?: string;
  basis_unit_id?: number;
  basis_unit_code?: string;
  basis_unit_label?: string;
  measure?: number | null;
  whole_units_only?: boolean;
};

type RateFields = {
  rate_milli_paise?: number | null;
  rate_basis?: RateBasis;
  explicit_rate?: boolean;
};

export type SaleCartLine = CartLine & RateFields & SaleQuantity & {
  entered_unit_id?: number;
  sale_item_id?: number;
  has_catalogue_rate?: boolean;
  require_resolved_rate?: boolean;
  editing_rate_basis?: RateBasis;
};

export type SaleLineSnapshot = SaleQuantity & RateFields & {
  entered_qty?: number;
  entered_unit_id?: number;
  entered_unit_code?: string;
  entered_unit_label?: string;
  basis_qty?: number;
  piece_qty?: number;
  gross_paise?: number;
  line_discount_paise?: number;
  bill_discount_paise?: number;
  net_paise?: number;
  returned_basis_qty?: number;
  rate_source?: RateSource;
  measure_unit_label?: string | null;
};

export type SalePreviewLine = SaleLineSnapshot & {
  line_value_paise: number;
  line_subtotal_paise: number;
  unknown_cost: boolean;
};

export type SaleCartPreview = {
  lines: SalePreviewLine[];
  cart_subtotal_paise: number;
  cart_total_paise: number;
  bill_discount_paise: number;
};

export type SnapshotSaleItem = SaleItem & SaleLineSnapshot;
export type SaleTotals = Sale & { refund_total_paise?: number; net_total_paise?: number };

export function saleNetTotal(sale: { total: number; refund_total_paise?: number; net_total_paise?: number }) {
  return sale.net_total_paise ?? (sale.total - (sale.refund_total_paise ?? 0));
}

export function saleWireLine(line: SaleCartLine) {
  const { kind, item_id, formula_id, qty, price, unit_type, line_discount, shade_note, display_name,
    entered_unit_id, rate_milli_paise, rate_basis, explicit_rate, sale_item_id } = line;
  return { kind, item_id, formula_id, qty, price, unit_type, line_discount, shade_note,
    display_name: line.item_name ?? display_name ?? null, entered_unit_id,
    rate_milli_paise: explicit_rate ? rate_milli_paise : undefined,
    rate_basis: explicit_rate ? rate_basis : undefined, explicit_rate, sale_item_id };
}

export type SaleWireLine = ReturnType<typeof saleWireLine>;

export function variationQuantity(v: SaleVariation): SaleQuantity {
  return {
    sell_unit_id: v.sell_unit_id,
    sell_unit_code: v.sell_unit,
    sell_unit_label: v.unit_label,
    basis_unit_id: v.stock_unit_id,
    basis_unit_code: v.stock_unit_code,
    measure: v.measure,
    whole_units_only: v.whole_units_only || (v.measure != null && v.sell_unit === "pc"),
  };
}

export const rateLabel = (rate: number, unit: string) => `₹${rateInput(rate)} / ${unit}`;

export function snapshotSellLabel({ basis_unit_label, measure_unit_label }: SaleLineSnapshot) {
  if (!basis_unit_label || !measure_unit_label) return undefined;
  const prefix = `${basis_unit_label} / `;
  return measure_unit_label.startsWith(prefix) ? measure_unit_label.slice(prefix.length) || undefined : undefined;
}

export function snapshotQuantity(line: SaleLineSnapshot & { qty: number; unit_type: string }) {
  if (line.measure != null && line.piece_qty != null && line.basis_qty != null && line.basis_unit_code) {
    const piece = snapshotSellLabel(line);
    return {
      qty: formatQtyNumber(line.piece_qty),
      unit: piece === "Piece" ? "pc" : piece ?? "piece",
      basis: `${formatQtyNumber(line.basis_qty)} ${line.basis_unit_code}`,
    };
  }
  return { qty: formatQtyNumber(line.qty), unit: line.unit_type, basis: undefined };
}

export function snapshotRate(line: SaleLineSnapshot) {
  if (line.rate_milli_paise == null) return null;
  const unit = line.rate_basis === "per_piece"
    ? (snapshotSellLabel(line) ?? (line.measure != null ? "piece" : line.entered_unit_code ?? "pc"))
    : (line.basis_unit_code ?? line.entered_unit_code ?? "");
  return { rupees: rateInput(line.rate_milli_paise), unit };
}

export type SalePriceEdit = {
  id: number; sale_id: number; sale_item_id: number; item_id: number | null;
  piece_qty: number; basis_qty: number; measure: number | null; measure_unit_label: string | null;
  before_rate_milli: number | null; before_rate_basis: RateBasis | null; after_rate_milli: number; after_rate_basis: RateBasis;
  before_total_paise: number | null; after_total_paise: number; reference_sale_item_id: number | null;
  edited_by: number; edited_at: number;
};

export const listSalePriceEdits = (sale_id: number) =>
  invoke<SalePriceEdit[]>("cmd_list_price_edits", { sale_id });

export function wholePiecesAvailable(basisQty: number, measure: number) {
  return Math.floor((basisQty + 1e-9) / measure);
}
