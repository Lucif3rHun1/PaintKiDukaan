import { useLayoutEffect, useRef, useState } from "react";

import { Alert, Button, Card, Field, MoneyInput } from "../../components/ui";
import { extractError } from "../../lib/extractError";
import { commitPendingMoneyEdit, hasRejectedMoneyEdit } from "../../lib/moneyEdit";
import { routes } from "../../lib/routes";
import { InterruptedWriteNotice } from "../../lib/security/appLock";
import { useIdleEditor, type IdleEditorSlot } from "../../lib/security/idleEditor";
import { useRawMoney } from "../../lib/security/useIdleCheckpoint";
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
  idle?: IdleEditorSlot<"vendor">;
}

export function VendorForm({ initial, defaultName = "", onSaved, onCancel, idle }: Props) {
  const isOwner = useSecurity((s) => s.session.user?.role === "owner");
  const editor = useIdleEditor("vendor", initial ? routes.vendor(initial.id) : routes.vendors, idle);
  const { memory, write } = editor;
  const ownerFields = isOwner ? memory?.ownerFields : undefined;
  const raw = useRawMoney<"opening">(ownerFields?.raw);
  const formRef = useRef<HTMLFormElement>(null);
  const [name, setName] = useState(memory?.name ?? initial?.name ?? defaultName);
  const [phone, setPhone] = useState(memory?.phone ?? initial?.phone ?? "");
  const [notes, setNotes] = useState(memory?.notes ?? initial?.notes ?? "");
  const [opening, setOpening] = useState(ownerFields?.opening ?? initial?.opening_balance ?? 0);
  const [error, setError] = useState<string | null>(null);
  const [busy, setBusy] = useState(false);

  useLayoutEffect(() => editor.commit(() => {
    const interruptedWrite = write.active.current || write.blocked;
    if (!editor.dirty.current && !interruptedWrite && Object.keys(raw.current.current).length === 0) return null;
    return {
      name, phone, notes, interruptedWrite,
      ownerFields: isOwner ? { opening, raw: raw.current.current } : undefined,
    };
  }));

  useGlobalShortcuts({ onSave: () => {
    commitPendingMoneyEdit(formRef.current);
    formRef.current?.requestSubmit();
  } });

  async function submit(e: React.SyntheticEvent<HTMLFormElement>) {
    e.preventDefault();
    if (busy || write.blocked || hasRejectedMoneyEdit(formRef.current)) return;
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
      ...(isOwner ? { opening_balance: opening } : {}),
    };
    const attempt = write.begin();
    if (!attempt) return;
    const live = () => attempt.live() && formRef.current !== null;
    setBusy(true);
    try {
      if (!initial) {
        const saved = await createVendor(fields);
        if (live()) {
          editor.dirty.current = false;
          onSaved(saved);
        }
        return;
      }
      // Only what changed: the opening balance is owner-only on the backend.
      const patch: VendorUpdate = {};
      for (const [key, value] of Object.entries(fields) as [keyof typeof fields, unknown][]) {
        if (value !== (initial[key] ?? null)) Object.assign(patch, { [key]: value });
      }
      const saved = Object.keys(patch).length ? await updateVendor(initial.id, patch) : initial;
      if (!live()) return;
      editor.dirty.current = false;
      onSaved(saved);
    } catch (err) {
      if (live()) setError(extractError(err));
    } finally {
      attempt.finish();
      if (live()) setBusy(false);
    }
  }

  return (
    <form ref={formRef} onChange={editor.markDirty} onSubmit={submit} className="grid gap-4">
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
            <MoneyInput value={opening} onChange={setOpening} raw={raw.slot("opening")} min={0} ariaLabel="Opening balance (₹)" />
          </Field>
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
          <Button type="submit" loading={busy} disabled={busy || write.blocked} shortcut="Ctrl+S">
            {initial ? "Save" : "Add vendor"}
          </Button>
        </div>
      </Card>
    </form>
  );
}
