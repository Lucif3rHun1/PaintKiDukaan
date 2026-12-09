import { useEffect, useState } from "react";
import { useIsMutating, useQuery } from "@tanstack/react-query";
import { Button, Field, LoadError, PageHeader, Select, Skeleton } from "../../components/ui";
import { withLastQuery } from "../../lib/hooks/useHashQuery";
import { setHash } from "../../lib/navigate";
import { routes } from "../../lib/routes";
import { InterruptedWriteNotice } from "../../lib/security/appLock";
import { setNavGuardActions, useDirtyForm } from "../../pos/hooks";
import { listCategories } from "../categories/api";
import { unitRegistryQuery } from "../units/api";
import { listBrands } from "./api";
import {
  createGroup, presetQuery, templateQuery, updateGroup,
  type GroupData, type GroupDetail, type GroupTemplate, type PriceBasis,
} from "./groupedApi";
import {
  CatalogueEditConflict, DimensionFields, dimensionsDraft, groupCheck, groupInput, priceBasisOptions, readDimensions,
  sellUnitsFor, stockUnitFor, unitOption, useCatalogueEdits, useGroupedEditor, useInventoryMutation, useSaveGroupedCheckpoint,
} from "./GroupFields";
import type { GroupFields } from "./groupedDraft";

export function NewGroupPage() {
  const { markDirty, resetDirty } = useDirtyForm();
  const saving = useIsMutating({ mutationKey: ["grouped-inventory"] }) > 0;
  const href = withLastQuery(routes.items);
  useEffect(() => {
    setNavGuardActions({ discard: async () => {
      if (saving) throw new Error("Wait for the catalogue submission to finish.");
      resetDirty();
    } });
    return () => setNavGuardActions(null);
  }, [resetDirty, saving]);

  return (
    <div className="min-h-0 flex-1 space-y-4 overflow-auto">
      <PageHeader back={{ label: "Inventory", href }} title="New product group"
        description="Start with a template, then choose how this product is stocked, sold and organised." />
      <div className="max-w-3xl p-4">
        <GroupEditor onDirty={markDirty} onCancel={() => setHash(href)} onSaved={(group) => {
          resetDirty();
          setHash(routes.itemGroup(group.id));
        }} />
      </div>
    </div>
  );
}

const placementHelp: Record<GroupTemplate["rate_placement"], string> = {
  group: "Use a shared group rate.",
  axis: "Set shared rates on the pricing axis, such as Thickness.",
  variation: "Set an individual rate on each variation that needs one.",
};

const fieldLabels: Record<keyof GroupFields, string> = {
  name: "Group name", brand: "Brand", category: "Category", units: "Price basis and units", whole: "Whole units setting",
};

export function GroupEditor({ group, checkpointKey = routes.newItemGroup, onCancel, onSaved, onDirty }: {
  group?: GroupDetail;
  checkpointKey?: string;
  onCancel: () => void;
  onSaved: (group: GroupDetail) => void;
  onDirty?: () => void;
}) {
  const editor = useGroupedEditor("group", checkpointKey, onDirty);
  const { memory, write, markDirty } = editor;
  const fields = useCatalogueEdits<GroupFields>({
    name: group?.name ?? "",
    brand: String(group?.brand_id ?? ""),
    category: String(group?.category_id ?? ""),
    units: { basis: group?.price_basis ?? "per_unit", sellId: String(group?.sell_unit_id ?? "") },
    whole: group?.whole_units_only ?? false,
  }, memory?.edits);
  const [templateId, setTemplateId] = useState(memory?.templateId ?? "");
  const name = fields.read("name");
  const brand = fields.read("brand");
  const category = fields.read("category");
  const { basis, sellId } = fields.read("units");
  const whole = fields.read("whole");
  const [axes, setAxes] = useState(memory?.axes ?? []);
  const [nextAxisKey, setNextAxisKey] = useState(memory?.nextAxisKey ?? 0);
  const [dims, setDims] = useState(memory?.dims ?? dimensionsDraft());
  useSaveGroupedCheckpoint(editor, {
    kind: "group", groupId: group?.id ?? null, templateId, edits: fields.edits, axes, nextAxisKey, dims,
  });

  const unitQuery = useQuery(unitRegistryQuery);
  const brands = useQuery({ queryKey: ["brands"], queryFn: listBrands });
  const categories = useQuery({ queryKey: ["categories"], queryFn: listCategories });
  const templates = useQuery({ ...templateQuery, enabled: !group });
  const units = unitQuery.data ?? [];
  const sell = units.find((unit) => String(unit.id) === sellId);
  const originalUnits = group?.price_basis === basis && group.sell_unit_id === sell?.id;
  const stock = originalUnits ? units.find((unit) => unit.id === group?.stock_unit_id) : stockUnitFor(units, basis, sellId);
  const sheetDefault = !group && axes.length === 0 && basis === "sqft" && sell?.code === "pc";
  const presets = useQuery({ ...presetQuery, enabled: sheetDefault });
  const mutation = useInventoryMutation(write, onSaved, group ? "Group updated" : "Group created");
  const canSave = !write.blocked && unitQuery.data != null && fields.conflicts.length === 0
    && (!group || Object.keys(fields.edits).length > 0);

  const template = templates.data?.find((entry) => String(entry.id) === templateId);
  const brandOptions = brands.data ?? [];
  const categoryOptions = (categories.data ?? []).filter((entry) => entry.is_active || entry.id === group?.category_id);

  function applyTemplate(id: string) {
    setTemplateId(id);
    const chosen = templates.data?.find((entry) => String(entry.id) === id);
    fields.change("units", { basis: chosen?.price_basis ?? "per_unit", sellId: String(chosen?.sell_unit_id ?? "") });
    fields.change("whole", chosen?.whole_units_only ?? false);
    setDims(dimensionsDraft());
    setAxes((chosen?.axes ?? []).map((axis, index) => ({ key: nextAxisKey + index, name: axis.name })));
    setNextAxisKey(nextAxisKey + (chosen?.axes.length ?? 0));
  }

  async function save() {
    if (!name.trim()) throw new Error("Enter a group name.");
    if (group) {
      const edits = fields.edits;
      const data: Partial<GroupData> = {
        ...(edits.name ? { name: name.trim() } : {}),
        ...(edits.brand ? { brand_id: brand ? Number(brand) : null } : {}),
        ...(edits.category ? { category_id: category ? Number(category) : null } : {}),
        ...(edits.whole ? { whole_units_only: whole } : {}),
      };
      if (edits.units) {
        if (!stock?.is_active || !sell?.is_active) throw new Error("Select active units that match the price basis.");
        Object.assign(data, { stock_unit_id: stock.id, sell_unit_id: sell.id, price_basis: basis });
      }
      return updateGroup(group.id, data);
    }
    if (!stock || !sell || ((!stock.is_active || !sell.is_active) && !originalUnits)) {
      throw new Error("Select active units that match the price basis.");
    }
    const data = {
      name: name.trim(), brand_id: brand ? Number(brand) : null, category_id: category ? Number(category) : null,
      stock_unit_id: stock.id, sell_unit_id: sell.id, price_basis: basis, whole_units_only: whole,
    };
    const axisData = axes.map((axis, index) => ({ name: axis.name.trim(), position: index + 1 }));
    if (axisData.some((axis) => !axis.name) ||
      new Set(axisData.map((axis) => axis.name.toLowerCase())).size !== axisData.length) {
      throw new Error("Enter a different, non-empty name for each axis.");
    }
    return createGroup(data, axisData, sheetDefault ? { dimensions: readDimensions(dims) } : undefined);
  }

  return (
    <form className="space-y-4" onChange={markDirty} onSubmit={(event) => {
      event.preventDefault();
      if (!mutation.isPending && canSave) mutation.mutate(save);
    }}>
      {unitQuery.error && <LoadError error={unitQuery.error} title="Couldn't load units" onRetry={() => void unitQuery.refetch()} />}
      {brands.error && <LoadError compact error={brands.error} title="Couldn't load brands" onRetry={() => void brands.refetch()} />}
      {categories.error && <LoadError compact error={categories.error} title="Couldn't load categories" onRetry={() => void categories.refetch()} />}
      {!group && templates.error && <LoadError compact error={templates.error} title="Couldn't load templates" onRetry={() => void templates.refetch()} />}
      {unitQuery.isPending && <Skeleton className="h-24" />}
      {write.blocked && <InterruptedWriteNotice />}
      <fieldset disabled={mutation.isPending || write.blocked || !unitQuery.data} className="space-y-4">
        {!group && (
          <Field label="Template" hint={template ? `${placementHelp[template.rate_placement]} Structure can be edited before saving.` : undefined}>
            <Select value={templateId} options={[
              { value: "", label: templates.isPending ? "Loading templates…" : "Start from scratch" },
              ...(templates.data ?? []).map((entry) => ({ value: String(entry.id), label: entry.name })),
            ]} onChange={(event) => applyTemplate(event.target.value)} />
          </Field>
        )}
        <Field label="Group name" required>
          <input required className={groupInput} value={name} onChange={(event) => fields.change("name", event.target.value)} />
        </Field>
        <div className="grid gap-3 sm:grid-cols-2">
          <Field label="Brand">
            <Select className="max-w-full" value={brand} disabled={!brands.data} options={[
              { value: "", label: "No brand" }, ...brandOptions.map((entry) => ({ value: String(entry.id), label: entry.name })),
            ]} onChange={(event) => fields.change("brand", event.target.value)} />
          </Field>
          <Field label="Category">
            <Select className="max-w-full" value={category} disabled={!categories.data} options={[
              { value: "", label: "No category" }, ...categoryOptions.map((entry) => ({ value: String(entry.id), label: entry.name })),
            ]} onChange={(event) => fields.change("category", event.target.value)} />
          </Field>
          <Field label="Price basis" required>
            <Select value={basis} options={priceBasisOptions} onChange={(event) => {
              const choice = event.target.value as PriceBasis;
              fields.change("units", { basis: choice, sellId: sellUnitsFor(units, choice).some((unit) => unit.id === sell?.id) ? sellId : "" });
            }} />
          </Field>
          <Field label="Sell unit" required>
            <Select className="max-w-full" value={sellId} required placeholder="Choose unit"
              options={sellUnitsFor(units, basis, group?.price_basis === basis ? group.sell_unit_id : undefined).map(unitOption)}
              onChange={(event) => fields.change("units", { basis, sellId: event.target.value })} />
          </Field>
          <div className="text-sm"><span className="font-medium">Stock unit</span>
            <p className="text-muted-foreground">{stock ? `${stock.label} (${stock.code})` : "Set by the price basis and sell unit"}</p>
          </div>
          <label className="flex items-center gap-2 self-center text-sm">
            <input type="checkbox" className={groupCheck} checked={whole} onChange={(event) => fields.change("whole", event.target.checked)} />
            Sell whole units only
          </label>
        </div>
        {group ? (
          <p className="text-xs text-muted-foreground">Used stock units, sell units and price bases are frozen. Archive and recreate to correct used structure.</p>
        ) : (
          <fieldset className="space-y-2">
            <legend className="mb-1 text-sm font-semibold">Variation axes</legend>
            <p className="text-sm text-muted-foreground">{axes.length ? "Add values and choose combinations after saving." : "No axes: one stock record is created automatically."}</p>
            {axes.map((axis, index) => (
              <div key={axis.key} className="flex items-end gap-2">
                <div className="min-w-0 flex-1">
                  <Field label={`Axis ${index + 1} name`} required>
                    <input required className={groupInput} value={axis.name} onChange={(event) =>
                      setAxes(axes.map((current) => current.key === axis.key ? { ...current, name: event.target.value } : current))} />
                  </Field>
                </div>
                <Button type="button" variant="ghost" aria-label={`Remove axis ${index + 1}`} onClick={() => {
                  setAxes(axes.filter((current) => current.key !== axis.key));
                  markDirty();
                }}>Remove</Button>
              </div>
            ))}
            <Button type="button" size="sm" variant="outline" disabled={axes.length >= 3} onClick={() => {
              setAxes([...axes, { key: nextAxisKey, name: "" }]);
              setNextAxisKey(nextAxisKey + 1);
              markDirty();
            }}>Add axis</Button>
            {axes.length >= 3 && <p className="text-xs text-muted-foreground">Maximum three axes per group.</p>}
          </fieldset>
        )}
        {sheetDefault && <>
          {presets.error && <LoadError compact error={presets.error} title="Couldn't load size presets" onRetry={() => void presets.refetch()} />}
          <DimensionFields value={dims} onChange={setDims} units={units} presets={presets.data} />
        </>}
      </fieldset>
      <CatalogueEditConflict fields={fields.conflicts.map((key) => fieldLabels[key])} onUseLatest={fields.useLatest} />
      {mutation.error && <LoadError error={mutation.error} title="Couldn't save group" />}
      <div className="flex flex-wrap justify-end gap-2">
        <Button type="button" variant="outline" disabled={mutation.isPending} onClick={onCancel}>Cancel</Button>
        <Button type="submit" loading={mutation.isPending} disabled={!canSave}>{group ? "Save group" : "Create group"}</Button>
      </div>
    </form>
  );
}
