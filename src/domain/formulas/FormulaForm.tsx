import { useEffect, useRef, useState } from "react";
import { flushSync } from "react-dom";
import { useQueryClient } from "@tanstack/react-query";
import { X } from "lucide-react";
import { Alert, Button, Card, Field, MoneyInput, PageHeader } from "../../components/ui";
import { setNavGuardActions, useDirtyForm } from "../../pos/hooks";
import { withLastQuery } from "../../lib/hooks/useHashQuery";
import { setHash } from "../../lib/navigate";
import { invalidateFormulaViews } from "../../lib/query";
import { routes } from "../../lib/routes";
import type { Role } from "../../lib/security/state";
import { toast } from "../../lib/feedback/toast";
import { useShortcut } from "../../lib/shortcuts";
import { extractError } from "../../lib/extractError";
import { ItemSearchInput } from "@/components/ui/ItemSearchInput";
import { formatHitName } from "../items/display";
import { createFormula, updateFormula } from "./api";
import type { Formula, NewFormula, UpdateFormula } from "./api";

interface Props {
  /** Absent = create a new formula. */
  initial?: Formula;
  onSaved: (f: Formula) => void;
  onCancel: () => void;
}

/** One card, no header of its own: #/formulas/new gives it a PageHeader, the edit dialog its title. */
export function FormulaForm({ initial, onSaved, onCancel }: Props) {
  const idRef = useRef<HTMLInputElement>(null);
  const formRef = useRef<HTMLFormElement>(null);
  const [idCode, setIdCode] = useState(initial?.id_code ?? "");
  const [name, setName] = useState(initial?.name ?? "");
  const [withBase, setWithBase] = useState(initial?.with_base ?? false);
  const [baseItemId, setBaseItemId] = useState<number | null>(initial?.base_item_id ?? null);
  const [baseItemName, setBaseItemName] = useState<string>(initial?.base_item_name ?? "");
  const [price, setPrice] = useState(initial?.retail_price_paise ?? 0);
  const [error, setError] = useState<string | null>(null);
  const [fieldErrors, setFieldErrors] = useState<Record<string, string>>({});
  const [busy, setBusy] = useState(false);

  function validate(): boolean {
    const e: Record<string, string> = {};
    if (!initial && !idCode.trim()) e.id_code = "Required";
    if (withBase && !baseItemId) e.base_item_id = "Pick a base item";
    if (price < 0) e.retail_price_paise = "Cannot be negative";
    setFieldErrors(e);
    return Object.keys(e).length === 0;
  }

  /**
   * MoneyInput keeps the typed text local and only writes it through on blur.
   * React batches that commit, so a plain `blur()` can still leave the old price
   * in state when the submit reads it — flushSync commits it first.
   */
  function commitPendingEdit(): void {
    const form = formRef.current;
    const active = document.activeElement;
    if (!form || !(active instanceof HTMLElement) || !form.contains(active)) return;
    flushSync(() => active.blur());
  }

  /**
   * A rejected amount is never written through, so the field still holds the
   * last committed value. Saving then would silently write an amount the
   * cashier never confirmed. MoneyInput marks that state with aria-invalid.
   */
  function hasRejectedAmount(): boolean {
    const form = formRef.current;
    if (!form) return false;
    return form.querySelector('input[inputmode="decimal"][aria-invalid="true"]') !== null;
  }

  async function submit(e: React.FormEvent) {
    e.preventDefault();
    if (busy) return;
    setError(null);
    if (hasRejectedAmount()) return;
    if (!validate()) return;
    setBusy(true);
    try {
      if (!initial) {
        const payload: NewFormula = {
          id_code: idCode.trim(),
          name: name.trim() || null,
          with_base: withBase,
          base_item_id: withBase ? baseItemId : null,
          retail_price_paise: price,
        };
        const saved = await toast.promise(createFormula(payload), {
          loading: "Saving formula…",
          success: (f) => `Added ${f.id_code}`,
          error: (err) => extractError(err),
        });
        onSaved(saved);
      } else {
        const patch: UpdateFormula = {
          name: name.trim() || null,
          with_base: withBase,
          base_item_id: withBase ? baseItemId : null,
          retail_price_paise: price,
        };
        const saved = await toast.promise(updateFormula(initial.id, patch), {
          loading: "Saving changes…",
          success: (f) => `Updated ${f.id_code}`,
          error: (err) => extractError(err),
        });
        onSaved(saved);
      }
    } catch (err) {
      setError(extractError(err));
      idRef.current?.focus();
    } finally {
      setBusy(false);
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
      commitPendingEdit();
      formRef.current?.requestSubmit();
    },
  });

  return (
    <form ref={formRef} onSubmit={(e) => void submit(e)} className="w-full max-w-[40rem] space-y-4">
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
                <span className="flex-1 truncate">{baseItemName}</span>
                <button
                  type="button"
                  onClick={() => { setBaseItemId(null); setBaseItemName(""); }}
                  className="text-muted-foreground hover:text-foreground"
                  aria-label="Clear base item"
                >
                  <X className="h-3 w-3" />
                </button>
              </div>
            ) : (
              <ItemSearchInput
                onPick={(hit) => {
                  if ("sku_code" in hit) {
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
          </div>
        ) : null}
        <Field label="Retail price (₹)" required error={fieldErrors.retail_price_paise}>
          <MoneyInput value={price} min={0} onChange={setPrice} required />
        </Field>
      </Card>

      {error ? <Alert variant="destructive">{error}</Alert> : null}

      <div className="flex justify-end gap-2">
        <Button type="button" variant="secondary" onClick={onCancel} disabled={busy} shortcut="Esc">
          Cancel
        </Button>
        <Button type="submit" loading={busy} disabled={busy} shortcut="F9">
          {busy ? "Saving…" : "Save"}
        </Button>
      </div>
    </form>
  );
}

/** #/formulas/new. Formulas are owner-only in the UI; anyone else lands on the list. */
export function FormulaFormPage({ role }: { role: Role }) {
  const qc = useQueryClient();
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
    if (role !== "owner") window.location.replace(back.href);
  }, [role, back.href]);
  if (role !== "owner") return null;

  return (
    <div className="flex min-h-0 flex-1 flex-col gap-3 overflow-auto">
      <PageHeader back={back} title="New formula" />
      <div onChange={markDirty}>
        <FormulaForm
          onCancel={() => setHash(back.href)}
          onSaved={(saved) => {
            resetDirty();
            void invalidateFormulaViews(qc);
            setHash(routes.formula(saved.id));
          }}
        />
      </div>
    </div>
  );
}
