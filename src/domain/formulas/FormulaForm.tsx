import { useEffect, useLayoutEffect, useRef, useState } from "react";
import { useQuery, useQueryClient } from "@tanstack/react-query";
import { X } from "lucide-react";
import { Alert, Button, Card, Field, MoneyInput, PageHeader } from "../../components/ui";
import { setNavGuardActions, useDirtyForm } from "../../pos/hooks";
import { withLastQuery } from "../../lib/hooks/useHashQuery";
import { commitPendingMoneyEdit, hasRejectedMoneyEdit } from "../../lib/moneyEdit";
import { setHash } from "../../lib/navigate";
import { invalidateFormulaViews } from "../../lib/query";
import { routes } from "../../lib/routes";
import { useSecurity, type Role } from "../../lib/security/state";
import { InterruptedWriteNotice } from "../../lib/security/appLock";
import { useIdleEditor, type IdleEditorSlot } from "../../lib/security/idleEditor";
import { useRawMoney } from "../../lib/security/useIdleCheckpoint";
import { toast } from "../../lib/feedback/toast";
import { useShortcut } from "../../lib/shortcuts";
import { extractError } from "../../lib/extractError";
import { ItemSearchInput } from "@/components/ui/ItemSearchInput";
import { getItem } from "../items/api";
import { formatHitName } from "../items/display";
import { createFormula, updateFormula } from "./api";
import type { Formula, NewFormula, UpdateFormula } from "./api";

interface Props {
  /** Absent = create a new formula. */
  initial?: Formula;
  onSaved: (f: Formula) => void;
  onCancel: () => void;
  onDirty?: () => void;
  idle?: IdleEditorSlot<"formula">;
}

/** One card, no header of its own: #/formulas/new gives it a PageHeader, the edit dialog its title. */
export function FormulaForm({ initial, onSaved, onCancel, onDirty, idle }: Props) {
  const editor = useIdleEditor("formula", initial ? routes.formula(initial.id) : routes.newFormula, idle, onDirty);
  const { memory, write } = editor;
  const raw = useRawMoney<"price">(memory?.raw);
  const idRef = useRef<HTMLInputElement>(null);
  const formRef = useRef<HTMLFormElement>(null);
  const [idCode, setIdCode] = useState(initial?.id_code ?? memory?.idCode ?? "");
  const [name, setName] = useState(memory?.name ?? initial?.name ?? "");
  const [withBase, setWithBase] = useState(memory?.withBase ?? initial?.with_base ?? false);
  const [baseItemId, setBaseItemId] = useState<number | null>(memory ? memory.baseItemId : initial?.base_item_id ?? null);
  const [baseItemName, setBaseItemName] = useState(memory ? "" : initial?.base_item_name ?? "");
  const [price, setPrice] = useState(memory?.price ?? initial?.retail_price_paise ?? 0);
  const [error, setError] = useState<string | null>(null);
  const [fieldErrors, setFieldErrors] = useState<Record<string, string>>({});
  const [busy, setBusy] = useState(false);
  const verifyingBase = !!baseItemId && !baseItemName && baseItemId === memory?.baseItemId;
  const baseQ = useQuery({
    queryKey: ["idle-resumed-item", baseItemId],
    queryFn: () => getItem(baseItemId!),
    enabled: verifyingBase,
  });
  const baseVerified = !verifyingBase || (!baseQ.isError && baseQ.data?.id === baseItemId && baseQ.data.is_active);
  const baseMessage = baseQ.isPending ? "Checking the base item…" : "Base item unavailable. Clear it and pick an available item.";

  useLayoutEffect(() => editor.commit(() => {
    const interruptedWrite = write.active.current || write.blocked;
    if (!editor.dirty.current && !interruptedWrite && Object.keys(raw.current.current).length === 0) return null;
    return { idCode: initial ? "" : idCode, name, withBase, baseItemId, price, raw: raw.current.current, interruptedWrite };
  }));

  function validate(): boolean {
    const e: Record<string, string> = {};
    if (!initial && !idCode.trim()) e.id_code = "Required";
    if (withBase && !baseItemId) e.base_item_id = "Pick a base item";
    if (price < 0) e.retail_price_paise = "Cannot be negative";
    setFieldErrors(e);
    return Object.keys(e).length === 0;
  }

  async function submit(e: React.FormEvent) {
    e.preventDefault();
    if (busy || write.blocked || !baseVerified) return;
    setError(null);
    if (hasRejectedMoneyEdit(formRef.current) || !validate()) return;
    const attempt = write.begin();
    if (!attempt) return;
    const live = () => attempt.live() && formRef.current !== null;
    setBusy(true);
    try {
      const fields = {
        name: name.trim() || null,
        with_base: withBase,
        base_item_id: withBase ? baseItemId : null,
        retail_price_paise: price,
      } satisfies UpdateFormula;
      const payload: NewFormula = { ...fields, id_code: idCode.trim() };
      const saved = initial ? await updateFormula(initial.id, fields) : await createFormula(payload);
      if (!live()) return;
      toast.success(`${initial ? "Updated" : "Added"} ${saved.id_code}`);
      editor.dirty.current = false;
      onSaved(saved);
    } catch (err) {
      if (!live()) return;
      setError(extractError(err));
      idRef.current?.focus();
    } finally {
      attempt.finish();
      if (live()) setBusy(false);
    }
  }

  // Global + in inputs, like PaymentForm: the edit form lives in a dialog, where page-scope keys are off.
  // Esc is the PageHeader's back on #/formulas/new and the dialog's close in edit.
  useShortcut({
    key: "F9",
    scope: "global",
    allowInInputs: true,
    description: "Save formula",
    onMatch: () => {
      // Commit the amount still being typed before the submit reads the state.
      commitPendingMoneyEdit(formRef.current);
      formRef.current?.requestSubmit();
    },
  });

  return (
    <form ref={formRef} onChange={editor.markDirty} onSubmit={(e) => void submit(e)} className="w-full max-w-[40rem] space-y-4">
      <Card as="section" depth="flat" className="space-y-3 p-4">
        <div className="grid gap-3 sm:grid-cols-[10rem_1fr]">
          <Field label="Shade ID" required error={fieldErrors.id_code}>
            <input
              ref={idRef}
              autoFocus
              value={idCode}
              onChange={(e) => setIdCode(e.target.value)}
              readOnly={!!initial}
              placeholder="e.g. 8827"
              autoComplete="off"
              autoCorrect="off"
              autoCapitalize="none"
              spellCheck={false}
              className="input font-mono"
              aria-readonly={!!initial}
            />
          </Field>
          <Field label="Name" hint="Optional — shown after the shade ID">
            <input
              value={name}
              onChange={(e) => setName(e.target.value)}
              placeholder="e.g. Rose Beige"
              autoComplete="off"
              autoCorrect="off"
              autoCapitalize="none"
              spellCheck={false}
              className="input"
            />
          </Field>
        </div>
        <label className="flex items-center gap-2 text-sm">
          <input
            type="checkbox"
            checked={withBase}
            onChange={(e) => {
              setWithBase(e.target.checked);
              if (!e.target.checked) {
                setBaseItemId(null);
                setBaseItemName("");
              }
            }}
            className="h-4 w-4"
          />
          Mixed on a base (white / neutral / deep)
        </label>
        {withBase ? (
          <div className="space-y-1">
            {baseItemId ? (
              <div className="flex items-center gap-2 rounded border border-border bg-muted/40 px-2 py-1.5 text-sm">
                <span className="flex-1 truncate">
                  {baseItemName || (baseQ.data && baseVerified ? formatHitName(baseQ.data) : `Item #${baseItemId}`)}
                </span>
                <button
                  type="button"
                  onClick={() => { editor.markDirty(); setBaseItemId(null); setBaseItemName(""); }}
                  className="text-muted-foreground hover:text-foreground"
                  aria-label="Clear base item"
                >
                  <X className="h-3 w-3" />
                </button>
              </div>
            ) : (
              <ItemSearchInput
                scanEnabled={!busy && !write.blocked}
                onPick={(hit) => {
                  if ("sku_code" in hit) {
                    editor.markDirty();
                    setBaseItemId(hit.id);
                    setBaseItemName(formatHitName(hit));
                  }
                }}
                acceptFormula={false}
                allowOutOfStock
                display={{ showBrand: true, showStock: false }}
              />
            )}
            {fieldErrors.base_item_id ? (
              <span role="alert" className="text-xs text-destructive">{fieldErrors.base_item_id}</span>
            ) : null}
            {!baseVerified && <p role="status" className="text-xs text-muted-foreground">{baseMessage}</p>}
          </div>
        ) : null}
        <Field label="Retail price (₹)" required error={fieldErrors.retail_price_paise}>
          <MoneyInput value={price} min={0} onChange={setPrice} raw={raw.slot("price")} required />
        </Field>
      </Card>

      {error ? <Alert variant="destructive">{error}</Alert> : null}
      {write.blocked && <InterruptedWriteNotice />}

      <div className="flex justify-end gap-2">
        <Button type="button" variant="secondary" onClick={onCancel} disabled={busy} shortcut="Esc">
          Cancel
        </Button>
        <Button type="submit" loading={busy} disabled={busy || write.blocked || !baseVerified} shortcut="F9">
          {busy ? "Saving…" : "Save"}
        </Button>
      </div>
    </form>
  );
}

/** #/formulas/new. Formulas are owner-only in the UI; anyone else lands on the list. */
export function FormulaFormPage({ role }: { role: Role }) {
  const qc = useQueryClient();
  const phase = useSecurity((s) => s.phase);
  // Any edit arms the app's unsaved-changes guard; the guard's Discard
  // disarms it. No Save as Draft: nothing could restore a formula draft.
  const { markDirty, resetDirty } = useDirtyForm();
  // ponytail: no dep array — resetDirty is stable, registration is idempotent.
  useEffect(() => {
    setNavGuardActions({
      discard: async () => {
        resetDirty();
      },
    });
    return () => setNavGuardActions(null);
  });
  const back = { label: "Formulas", href: withLastQuery(routes.formulas) };

  useEffect(() => {
    if (phase === "unlocked" && role !== "owner") window.location.replace(back.href);
  }, [phase, role, back.href]);
  if (role !== "owner") return null;

  return (
    <div className="flex min-h-0 flex-1 flex-col gap-3 overflow-auto">
      <PageHeader back={back} title="New formula" />
        <FormulaForm
          onDirty={markDirty}
          onCancel={() => setHash(back.href)}
          onSaved={(saved) => {
            resetDirty();
            void invalidateFormulaViews(qc);
            setHash(routes.formula(saved.id));
          }}
        />
    </div>
  );
}
