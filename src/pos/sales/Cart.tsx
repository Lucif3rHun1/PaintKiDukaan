import { Lock, ShoppingCart, X } from "lucide-react";
import {
  Button,
  EmptyState,
  MoneyInput,
  MoneyStatic,
  QtyInput,
  Select,
  StockStatusBadge,
} from "../../components/ui";
import { toTitleCase } from "../../lib/format/titleCase";
import { formatRupeesFromPaise } from "../../lib/money";
import { computeLineValue } from "@/lib/cartMath";
import { isDecimalUnit, type SaleKind } from "./useSaleDraft";
import { useUnitPrecision } from "../../lib/unitPrecision";
import type { CartLine } from "../types";
import type { SaleUnit } from "../../domain/types";
import type { MoneyInputProps } from "../../components/ui/MoneyInput";
import type { SaleMoneyField } from "../../lib/security/idleCheckpoint";

interface CartProps {
  lines: CartLine[];
  kind: SaleKind;
  canOwner: boolean;
  saleUnits: SaleUnit[];
  onUpdateLine: (index: number, patch: Partial<CartLine>) => void;
  onRemoveLine: (index: number) => void;
  onQtyChange: (index: number, rawQty: number) => void;
  onAmountChange: (index: number, amountPaise: number) => void;
  onSetLastUsedUnit: (unit: string) => void;
  moneySlot?: (key: Extract<SaleMoneyField, `line:${string}`>) => MoneyInputProps["raw"];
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
}: CartProps) {
  const precisionOf = useUnitPrecision();
  if (lines.length === 0) {
    return <EmptyState icon={ShoppingCart} title="Cart is empty" description="Scan or search an item (F2)." />;
  }
  // Rate and line discount are owner-only on final bills.
  const priceLocked = !canOwner && kind === "final";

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
            const decUnit = isDecimalUnit(l.unit_type, precisionOf);
            // Gross, as before: qty × rate. The net after the line discount shows under it.
            const gross = l.qty * l.price;
            return (
              <tr
                key={l.item_id != null ? `i-${l.item_id}` : l.formula_id != null ? `f-${l.formula_id}` : `c-${i}`}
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
                    <StockStatusBadge qty={l.current_qty_at_add} reorderLevel={l.min_stock_at_add} />
                  ) : (
                    <span className="text-muted-foreground">–</span>
                  )}
                </td>
                <td className="py-1.5 pr-2">
                  <div className="flex items-center gap-1.5">
                    <QtyInput
                      value={l.qty}
                      precision={precisionOf(l.unit_type)}
                      min={decUnit ? 0.001 : 1}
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
                    ) : (
                      <span className="text-xs text-muted-foreground">{l.unit_type}</span>
                    )}
                  </div>
                </td>
                <td className="py-1.5 pr-2">
                  <MoneyInput ariaLabel={`Rate for line ${i + 1}`} raw={moneySlot?.(`line:${i}:rate`)} value={l.price} onChange={(v) => onUpdateLine(i, { price: v })} disabled={priceLocked} className="w-24" />
                </td>
                <td className="py-1.5 pr-2">
                  <MoneyInput
                    value={l.line_discount}
                    ariaLabel={`Discount for line ${i + 1}`}
                    raw={moneySlot?.(`line:${i}:discount`)}
                    onChange={(v) => onUpdateLine(i, { line_discount: Math.max(0, v) })}
                    min={0}
                    disabled={priceLocked}
                    zeroLabel="-"
                    className="w-24"
                  />
                </td>
                <td className="whitespace-nowrap py-1.5 pr-2 text-right">
                  {decUnit ? (
                    // Editable for mtr/kg: typing an amount recomputes the qty.
                    <MoneyInput ariaLabel={`Amount for line ${i + 1}`} raw={moneySlot?.(`line:${i}:amount`)} value={gross} onChange={(v) => onAmountChange(i, v)} disabled={l.price <= 0} className="w-28" />
                  ) : (
                    <span className="inline-flex items-center gap-1">
                      <Lock className="size-3 text-muted-foreground" aria-label="Amount follows qty × rate" />
                      <MoneyStatic paise={gross} className="font-medium" />
                    </span>
                  )}
                  {l.line_discount > 0 ? (
                    <div className="text-xs text-muted-foreground tabular-nums">
                      = {formatRupeesFromPaise(computeLineValue(l.qty, l.price, l.line_discount))}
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
