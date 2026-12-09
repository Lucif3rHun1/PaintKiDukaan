import { useState } from "react";
import { Alert, Button, Field, LoadError, Select } from "../../components/ui";
import { InterruptedWriteNotice } from "../../lib/security/appLock";
import {
  createAxis, createAxisValue, parseRateInput, rateInput, updateAxis, updateAxisValue,
  type Axis, type AxisValue, type GroupDetail, type PriceData, type UnitPreset,
} from "./groupedApi";
import { CatalogueEditConflict, groupInput, useCatalogueEdits, useGroupedEditor, useInventoryMutation, useSaveGroupedCheckpoint } from "./GroupFields";
import type { GroupedForm, RateEdit, RateTarget } from "./groupedDraft";

export const displayRate = (rate: number) => `₹${rateInput(rate)}`;

export function RateEditor({ basis, retail, cost, showCost, override, onSave, target, form }: {
  basis: string;
  retail?: number | null;
  cost?: number | null;
  showCost?: boolean;
  override?: boolean;
  onSave: (data: PriceData) => Promise<unknown>;
  target: RateTarget;
  form: GroupedForm;
}) {
  const editor = useGroupedEditor("rates", form.checkpointKey, form.onDirty);
  const [retailEdit, setRetailEdit] = useState(editor.memory?.retail);
  const [costEdit, setCostEdit] = useState(showCost ? editor.memory?.cost : undefined);
  useSaveGroupedCheckpoint(editor, { kind: "rates", target, retail: retailEdit, cost: costEdit });
  const blocked = editor.write.blocked;
  const mutation = useInventoryMutation(editor.write, form.onSaved, "Rates updated");
  const hint = `₹ per ${basis}. Blank ${override ? "uses the next available rate" : "clears the rate"}; 0 is an explicit rate.`;
  const currentRetail = rateInput(retail);
  const currentCost = rateInput(cost);
  const retailConflict = retailEdit != null && retailEdit.base !== currentRetail;
  const costConflict = costEdit != null && costEdit.base !== currentCost;
  const canSave = !blocked && (retailEdit != null || costEdit != null) && !retailConflict && !costConflict;

  function editRate(edit: RateEdit | undefined, current: string, text: string): RateEdit | undefined {
    const base = edit?.base ?? current;
    return text === base ? undefined : { base, text };
  }

  return (
    <form className="space-y-4" onChange={editor.markDirty} onSubmit={(event) => {
      event.preventDefault();
      if (!mutation.isPending && canSave) mutation.mutate(async () => {
        const data: PriceData = {};
        if (retailEdit) data.retail_rate_milli = parseRateInput(retailEdit.text);
        if (costEdit) data.cost_rate_milli = parseRateInput(costEdit.text);
        await onSave(data);
      });
    }}>
      {blocked && <InterruptedWriteNotice />}
      <fieldset disabled={mutation.isPending || blocked} className="space-y-3">
        <Field label="Retail rate (₹)" hint={hint}>
          <input data-autofocus className={groupInput} inputMode="decimal" value={retailEdit?.text ?? currentRetail}
            onChange={(event) => setRetailEdit(editRate(retailEdit, currentRetail, event.target.value))} />
        </Field>
        {retailConflict && <Alert variant="warning" title="The retail rate changed while you were editing">
          <Button type="button" variant="outline" onClick={() => setRetailEdit(undefined)}>Use latest retail rate</Button>
        </Alert>}
        {showCost && <Field label="Cost rate (₹)" hint={hint}>
          <input className={groupInput} inputMode="decimal" value={costEdit?.text ?? currentCost}
            onChange={(event) => setCostEdit(editRate(costEdit, currentCost, event.target.value))} />
        </Field>}
        {costConflict && <Alert variant="warning" title="The cost rate changed while you were editing">
          <Button type="button" variant="outline" onClick={() => setCostEdit(undefined)}>Use latest cost rate</Button>
        </Alert>}
      </fieldset>
      {mutation.error && <LoadError error={mutation.error} title="Couldn't save rates" />}
      <div className="flex flex-wrap justify-end gap-2">
        <Button type="button" variant="outline" disabled={mutation.isPending} onClick={form.onClose}>Cancel</Button>
        <Button type="submit" loading={mutation.isPending} disabled={!canSave}>Save rates</Button>
      </div>
    </form>
  );
}

export function AxisEditor({ group, axis, form }: { group: GroupDetail; axis?: Axis; form: GroupedForm }) {
  const editor = useGroupedEditor("axis", form.checkpointKey, form.onDirty);
  const fields = useCatalogueEdits({ name: axis?.name ?? "" }, editor.memory?.edits);
  const name = fields.read("name");
  useSaveGroupedCheckpoint(editor, { kind: "axis", axisId: axis?.id ?? null, edits: fields.edits });
  const blocked = editor.write.blocked;
  const canSave = !blocked && fields.edits.name != null && fields.conflicts.length === 0;
  const mutation = useInventoryMutation(editor.write, form.onSaved, axis ? "Axis updated" : "Axis added");

  return (
    <form className="space-y-4" onChange={editor.markDirty} onSubmit={(event) => {
      event.preventDefault();
      if (!mutation.isPending && canSave) mutation.mutate(async () => {
        const next = name.trim();
        if (!next || group.axes.some((entry) => entry.id !== axis?.id && entry.name.toLowerCase() === next.toLowerCase())) {
          throw new Error("Enter a different, non-empty name for the axis.");
        }
        if (axis) return updateAxis(axis.id, { name: next, position: axis.position });
        const position = [1, 2, 3].find((candidate) => !group.axes.some((entry) => entry.position === candidate));
        if (!position) throw new Error("A group can have at most three axes.");
        await createAxis(group.id, { name: next, position });
      });
    }}>
      {blocked && <InterruptedWriteNotice />}
      <Field label="Axis name" required>
        <input data-autofocus className={groupInput} required disabled={mutation.isPending || blocked} value={name} onChange={(event) => fields.change("name", event.target.value)} />
      </Field>
      <CatalogueEditConflict fields={fields.conflicts.map(() => "Axis name")} onUseLatest={fields.useLatest} />
      {mutation.error && <LoadError error={mutation.error} title="Couldn't save axis" />}
      <div className="flex flex-wrap justify-end gap-2">
        <Button type="button" variant="outline" disabled={mutation.isPending} onClick={form.onClose}>Cancel</Button>
        <Button type="submit" loading={mutation.isPending} disabled={!canSave}>Save axis</Button>
      </div>
    </form>
  );
}

export function AxisValueEditor({ axis, value, presets, form }: {
  axis: Axis; value?: AxisValue; presets: UnitPreset[]; form: GroupedForm;
}) {
  const editor = useGroupedEditor("axis-value", form.checkpointKey, form.onDirty);
  const fields = useCatalogueEdits({ text: value?.value ?? "" }, editor.memory?.edits);
  const text = fields.read("text");
  useSaveGroupedCheckpoint(editor, { kind: "axis-value", axisId: axis.id, valueId: value?.id ?? null, edits: fields.edits });
  const blocked = editor.write.blocked;
  const canSave = !blocked && fields.edits.text != null && fields.conflicts.length === 0;
  const mutation = useInventoryMutation(editor.write, form.onSaved, value ? "Value updated" : "Value added");

  return (
    <form className="space-y-4" onChange={editor.markDirty} onSubmit={(event) => {
      event.preventDefault();
      if (!mutation.isPending && canSave) mutation.mutate(async () => {
        const next = text.trim();
        if (!next || axis.values.some((entry) => entry.id !== value?.id && entry.value.toLowerCase() === next.toLowerCase())) {
          throw new Error("Enter a different, non-empty value for this axis.");
        }
        if (value) return updateAxisValue(value.id, { value: next });
        await createAxisValue(axis.id, { value: next, position: Math.max(0, ...axis.values.map((entry) => entry.position)) + 1 });
      });
    }}>
      {blocked && <InterruptedWriteNotice />}
      {!value && presets.length > 0 && (
        <Field label="Use a preset">
          <Select className="max-w-full" disabled={mutation.isPending || blocked} value=""
            options={[{ value: "", label: "Choose a preset or type a value" }, ...presets.map((preset) => ({
              value: String(preset.id), label: `${preset.label} · ${preset.kind.replaceAll("_", " ")}`,
            }))]} onChange={(event) => {
            const selected = presets.find((preset) => preset.id === Number(event.target.value));
            if (selected) fields.change("text", selected.label);
          }} />
        </Field>
      )}
      <Field label={`${axis.name} value`} required>
        <input data-autofocus className={groupInput} required disabled={mutation.isPending || blocked} value={text} onChange={(event) => fields.change("text", event.target.value)} />
      </Field>
      <CatalogueEditConflict fields={fields.conflicts.map(() => `${axis.name} value`)} onUseLatest={fields.useLatest} />
      {mutation.error && <LoadError error={mutation.error} title="Couldn't save axis value" />}
      <div className="flex flex-wrap justify-end gap-2">
        <Button type="button" variant="outline" disabled={mutation.isPending} onClick={form.onClose}>Cancel</Button>
        <Button type="submit" loading={mutation.isPending} disabled={!canSave}>Save value</Button>
      </div>
    </form>
  );
}
