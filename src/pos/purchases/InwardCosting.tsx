import { useRef, useState } from "react";
import { Alert, Button, Field, InlineDialog, MoneyInput, MoneyStatic, Select } from "../../components/ui";
import { parseRateInput, rateInput } from "../../domain/items/groupedApi";
import { tryParseRupeesToPaise } from "../../lib/money";
import { formatQty } from "../../lib/format/qty";
import { useRawMoney } from "../../lib/security/useIdleCheckpoint";
import type { CompleteInward, InwardPaymentMode, InwardRate, InwardReceipt, InwardReceiptItem } from "../types";

const MAX_AMOUNT = 100_000_000_000;
const modes: { value: InwardPaymentMode; label: string }[] = [
  { value: "cash", label: "Cash" }, { value: "upi", label: "UPI" }, { value: "card", label: "Card" },
  { value: "bank", label: "Bank" }, { value: "cheque", label: "Cheque" },
];
type RateBasis = InwardRate["rate_basis"];
type RateEdit = { basis: RateBasis; values: Partial<Record<RateBasis, string>> };
type AmountName = "discount" | "freight" | "tax" | "payment" | `line:${number}`;
type LineEdit = { cost: RateEdit; mrp: RateEdit };
const emptyRate: RateEdit = { basis: "per_basis", values: {} };
const emptyLine: LineEdit = { cost: emptyRate, mrp: emptyRate };

function amountFor(rate: InwardRate, line: InwardReceiptItem) {
  const qty = rate.rate_basis === "per_piece" ? line.piece_qty : line.basis_qty;
  const product = BigInt(Math.round(qty * 1000)) * BigInt(rate.rate_milli);
  if (product > 9_007_199_254_740_992_000n) throw new Error("Quantity × rate is outside the supported range.");
  const amount = Number((product + 500_000n) / 1_000_000n);
  if (amount > MAX_AMOUNT) throw new Error("Line amount is outside the allowed range.");
  return amount;
}

function enteredRate(edit: RateEdit): InwardRate | null {
  const rate = parseRateInput(edit.values[edit.basis] ?? "");
  return rate == null ? null : { rate_milli: rate, rate_basis: edit.basis };
}

function switchBasis(edit: RateEdit, basis: RateBasis, measure: number | null): RateEdit {
  if (edit.basis === basis || edit.values[basis] != null) return { ...edit, basis };
  try {
    const rate = enteredRate(edit);
    if (!rate) return { ...edit, basis };
    const measureMilli = BigInt(Math.round((measure ?? 1) * 1000));
    if (measureMilli <= 0n) return { ...edit, basis };
    const divisor = basis === "per_piece" ? 1000n : measureMilli;
    const dividend = BigInt(rate.rate_milli) * (basis === "per_piece" ? measureMilli : 1000n);
    return dividend % divisor === 0n && dividend / divisor <= 9_007_199_254_740_992n
      ? { basis, values: { ...edit.values, [basis]: rateInput(Number(dividend / divisor)) } }
      : { ...edit, basis };
  } catch {
    return { ...edit, basis };
  }
}

export function InwardCosting({ receipt, busy, error, onClose, onComplete }: {
  receipt: InwardReceipt;
  busy: boolean;
  error: string;
  onClose: () => void;
  onComplete: (req: CompleteInward) => void;
}) {
  const [edits, setEdits] = useState<Record<number, LineEdit>>({});
  const [amounts, setAmounts] = useState<Partial<Record<AmountName, number>>>({});
  const [tender, setTender] = useState<InwardPaymentMode>("cash");
  const [reference, setReference] = useState("");
  const raw = useRawMoney<AmountName>();
  const form = useRef<HTMLFormElement>(null);
  const financial = receipt.receipt_kind === "purchase";
  const free = receipt.receipt_kind === "free";
  let req: CompleteInward | null = null;
  let validation = "";
  let total = 0;
  const previews: Record<number, number> = {};
  const readAmount = (field: AmountName) => {
    const pending = raw.current.current[field];
    if (pending == null) return amounts[field] ?? 0;
    if (!pending.trim()) return 0;
    const amount = tryParseRupeesToPaise(pending);
    if (amount == null) throw new Error("Enter a valid non-negative money amount.");
    return amount;
  };
  try {
    if (financial && receipt.vendor_id == null) throw new Error("A vendor is required to complete a purchase.");
    const lines = free ? [] : receipt.items.map((line) => {
      const edit = edits[line.id] ?? emptyLine;
      const cost = enteredRate(edit.cost);
      const mrp = enteredRate(edit.mrp);
      const discount = financial ? readAmount(`line:${line.id}`) : 0;
      if (financial && (cost == null || cost.rate_milli <= 0)) throw new Error(`Enter a positive cost for ${line.item_name}.`);
      const gross = cost ? amountFor(cost, line) : 0;
      if (discount > gross) throw new Error(`Line discount exceeds the cost of ${line.item_name}.`);
      previews[line.id] = gross - discount;
      return {
        line_id: line.id, entered_qty: line.entered_qty, cost,
        ...(financial && { line_discount_paise: discount }), ...(mrp && { mrp }),
      };
    });
    const subtotal = Object.values(previews).reduce((sum, value) => sum + value, 0);
    const discount = financial ? readAmount("discount") : 0;
    const freight = financial ? readAmount("freight") : 0;
    const tax = financial ? readAmount("tax") : 0;
    const paid = financial ? readAmount("payment") : 0;
    if (discount > subtotal) throw new Error("Bill discount exceeds subtotal.");
    total = financial ? subtotal - discount + freight + tax : 0;
    if (subtotal > MAX_AMOUNT || total > MAX_AMOUNT) throw new Error("Total is outside the allowed range.");
    if (financial && total <= 0) throw new Error("Purchase total must be positive.");
    if (paid > total) throw new Error("Paid now cannot exceed the total.");
    req = {
      purchase_id: receipt.id, lines,
      ...(financial && { discount_paise: discount, freight_paise: freight, tax_paise: tax }),
      ...(paid > 0 && { paid_now: { amount_paise: paid, mode: tender, ...(reference.trim() && { reference: reference.trim() }) } }),
    };
  } catch (e) {
    validation = e instanceof Error ? e.message : "Costing is invalid.";
  }

  function money(field: AmountName, label: string) {
    return <Field label={label}>
      <MoneyInput ariaLabel={label} value={amounts[field] ?? 0} raw={raw.slot(field)} min={0}
        onChange={(value) => setAmounts((current) => ({ ...current, [field]: value }))} />
    </Field>;
  }

  function rateField(line: InwardReceiptItem, edit: LineEdit, key: "cost" | "mrp", index: number) {
    const current = edit[key];
    const name = key === "cost" ? "Cost" : "MRP (optional)";
    const prefix = `inward-rate-${line.id}-${key}`;
    const update = (next: RateEdit) => setEdits((old) => ({
      ...old, [line.id]: { ...old[line.id] ?? emptyLine, [key]: next },
    }));
    return <div className="grid gap-2 sm:grid-cols-2">
      <Field label={`${name} basis`} htmlFor={`${prefix}-basis`}>
        <Select id={`${prefix}-basis`} value={current.basis} onChange={(e) => {
          const basis = e.target.value === "per_piece" ? "per_piece" : "per_basis";
          update(switchBasis(current, basis, line.measure));
        }} options={[
          { value: "per_piece", label: "Per piece / sell unit" },
          { value: "per_basis", label: `Per ${line.basis_unit_code}` },
        ]} />
      </Field>
      <Field label={`${name} (₹)`} htmlFor={prefix} hint="Up to five decimal places.">
        <input id={prefix} aria-label={`${name} for line ${index + 1}`} inputMode="decimal" className="input h-10 w-full px-3"
          value={current.values[current.basis] ?? ""} onChange={(e) => update({
            ...current, values: { ...current.values, [current.basis]: e.target.value },
          })} />
      </Field>
    </div>;
  }

  return (
    <InlineDialog open onClose={() => { if (!busy) onClose(); }} size="lg" title={`Complete costing · ${receipt.purchase_number}`}
      description="Stock was already received. Completing the costing does not post stock again.">
      <form ref={form} className="space-y-4" onSubmit={(e) => {
        e.preventDefault();
        if (req && !busy) onComplete(req);
      }}>
        {free ? <p>Free goods finalize at zero cost with no payable.</p> : receipt.items.map((line, index) => {
          const edit = edits[line.id] ?? emptyLine;
          return <fieldset key={line.id} className="space-y-3 rounded-lg border border-border p-3" disabled={busy}>
            <legend className="px-1 font-medium">{line.item_name}</legend>
            <p className="text-sm text-muted-foreground">{formatQty(line.entered_qty, line.entered_unit_code)} entered · {formatQty(line.basis_qty, line.basis_unit_code)} in stock</p>
            {rateField(line, edit, "cost", index)}
            {rateField(line, edit, "mrp", index)}
            {financial && money(`line:${line.id}`, `Line discount for ${line.item_name}`)}
            {previews[line.id] != null && <MoneyStatic paise={previews[line.id]} />}
          </fieldset>;
        })}
        {!financial && !free && <p className="text-sm text-muted-foreground">Leave cost blank for opening stock with an unknown cost.</p>}
        {financial && <fieldset disabled={busy} className="grid gap-3 sm:grid-cols-2">
          {money("discount", "Bill discount")}
          {money("freight", "Freight")}
          {money("tax", "Tax")}
          {money("payment", "Paid now")}
          <Field label="Payment mode" htmlFor="inward-payment-mode">
            <Select id="inward-payment-mode" value={tender} options={modes} onChange={(e) => {
              const mode = modes.find(({ value }) => value === e.target.value)?.value;
              if (mode) setTender(mode);
            }} />
          </Field>
          <Field label="Payment reference" htmlFor="inward-payment-ref">
            <input id="inward-payment-ref" className="input h-10 w-full px-3" value={reference} onChange={(e) => setReference(e.target.value)} />
          </Field>
          <div className="flex items-center gap-2 font-semibold">Computed total: {req ? <MoneyStatic paise={total} /> : "—"}</div>
        </fieldset>}
        {validation && <p role="status" className="text-sm text-muted-foreground">{validation}</p>}
        {error && <Alert variant="destructive" title="Costing not completed">{error}</Alert>}
        <Button type="submit" loading={busy} disabled={!req}>Finalize costing</Button>
      </form>
    </InlineDialog>
  );
}
