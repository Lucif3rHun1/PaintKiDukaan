import { useLayoutEffect, useRef, useState } from "react";
import { useQuery, useQueryClient } from "@tanstack/react-query";

import { Alert, Button, DatePicker, Field, InlineDialog, LoadError, Money, MoneyInput, Radio, Skeleton } from "../../components/ui";
import { extractError } from "../../lib/extractError";
import { toast } from "../../lib/feedback/toast";
import { formatRupeesFromPaise } from "../../lib/money";
import { commitPendingMoneyEdit, hasRejectedMoneyEdit } from "../../lib/moneyEdit";
import { invalidateCustomerViews, invalidateVendorViews } from "../../lib/query";
import { useShortcut } from "../../lib/shortcuts";
import { useGlobalShortcuts } from "../../lib/shortcuts/useGlobalShortcuts";
import { getPref, setPref } from "../../lib/storage";
import { todayLocalYyyymmdd } from "../../lib/date";
import { routes } from "../../lib/routes";
import { paymentCheckpointKey, readIdlePaymentTarget } from "../../lib/security/idleCheckpoint";
import { useIdleEditor } from "../../lib/security/idleEditor";
import { useRawMoney } from "../../lib/security/useIdleCheckpoint";
import { useClaimedWrite } from "../../lib/useClaimedWrite";
import { PAYMENT_MODE_LABELS } from "../../pos/sales/SplitPayment";
import { toTitleCase } from "../../lib/format/titleCase";
import { getVendor, recordVendorPayment, vendorOutstanding } from "../vendors/api";
import { getCustomer } from "../ipc";
import { customerOutstanding, recordCustomerPayment } from "./api";

const MODES = ["cash", "upi", "card", "bank", "cheque"] as const;

const PARTY = {
  customer: {
    key: "customer-outstanding",
    lastModeKey: "customerPayment:lastMode",
    balance: "receivable",
    full: "Full balance",
    over: "More than the customer's outstanding. The extra stays on the account as credit.",
    submit: "Record payment",
  },
  vendor: {
    key: "vendor-outstanding",
    lastModeKey: "vendorPayment:lastMode",
    balance: "payable",
    full: "Full payable",
    over: "More than the payable. The extra stays with the vendor as an advance.",
    submit: "Pay vendor",
  },
} as const;

interface Party {
  id: number;
  name: string;
}

type Props = { onSaved: () => void; onCancel: () => void; onBusyChange?: (busy: boolean) => void; host?: string; unavailable?: boolean } & (
  | {
      customer: Party;
      /** Settle against this final bill of the customer. */
      saleId?: number;
      defaultAmount?: number;
    }
  | { vendor: Party }
);

export function useIdlePaymentTarget(host: string) {
  const [target] = useState(() => readIdlePaymentTarget(host));
  return target;
}

export function PartyPaymentDialog({
  kind, selection, host, onClose, sale,
}: {
  kind: "customer" | "vendor";
  selection: { id: number; name?: string } | null;
  host: string;
  onClose: () => void;
  sale?: { id: number; due: number; title: string; description: string };
}) {
  const id = selection?.id;
  const [busy, setBusy] = useState(false);
  const partyQ = useQuery<Party | null>({
    queryKey: [kind, id],
    queryFn: () => kind === "customer" ? getCustomer(id!) : getVendor(id!),
    enabled: id !== undefined && selection?.name === undefined,
  });
  const party = selection?.name !== undefined ? { id: selection.id, name: selection.name }
    : partyQ.data?.id === id ? partyQ.data : null;
  const title = sale?.title ?? `${kind === "vendor" ? "Pay vendor" : "Record payment"}${party ? ` · ${toTitleCase(party.name)}` : ""}`;

  return (
    <InlineDialog open={selection !== null} onClose={onClose} dismissible={!busy} title={title} description={sale?.description} size="md">
      {selection && (party ? (
        <PaymentForm
          key={party.id}
          {...(kind === "customer"
            ? { customer: party, saleId: sale?.id, defaultAmount: sale?.due }
            : { vendor: party })}
          host={host}
          unavailable={sale !== undefined && sale.due <= 0}
          onBusyChange={setBusy}
          onSaved={onClose}
          onCancel={onClose}
        />
      ) : partyQ.isPending ? <Skeleton aria-label="Checking payment account" className="h-24" />
        : partyQ.isError ? <LoadError compact error={partyQ.error} title="Couldn't check payment account" onRetry={() => void partyQ.refetch()} />
        : <Alert variant="warning">Payment account not found. No payment can be submitted.</Alert>)}
    </InlineDialog>
  );
}

/** Money received from a customer (on account, or against one bill), or paid to a vendor. */
export function PaymentForm(props: Props) {
  const { onSaved, onCancel } = props;
  const isVendor = "vendor" in props;
  const party = isVendor ? props.vendor : props.customer;
  const saleId = isVendor ? undefined : props.saleId;
  const partyKind = isVendor ? "vendor" : "customer";
  const target = { partyKind, partyId: party.id, saleId: saleId ?? null } as const;
  const host = props.host ?? (isVendor ? routes.vendor(party.id) : saleId ? routes.sale(saleId) : routes.customer(party.id));
  const editor = useIdleEditor("payment", paymentCheckpointKey(host, target));
  const { memory, write } = editor;
  const raw = useRawMoney<"amount">(memory?.raw);
  const copy = PARTY[isVendor ? "vendor" : "customer"];
  const queryClient = useQueryClient();
  const refresh = () => isVendor ? invalidateVendorViews(queryClient) : invalidateCustomerViews(queryClient);
  const intent = useClaimedWrite(refresh, paymentCheckpointKey(host, target));
  const formRef = useRef<HTMLFormElement>(null);
  const [amount, setAmount] = useState(memory?.amount ?? (isVendor ? undefined : props.defaultAmount) ?? 0);
  const [mode, setMode] = useState<typeof MODES[number]>(() => {
    const last = getPref<string>(copy.lastModeKey, "upi");
    return memory?.mode ?? MODES.find((mode) => mode === last) ?? "upi";
  });
  const [reference, setReference] = useState(memory?.reference ?? "");
  const [date, setDate] = useState(() => memory?.date ?? todayLocalYyyymmdd());
  const [notes, setNotes] = useState(memory?.notes ?? "");
  const [error, setError] = useState<string | null>(null);
  const [busy, setBusy] = useState(false);

  const balance = useQuery<{ outstanding: number }>({
    queryKey: [copy.key, party.id],
    queryFn: () => (isVendor ? vendorOutstanding(party.id) : customerOutstanding(party.id)),
  });
  const due = balance.data?.outstanding ?? 0;
  const blocked = write.blocked || props.unavailable;

  useLayoutEffect(() => editor.commit(() => {
    const interruptedWrite = write.active.current || write.blocked;
    if (!editor.dirty.current && !interruptedWrite && Object.keys(raw.current.current).length === 0) return null;
    return { ...target, amount, raw: raw.current.current, mode, reference, date, notes, interruptedWrite };
  }));

  const fillDue = () => {
    if (blocked || busy || !(due > 0)) return;
    editor.markDirty();
    raw.clear();
    setAmount(due);
  };

  useShortcut({
    key: "f",
    alt: true,
    scope: "global",
    allowInInputs: true,
    description: copy.full,
    onMatch: fillDue,
  });
  // The amount is still being typed: commit it before the submit reads it.
  const save = () => {
    if (blocked || busy || write.active.current) return;
    commitPendingMoneyEdit(formRef.current);
    formRef.current?.requestSubmit();
  };
  useGlobalShortcuts({ onSave: save });
  // Global like Alt+F: the form lives in a dialog, where page-scope keys are off.
  useShortcut({ key: "F9", scope: "global", allowInInputs: true, description: "Save payment", onMatch: save });

  async function submit(e: React.SyntheticEvent<HTMLFormElement>) {
    e.preventDefault();
    if (busy || blocked) return;
    setError(null);
    // A rejected amount was never written through: saving it would write the
    // previous amount instead of the one on screen.
    if (hasRejectedMoneyEdit(formRef.current)) return;
    if (!(amount > 0)) {
      setError("Enter an amount above ₹0.");
      return;
    }
    const attempt = write.begin();
    if (!attempt) return;
    const live = () => attempt.live() && formRef.current !== null;
    setBusy(true);
    props.onBusyChange?.(true);
    try {
      const note = notes.trim() || null;
      const ref = mode === "cash" ? null : reference.trim() || null;
      const result = isVendor
        ? await intent.run("record_vendor_payment", party.id, { vendor_id: party.id, amount, mode, date, notes: note, reference: ref }, recordVendorPayment)
        : await intent.run("record_customer_payment", party.id, { customer_id: party.id, amount, mode, date, note, reference: ref, sale_id: saleId ?? null }, recordCustomerPayment);
      if (!result || !live()) return;
      const out = result.value;
      queryClient.setQueryData([copy.key, party.id], out);
      void refresh();
      setPref(copy.lastModeKey, mode);
      const paid = formatRupeesFromPaise(amount);
      const now = formatRupeesFromPaise(out.outstanding);
      toast.success(
        isVendor
          ? `${paid} paid to ${toTitleCase(party.name)} · payable now ${now}`
          : `${paid} received from ${toTitleCase(party.name)} · balance now ${now}`,
      );
      editor.dirty.current = false;
      onSaved();
    } catch (err) {
      if (live()) setError(extractError(err));
    } finally {
      attempt.finish();
      if (live()) {
        setBusy(false);
        props.onBusyChange?.(false);
      }
    }
  }

  return (
    <form ref={formRef} onChange={editor.markDirty} onSubmit={submit} className="grid gap-4">
      <div className="flex items-end justify-between border-b border-border pb-3">
        <p className="text-sm text-muted-foreground">{isVendor ? "Payable now" : saleId ? "Outstanding (all bills)" : "Balance due now"}</p>
        <div aria-live="polite" className="text-xl font-semibold">
          {balance.isPending ? (
            <Skeleton className="h-7 w-28" />
          ) : balance.isError ? (
            <span className="text-sm font-normal text-muted-foreground">Unavailable</span>
          ) : (
            <Money paise={due} balance={copy.balance} />
          )}
        </div>
      </div>

      <Field label="Amount" required>
        <div className="flex items-center gap-2">
          <MoneyInput value={amount} onChange={setAmount} raw={raw.slot("amount")} min={0} required autoFocus disabled={busy} className="flex-1 [&_input]:text-lg [&_input]:font-semibold" />
          <Button type="button" variant="outline" size="sm" shortcut="Alt+F" disabled={busy || blocked || !(due > 0)} onClick={fillDue}>
            {copy.full}
          </Button>
        </div>
      </Field>

      <fieldset disabled={busy}>
        <legend className="mb-1 text-sm font-medium text-foreground">Mode</legend>
        <div className="flex flex-wrap gap-x-4">
          {MODES.map((m) => (
            <Radio key={m} name="payment-mode" label={PAYMENT_MODE_LABELS[m]} checked={mode === m} onChange={() => setMode(m)} />
          ))}
        </div>
      </fieldset>

      <fieldset disabled={busy} className="grid min-w-0 gap-4 sm:grid-cols-2">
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
          <DatePicker value={date} onChange={(value) => { editor.markDirty(); setDate(value); }} maxDate={todayLocalYyyymmdd()} />
        </Field>
      </fieldset>

      <Field label="Notes">
        <input
          disabled={busy}
          value={notes}
          onChange={(e) => setNotes(e.target.value)}
          autoComplete="off"
          className="input focus-visible:ring-2 focus-visible:ring-ring focus-visible:ring-offset-2"
        />
      </Field>

      {balance.data && amount > due ? <Alert variant="warning">{copy.over}</Alert> : null}
      {error ? <Alert variant="destructive">{error}</Alert> : null}
      {intent.dialog}
      {write.blocked ? (
        <Alert variant="warning" title="Check whether this payment was recorded">
          The app locked during submission. This form won’t submit again. Check the fresh payment history before starting a new payment.
          If you can’t view the history, ask the owner to check it.
        </Alert>
      ) : props.unavailable ? <Alert variant="warning">This bill no longer has an amount due.</Alert> : null}

      <div className="flex justify-end gap-2 border-t border-border pt-4">
        <Button type="button" variant="secondary" onClick={onCancel} disabled={busy}>
          Cancel
        </Button>
        <Button type="submit" loading={busy} disabled={busy || blocked} shortcut="F9">
          {copy.submit}
        </Button>
      </div>
    </form>
  );
}
