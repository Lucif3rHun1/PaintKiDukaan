import { useRef, useState } from "react";
import { useQuery } from "@tanstack/react-query";

import { Alert, Button, Card, Field, LoadError, Select } from "../../components/ui";
import { extractError } from "../../lib/extractError";
import { INLINE_ERROR_META } from "../../lib/query";
import { routes } from "../../lib/routes";
import { useGlobalShortcuts } from "../../lib/shortcuts/useGlobalShortcuts";
import { isAppError } from "../../lib/types";
import { listCustomerTypes } from "../customerTypes/api";
import { createCustomer, updateCustomer } from "./api";
import type { Customer, CustomerUpdate } from "../types";

const PHONE_RE = /^[6-9]\d{9}$/;
const INPUT_CLASS = "input focus-visible:ring-2 focus-visible:ring-ring focus-visible:ring-offset-2";

interface Props {
  /** The customer to edit; omitted to create one. */
  initial?: Customer;
  role: "owner" | "cashier" | "stocker";
  onSaved: (c: Customer) => void;
  onCancel: () => void;
}

export function CustomerForm({ initial, role, onSaved, onCancel }: Props) {
  const isOwner = role === "owner";
  const formRef = useRef<HTMLFormElement>(null);
  const [name, setName] = useState(initial?.name ?? "");
  const [phone, setPhone] = useState(initial?.phone ?? "");
  // null = untouched: on create it follows the Retailer default once types load.
  const [typeId, setTypeId] = useState<string | null>(initial ? String(initial.customer_type_id ?? "") : null);
  const [notes, setNotes] = useState(initial?.notes ?? "");
  const [flagged, setFlagged] = useState(initial?.is_flagged ?? false);
  const [opening, setOpening] = useState(initial ? String(initial.opening_balance_paise / 100) : "0");
  const [error, setError] = useState<string | null>(null);
  const [existingId, setExistingId] = useState<number | null>(null);
  const [busy, setBusy] = useState(false);

  const types = useQuery({ queryKey: ["customer-types"], queryFn: () => listCustomerTypes(), meta: INLINE_ERROR_META });
  const typeValue = typeId ?? String(types.data?.find((t) => t.name === "Retailer")?.id ?? "");

  useGlobalShortcuts({ onSave: () => formRef.current?.requestSubmit() });

  async function submit(e: React.SyntheticEvent<HTMLFormElement>) {
    e.preventDefault();
    if (busy) return;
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
      ...(isOwner ? { is_flagged: flagged, opening_balance_paise: Math.round(Number(opening || "0") * 100) } : {}),
    };
    setBusy(true);
    try {
      if (!initial) {
        onSaved(await createCustomer(fields));
        return;
      }
      // Only what changed: a cashier's edit must not resend owner-only fields.
      const patch: CustomerUpdate = {};
      for (const [key, value] of Object.entries(fields) as [keyof typeof fields, unknown][]) {
        if (value !== (initial[key as keyof Customer] ?? null)) Object.assign(patch, { [key]: value });
      }
      onSaved(Object.keys(patch).length ? await updateCustomer(initial.id, patch) : initial);
    } catch (err) {
      if (isAppError(err) && err.existing_id != null) setExistingId(err.existing_id);
      else setError(extractError(err));
    } finally {
      setBusy(false);
    }
  }

  return (
    <form ref={formRef} onSubmit={submit} className="grid gap-4">
      <Card depth="flat" className="gap-4 p-4">
        <Field label="Name" required>
          <input value={name} onChange={(e) => setName(e.target.value)} required autoComplete="off" spellCheck={false} className={INPUT_CLASS} />
        </Field>

        <Field label="Phone" required>
          <input
            value={phone}
            onChange={(e) => setPhone(e.target.value)}
            inputMode="numeric"
            pattern="[6-9][0-9]{9}"
            maxLength={10}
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
            options={[{ value: "", label: "—" }, ...(types.data ?? []).map((t) => ({ value: String(t.id), label: t.name }))]}
            size="md"
          />
          {types.error ? (
            <LoadError compact error={types.error} title="Couldn't load customer types" onRetry={() => void types.refetch()} className="mt-1" />
          ) : null}
        </Field>

        {isOwner ? (
          <>
            <Field label="Opening balance (₹)" hint="What they owed before using this app.">
              <input value={opening} onChange={(e) => setOpening(e.target.value)} type="number" min={0} step="0.01" autoComplete="off" className={INPUT_CLASS} />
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

        <div className="flex justify-end gap-2 border-t border-border pt-4">
          <Button type="button" variant="secondary" onClick={onCancel} disabled={busy}>
            Cancel
          </Button>
          <Button type="submit" loading={busy} disabled={busy} shortcut="Ctrl+S">
            {initial ? "Save" : "Add customer"}
          </Button>
        </div>
      </Card>
    </form>
  );
}
