import { useRef, useState } from "react";

import { Alert, Button, Card, Field } from "../../components/ui";
import { extractError } from "../../lib/extractError";
import { useSecurity } from "../../lib/security/state";
import { useGlobalShortcuts } from "../../lib/shortcuts/useGlobalShortcuts";
import { createVendor, updateVendor } from "./api";
import type { Vendor, VendorUpdate } from "../types";

const PHONE_RE = /^[6-9]\d{9}$/;
const INPUT_CLASS = "input focus-visible:ring-2 focus-visible:ring-ring focus-visible:ring-offset-2";

interface Props {
  /** The vendor to edit; omitted to create one. */
  initial?: Vendor;
  /** Prefills Name on create (the name typed in the inward vendor picker). */
  defaultName?: string;
  onSaved: (v: Vendor) => void;
  onCancel: () => void;
}

export function VendorForm({ initial, defaultName = "", onSaved, onCancel }: Props) {
  const isOwner = useSecurity((s) => s.session.user?.role === "owner");
  const formRef = useRef<HTMLFormElement>(null);
  const [name, setName] = useState(initial?.name ?? defaultName);
  const [phone, setPhone] = useState(initial?.phone ?? "");
  const [notes, setNotes] = useState(initial?.notes ?? "");
  const [opening, setOpening] = useState(initial ? String(initial.opening_balance / 100) : "0");
  const [error, setError] = useState<string | null>(null);
  const [busy, setBusy] = useState(false);

  useGlobalShortcuts({ onSave: () => formRef.current?.requestSubmit() });

  async function submit(e: React.SyntheticEvent<HTMLFormElement>) {
    e.preventDefault();
    if (busy) return;
    setError(null);
    if (!name.trim()) {
      setError("Name is required");
      return;
    }
    if (phone && !PHONE_RE.test(phone)) {
      setError("Phone must be 10 digits, starting with 6-9");
      return;
    }
    const fields = {
      name: name.trim(),
      phone: phone || null,
      notes: notes.trim() || null,
      ...(isOwner ? { opening_balance: Math.round(Number(opening || "0") * 100) } : {}),
    };
    setBusy(true);
    try {
      if (!initial) {
        onSaved(await createVendor(fields));
        return;
      }
      // Only what changed: the opening balance is owner-only on the backend.
      const patch: VendorUpdate = {};
      for (const [key, value] of Object.entries(fields) as [keyof typeof fields, unknown][]) {
        if (value !== (initial[key] ?? null)) Object.assign(patch, { [key]: value });
      }
      onSaved(Object.keys(patch).length ? await updateVendor(initial.id, patch) : initial);
    } catch (err) {
      setError(extractError(err));
    } finally {
      setBusy(false);
    }
  }

  return (
    <form ref={formRef} onSubmit={submit} className="grid gap-4">
      <Card depth="flat" className="gap-4 p-4">
        <Field label="Name" required>
          <input
            value={name}
            onChange={(e) => setName(e.target.value)}
            required
            data-autofocus
            autoComplete="off"
            spellCheck={false}
            className={INPUT_CLASS}
          />
        </Field>

        <Field label="Phone">
          <input
            value={phone}
            onChange={(e) => setPhone(e.target.value)}
            inputMode="numeric"
            pattern="[6-9][0-9]{9}"
            maxLength={10}
            autoComplete="off"
            className={INPUT_CLASS}
          />
        </Field>

        {isOwner ? (
          <Field label="Opening balance (₹)" hint="What the shop owed them before using this app.">
            <input value={opening} onChange={(e) => setOpening(e.target.value)} type="number" min={0} step="0.01" autoComplete="off" className={INPUT_CLASS} />
          </Field>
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
            {initial ? "Save" : "Add vendor"}
          </Button>
        </div>
      </Card>
    </form>
  );
}
