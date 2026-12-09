import { useLayoutEffect, useRef, useState } from "react";
import { useQuery } from "@tanstack/react-query";

import { Alert, Button, Card, Field, LoadError, MoneyInput, Select } from "../../components/ui";
import { extractError } from "../../lib/extractError";
import { commitPendingMoneyEdit, hasRejectedMoneyEdit } from "../../lib/moneyEdit";
import { routes } from "../../lib/routes";
import { InterruptedWriteNotice } from "../../lib/security/appLock";
import { useIdleEditor, type IdleEditorSlot } from "../../lib/security/idleEditor";
import { useRawMoney } from "../../lib/security/useIdleCheckpoint";
import { useGlobalShortcuts } from "../../lib/shortcuts/useGlobalShortcuts";
import { isAppError } from "../../lib/types";
import { listCustomerTypes } from "../customerTypes/api";
import { createCustomer, updateCustomer } from "./api";
import type { Customer, CustomerUpdate } from "../types";

const PHONE_RE = /^[6-9]\d{9}$/;
const INPUT_CLASS = "input focus-visible:ring-2 focus-visible:ring-ring focus-visible:ring-offset-2";

/** Digits only; drops a pasted +91 / 91 / 0 prefix (only once the number is too long, so a real 91… number survives typing). */
export function normalizePhone(raw: string): string {
  let d = raw.replace(/\D/g, "");
  if (d.length > 10 && d.startsWith("91")) d = d.slice(2);
  else if (d.length > 10 && d.startsWith("0")) d = d.slice(1);
  return d.slice(0, 10);
}

interface Props {
  /** The customer to edit; omitted to create one. */
  initial?: Customer;
  role: "owner" | "cashier" | "stocker";
  onSaved: (c: Customer) => void;
  onCancel: () => void;
  onDirty?: () => void;
  idle?: IdleEditorSlot<"customer">;
}

export function CustomerForm({ initial, role, onSaved, onCancel, onDirty, idle }: Props) {
  const isOwner = role === "owner";
  const editor = useIdleEditor("customer", initial ? routes.customer(initial.id) : routes.customers, idle, onDirty);
  const { memory, write } = editor;
  const ownerFields = isOwner ? memory?.ownerFields : undefined;
  const raw = useRawMoney<"opening">(ownerFields?.raw);
  const formRef = useRef<HTMLFormElement>(null);
  const [name, setName] = useState(memory?.name ?? initial?.name ?? "");
  const [phone, setPhone] = useState(memory?.phone ?? initial?.phone ?? "");
  // null = untouched: on create it follows the Retailer default once types load.
  const [typeId, setTypeId] = useState<string | null>(memory?.typeId ?? (initial ? String(initial.customer_type_id ?? "") : null));
  const [notes, setNotes] = useState(memory?.notes ?? initial?.notes ?? "");
  const [flagged, setFlagged] = useState(ownerFields?.flagged ?? initial?.is_flagged ?? false);
  const [opening, setOpening] = useState(ownerFields?.opening ?? initial?.opening_balance_paise ?? 0);
  const [error, setError] = useState<string | null>(null);
  const [existingId, setExistingId] = useState<number | null>(null);
  const [busy, setBusy] = useState(false);

  const types = useQuery({ queryKey: ["customer-types"], queryFn: () => listCustomerTypes() });
  const typeValue = typeId ?? String(types.data?.find((t) => t.name === "Retailer")?.id ?? "");
  const typeUnavailable = !!memory?.typeId && typeValue === memory.typeId
    && !types.data?.some((type) => String(type.id) === typeValue);

  useLayoutEffect(() => editor.commit(() => {
    const interruptedWrite = write.active.current || write.blocked;
    if (!editor.dirty.current && !interruptedWrite && Object.keys(raw.current.current).length === 0) return null;
    return {
      name, phone, typeId: typeValue, notes, interruptedWrite,
      ownerFields: isOwner ? { flagged, opening, raw: raw.current.current } : undefined,
    };
  }));

  useGlobalShortcuts({ onSave: () => {
    commitPendingMoneyEdit(formRef.current);
    formRef.current?.requestSubmit();
  } });

  async function submit(e: React.SyntheticEvent<HTMLFormElement>) {
    e.preventDefault();
    if (busy || write.blocked || typeUnavailable || hasRejectedMoneyEdit(formRef.current)) return;
    setError(null);
    setExistingId(null);
    if (!PHONE_RE.test(phone)) {
      setError("Phone must be 10 digits, starting with 6-9");
      return;
    }
    const fields = {
      name: name.trim(),
      phone,
      customer_type_id: typeValue ? Number(typeValue) : null,
      notes: notes.trim() || null,
      ...(isOwner ? { is_flagged: flagged, opening_balance_paise: opening } : {}),
    };
    const attempt = write.begin();
    if (!attempt) return;
    const live = () => attempt.live() && formRef.current !== null;
    setBusy(true);
    try {
      if (!initial) {
        const saved = await createCustomer(fields);
        if (!live()) return;
        editor.dirty.current = false;
        onSaved(saved);
        return;
      }
      // Only what changed: a cashier's edit must not resend owner-only fields.
      const patch: CustomerUpdate = {};
      for (const [key, value] of Object.entries(fields) as [keyof typeof fields, unknown][]) {
        if (value !== (initial[key as keyof Customer] ?? null)) Object.assign(patch, { [key]: value });
      }
      const saved = Object.keys(patch).length ? await updateCustomer(initial.id, patch) : initial;
      if (!live()) return;
      editor.dirty.current = false;
      onSaved(saved);
    } catch (err) {
      if (!live()) return;
      if (isAppError(err) && err.existing_id != null) setExistingId(err.existing_id);
      else setError(extractError(err));
    } finally {
      attempt.finish();
      if (live()) setBusy(false);
    }
  }

  return (
    <form ref={formRef} onChange={editor.markDirty} onSubmit={submit} className="grid gap-4">
      <Card depth="flat" className="gap-4 p-4">
        <Field label="Name" required>
          <input value={name} onChange={(e) => setName(e.target.value)} required autoComplete="off" spellCheck={false} className={INPUT_CLASS} />
        </Field>

        <Field label="Phone" required>
          <input
            value={phone}
            onChange={(e) => setPhone(normalizePhone(e.target.value))}
            inputMode="numeric"
            pattern="[6-9][0-9]{9}"
            required
            autoComplete="off"
            className={INPUT_CLASS}
          />
          {existingId != null ? (
            <p role="alert" className="mt-1 text-sm text-destructive">
              Another customer has this phone.{" "}
              <a href={routes.customer(existingId)} onClick={onCancel} className="font-medium underline underline-offset-2">
                Open existing customer
              </a>
            </p>
          ) : null}
        </Field>

        <Field label="Type">
          <Select
            value={typeValue}
            onChange={(e) => setTypeId(e.target.value)}
            options={[
              { value: "", label: "—" },
              ...typeUnavailable ? [{ value: typeValue, label: types.isPending ? "Checking selected type…" : "Selected type unavailable" }] : [],
              ...(types.data ?? []).map((t) => ({ value: String(t.id), label: t.name })),
            ]}
            size="md"
          />
          {types.error ? (
            <LoadError compact error={types.error} title="Couldn't load customer types" onRetry={() => void types.refetch()} className="mt-1" />
          ) : null}
        </Field>

        {isOwner ? (
          <>
            <Field label="Opening balance (₹)" hint="What they owed before using this app.">
              <MoneyInput value={opening} onChange={setOpening} raw={raw.slot("opening")} min={0} ariaLabel="Opening balance (₹)" />
            </Field>
            <label className="flex items-center gap-2 text-sm">
              <input type="checkbox" checked={flagged} onChange={(e) => setFlagged(e.target.checked)} className="h-4 w-4" />
              Flagged: bills need an acknowledgement
            </label>
          </>
        ) : null}

        <Field label="Notes">
          <textarea value={notes} onChange={(e) => setNotes(e.target.value)} rows={2} className={INPUT_CLASS} />
        </Field>

        {error ? <Alert variant="destructive">{error}</Alert> : null}
        {write.blocked && <InterruptedWriteNotice />}

        <div className="flex justify-end gap-2 border-t border-border pt-4">
          <Button type="button" variant="secondary" onClick={onCancel} disabled={busy}>
            Cancel
          </Button>
          <Button type="submit" loading={busy} disabled={busy || write.blocked || typeUnavailable} shortcut="Ctrl+S">
            {initial ? "Save" : "Add customer"}
          </Button>
        </div>
      </Card>
    </form>
  );
}
