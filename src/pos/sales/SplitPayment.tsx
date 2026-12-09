import { useEffect, useRef } from "react";
import { X } from "lucide-react";
import { Badge, Button, MoneyInput } from "../../components/ui";
import type { PaymentMode, PaymentSplit } from "../types";
import { getPref, setPref } from "../../lib/storage";
import type { MoneyInputProps } from "../../components/ui/MoneyInput";

interface Props {
  total: number;
  splits: PaymentSplit[];
  onChange: (splits: PaymentSplit[]) => void;
  /**
   * When true, a "Balance" tender button appears. Settles against the
   * customer's outstanding ledger via customer_payments instead of paying
   * out cash. Only meaningful when the linked sale has a customer
   * (walk-in sales have no balance to settle against).
   */
  balanceTenderAvailable?: boolean;
  /** Where the last-used mode is remembered; returns keep their own. */
  prefKey?: string;
  moneySlot?: (mode: PaymentMode) => MoneyInputProps["raw"];
  preserveInitialSplits?: boolean;
}

type QuickPaymentMode = Exclude<PaymentMode, "balance">;

const PAYMENT_MODE_BUTTONS: readonly {
  readonly value: QuickPaymentMode;
  readonly label: string;
}[] = [
  { value: "cash", label: "Cash" },
  { value: "upi", label: "UPI" },
  { value: "card", label: "Card" },
  { value: "bank", label: "Bank" },
  { value: "cheque", label: "Cheque" },
];

export const PAYMENT_MODE_LABELS: Record<PaymentMode, string> = {
  cash: "Cash",
  upi: "UPI",
  card: "Card",
  bank: "Bank",
  cheque: "Cheque",
  balance: "Dues",
};

/** Older payments were saved with these modes. */
const LEGACY_MODE_LABELS: Record<string, string> = { neft: "Bank", other: "Other" };

/** Label for a stored mode, or a comma list of them: "cash,upi" → "Cash, UPI". */
export function paymentModeLabel(modes: string): string {
  return modes
    .split(",")
    .map((m) => PAYMENT_MODE_LABELS[m as PaymentMode] ?? LEGACY_MODE_LABELS[m] ?? m)
    .join(", ");
}

export function SplitPayment({ total, splits, onChange, balanceTenderAvailable, prefKey = "sale:lastPaymentMode", moneySlot, preserveInitialSplits }: Props) {
  const rootRef = useRef<HTMLDivElement>(null);
  const pendingFocusIndex = useRef<number | null>(null);
  const initializedDefaultSplit = useRef(false);

  const prevTotal = useRef(total);
  useEffect(() => {
    if (!initializedDefaultSplit.current) {
      initializedDefaultSplit.current = true;
      if (!preserveInitialSplits && total > 0 && splits.length === 0) {
        const savedMode = getPref<QuickPaymentMode>(prefKey, "cash");
        onChange([{ mode: savedMode, amount: total }]);
      }
    } else if (
      prevTotal.current !== total &&
      splits.length === 1 &&
      // Only a split that was tracking the total follows it: a loaded FBill's
      // or restored draft's part payment must survive the 0 -> total jump.
      splits[0].amount === prevTotal.current
    ) {
      onChange([{ ...splits[0], amount: total }]);
    }
    prevTotal.current = total;
  }, [onChange, prefKey, preserveInitialSplits, splits, total]);

  useEffect(() => {
    const index = pendingFocusIndex.current;
    if (index === null) return;
    focusAmountInput(index);
    pendingFocusIndex.current = null;
  }, [splits.length]);

  function focusAmountInput(index: number) {
    const input = rootRef.current?.querySelectorAll<HTMLInputElement>(
      "[data-payment-amount] input",
    )[index];
    input?.focus();
    input?.select();
  }

  function addOrFocusSplit(mode: QuickPaymentMode | "balance") {
    setPref(prefKey, mode);
    const existingIndex = splits.findIndex((split) => split.mode === mode);
    if (existingIndex >= 0) {
      focusAmountInput(existingIndex);
      return;
    }

    const currentTotal = splits.reduce((sum, s) => sum + s.amount, 0);
    // Never block adding a second tender: when the first already covers the
    // total the new row starts at 0, and the save guard ("set every payment
    // above ₹0") forces the cashier to size both rows before saving. Editing
    // the new row then refills the first via handleChange.
    pendingFocusIndex.current = splits.length;
    const remaining = Math.max(0, total - currentTotal);
    const amount = splits.length === 0 ? total : remaining;
    onChange([...splits, { mode, amount }]);
  }

  function handleChange(index: number, patch: Partial<PaymentSplit>) {
    const next = splits.map((s, i) => (i === index ? { ...s, ...patch } : s));
    // First split is the running remainder — re-fill it whenever any
    // later split changes. Editing the first split itself is a direct commit.
    if (next.length > 1 && index !== 0 && patch.amount !== undefined) {
      const others = next
        .slice(1)
        .reduce((sum, s) => sum + s.amount, 0);
      next[0] = {
        ...next[0],
        amount: Math.max(0, total - others),
      };
    }
    // M3: Clamp first split so total doesn't exceed bill total
    if (index === 0 && patch.amount !== undefined) {
      const othersSum = next.slice(1).reduce((sum, s) => sum + s.amount, 0);
      next[0] = { ...next[0], amount: Math.min(next[0].amount, Math.max(0, total - othersSum)) };
    }
    onChange(next);
  }

  function removeSplit(index: number) {
    moneySlot?.(splits[index].mode)?.onChange(undefined);
    const remaining = splits.filter((_, i) => i !== index);
    if (remaining.length === 1 && total > 0) {
      remaining[0] = { ...remaining[0], amount: total };
    } else if (remaining.length > 1) {
      const othersSum = remaining.slice(1).reduce((sum, s) => sum + s.amount, 0);
      remaining[0] = { ...remaining[0], amount: Math.max(0, total - othersSum) };
    }
    onChange(remaining);
  }

  return (
    <div ref={rootRef} className="space-y-2">
      <div className="flex items-center justify-between">
        <p className="text-sm font-medium text-foreground">Payments</p>
      </div>

      <div data-payment-modes className="flex flex-wrap gap-2">
        {PAYMENT_MODE_BUTTONS.map((mode) => (
          <Button
            key={mode.value}
            type="button"
            variant="outline"
            size="sm"
            aria-pressed={splits.some((split) => split.mode === mode.value)}
            onClick={() => addOrFocusSplit(mode.value)}
          >
            {mode.label}
          </Button>
        ))}
        {balanceTenderAvailable && (
          <Button
            key="balance"
            type="button"
            variant="outline"
            size="sm"
            aria-pressed={splits.some((split) => split.mode === "balance")}
            onClick={() => addOrFocusSplit("balance")}
            title="Settles against the customer's outstanding ledger instead of paying out cash"
          >
            {PAYMENT_MODE_LABELS.balance}
          </Button>
        )}
      </div>

      {splits.map((split, index) => (
        <div
          key={index}
          className="grid grid-cols-[auto_9rem_auto] items-center gap-2"
        >
          <Badge variant={split.mode === "balance" ? "info" : "muted"} size="sm">
            {PAYMENT_MODE_LABELS[split.mode]}
          </Badge>
          <div data-payment-amount>
            <MoneyInput
              ariaLabel={`${PAYMENT_MODE_LABELS[split.mode]} amount`}
              raw={moneySlot?.(split.mode)}
              value={split.amount}
              onChange={(amount) => handleChange(index, { amount })}
              min={0}
            />
          </div>
          <Button
            variant="destructive"
            size="icon-sm"
            icon={X}
            type="button"
            onClick={() => removeSplit(index)}
            aria-label="Remove payment"
          />
        </div>
      ))}
    </div>
  );
}
