import { useRef, useState } from "react";
import { useQuery, useQueryClient } from "@tanstack/react-query";

import { Alert, Button, DatePicker, Field, Money, MoneyInput, Radio, Skeleton } from "../../components/ui";
import { extractError } from "../../lib/extractError";
import { toast } from "../../lib/feedback/toast";
import { formatRupeesFromPaise } from "../../lib/money";
import { INLINE_ERROR_META, invalidateCustomerViews } from "../../lib/query";
import { useShortcut } from "../../lib/shortcuts";
import { useGlobalShortcuts } from "../../lib/shortcuts/useGlobalShortcuts";
import { getPref, setPref } from "../../lib/storage";
import { todayLocalYyyymmdd } from "../../lib/date";
import { PAYMENT_MODE_LABELS } from "../../pos/sales/SplitPayment";
import { toTitleCase } from "../../lib/format/titleCase";
import { customerOutstanding, recordCustomerPayment } from "./api";

const MODES = ["cash", "upi", "card", "bank", "cheque"] as const;
const LAST_MODE_KEY = "customerPayment:lastMode";

interface Props {
  customer: { id: number; name: string };
  /** Settle against this final bill of the customer. */
  saleId?: number;
  defaultAmount?: number;
  onSaved: () => void;
  onCancel: () => void;
}

/** Money received from a customer: on account, or against one bill. */
export function PaymentForm({ customer, saleId, defaultAmount = 0, onSaved, onCancel }: Props) {
  const queryClient = useQueryClient();
  const formRef = useRef<HTMLFormElement>(null);
  const [amount, setAmount] = useState(defaultAmount);
  const [mode, setMode] = useState<string>(() => {
    const last = getPref(LAST_MODE_KEY, "upi");
    return (MODES as readonly string[]).includes(last) ? last : "upi";
  });
  const [reference, setReference] = useState("");
  const [date, setDate] = useState(todayLocalYyyymmdd);
  const [notes, setNotes] = useState("");
  const [error, setError] = useState<string | null>(null);
  const [busy, setBusy] = useState(false);

  const balance = useQuery({
    queryKey: ["customer-outstanding", customer.id],
    queryFn: () => customerOutstanding(customer.id),
    meta: INLINE_ERROR_META,
  });
  const due = balance.data?.outstanding ?? 0;

  useShortcut({
    key: "f",
    alt: true,
    scope: "global",
    allowInInputs: true,
    description: "Full balance",
    onMatch: () => {
      if (due > 0) setAmount(due);
    },
  });
  const save = () => formRef.current?.requestSubmit();
  useGlobalShortcuts({ onSave: save });
  // Global like Alt+F: the form lives in a dialog, where page-scope keys are off.
  useShortcut({ key: "F9", scope: "global", allowInInputs: true, description: "Save payment", onMatch: save });

  async function submit(e: React.SyntheticEvent<HTMLFormElement>) {
    e.preventDefault();
    if (busy) return;
    setError(null);
    if (!(amount > 0)) {
      setError("Enter an amount above ₹0.");
      return;
    }
    setBusy(true);
    try {
      const out = await recordCustomerPayment({
        customer_id: customer.id,
        amount,
        mode,
        date,
        note: notes.trim() || null,
        reference: mode === "cash" ? null : reference.trim() || null,
        sale_id: saleId ?? null,
      });
      queryClient.setQueryData(["customer-outstanding", customer.id], out);
      void invalidateCustomerViews(queryClient);
      setPref(LAST_MODE_KEY, mode);
      toast.success(
        `${formatRupeesFromPaise(amount)} received from ${toTitleCase(customer.name)} · balance now ${formatRupeesFromPaise(out.outstanding)}`,
      );
      onSaved();
    } catch (err) {
      setError(extractError(err));
    } finally {
      setBusy(false);
    }
  }

  return (
    <form ref={formRef} onSubmit={submit} className="grid gap-4">
      <div className="flex items-end justify-between border-b border-border pb-3">
        <p className="text-sm text-muted-foreground">{saleId ? "Outstanding (all bills)" : "Balance due now"}</p>
        <div aria-live="polite" className="text-xl font-semibold">
          {balance.isPending ? (
            <Skeleton className="h-7 w-28" />
          ) : balance.isError ? (
            <span className="text-sm font-normal text-muted-foreground">Unavailable</span>
          ) : (
            <Money paise={due} balance="receivable" />
          )}
        </div>
      </div>

      <Field label="Amount" required>
        <div className="flex items-center gap-2">
          <MoneyInput value={amount} onChange={setAmount} min={0} required autoFocus className="flex-1 [&_input]:text-lg [&_input]:font-semibold" />
          <Button type="button" variant="outline" size="sm" shortcut="Alt+F" disabled={!(due > 0)} onClick={() => setAmount(due)}>
            Full balance
          </Button>
        </div>
      </Field>

      <fieldset>
        <legend className="mb-1 text-sm font-medium text-foreground">Mode</legend>
        <div className="flex flex-wrap gap-x-4">
          {MODES.map((m) => (
            <Radio key={m} name="payment-mode" label={PAYMENT_MODE_LABELS[m]} checked={mode === m} onChange={() => setMode(m)} />
          ))}
        </div>
      </fieldset>

      <div className="grid gap-4 sm:grid-cols-2">
        {mode !== "cash" ? (
          <Field label="Reference">
            <input
              value={reference}
              onChange={(e) => setReference(e.target.value)}
              placeholder={mode === "cheque" ? "Cheque no." : "UTR / txn id"}
              autoComplete="off"
              spellCheck={false}
              className="input focus-visible:ring-2 focus-visible:ring-ring focus-visible:ring-offset-2"
            />
          </Field>
        ) : null}
        <Field label="Date" required>
          <DatePicker value={date} onChange={setDate} />
        </Field>
      </div>

      <Field label="Notes">
        <input
          value={notes}
          onChange={(e) => setNotes(e.target.value)}
          autoComplete="off"
          className="input focus-visible:ring-2 focus-visible:ring-ring focus-visible:ring-offset-2"
        />
      </Field>

      {balance.data && amount > due ? (
        <Alert variant="warning">More than the customer's outstanding. The extra stays on the account as credit.</Alert>
      ) : null}
      {error ? <Alert variant="destructive">{error}</Alert> : null}

      <div className="flex justify-end gap-2 border-t border-border pt-4">
        <Button type="button" variant="secondary" onClick={onCancel} disabled={busy}>
          Cancel
        </Button>
        <Button type="submit" loading={busy} disabled={busy} shortcut="F9">
          Record payment
        </Button>
      </div>
    </form>
  );
}
