import { useState } from "react";
import { useQuery } from "@tanstack/react-query";
import { Button, Field, LoadError, Select } from "../../components/ui";
import { InterruptedWriteNotice } from "../../lib/security/appLock";
import { listLocations, listSubLocations } from "../locations/api";
import type { Unit } from "../units/api";
import {
  bulkCreateVariations, createVariation, updateVariation,
  type Axis, type AxisPair, type GroupDetail, type UnitPreset, type Variation, type VariationData,
} from "./groupedApi";
import {
  CatalogueEditConflict, DimensionFields, dimensionsDraft, groupCheck, groupInput, presetDimensions, readDimensions,
  useCatalogueEdits, useGroupedEditor, useInventoryMutation, useSaveGroupedCheckpoint, type DimensionsDraft,
} from "./GroupFields";
import type { GroupedForm, VariationFields } from "./groupedDraft";

export const BULK_MAX = 200;

function combinationKey(pairs: AxisPair[]) {
  return [...pairs].sort(([a], [b]) => a - b).map(([axis, value]) => `${axis}:${value}`).join("/");
}

function variationLabel(axes: Axis[], pairs: AxisPair[]) {
  return axes.map((axis) => axis.values.find((v) => v.id === pairs.find(([id]) => id === axis.id)?.[1])?.value).join(" · ");
}

function dimensionsFromSelection(axes: Axis[], pairs: AxisPair[], presets: UnitPreset[]) {
  const valueLabels = axes.filter((axis) => axis.name.trim().toLowerCase() === "size").map((axis) =>
    axis.values.find((value) => value.id === pairs.find(([id]) => id === axis.id)?.[1])?.value,
  );
  const preset = presets.find((entry) => entry.kind === "sheet_size" && valueLabels.includes(entry.label));
  return preset ? dimensionsDraft(presetDimensions(preset)) : undefined;
}

type VariationFormProps = {
  group: GroupDetail;
  sheet: boolean;
  units: Unit[];
  presets: UnitPreset[];
  form: GroupedForm;
};

const fieldLabels: Record<keyof VariationFields, string> = {
  selected: "Axis values", label: "Variation label", minimum: "Minimum stock",
  dims: "Sheet dimensions", location: "Location", position: "Position", label1: "Label line 1", label2: "Label line 2",
};

export function VariationEditor({ group, variation, sheet, units, presets, form }: VariationFormProps & { variation?: Variation }) {
  const editor = useGroupedEditor("variation", form.checkpointKey, form.onDirty);
  const { memory } = editor;
  const fields = useCatalogueEdits<VariationFields>({
    selected: Object.fromEntries(variation?.axis_values ?? []),
    label: variation?.variation_label ?? "",
    minimum: String(variation?.min_stock ?? 0),
    dims: dimensionsDraft(variation?.dimensions),
    location: { primary: variation?.primary_location_id ?? null, sub: variation?.sub_location_id ?? null },
    position: variation?.position ?? "",
    label1: variation?.label_line1 ?? "",
    label2: variation?.label_line2 ?? "",
  }, memory?.edits);
  const selected = fields.read("selected");
  const label = fields.read("label");
  const minimum = fields.read("minimum");
  const dims = fields.read("dims");
  const [dimEdited, setDimEdited] = useState(memory?.dimEdited ?? false);
  const { primary, sub } = fields.read("location");
  const position = fields.read("position");
  const label1 = fields.read("label1");
  const label2 = fields.read("label2");
  useSaveGroupedCheckpoint(editor, {
    kind: "variation", variationId: variation?.id ?? null, edits: fields.edits, dimEdited,
  });

  const locations = useQuery({ queryKey: ["locations"], queryFn: () => listLocations(false) });
  const subLocations = useQuery({
    queryKey: ["sub-locations", primary],
    queryFn: () => listSubLocations(primary ?? undefined),
    enabled: primary != null,
  });
  const editShape = !variation || (group.is_active && variation.is_active);
  const pairs: AxisPair[] = group.axes.flatMap((axis) => selected[axis.id] ? [[axis.id, selected[axis.id]]] : []);
  const derivedLabel = variationLabel(group.axes, pairs);
  const complete = pairs.length === group.axes.length;
  const duplicate = complete && group.variations.some((entry) =>
    entry.id !== variation?.id && combinationKey(entry.axis_values) === combinationKey(pairs));
  const dimensions = !variation && !dimEdited ? dimensionsFromSelection(group.axes, pairs, presets) ?? dims : dims;
  const blocked = editor.write.blocked;
  const mutation = useInventoryMutation(editor.write, form.onSaved, variation ? "Stock record updated" : "Variation created");
  const canSave = !blocked && complete && !duplicate && fields.conflicts.length === 0
    && (!variation || Object.keys(fields.edits).length > 0);

  async function save() {
    const min_stock = Number(minimum);
    if (!Number.isFinite(min_stock) || min_stock < 0) throw new Error("Enter a non-negative minimum stock.");
    if (!complete || duplicate) throw new Error("Choose an unused combination with one value for every axis.");
    const name = label.trim() || derivedLabel;
    const notes = position.trim() || null;
    const line1 = label1.trim() || null;
    const line2 = label2.trim() || null;
    const edits = fields.edits;
    const data: VariationData = {
      ...(group.axes.length && (!variation || edits.label) ? { variation_label: name } : {}),
      ...(group.axes.length && editShape && (!variation || edits.selected) ? { axis_values: pairs } : {}),
      ...(sheet && editShape && (!variation || edits.dims) ? { dimensions: readDimensions(dimensions) } : {}),
      ...(!variation || edits.minimum ? { min_stock } : {}),
      ...(edits.location && primary !== (variation?.primary_location_id ?? null) ? { primary_location_id: primary } : {}),
      ...(edits.location && sub !== (variation?.sub_location_id ?? null) ? { sub_location_id: sub } : {}),
      ...(edits.position ? { position: notes } : {}),
      ...(edits.label1 ? { label_line1: line1 } : {}),
      ...(edits.label2 ? { label_line2: line2 } : {}),
    };
    return variation ? updateVariation(variation.id, data) : createVariation(group.id, data);
  }

  return (
    <form className="space-y-4" onChange={editor.markDirty} onSubmit={(event) => {
      event.preventDefault();
      if (!mutation.isPending && canSave) mutation.mutate(save);
    }}>
      {blocked && <InterruptedWriteNotice />}
      <fieldset disabled={mutation.isPending || blocked} className="space-y-3">
        {editShape && <div className="grid gap-3 sm:grid-cols-2">
          {group.axes.map((axis) => (
            <Field key={axis.id} label={axis.name} required>
              <Select className="max-w-full" required placeholder="Choose a value" value={String(selected[axis.id] ?? "")}
                options={axis.values.map((value) => ({ value: String(value.id), label: value.value }))}
                onChange={(event) => fields.change("selected", { ...selected, [axis.id]: Number(event.target.value) })} />
            </Field>
          ))}
        </div>}
        {group.axes.length > 0 && (
          <Field label="Variation label" hint="Leave blank to use the selected values.">
            <input className={groupInput} value={label} placeholder={complete ? derivedLabel : undefined} onChange={(event) => fields.change("label", event.target.value)} />
          </Field>
        )}
        {duplicate && <p role="status" className="text-sm text-warning">This combination already has a variation, including archived records.</p>}
        {sheet && editShape && <DimensionFields units={units} presets={presets} value={dimensions} onChange={(value) => {
          fields.change("dims", value);
          setDimEdited(true);
        }} />}
        <Field label="Minimum stock" hint={`Enter in sell units (${units.find((unit) => unit.id === group.sell_unit_id)?.code ?? "units"}).`}>
          <input className={groupInput} type="number" min="0" step={group.whole_units_only ? 1 : "any"} value={minimum} onChange={(event) => fields.change("minimum", event.target.value)} />
        </Field>
        <fieldset className="grid gap-3 sm:grid-cols-2">
          <legend className="mb-2 text-sm font-semibold">Location</legend>
          {locations.error && <LoadError compact className="sm:col-span-2" title="Couldn't load locations" error={locations.error}
            onRetry={() => void locations.refetch()} />}
          {subLocations.error && <LoadError compact className="sm:col-span-2" title="Couldn't load sub-locations" error={subLocations.error}
            onRetry={() => void subLocations.refetch()} />}
          <Field label="Primary location">
            <Select className="max-w-full" disabled={!locations.data} value={String(primary ?? "")} onChange={(event) => {
              fields.change("location", { primary: Number(event.target.value) || null, sub: null });
            }} options={[
              { value: "", label: locations.isPending ? "Loading locations…" : "No location" },
              ...(primary != null && !locations.data?.some((entry) => entry.id === primary) ? [{ value: String(primary), label: `Current location (#${primary})` }] : []),
              ...(locations.data ?? []).map((entry) => ({ value: String(entry.id), label: entry.name })),
            ]} />
          </Field>
          <Field label="Sub-location">
            <Select className="max-w-full" disabled={primary == null || !subLocations.data} value={String(sub ?? "")}
              onChange={(event) => fields.change("location", { primary, sub: Number(event.target.value) || null })} options={[
                { value: "", label: primary != null && subLocations.isPending ? "Loading sub-locations…" : "No sub-location" },
                ...(sub != null && !subLocations.data?.some((entry) => entry.id === sub) ? [{ value: String(sub), label: `Current sub-location (#${sub})` }] : []),
                ...(subLocations.data ?? []).map((entry) => ({ value: String(entry.id), label: entry.position ? `${entry.name} (${entry.position})` : entry.name })),
              ]} />
          </Field>
          <Field label="Position">
            <input className={groupInput} value={position} onChange={(event) => fields.change("position", event.target.value)} placeholder="e.g. Aisle 3, Bay 2" />
          </Field>
        </fieldset>
        <fieldset className="grid gap-3 sm:grid-cols-2">
          <legend className="mb-2 text-sm font-semibold">Barcode label</legend>
          <Field label="Label line 1" hint="Blank prints the shop name.">
            <input className={groupInput} value={label1} onChange={(event) => fields.change("label1", event.target.value)} />
          </Field>
          <Field label="Label line 2" hint="Blank prints the item name.">
            <input className={groupInput} value={label2} onChange={(event) => fields.change("label2", event.target.value)} />
          </Field>
        </fieldset>
        {!variation && <p className="text-xs text-muted-foreground">SKU and barcode are minted automatically. Pricing can be added later.</p>}
        {variation && <p className="text-xs text-muted-foreground">Dimensions and combinations cannot change once used in stock or a document.</p>}
      </fieldset>
      <CatalogueEditConflict fields={fields.conflicts.map((key) => fieldLabels[key])} onUseLatest={fields.useLatest} />
      {mutation.error && <LoadError error={mutation.error} title="Couldn't save stock record" />}
      <div className="flex flex-wrap justify-end gap-2">
        <Button type="button" variant="outline" disabled={mutation.isPending} onClick={form.onClose}>Cancel</Button>
        <Button type="submit" loading={mutation.isPending} disabled={!canSave}>{variation ? "Save stock record" : "Create variation"}</Button>
      </div>
    </form>
  );
}

export function BulkVariationEditor({ group, sheet, units, presets, form }: VariationFormProps) {
  const editor = useGroupedEditor("bulk", form.checkpointKey, form.onDirty);
  const { memory } = editor;
  const [selected, setSelected] = useState<Set<number>>(() => new Set(memory?.selected));
  const [preview, setPreview] = useState(memory?.preview ?? false);
  const [dimensionValues, setDimensionValues] = useState<Record<number, DimensionsDraft>>(memory?.dimensionValues ?? {});
  const [dimensionAxis, setDimensionAxis] = useState(memory?.dimensionAxis ??
    group.axes.find((axis) => axis.name.trim().toLowerCase() === "size")?.id ?? group.axes[0]?.id);
  useSaveGroupedCheckpoint(editor, { kind: "bulk", selected: [...selected], preview, dimensionValues, dimensionAxis });
  const selection = group.axes.map((axis) => axis.values.filter((value) => selected.has(value.id)));
  const size = selection.reduce((count, values) => count * values.length, 1);
  const blocked = editor.write.blocked;
  const mutation = useInventoryMutation(editor.write, form.onSaved, "Variations created");
  const candidates = preview && size > 0 && size <= BULK_MAX
    ? group.axes.reduce<AxisPair[][]>((partial, axis, index) => partial.flatMap((pairs) =>
      selection[index].map<AxisPair[]>((value) => [...pairs, [axis.id, value.id]])), [[]])
    : [];
  const existing = new Set(group.variations.map((entry) => combinationKey(entry.axis_values)));
  const missing = candidates.filter((pairs) => !existing.has(combinationKey(pairs)));
  const dimensionValuesInBatch = group.axes.find((axis) => axis.id === dimensionAxis)?.values.filter((value) =>
    missing.some((pairs) => pairs.some(([axis, id]) => axis === dimensionAxis && id === value.id))) ?? [];

  function dimsFor(id: number) {
    const label = dimensionValuesInBatch.find((value) => value.id === id)?.value;
    const preset = presets.find((entry) => entry.kind === "sheet_size" && entry.label === label);
    return dimensionValues[id] ?? dimensionsDraft(preset && presetDimensions(preset));
  }

  async function save() {
    if (!missing.length || missing.length > BULK_MAX) throw new Error("Preview 1–200 missing variations before saving.");
    return bulkCreateVariations(group.id, missing.map((pairs) => {
      const valueId = pairs.find(([axis]) => axis === dimensionAxis)?.[1];
      return {
        variation_label: variationLabel(group.axes, pairs),
        axis_values: pairs,
        ...(sheet && valueId != null ? { dimensions: readDimensions(dimsFor(valueId)) } : {}),
      };
    }));
  }

  return (
    <form className="space-y-4" onChange={editor.markDirty} onSubmit={(event) => { event.preventDefault(); if (!mutation.isPending) mutation.mutate(save); }}>
      <p className="text-sm text-muted-foreground">Choose values to combine. Existing combinations stay unchanged.</p>
      {blocked && <InterruptedWriteNotice />}
      <fieldset disabled={mutation.isPending || blocked} className="space-y-4">
        {group.axes.map((axis) => (
          <fieldset key={axis.id} className="space-y-2">
            <legend className="mb-1 text-sm font-semibold">{axis.name}</legend>
            <div className="flex max-h-40 flex-wrap gap-2 overflow-y-auto">
              {axis.values.map((value) => (
                <label key={value.id} className="inline-flex items-center gap-2 rounded-md border border-border px-2 py-1 text-sm">
                  <input type="checkbox" className={groupCheck} checked={selected.has(value.id)} onChange={(event) => {
                    const next = new Set(selected);
                    if (event.target.checked) next.add(value.id); else next.delete(value.id);
                    setSelected(next);
                    setPreview(false);
                  }} />
                  <span className="break-all">{value.value}</span>
                </label>
              ))}
            </div>
          </fieldset>
        ))}
        <p role="status" className={size > BULK_MAX ? "text-warning" : "text-muted-foreground"}>
          {size > BULK_MAX ? `Select fewer values. ${size} combinations exceed the limit of ${BULK_MAX}.`
            : size ? `${size} selected combination${size === 1 ? "" : "s"}` : "Select at least one value on each axis."}
        </p>
        <Button type="button" variant="outline" disabled={size === 0 || size > BULK_MAX} onClick={() => setPreview(true)}>Preview combinations</Button>
        {preview && (
          <section className="space-y-3" aria-label="Bulk variation preview">
            <p role="status">{missing.length} to create · {candidates.length - missing.length} existing</p>
            {missing.length > 0 && (
              <ul className="max-h-40 list-inside list-disc overflow-auto text-sm" tabIndex={0} aria-label="Missing combinations">
                {missing.map((pairs) => <li key={combinationKey(pairs)} className="break-words">{variationLabel(group.axes, pairs)}</li>)}
              </ul>
            )}
            {sheet && missing.length > 0 && (
              <>
                <Field label="Dimensions vary by" hint="Each value gets one length and width. Use single creation for unusual sheets.">
                  <Select value={String(dimensionAxis)} options={group.axes.map((axis) => ({ value: String(axis.id), label: axis.name }))}
                    onChange={(event) => setDimensionAxis(Number(event.target.value))} />
                </Field>
                {dimensionValuesInBatch.map((value) => (
                  <section key={value.id} className="space-y-2 rounded-md border border-border p-3" aria-label={`Dimensions for ${value.value}`}>
                    <h3 className="text-sm font-medium">{value.value}</h3>
                    <DimensionFields units={units} presets={presets} value={dimsFor(value.id)}
                      onChange={(dims) => setDimensionValues({ ...dimensionValues, [value.id]: dims })} />
                  </section>
                ))}
              </>
            )}
          </section>
        )}
      </fieldset>
      {mutation.error && <LoadError error={mutation.error} title="Couldn't create variations" />}
      <div className="flex flex-wrap justify-end gap-2">
        <Button type="button" variant="outline" disabled={mutation.isPending} onClick={form.onClose}>Cancel</Button>
        <Button type="submit" loading={mutation.isPending} disabled={blocked || missing.length === 0}>
          {missing.length ? `Create ${missing.length} variation${missing.length === 1 ? "" : "s"}` : "Create variations"}
        </Button>
      </div>
    </form>
  );
}
