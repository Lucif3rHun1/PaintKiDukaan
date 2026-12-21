import { Lock, ShoppingCart, X } from "lucide-react";
import {
  Button,
  EmptyState,
  MoneyInput,
  MoneyStatic,
  QtyInput,
  Select,
  Skeleton,
  StockStatusBadge,
} from "../../components/ui";
import { toTitleCase } from "../../lib/format/titleCase";
import { formatQty } from "../../lib/format/qty";
import { formatRupeesFromPaise } from "../../lib/money";
import { convertedRate } from "./cartMath";
import { usePosUnitPrecision, type SaleKind } from "./useSaleDraft";
import { stepForPrecision } from "../../lib/unitPrecision";
import { rateLabel, wholePiecesAvailable, type RateBasis, type SaleCartLine, type SaleLineRate, type SalePreviewLine } from "./rates";
import type { SaleUnit } from "../../domain/types";
import type { MoneyInputProps } from "../../components/ui/MoneyInput";
import type { SaleMoneyField } from "../../lib/security/idleCheckpoint";

interface CartProps {
  lines: SaleCartLine[];
  kind: SaleKind;
  canOwner: boolean;
  saleUnits: SaleUnit[];
  onUpdateLine: (index: number, patch: Partial<SaleCartLine>) => void;
  onRemoveLine: (index: number) => void;
  onQtyChange: (index: number, rawQty: number) => void;
  onAmountChange: (index: number, amountPaise: number, rateMilli?: number | null) => void;
  onSetLastUsedUnit: (unit: string) => void;
  moneySlot?: (key: Extract<SaleMoneyField, `line:${string}`>) => MoneyInputProps["raw"];
  previewLines?: SalePreviewLine[];
  checkingTotals?: boolean;
  rates?: (SaleLineRate | undefined)[];
  lineIssues?: (string | null)[];
  onChangeEnteredUnit?: (index: number, unit: string, id: number) => void;
}

/** One row per line; DOM order is the Tab order: name (FBill), Qty, Rate, Disc, Amount (mtr/kg), remove. */
export function Cart({
  lines,
  kind,
  canOwner,
  saleUnits,
  onUpdateLine,
  onRemoveLine,
  onQtyChange,
  onAmountChange,
  onSetLastUsedUnit,
  moneySlot,
  previewLines,
  checkingTotals,
  rates,
  lineIssues,
  onChangeEnteredUnit,
}: CartProps) {
  const { precisionOf } = usePosUnitPrecision();
  if (lines.length === 0) {
    return <EmptyState icon={ShoppingCart} title="Cart is empty" description="Scan or search an item (F2)." />;
  }
  const discountLocked = !canOwner && kind === "final";

  return (
    <div className="overflow-x-auto">
      <table className="w-full text-sm">
        <thead className="border-b border-border text-left text-xs text-muted-foreground">
          <tr>
            <th className="w-8 py-2 text-center font-medium">#</th>
            <th className="py-2 pr-2 font-medium">Item</th>
            <th className="py-2 pr-2 font-medium">Stock</th>
            <th className="py-2 pr-2 font-medium">Qty</th>
            <th className="py-2 pr-2 text-right font-medium">Rate</th>
            <th className="py-2 pr-2 text-right font-medium">Disc</th>
            <th className="py-2 pr-2 text-right font-medium">Amount</th>
            <th className="w-8 py-2">
              <span className="sr-only">Remove</span>
            </th>
          </tr>
        </thead>
        <tbody>
          {lines.map((l, i) => {
            const name = l.item_name ? toTitleCase(l.item_name) : `#${l.item_id}`;
            const precision = precisionOf(l.unit_type);
            const resolved = rates?.[i];
            const preview = previewLines?.[i];
            const snapshot = l.sale_item_id != null && l.rate_milli_paise != null;
            const rate = l.explicit_rate ? l.rate_milli_paise : preview?.rate_milli_paise
              ?? (snapshot ? l.rate_milli_paise : resolved?.rate_milli_paise)
              ?? (l.kind === "formula" ? l.price * 1000 : null);
            const authoritativeMode = l.explicit_rate ? l.rate_basis : preview?.rate_basis
              ?? (snapshot ? l.rate_basis : resolved?.rate_basis);
            const mode = l.editing_rate_basis ?? authoritativeMode ?? "per_basis";
            const measured = l.measure != null && l.basis_unit_code != null && l.sell_unit_code != null
              && l.sell_unit_code !== l.basis_unit_code;
            const needsEntry = !l.explicit_rate && !snapshot && (
              l.item_id != null ? l.has_catalogue_rate === false || resolved?.rate_milli_paise === 0 : l.kind === "item"
            );
            const rateUnit = (basis: RateBasis) => basis === "per_piece" ? l.sell_unit_code ?? "piece" : l.basis_unit_code ?? l.unit_type;
            const currentMode = authoritativeMode ?? "per_basis";
            const otherMode = currentMode === "per_piece" ? "per_basis" : "per_piece";
            const converted = measured && rate != null ? convertedRate(rate, l.measure!, currentMode === "per_piece") : null;
            const rateValue = needsEntry || mode !== currentMode ? null : rate;
            return (
              <tr
                key={l.sale_item_id != null ? `s-${l.sale_item_id}` : l.item_id != null ? `i-${l.item_id}` : `c-${i}`}
                className="border-b border-border"
              >
                <td className="py-1.5 text-center text-xs text-muted-foreground tabular-nums">{i + 1}</td>
                <td className="min-w-40 py-1.5 pr-2">
                  {kind === "fbill" ? (
                    <input
                      type="text"
                      aria-label={`Line ${i + 1} name`}
                      value={l.item_name ?? ""}
                      onChange={(e) => onUpdateLine(i, { item_name: e.target.value, display_name: e.target.value })}
                      placeholder="Item name"
                      className="input h-10 w-full px-2"
                    />
                  ) : (
                    <div className="font-medium text-foreground">{name}</div>
                  )}
                  {l.shade_note ? <div className="text-xs text-muted-foreground">{l.shade_note}</div> : null}
                </td>
                <td className="whitespace-nowrap py-1.5 pr-2">
                  {l.current_qty_at_add != null ? (
                    <>
                      <StockStatusBadge qty={l.current_qty_at_add} reorderLevel={l.min_stock_at_add}
                        unit={l.measure != null ? l.basis_unit_code : undefined} />
                      {measured && l.whole_units_only && l.measure! > 0 && l.current_qty_at_add > 0 && (
                        <div className="text-xs text-muted-foreground">
                          {formatQty(wholePiecesAvailable(l.current_qty_at_add, l.measure!), l.sell_unit_code!)}
                        </div>
                      )}
                    </>
                  ) : (
                    <span className="text-muted-foreground">–</span>
                  )}
                </td>
                <td className="py-1.5 pr-2">
                  <div className="flex items-center gap-1.5">
                    <QtyInput
                      value={l.qty}
                      precision={measured ? undefined : precision}
                      step={measured && l.whole_units_only && l.unit_type === l.basis_unit_code ? l.measure!
                        : precision === undefined ? undefined : stepForPrecision(precision)}
                      min={precision === undefined ? undefined : stepForPrecision(precision)}
                      disabled={precision === undefined}
                      ariaLabel={`Qty of ${name}`}
                      onChange={(v) => onQtyChange(i, v)}
                    />
                    {kind === "fbill" && l.item_id === null ? (
                      <Select
                        size="sm"
                        className="w-20"
                        aria-label={`Unit of line ${i + 1}`}
                        value={l.unit_type}
                        onChange={(e) => {
                          onSetLastUsedUnit(e.target.value);
                          onUpdateLine(i, { unit_type: e.target.value });
                        }}
                        options={saleUnits.map((u) => ({ value: u.code, label: u.label }))}
                      />
                    ) : measured && l.sell_unit_id != null && l.basis_unit_id != null && onChangeEnteredUnit ? (
                      <Select
                        size="sm"
                        aria-label={`Quantity unit for line ${i + 1}`}
                        value={l.unit_type}
                        disabled={precision === undefined || precisionOf(l.sell_unit_code!) === undefined
                          || precisionOf(l.basis_unit_code!) === undefined || !!lineIssues?.[i]?.includes("whole number")}
                        options={[
                          { value: l.sell_unit_code!, label: l.sell_unit_label || "Piece" },
                          { value: l.basis_unit_code!, label: l.basis_unit_label || l.basis_unit_code! },
                        ]}
                        onChange={(e) => onChangeEnteredUnit(i, e.target.value, e.target.value === l.sell_unit_code ? l.sell_unit_id! : l.basis_unit_id!)}
                      />
                    ) : (
                      <span className="text-xs text-muted-foreground">{l.unit_type}</span>
                    )}
                  </div>
                </td>
                <td className="py-1.5 pr-2">
                  {measured && <Select size="sm" aria-label={`Rate basis for line ${i + 1}`} value={mode}
                    options={[{ value: "per_piece", label: `Per piece (${rateUnit("per_piece")})` }, { value: "per_basis", label: `Per ${rateUnit("per_basis")}` }]}
                    onChange={(e) => {
                      moneySlot?.(`line:${i}:rate`)?.onChange(undefined);
                      onUpdateLine(i, { editing_rate_basis: e.target.value as RateBasis });
                    }}
                  />}
                  <MoneyInput key={mode} milliPaise required
                    ariaLabel={measured ? `Rate per ${rateUnit(mode)} for line ${i + 1}` : `Rate for line ${i + 1}`}
                    raw={moneySlot?.(`line:${i}:rate`)} value={rateValue ?? 0}
                    zeroLabel={rateValue == null ? "Enter price" : undefined}
                    min={0}
                    onChange={(v) => {
                      if (mode === currentMode && v === rateValue) return;
                      onUpdateLine(i, { price: Math.round(v / 1000), rate_milli_paise: v, rate_basis: mode, explicit_rate: true });
                    }}
                    className="min-w-24"
                  />
                  {needsEntry && <span className="block text-xs text-muted-foreground">Enter price</span>}
                  {converted && !needsEntry && (
                    <span className="block text-xs text-muted-foreground">
                      {converted.approximate ? "≈ " : ""}{rateLabel(converted.milli, rateUnit(otherMode))} (converted)
                    </span>
                  )}
                  {!l.explicit_rate && !snapshot && resolved?.reference_sale_item_id != null && (
                    <span className="block text-xs text-muted-foreground">
                      {needsEntry && resolved.rate_milli_paise != null
                        ? `Customer reference: ${rateLabel(resolved.rate_milli_paise, rateUnit(resolved.rate_basis))}`
                        : "Last agreed customer rate"}
                    </span>
                  )}
                  {lineIssues?.[i] && <span className="block text-xs text-destructive">{lineIssues[i]}</span>}
                </td>
                <td className="py-1.5 pr-2">
                  <MoneyInput
                    value={l.line_discount}
                    ariaLabel={`Discount for line ${i + 1}`}
                    raw={moneySlot?.(`line:${i}:discount`)}
                    onChange={(v) => onUpdateLine(i, { line_discount: Math.max(0, v) })}
                    min={0}
                    disabled={discountLocked}
                    zeroLabel="-"
                    className="w-24"
                  />
                </td>
                <td className="whitespace-nowrap py-1.5 pr-2 text-right">
                  {!preview ? (
                    checkingTotals && !lineIssues?.[i] ? <Skeleton aria-label={`Checking amount for line ${i + 1}`} className="ml-auto h-5 w-20" />
                      : <span className="text-muted-foreground">—</span>
                  ) : precision === 3 && !measured ? (
                    // Editable for mtr/kg: typing an amount recomputes the qty.
                    <MoneyInput ariaLabel={`Amount for line ${i + 1}`} raw={moneySlot?.(`line:${i}:amount`)} value={preview.line_value_paise} onChange={(v) => onAmountChange(i, v, rate)} disabled={rate == null || rate <= 0} className="w-28" />
                  ) : (
                    <span className="inline-flex items-center gap-1">
                      <Lock className="size-3 text-muted-foreground" aria-label="Amount follows qty × rate" />
                      <MoneyStatic paise={preview.line_value_paise} className="font-medium" />
                    </span>
                  )}
                  {preview?.net_paise != null && (preview.line_discount_paise || preview.bill_discount_paise) ? (
                    <div className="text-xs text-muted-foreground tabular-nums">
                      Net {formatRupeesFromPaise(preview.net_paise)}
                    </div>
                  ) : null}
                </td>
                <td className="py-1.5">
                  <Button
                    variant="destructive"
                    size="icon-sm"
                    icon={X}
                    type="button"
                    onClick={() => onRemoveLine(i)}
                    aria-label={`Remove ${name} from cart`}
                    title="Remove line"
                  />
                </td>
              </tr>
            );
          })}
        </tbody>
      </table>
    </div>
  );
}
