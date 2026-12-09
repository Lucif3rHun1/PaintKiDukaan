import { useLayoutEffect, useState } from "react";
import { useMutation, useQueryClient } from "@tanstack/react-query";
import { Alert, Button, Field, Select } from "../../components/ui";
import { toast } from "../../lib/feedback/toast";
import { extractError } from "../../lib/extractError";
import { useIdleEditor } from "../../lib/security/idleEditor";
import type { useIdleWrite } from "../../lib/security/useIdleCheckpoint";
import type { Unit } from "../units/api";
import { invalidateGroupedInventory, type Dimensions, type PriceBasis, type UnitPreset } from "./groupedApi";
import type { DimensionsDraft, FieldEdits, GroupedInventoryDraft } from "./groupedDraft";

export type { DimensionsDraft } from "./groupedDraft";

export const groupInput = "h-10 min-w-0 w-full rounded-md border border-input bg-background px-3 text-sm text-foreground outline-none placeholder:text-muted-foreground focus-visible:border-ring focus-visible:ring-2 focus-visible:ring-ring/40";
export const groupCheck = "size-4 shrink-0 accent-primary focus-visible:outline focus-visible:outline-2 focus-visible:outline-offset-2 focus-visible:outline-ring";

export const priceBasisOptions: { value: PriceBasis; label: string }[] = [
  { value: "per_unit", label: "Per unit" },
  { value: "sqft", label: "Per square foot" },
  { value: "metre", label: "Per metre" },
  { value: "kg", label: "Per kilogram" },
];

export const basisLabel = (basis: PriceBasis) => priceBasisOptions.find((option) => option.value === basis)?.label ?? basis;

export function unitOption(unit: Unit) {
  return { value: String(unit.id), label: `${unit.label} (${unit.code})${unit.is_active ? "" : " · Inactive"}` };
}

export function stockUnitFor(units: Unit[], basis: PriceBasis, sellId: string) {
  const baseCode = basis === "metre" ? "m" : basis;
  return units.find((u) => basis === "per_unit" ? String(u.id) === sellId : u.code === baseCode);
}

export function sellUnitsFor(units: Unit[], basis: PriceBasis, keepId?: number) {
  return units.filter((unit) => {
    if (unit.id === keepId) return true;
    if (!unit.is_active || !unit.is_sellable || unit.is_purchase_packaging) return false;
    if (basis === "per_unit" || (basis === "sqft" && unit.code === "pc")) return true;
    const dimension = basis === "sqft" ? "area" : basis === "metre" ? "length" : "mass";
    return unit.dimension_class === dimension && unit.factor_to_base != null &&
      Math.abs(Math.round(unit.factor_to_base * 1000) / 1000 - unit.factor_to_base) <= 1e-9;
  });
}

export function dimensionsDraft(dims?: Dimensions | null): DimensionsDraft {
  return dims
    ? { length: String(dims.length), width: String(dims.width), unit_id: String(dims.unit_id) }
    : { length: "", width: "", unit_id: "" };
}

export function readDimensions(draft: DimensionsDraft): Dimensions {
  const length = Number(draft.length);
  const width = Number(draft.width);
  const unit_id = Number(draft.unit_id);
  if (!Number.isFinite(length) || length <= 0 || !Number.isFinite(width) || width <= 0 || !unit_id) {
    throw new Error("Enter a positive sheet length and width and choose a dimension unit.");
  }
  return { length, width, unit_id };
}

export function presetDimensions(preset: UnitPreset): Dimensions | undefined {
  if (preset.dim_length == null || preset.dim_width == null || preset.dim_unit_id == null) return;
  return { length: preset.dim_length, width: preset.dim_width, unit_id: preset.dim_unit_id };
}

export function DimensionFields({ value, onChange, units, presets = [] }: {
  value: DimensionsDraft;
  onChange: (next: DimensionsDraft) => void;
  units: Unit[];
  presets?: UnitPreset[];
}) {
  const options = units.filter((unit) => unit.dimension_class === "length" &&
    (String(unit.id) === value.unit_id || (unit.is_active && unit.base_code === "m" && unit.factor_to_base != null)));
  const sizes = presets.filter((preset) => preset.kind === "sheet_size" && presetDimensions(preset));
  return (
    <fieldset className="grid grid-cols-1 gap-3 sm:grid-cols-3">
      <legend className="mb-2 text-sm font-semibold text-foreground">Sheet dimensions</legend>
      {sizes.length > 0 && (
        <div className="sm:col-span-3">
          <Field label="Sheet size preset">
            <Select value="" className="max-w-full" options={[{ value: "", label: "Choose preset or enter dimensions" }, ...sizes.map((p) => ({ value: String(p.id), label: p.label }))]} onChange={(event) => {
              const preset = sizes.find((p) => p.id === Number(event.target.value));
              if (preset) onChange(dimensionsDraft(presetDimensions(preset)));
            }} />
          </Field>
        </div>
      )}
      <Field label="Length" required>
        <input className={groupInput} type="number" min="0" step="any" required value={value.length} onChange={(event) => onChange({ ...value, length: event.target.value })} />
      </Field>
      <Field label="Width" required>
        <input className={groupInput} type="number" min="0" step="any" required value={value.width} onChange={(event) => onChange({ ...value, width: event.target.value })} />
      </Field>
      <Field label="Dimension unit" required>
        <Select className="max-w-full" required placeholder="Choose unit" value={value.unit_id} options={options.map(unitOption)} onChange={(event) => onChange({ ...value, unit_id: event.target.value })} />
      </Field>
      <p className="text-xs text-muted-foreground sm:col-span-3">The shop calculates square feet per sheet from these dimensions.</p>
    </fieldset>
  );
}

function isDraftKind<K extends GroupedInventoryDraft["kind"]>(
  draft: GroupedInventoryDraft | undefined,
  kind: K,
): draft is Extract<GroupedInventoryDraft, { kind: K }> {
  return draft?.kind === kind;
}

export function useGroupedEditor<K extends GroupedInventoryDraft["kind"]>(kind: K, key: string, onDirty?: () => void) {
  const editor = useIdleEditor("groupedInventory", key, undefined, onDirty);
  return { ...editor, memory: isDraftKind(editor.memory, kind) ? editor.memory : undefined };
}

export function useSaveGroupedCheckpoint(editor: ReturnType<typeof useGroupedEditor>, fields: GroupedInventoryDraft) {
  useLayoutEffect(() => editor.commit(() => {
    const interruptedWrite = editor.write.blocked || editor.write.active.current;
    return editor.dirty.current || interruptedWrite ? { ...fields, interruptedWrite } : null;
  }));
}

function sameField(left: unknown, right: unknown) {
  return left === right || (left != null && right != null && typeof left === "object" && typeof right === "object"
    && JSON.stringify(left) === JSON.stringify(right));
}

export function useCatalogueEdits<T extends object>(current: T, restored?: FieldEdits<T>) {
  const [edits, setEdits] = useState<FieldEdits<T>>(restored ?? {});
  const keys = Object.keys(edits) as (keyof T)[];
  const conflicts = keys.filter((key) => {
    const edit = edits[key];
    return edit && !sameField(edit.base, current[key]);
  });
  return {
    edits,
    conflicts,
    read<K extends keyof T>(key: K): T[K] {
      const edit = edits[key];
      return edit ? edit.value : current[key];
    },
    change<K extends keyof T>(key: K, value: T[K]) {
      setEdits((previous) => {
        const edit = previous[key];
        const base = edit ? edit.base : current[key];
        if (sameField(base, value)) {
          if (!edit) return previous;
          const rest = { ...previous };
          delete rest[key];
          return rest;
        }
        return { ...previous, [key]: { base, value } };
      });
    },
    useLatest() {
      setEdits((previous) => {
        const next = { ...previous };
        for (const key of conflicts) delete next[key];
        return next;
      });
    },
  };
}

export function CatalogueEditConflict({ fields, onUseLatest }: { fields: string[]; onUseLatest: () => void }) {
  if (fields.length === 0) return null;
  return (
    <Alert variant="warning" title="Catalogue fields changed while you were editing">
      <p>{fields.join(", ")}. Load the latest values for these fields before saving. Your other edits will stay.</p>
      <Button type="button" variant="outline" onClick={onUseLatest}>Use latest values</Button>
    </Alert>
  );
}

type InventoryWrite = ReturnType<typeof useIdleWrite>;
type Attempt = NonNullable<ReturnType<InventoryWrite["begin"]>>;

export function useInventoryMutation<T>(write: InventoryWrite, onSaved: (result: T) => void, success: string) {
  const client = useQueryClient();
  const mutation = useMutation({
    mutationKey: ["grouped-inventory"],
    mutationFn: async ({ save, attempt }: { save: () => Promise<T>; attempt: Attempt }) => {
      try {
        return { ok: true as const, result: await save(), attempt };
      } catch (error) {
        return { ok: false as const, error: new Error(extractError(error)), attempt };
      }
    },
    onSuccess: (outcome) => {
      if (!outcome.ok || !outcome.attempt.live()) return;
      void invalidateGroupedInventory(client);
      toast.success(success);
    },
    onSettled: (_data, _error, { attempt }) => attempt.finish(),
  });
  return {
    ...mutation,
    error: mutation.data?.ok === false && mutation.data.attempt.live() ? mutation.data.error : null,
    mutate(save: () => Promise<T>) {
      const attempt = write.begin();
      if (attempt) mutation.mutate({ save, attempt }, {
        onSuccess: (outcome) => { if (outcome.ok && attempt.live()) onSaved(outcome.result); },
      });
    },
  };
}
