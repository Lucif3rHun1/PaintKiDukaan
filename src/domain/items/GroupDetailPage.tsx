import { useCallback, useEffect, useState } from "react";
import { useIsMutating, useQuery } from "@tanstack/react-query";
import { Archive, Package, Pencil, Plus, Printer } from "lucide-react";
import {
  ActionMenu, Alert, Badge, Button, Card, DataTable, EmptyState, InlineDialog, LoadError, PageHeader, Skeleton,
  recordLinkClass, useUnsavedCloseGuard,
} from "../../components/ui";
import { UnsavedChangesModal } from "@/components/ui/UnsavedChangesModal";
import { seedLabels } from "../../barcodes/seed";
import { formatQty } from "../../lib/format/qty";
import { withLastQuery } from "../../lib/hooks/useHashQuery";
import { routes } from "../../lib/routes";
import { InterruptedWriteNotice } from "../../lib/security/appLock";
import { acknowledgeIdleCheckpoint } from "../../lib/security/idleCheckpoint";
import { useIdleCheckpoint } from "../../lib/security/useIdleCheckpoint";
import type { Role } from "../../lib/security/state";
import { setNavGuardActions, useDirtyForm } from "../../pos/hooks";
import { unitRegistryQuery } from "../units/api";
import { AxisEditor, AxisValueEditor, RateEditor, displayRate } from "./GroupAxes";
import { GroupEditor } from "./GroupEditor";
import { basisLabel, useGroupedEditor, useInventoryMutation, useSaveGroupedCheckpoint } from "./GroupFields";
import { BulkVariationEditor, VariationEditor } from "./GroupVariations";
import {
  archiveGroup, archiveVariation, getGroup, groupDetailKey, presetQuery, setAxisPrice, setGroupPrice, setVariationPrice,
  type Axis, type AxisValue, type GroupDetail, type Variation,
} from "./groupedApi";
import type { GroupedForm, GroupedInventoryDraft } from "./groupedDraft";

const archiveMessage = "Existing stock can sell through. No new stock can be received.";

type Editor =
  | { type: "group" }
  | { type: "axis"; axis?: Axis }
  | { type: "axis-value"; axis: Axis; value?: AxisValue }
  | { type: "axis-rate"; axis: Axis; value: AxisValue }
  | { type: "group-rate" }
  | { type: "variation-rate"; variation: Variation }
  | { type: "variation"; variation?: Variation }
  | { type: "bulk" }
  | { type: "archive"; variation?: Variation };

function restoreEditor(draft: GroupedInventoryDraft | undefined, group: GroupDetail, owner: boolean): Editor | undefined {
  const axisOf = (id: number | null) => group.axes.find((axis) => axis.id === id);
  const variationOf = (id: number | null) => group.variations.find((variation) => variation.id === id);
  switch (draft?.kind) {
    case "group": return draft.groupId === group.id ? { type: "group" } : undefined;
    case "axis": {
      const axis = axisOf(draft.axisId);
      return draft.axisId == null || axis ? { type: "axis", axis } : undefined;
    }
    case "axis-value": {
      const axis = axisOf(draft.axisId);
      const value = axis?.values.find((entry) => entry.id === draft.valueId);
      return axis && (draft.valueId == null || value) ? { type: "axis-value", axis, value } : undefined;
    }
    case "variation": {
      const variation = variationOf(draft.variationId);
      return draft.variationId == null || variation ? { type: "variation", variation } : undefined;
    }
    case "bulk": return { type: "bulk" };
    case "rates": {
      if (!owner) return;
      const target = draft.target;
      if (target.type === "group") return { type: "group-rate" };
      if (target.type === "variation") {
        const variation = variationOf(target.variationId);
        return variation ? { type: "variation-rate", variation } : undefined;
      }
      const axis = axisOf(target.axisId);
      const value = axis?.values.find((entry) => entry.id === target.valueId);
      return axis && value ? { type: "axis-rate", axis, value } : undefined;
    }
    case "archive": {
      if (!owner) return;
      const variation = variationOf(draft.variationId);
      return draft.variationId == null || variation ? { type: "archive", variation } : undefined;
    }
  }
}

export function GroupDetailPage({ id, role }: { id: number; role: Role }) {
  const query = useQuery({ queryKey: groupDetailKey(id), queryFn: () => getGroup(id), staleTime: 0 });
  const back = { label: "Inventory", href: withLastQuery(routes.items) };
  return (
    <div className="min-h-0 flex-1 overflow-auto">
      {!query.data && <PageHeader title="Product group" back={back} />}
      {query.isPending && <Skeleton className="m-4 h-40" />}
      {query.error && <LoadError className="m-4 max-w-xl" title="Couldn't load product group" error={query.error} onRetry={() => void query.refetch()} />}
      {query.data && <GroupDetailContent group={query.data} role={role} back={back} />}
    </div>
  );
}

function GroupDetailContent({ group, role, back }: {
  group: GroupDetail; role: Role; back: { label: string; href: string };
}) {
  const isOwner = role === "owner";
  const checkpointKey = routes.itemGroup(group.id);
  const resume = useIdleCheckpoint("groupedInventory", checkpointKey);
  const [restoredEditor] = useState(() => restoreEditor(resume?.fields, group, isOwner));
  const [dialog, setDialog] = useState<{ editor: Editor; open: boolean; serial: number } | null>(() => {
    return restoredEditor ? { editor: restoredEditor, open: true, serial: 1 } : null;
  });
  useEffect(() => { if (resume && !restoredEditor) acknowledgeIdleCheckpoint(resume); }, [resume, restoredEditor]);
  const guard = useUnsavedCloseGuard();
  const { markDirty, resetDirty } = useDirtyForm();
  const markGuardDirty = guard.markDirty;
  const markEdited = useCallback(() => {
    markGuardDirty();
    markDirty();
  }, [markGuardDirty, markDirty]);
  const unitQuery = useQuery(unitRegistryQuery);
  const presets = useQuery({ ...presetQuery, enabled: group.is_active });
  const saving = useIsMutating({ mutationKey: ["grouped-inventory"] }) > 0;
  const units = unitQuery.data ?? [];
  const stock = units.find((unit) => unit.id === group.stock_unit_id);
  const sell = units.find((unit) => unit.id === group.sell_unit_id);
  const sheet = group.price_basis === "sqft" && sell?.code === "pc";
  const rateUnit = group.price_basis === "sqft" ? "sqft" : group.price_basis === "metre" ? "m" : group.price_basis === "kg" ? "kg" : (stock?.code ?? "unit");
  const pricedAxis = group.axes.find((axis) => axis.values.some((value) => value.retail_rate_milli != null));
  const canCreateVariation = group.is_active && group.axes.length > 0 && group.axes.every((axis) => axis.values.length > 0) && Boolean(sell);
  const simple = group.axes.length === 0;
  const editor = dialog?.editor;
  const show = (next: Editor) => setDialog((current) => ({ editor: next, open: true, serial: (current?.serial ?? 0) + 1 }));
  const clearGuardDirty = guard.clearDirty;
  const close = useCallback(() => {
    clearGuardDirty();
    resetDirty();
    setDialog((current) => current && { ...current, open: false });
  }, [clearGuardDirty, resetDirty]);
  useEffect(() => {
    if (!dialog?.open) return;
    setNavGuardActions({ discard: async () => {
      if (saving) throw new Error("Wait for the catalogue submission to finish.");
      close();
    } });
    return () => setNavGuardActions(null);
  }, [close, dialog?.open, saving]);
  const requestClose = () => { if (!saving) guard.requestClose(close); };
  const form: GroupedForm = { checkpointKey, onDirty: markEdited, onClose: requestClose, onSaved: close };
  const variationForm = { group, sheet, units, presets: presets.data ?? [], form };
  const variantName = (variation: Variation) => variation.is_default_variation ? "Stock record" : variation.variation_label;

  let title = "";
  let body;
  switch (editor?.type) {
    case "group":
      title = "Edit product group";
      body = <GroupEditor group={group} checkpointKey={checkpointKey} onDirty={markEdited} onSaved={close} onCancel={requestClose} />;
      break;
    case "axis": {
      title = editor.axis ? `Edit ${editor.axis.name}` : "Add axis";
      const axis = group.axes.find((entry) => entry.id === editor.axis?.id);
      body = <AxisEditor group={group} axis={axis ?? editor.axis} form={form} />;
      break;
    }
    case "axis-value": {
      title = editor.value ? `Edit ${editor.value.value}` : `Add ${editor.axis.name} value`;
      const axis = group.axes.find((entry) => entry.id === editor.axis.id) ?? editor.axis;
      const value = axis.values.find((entry) => entry.id === editor.value?.id);
      body = <AxisValueEditor axis={axis} value={value ?? editor.value} presets={presets.data ?? []} form={form} />;
      break;
    }
    case "group-rate":
      title = "Edit group rates";
      body = <RateEditor basis={rateUnit} showCost retail={group.retail_rate_milli} cost={group.cost_rate_milli}
        target={{ type: "group" }} form={form} onSave={(data) => setGroupPrice(group.id, data)} />;
      break;
    case "axis-rate": {
      const { axis, value } = editor;
      const current = group.axes.find((entry) => entry.id === axis.id)?.values.find((entry) => entry.id === value.id);
      title = `Edit retail rate for ${value.value}`;
      body = <RateEditor basis={rateUnit} retail={current?.retail_rate_milli} override form={form}
        target={{ type: "axis", axisId: axis.id, valueId: value.id }} onSave={(data) => {
        if (data.retail_rate_milli != null && pricedAxis && pricedAxis.id !== axis.id) {
          throw new Error(`Only one axis may have retail rates. Clear ${pricedAxis.name} rates first.`);
        }
        return setAxisPrice(value.id, data.retail_rate_milli ?? null);
      }} />;
      break;
    }
    case "variation-rate": {
      const { variation } = editor;
      const current = group.variations.find((entry) => entry.id === variation.id);
      title = `Edit rate overrides · ${variantName(variation)}`;
      body = <RateEditor basis={rateUnit} override showCost
        retail={current?.rate_source === "variation" ? current.catalogue_rate_milli : null}
        cost={current?.cost_rate_override_milli} target={{ type: "variation", variationId: variation.id }}
        form={form} onSave={(data) => setVariationPrice(variation.id, data)} />;
      break;
    }
    case "variation": {
      title = editor.variation ? `Edit ${variantName(editor.variation)}` : "Add variation";
      const variation = group.variations.find((entry) => entry.id === editor.variation?.id);
      body = <VariationEditor {...variationForm} variation={variation ?? editor.variation} />;
      break;
    }
    case "bulk":
      title = "Create variations in bulk";
      body = <BulkVariationEditor {...variationForm} />;
      break;
    case "archive": {
      const { variation } = editor;
      title = variation ? `Archive ${variantName(variation)}?` : `Archive ${group.name}?`;
      body = <ArchiveGroupRecord form={form} variationId={variation?.id} onArchive={() =>
        variation ? archiveVariation(variation.id) : archiveGroup(group.id)} />;
      break;
    }
  }

  return (
    <>
      <PageHeader title={group.name} back={back}
        titleAddon={!group.is_active && <Badge variant="muted">Archived</Badge>}
        description={`${basisLabel(group.price_basis)} · Stock in ${stock?.code ?? "—"} · Sell in ${sell?.code ?? "—"}${group.whole_units_only ? " · Whole sell units only" : ""}`}
        actions={<>
          {group.is_active && <Button type="button" variant="outline" icon={Pencil} onClick={() => show({ type: "group" })}>Edit group</Button>}
          {isOwner && group.is_active && <Button type="button" variant="destructive" icon={Archive} onClick={() => show({ type: "archive" })}>Archive group</Button>}
        </>}
      />
      <div className="space-y-4 p-4">
        {!group.is_active && <Alert variant="warning" title="Archived · sell-through only">{archiveMessage}</Alert>}
        {unitQuery.error && <LoadError compact title="Couldn't load units" error={unitQuery.error} onRetry={() => void unitQuery.refetch()} />}
        {presets.error && <LoadError compact title="Couldn't load presets" error={presets.error} onRetry={() => void presets.refetch()} />}
        <Card size="sm">
          <Card.Header className="flex flex-wrap items-start justify-between gap-2">
            <div>
              <h2 className="text-base font-semibold">Group rates</h2>
              <p className="text-sm text-muted-foreground">Shared fallback per {rateUnit}. An axis rate or a variation override takes precedence for retail.</p>
            </div>
            {isOwner && <Button type="button" size="sm" variant="outline" onClick={() => show({ type: "group-rate" })}>Edit group rates</Button>}
          </Card.Header>
          <Card.Body>
            <dl className="flex flex-wrap gap-x-8 gap-y-2 text-sm">
              <div><dt className="text-muted-foreground">Retail</dt><dd>{group.retail_rate_milli == null ? "No group rate" : displayRate(group.retail_rate_milli)}</dd></div>
              {isOwner && <div><dt className="text-muted-foreground">Cost</dt><dd>{group.cost_rate_milli == null ? "Unknown" : displayRate(group.cost_rate_milli)}</dd></div>}
            </dl>
          </Card.Body>
        </Card>
        {!simple && (
          <section aria-labelledby="group-axes-heading" className="space-y-3">
            <div className="flex flex-wrap items-start justify-between gap-2">
              <div>
                <h2 id="group-axes-heading" className="text-base font-semibold">Variation axes</h2>
                <p className="text-sm text-muted-foreground">
                  {pricedAxis ? `${pricedAxis.name} is the only axis with retail rates.` : "At most one axis can have retail rates."}
                  {" "}Add a value for each choice you stock.
                </p>
              </div>
              {group.is_active && group.axes.length < 3 && group.variations.length === 0 &&
                <Button type="button" variant="outline" size="sm" icon={Plus} onClick={() => show({ type: "axis" })}>Add axis</Button>}
            </div>
            <div className="grid gap-3 md:grid-cols-2 xl:grid-cols-3">
              {group.axes.map((axis) => (
                <Card key={axis.id} size="sm" className="min-w-0">
                  <Card.Header className="flex flex-wrap items-center justify-between gap-2">
                    <h3 className="break-all text-sm font-semibold">{axis.name}</h3>
                    {group.is_active && (
                      <div className="flex flex-wrap gap-1">
                        <Button type="button" size="xs" variant="ghost" aria-label={`Edit ${axis.name} axis`} onClick={() => show({ type: "axis", axis })}>Edit</Button>
                        <Button type="button" size="xs" variant="outline" aria-label={`Add ${axis.name} value`} onClick={() => show({ type: "axis-value", axis })}>Add value</Button>
                      </div>
                    )}
                  </Card.Header>
                  <Card.Body>
                    {axis.values.length === 0 ? <p className="text-sm text-muted-foreground">No values yet</p> : (
                      <ul className="max-h-64 divide-y divide-border overflow-y-auto">
                        {axis.values.map((value) => {
                          const priceEdit = isOwner && (!pricedAxis || pricedAxis.id === axis.id);
                          return (
                            <li key={value.id} className="flex flex-wrap items-center justify-between gap-1 py-2">
                              <span className="min-w-0 break-all text-sm">{value.value}</span>
                              <div className="flex flex-wrap items-center gap-2">
                                {value.retail_rate_milli != null && <span className="text-sm tabular-nums">{displayRate(value.retail_rate_milli)}</span>}
                                {(group.is_active || priceEdit) && <ActionMenu label={`Actions for ${value.value} (${axis.name})`} items={[
                                  ...(group.is_active ? [{ label: "Edit value", onSelect: () => show({ type: "axis-value", axis, value }) }] : []),
                                  ...(priceEdit ? [{ label: "Set retail rate", onSelect: () => show({ type: "axis-rate", axis, value }) }] : []),
                                ]} />}
                              </div>
                            </li>
                          );
                        })}
                      </ul>
                    )}
                  </Card.Body>
                </Card>
              ))}
            </div>
          </section>
        )}
        <section aria-labelledby="group-variations-heading" className="space-y-3">
          <div className="flex flex-wrap items-start justify-between gap-2">
            <div>
              <h2 id="group-variations-heading" className="text-base font-semibold">{simple ? "Stock record" : `Variations (${group.variations.length})`}</h2>
              <p className="text-sm text-muted-foreground">{simple ? "This product has no variation axes." : "Each combination has its own stock, SKU and barcode."}</p>
            </div>
            {group.is_active && !simple && (
              <div className="flex flex-wrap gap-2">
                <Button type="button" variant="outline" disabled={!canCreateVariation} onClick={() => show({ type: "bulk" })}>Bulk create</Button>
                <Button type="button" icon={Plus} disabled={!canCreateVariation} onClick={() => show({ type: "variation" })}>Add variation</Button>
              </div>
            )}
          </div>
          {group.variations.length === 0 ? (
            <EmptyState icon={Package} title="No variations yet"
              description={group.axes.some((axis) => axis.values.length === 0) ? "Add at least one value on each axis first." : "Choose one value per axis to create a variation."} />
          ) : (
            <div tabIndex={0} aria-label={simple ? "Stock record table" : "Variation table"}>
              <DataTable<Variation> data={group.variations} keyExtractor={(variation) => variation.id} tableClassName="w-full"
                caption={simple ? "Stock record" : "Variations"} columns={[
                  { header: simple ? "SKU" : "Variation", cell: (variation) =>
                    <div className="min-w-32 max-w-72 whitespace-normal break-words font-medium">
                      <a className={recordLinkClass} href={routes.item(variation.id)}>{simple ? variation.sku_code : variation.variation_label}</a>
                      {!simple && <p className="text-xs text-muted-foreground">{variation.sku_code}</p>}
                      {variation.measure != null && <p className="text-xs text-muted-foreground">{formatQty(variation.measure, rateUnit)} per {sell?.code ?? "sell unit"}</p>}
                      {!variation.is_active && <Badge variant="muted" size="sm">Archived · sell-through</Badge>}
                    </div> },
                  { header: "Barcode", cell: (variation) => <span className="font-mono text-xs">{variation.barcode ?? "—"}</span> },
                  { header: "On hand", className: "tabular-nums", cell: (variation) => formatQty(variation.current_qty, variation.stock_unit_code) },
                  { header: "Retail source", cell: (variation) =>
                    !variation.has_catalogue_rate ? <Badge variant="warning" size="sm">Price at sale</Badge>
                      : variation.rate_source === "variation" && variation.catalogue_rate_milli != null
                        ? <>{displayRate(variation.catalogue_rate_milli)} <span className="text-xs text-muted-foreground">/ {rateUnit} · override</span></>
                        : <span className="text-muted-foreground">{variation.rate_source === "axis" ? pricedAxis?.name ?? "Axis rate" : "Group rate"}</span> },
                  { header: "Actions", cell: (variation) =>
                    <ActionMenu label={`Actions for ${simple ? variation.sku_code : variation.variation_label}`} items={[
                      { label: "Edit stock record", icon: Pencil, onSelect: () => show({ type: "variation", variation }) },
                      ...(isOwner ? [{ label: "Edit rate overrides", onSelect: () => show({ type: "variation-rate", variation }) }] : []),
                      { label: "Print labels", icon: Printer, onSelect: () => void seedLabels([{ item_id: variation.id, qty: 1 }], variation.name) },
                      ...(isOwner && variation.is_active && !simple ? [{ label: "Archive variation", icon: Archive, danger: true, onSelect: () => show({ type: "archive", variation }) }] : []),
                    ]} /> },
                ]} />
            </div>
          )}
        </section>
      </div>
      {dialog && <InlineDialog open={dialog.open && !guard.guardOpen} title={title} dismissible={!saving && !guard.guardOpen}
        size="lg" onClose={requestClose}>
        {dialog.open && <div key={dialog.serial}>{body}</div>}
      </InlineDialog>}
      <UnsavedChangesModal open={guard.guardOpen} onDiscard={guard.discardAndClose} onCancel={guard.keepEditing} />
    </>
  );
}

function ArchiveGroupRecord({ onArchive, form, variationId }: { onArchive: () => Promise<void>; form: GroupedForm; variationId?: number }) {
  const editor = useGroupedEditor("archive", form.checkpointKey, form.onDirty);
  useSaveGroupedCheckpoint(editor, { kind: "archive", variationId: variationId ?? null });
  const blocked = editor.write.blocked;
  const mutation = useInventoryMutation(editor.write, form.onSaved, "Catalogue record archived");
  return (
    <div className="space-y-4">
      <p className="text-sm text-muted-foreground">{archiveMessage}</p>
      {blocked && <InterruptedWriteNotice />}
      {mutation.error && <LoadError title="Couldn't archive record" error={mutation.error} />}
      <div className="flex flex-wrap justify-end gap-2">
        <Button type="button" variant="outline" disabled={mutation.isPending} onClick={form.onClose}>Cancel</Button>
        <Button type="button" variant="destructive" loading={mutation.isPending} disabled={blocked} onClick={() => {
          editor.markDirty();
          mutation.mutate(onArchive);
        }}>Archive</Button>
      </div>
    </div>
  );
}
