import { useEffect, useLayoutEffect, useRef, useState } from "react";
import { useQueries, useQuery, useQueryClient } from "@tanstack/react-query";
import { PackagePlus, Printer, Save } from "lucide-react";
import {
  Alert, Button, Card, Combobox, DataTable, DatePicker, EmptyState, Field, KbdHint, LoadError,
  PageHeader, Select, Skeleton, UnsavedChangesModal, type LegacyColumnDef,
} from "../../components/ui";
import { seedLabels } from "../../barcodes/seed";
import { invalidateGroupedInventory, type GroupDetail, type Variation } from "../../domain/items/groupedApi";
import { listLocations } from "../../domain/locations/api";
import { unitRegistryQuery } from "../../domain/units/api";
import { todayLocalYyyymmdd } from "../../lib/date";
import { extractError } from "../../lib/extractError";
import { toast } from "../../lib/feedback/toast";
import { formatQty } from "../../lib/format/qty";
import { withLastQuery } from "../../lib/hooks/useHashQuery";
import { setHash } from "../../lib/navigate";
import { invalidateList, invalidateListMetrics } from "../../lib/query/invalidateList";
import { routes } from "../../lib/routes";
import { InterruptedWriteNotice } from "../../lib/security/appLock";
import type { InwardEditorDialog, InwardPhysicalLine, InwardVariationCheckpoint } from "../../lib/security/idleCheckpoint";
import { takeUiLease, useSecurity } from "../../lib/security/state";
import { isModalOpen, useShortcut } from "../../lib/shortcuts";
import { useGlobalShortcuts } from "../../lib/shortcuts/useGlobalShortcuts";
import { setPref } from "../../lib/storage";
import { createInward, listInwardVendors, vendorInwardPreference } from "../api";
import { setNavGuardActions } from "../hooks";
import type { InwardEntryMode, InwardVendor, ReceiptKind } from "../types";
import { InwardDialogs, useInwardDialogs } from "./InwardDialogs";
import { groupQuery, InwardProductPicker, productInputId } from "./InwardProductPicker";
import { dimensionsUnits, receiptQuantity } from "./receiptQuantity";
import { useReceiptDraft } from "./useReceiptDraft";

const modeOptions: { value: InwardEntryMode; label: string }[] = [
  { value: "pieces", label: "Pieces / sell unit" },
  { value: "sqft", label: "Square feet" },
  { value: "dimensions", label: "Dimensions and pieces" },
];
const kinds: { value: ReceiptKind; label: string }[] = [
  { value: "purchase", label: "Purchase" },
  { value: "free", label: "Free goods" },
  { value: "opening", label: "Opening stock" },
];
const focusProduct = () => document.getElementById(productInputId)?.focus();

function definitiveRejection(error: unknown) {
  return typeof error === "object" && error !== null && "code" in error && (
    error.code === "validation" || (error.code === "conflict" && "existing_id" in error &&
      typeof error.existing_id === "number" && Number.isSafeInteger(error.existing_id) && error.existing_id > 0)
  );
}

export default function InwardPage() {
  const role = useSecurity((s) => s.session.user?.role);
  const isOwner = role === "owner";
  const qc = useQueryClient();
  const mounted = useRef(false);
  useLayoutEffect(() => {
    mounted.current = true;
    return () => { mounted.current = false; };
  }, []);
  const [busy, setBusy] = useState(false);
  const [holding, setHolding] = useState(false);
  const [cleaning, setCleaning] = useState(false);
  const captureDialog = useRef<(() => InwardEditorDialog | null) | null>(null);
  const captureVariation = useRef<(() => InwardVariationCheckpoint) | null>(null);
  const draft = useReceiptDraft(
    () => captureDialog.current?.() ?? null, () => captureVariation.current?.() ?? null, busy || holding || cleaning,
  );
  const dialogs = useInwardDialogs(draft.memory?.dialog);
  const { entry, lines } = draft;
  const locations = useQuery({ queryKey: ["locations"], queryFn: () => listLocations(false) });
  const [vendorSearch, setVendorSearch] = useState("");
  const vendors = useQuery({ queryKey: ["list", "cmd_list_inward_vendors", vendorSearch], queryFn: () => listInwardVendors(vendorSearch) });
  const units = useQuery(unitRegistryQuery);
  const pref = useQuery({
    queryKey: ["vendor-inward-preference", draft.vendorId],
    queryFn: () => draft.vendorId != null ? vendorInwardPreference(draft.vendorId) : null,
    enabled: draft.vendorId != null,
  });
  const preference = draft.preference ?? pref.data ?? { entry_mode: "pieces" as const, dim_unit_id: null };
  const ids = [...new Set([...lines, ...(entry ? [entry] : [])].flatMap((line) => line.groupId == null ? [] : [line.groupId]))];
  const groups = useQueries({ queries: ids.map(groupQuery) });
  const lengths = dimensionsUnits(units.data ?? []);
  const holdingRef = useRef(false);
  const [error, setError] = useState("");
  const [exitOpen, setExitOpen] = useState(false);
  const [discardOpen, setDiscardOpen] = useState(false);
  const [today, setToday] = useState(todayLocalYyyymmdd);
  const location = locations.data?.find(({ id }) => id === draft.locationId) ?? (draft.locationId === null ? locations.data?.[0] : undefined);
  const exitHref = withLastQuery(routes.inward);

  function evaluate(line: InwardPhysicalLine) {
    const group = groups[ids.indexOf(line.groupId ?? 0)];
    if (units.isError) return { error: "Unit precision unavailable. Retry loading units." };
    if (units.isPending) return { error: "Loading unit precision…" };
    if (group?.isPending) return { error: "Checking variation…" };
    return receiptQuantity(line, group?.data, units.data);
  }
  const checks = lines.map(evaluate);
  const rowError = checks.find((result) => result.error)?.error;
  const entryCheck = entry ? evaluate(entry) : null;
  const duplicate = entry && lines.some((line) => line.itemId === entry.itemId && line.rowId !== draft.editingRow);
  const [pickedVendor, setPickedVendor] = useState<InwardVendor | null>(null);
  const vendorName = pickedVendor?.id === draft.vendorId ? pickedVendor?.name : vendors.data?.find((vendor) => vendor.id === draft.vendorId)?.name;
  const blockReason =
    draft.write.blocked ? "Check the inward records first."
    : draft.loadError ?? draft.draftError ?? (draft.loading ? "Loading draft…"
    : draft.receiptAttempt ? null
    : entry ? "Add or cancel the line in the pad."
    : !lines.length ? "Add at least one line."
    : rowError ?? (!location ? "Pick an active location."
    : draft.kind === "purchase" && draft.vendorId == null ? "Pick a vendor for this purchase."
    : draft.vendorId != null && preference.entry_mode === "dimensions" && !lengths.some(({ id }) => id === preference.dim_unit_id) ? "Pick the preferred dimension unit."
    : null));
  const labelLines = checks.flatMap((result) => result.wire ? [{ item_id: result.wire.item_id, qty: result.pieces }] : []);
  const pickVendor = (vendor: InwardVendor | null) => {
    setPickedVendor(vendor);
    draft.updateHeader({ vendorId: vendor?.id ?? null });
    setVendorSearch("");
  };

  async function submit(labels: boolean) {
    if (blockReason || busy || cleaning || holdingRef.current || (!location && !draft.receiptAttempt)) return;
    const operation = draft.write.begin();
    if (!operation) return;
    setBusy(true);
    setError("");
    const source = window.location.hash;
    const retry = draft.receiptAttempt !== null;
    let attempt = draft.receiptAttempt;
    async function restoreRejected(saved: NonNullable<typeof attempt>) {
      try {
        await draft.rejectReceipt(saved);
        if (operation?.live()) void invalidateList(qc, "inward-draft");
      } catch {
        // Persistence shows the error; only draft cleanup is available until it succeeds.
      }
    }
    try {
      if (attempt?.rejected) {
        await restoreRejected(attempt);
        return;
      }
      if (!attempt && location) {
        attempt = await draft.prepareReceipt({
          vendor_id: draft.vendorId ?? null, location_id: location.id, receipt_kind: draft.kind,
          ...(isOwner && { date: draft.billDate }),
          notes: draft.notes.trim() || null, bill_number: draft.billNumber.trim() || null,
          ...(draft.vendorId != null && (draft.preference != null || pref.isSuccess) && {
            vendor_preference: { entry_mode: preference.entry_mode, dim_unit_id: preference.entry_mode === "dimensions" ? preference.dim_unit_id ?? null : null },
          }),
          lines: checks.flatMap((result) => result.wire ? [result.wire] : []),
        }, labels);
      }
      if (!attempt || !operation.live() || !mounted.current) return;
      const receipt = await createInward(attempt.request, attempt.draftId);
      if (!operation.live()) return;
      setPref("inward:lastVendor", attempt.request.vendor_id ?? null);
      setPref("inward:lastLocation", attempt.request.location_id);
      draft.finalizeReceipt();
      void invalidateGroupedInventory(qc);
      void invalidateList(qc, "cmd_list_purchases_paged");
      void invalidateListMetrics(qc, "cmd_purchase_period_summary");
      void invalidateList(qc, "inward-draft");
      if (attempt.request.vendor_id != null && attempt.request.vendor_preference) {
        qc.setQueryData(["vendor-inward-preference", attempt.request.vendor_id], attempt.request.vendor_preference);
      }
      const href = routes.inwardEntry(receipt.id);
      toast.success({ message: `${receipt.purchase_number} received`, href });
      const stillHere = () => operation.live() && mounted.current && source === window.location.hash;
      if (!retry && attempt.queueLabels && stillHere()) await seedLabels(labelLines, receipt.purchase_number, stillHere);
      if (stillHere()) setHash(href);
    } catch (e) {
      if (!operation.live()) return;
      setError(extractError(e));
      if (attempt && definitiveRejection(e)) await restoreRejected(attempt);
    } finally {
      operation.finish();
      if (operation.live()) setBusy(false);
    }
  }

  async function saveDraftAndLeave() {
    if (draft.receiptAttempt || cleaning || draft.loadError || draft.draftError || draft.write.blocked || busy || draft.write.active.current || holdingRef.current) return false;
    const live = takeUiLease();
    holdingRef.current = true;
    setHolding(true);
    try {
      await draft.saveDraftNow();
      if (live()) draft.resetDirty();
      return live();
    } finally {
      holdingRef.current = false;
      if (live()) setHolding(false);
    }
  }
  function holdDraft() {
    const live = takeUiLease();
    void saveDraftAndLeave().then((saved) => { if (live() && saved) setHash(exitHref); }, () => {});
  }
  async function discard() {
    const live = takeUiLease();
    setCleaning(true);
    try {
      await draft.resetDraft();
      if (live()) draft.clearLocal();
    } finally {
      if (live()) setCleaning(false);
    }
  }
  function discardLocally(leave: boolean) {
    const live = takeUiLease();
    void discard().then(() => { if (live() && leave) setHash(exitHref); }, () => {});
  }
  useEffect(() => {
    setNavGuardActions({
      saveDraft: draft.loadError || draft.draftError || draft.write.blocked || busy || holding || cleaning || draft.receiptAttempt ? undefined : async () => {
        if (!await saveDraftAndLeave()) throw new Error("Draft was not saved.");
      },
      discard: draft.write.blocked || busy || holding || draft.receiptAttempt ? async () => { draft.resetDirty(); } : discard,
    });
    return () => setNavGuardActions(null);
  });
  useEffect(() => { if (!draft.loading) focusProduct(); }, [draft.loading]);
  useEffect(() => {
    let timer: number;
    function updateToday() {
      window.clearTimeout(timer);
      setToday(todayLocalYyyymmdd());
      const now = new Date();
      const midnight = new Date(now);
      midnight.setHours(24, 0, 0, 0);
      timer = window.setTimeout(updateToday, midnight.getTime() - now.getTime());
    }
    updateToday();
    window.addEventListener("focus", updateToday);
    return () => { window.clearTimeout(timer); window.removeEventListener("focus", updateToday); };
  }, []);
  useShortcut({ key: "F2", allowInInputs: true, description: "Find product group", onMatch: focusProduct });
  useShortcut({ key: "F9", allowInInputs: true, description: "Receive stock", onMatch: () => void submit(false) });
  useGlobalShortcuts({ onSave: () => { if (!isModalOpen()) void submit(false); } });
  const lengthsDefault = lengths.find(({ id }) => id === preference.dim_unit_id)?.id ?? lengths[0]?.id ?? 0;

  function pickVariation(group: GroupDetail, item: Variation) {
    const sell = units.data?.find(({ id }) => id === group.sell_unit_id);
    const mode = group.price_basis === "sqft" && sell?.code === "pc" ? preference.entry_mode : "pieces";
    const source = units.data?.find(({ id }) => id === item.dimensions?.unit_id)?.factor_to_base;
    const target = lengths.find(({ id }) => id === lengthsDefault)?.factor_to_base;
    const ratio = source && target ? source / target : null;
    const dimensions = ratio != null && item.dimensions
      ? { length: item.dimensions.length * ratio, width: item.dimensions.width * ratio, unit_id: lengthsDefault }
      : { length: 0, width: 0, unit_id: lengthsDefault };
    draft.stage({
      rowId: entry?.rowId ?? crypto.randomUUID(), name: item.variation_label || item.name,
      groupId: group.id, itemId: item.id, qty: entry?.qty ?? 1, mode,
      ...(mode === "dimensions" && { dimensions }),
      legacyPackageFactor: entry?.legacyPackageFactor,
    });
  }

  const columns: LegacyColumnDef<InwardPhysicalLine>[] = [
    { id: "item", header: "Variation", cell: (line) => <span className="font-medium">{line.name}</span> },
    { id: "qty", header: "Entered", cell: (line) => <span className="tabular-nums">{line.qty} {line.legacyUnit ?? (line.mode === "sqft" ? "sqft" : "sell units")}</span> },
    { id: "basis", header: "Stock quantity", cell: (_, index) => {
      const result = checks[index];
      return result?.wire ? formatQty(result.basisQty, result.basisCode) : <span className="text-warning">{result?.error}</span>;
    } },
    { id: "actions", header: "Actions", cell: (line) => <div className="flex gap-1">
      <Button variant="ghost" size="sm" aria-label={`Edit ${line.name}`} disabled={entry != null} onClick={() => draft.edit(line)}>Edit</Button>
      <Button variant="ghost" size="sm" aria-label={`Remove ${line.name}`} disabled={entry != null} onClick={() => draft.remove(line.rowId)}>Remove</Button>
    </div> },
  ];
  const selectedGroup = entry ? groups[ids.indexOf(entry.groupId ?? 0)]?.data : undefined;
  const sellUnit = units.data?.find((unit) => unit.id === selectedGroup?.sell_unit_id);
  const entryUnit = entry?.mode === "sqft" ? units.data?.find((unit) => unit.id === selectedGroup?.stock_unit_id) : sellUnit;
  const sheet = selectedGroup?.price_basis === "sqft" && sellUnit?.code === "pc";

  return (
    <div>
      <PageHeader back={{ label: "Inward", href: exitHref, onBack: () => {
        if (busy || holding || cleaning) return;
        if (draft.dirty && !draft.receiptAttempt) setExitOpen(true); else setHash(exitHref);
      } }} title="New inward" accent="green" />
      <fieldset className="min-w-0 space-y-4 p-4" disabled={busy || holding || cleaning || draft.loading || draft.write.blocked || !!draft.loadError || !!draft.draftError || !!draft.receiptAttempt}>
        {draft.write.blocked && <InterruptedWriteNotice />}
        {draft.loading && <Skeleton aria-label="Loading inward draft" className="h-10 w-full" />}
        {draft.isRestored && <Alert variant="info">Draft restored. Review quantities before receiving stock.</Alert>}
        {draft.draftError && <Alert variant="destructive" title="Draft could not be opened">{draft.draftError} The saved draft was not deleted.</Alert>}
        {units.isError && <LoadError compact error={units.error} title="Couldn't load unit precision" onRetry={() => void units.refetch()} />}
        {locations.isError && <LoadError compact error={locations.error} title="Couldn't load locations" onRetry={() => void locations.refetch()} />}
        {vendors.isError && <LoadError compact error={vendors.error} title="Couldn't load vendors" onRetry={() => void vendors.refetch()} />}
        <Card as="section" aria-label="Receipt details" depth="flat" className="grid gap-3 p-4 sm:grid-cols-2 xl:grid-cols-4">
          <Field label="Receipt kind" htmlFor="inward-kind">
            <Select id="inward-kind" value={draft.kind} options={kinds} onChange={(e) => {
              const kind = kinds.find(({ value }) => value === e.target.value)?.value;
              if (kind) draft.setKind(kind);
            }} />
          </Field>
          <div className="space-y-1">
            <label htmlFor="inward-vendor" className="text-sm font-medium">Vendor</label>
            {draft.vendorId != null ? (
              <div className="flex h-10 items-center justify-between gap-2">
                <span>{vendorName ?? `Vendor #${draft.vendorId}`}</span>
                <Button type="button" variant="ghost" aria-label="Clear vendor" onClick={() => pickVendor(null)}>Change</Button>
              </div>
            ) : (
              <Combobox id="inward-vendor" label="Search vendors" query={vendorSearch} onQueryChange={setVendorSearch}
                options={vendors.data ?? []}
                optionKey={(vendor) => vendor.id} renderOption={(vendor) => vendor.name} onPick={pickVendor} />
            )}
            {draft.vendorId == null && <Button type="button" size="xs" variant="ghost" onClick={() => dialogs.setOpen("vendor")}>New vendor</Button>}
          </div>
          <Field label="Vendor bill no" htmlFor="inward-bill-no">
            <input id="inward-bill-no" className="input h-10 w-full px-3" value={draft.billNumber} onChange={(e) => draft.updateHeader({ billNumber: e.target.value })} />
          </Field>
          <Field label="Bill date" htmlFor={isOwner ? undefined : "inward-bill-date"}>
            {isOwner ? <DatePicker value={draft.billDate} maxDate={today} onChange={(date) => draft.updateHeader({ billDate: date })} />
              : <input id="inward-bill-date" className="input h-10 w-full px-3" value={today} readOnly />}
          </Field>
          <Field label="Location" htmlFor="inward-location">
            <Select id="inward-location" value={location ? String(location.id) : ""} placeholder={locations.isPending ? "Loading…" : "Pick location"}
              options={(locations.data ?? []).map(({ id, name }) => ({ value: String(id), label: name }))}
              onChange={(e) => draft.updateHeader({ locationId: Number(e.target.value) })} />
          </Field>
          <Field label="Preferred entry mode" htmlFor="inward-preferred-mode">
            <Select id="inward-preferred-mode" value={preference.entry_mode} options={modeOptions} onChange={(e) => {
              const mode = modeOptions.find(({ value }) => value === e.target.value)?.value;
              if (mode) draft.setPreference({ entry_mode: mode, dim_unit_id: mode === "dimensions" ? lengthsDefault || null : null });
            }} />
          </Field>
          {preference.entry_mode === "dimensions" && <Field label="Preferred dimension unit" htmlFor="inward-preferred-unit">
            <Select id="inward-preferred-unit" value={String(lengthsDefault || "")} options={lengths.map((unit) => ({ value: String(unit.id), label: unit.code }))}
              onChange={(e) => draft.setPreference({ entry_mode: "dimensions", dim_unit_id: Number(e.target.value) })} />
          </Field>}
          <Field label="Notes" htmlFor="inward-notes">
            <input id="inward-notes" className="input h-10 w-full px-3" value={draft.notes} onChange={(e) => draft.updateHeader({ notes: e.target.value })} />
          </Field>
          {pref.isError && <LoadError compact error={pref.error} title="Couldn't load vendor preference" onRetry={() => void pref.refetch()} />}
        </Card>
        <Card as="section" depth="flat" className="space-y-3 p-4">
          <h2 className="flex items-center gap-2 font-semibold">Items <KbdHint keys="F2" /></h2>
          <InwardProductPicker units={units.data ?? []} defaultDimUnitId={lengthsDefault} onPick={pickVariation}
            restored={draft.memory?.quickVariation} capture={captureVariation} />
          {entry && (
            <form aria-label="Receipt line" className="space-y-3 rounded-lg border border-border p-3" onSubmit={(e) => {
              e.preventDefault();
              if (!entryCheck?.wire || duplicate) return;
              draft.commit();
              focusProduct();
            }} onKeyDown={(e) => {
              if (e.key !== "Escape") return;
              e.stopPropagation();
              e.preventDefault();
              draft.cancel();
              focusProduct();
            }}>
              <h3 className="font-medium">{entry.name}</h3>
              {entry.legacyPackageFactor != null && entry.legacyPackageFactor !== 1 && <Alert variant="warning">Older draft used {entry.legacyPackageFactor} units per package. Verify the loose quantity before receiving.</Alert>}
              <div className="grid gap-3 sm:grid-cols-3">
                <Field label="Entry mode" htmlFor="inward-entry-mode">
                  <Select id="inward-entry-mode" value={entry.mode} disabled={!sheet} options={modeOptions} onChange={(e) => {
                    const mode = modeOptions.find(({ value }) => value === e.target.value)?.value;
                    if (mode) draft.stage({ ...entry, mode, dimensions: mode === "dimensions" ? { length: 0, width: 0, unit_id: lengthsDefault } : undefined });
                  }} />
                </Field>
                <Field label="Quantity" htmlFor="inward-qty">
                  <input id="inward-qty" type="number" min={0} step="any" autoFocus disabled={units.isPending || units.isError || !entryUnit?.is_active}
                    className="input h-10 w-full px-3" value={entry.qty} onChange={(e) => draft.stage({ ...entry, qty: Number(e.target.value), legacyPackageFactor: undefined })} />
                </Field>
                {entry.mode === "dimensions" && <ReceiptDimensionFields line={entry} units={lengths} fallback={lengthsDefault} onChange={draft.stage} />}
              </div>
              {entryCheck?.error && <p role="status" className="text-sm text-warning">{entryCheck.error}</p>}
              {duplicate && <p role="status" className="text-sm text-warning">Variation already on this receipt. Edit that line instead.</p>}
              {entryCheck?.wire && <p className="text-sm text-muted-foreground">Stock to receive: {formatQty(entryCheck.basisQty, entryCheck.basisCode)}</p>}
              <div className="flex flex-wrap gap-2">
                <Button type="submit" icon={PackagePlus} disabled={!entryCheck?.wire || !!duplicate}>{draft.editingRow ? "Update line" : "Add to inward"}</Button>
                <Button type="button" variant="outline" onClick={draft.cancel}>Cancel line</Button>
              </div>
            </form>
          )}
          {lines.length > 0 ? <DataTable data={lines} columns={columns} keyExtractor={(line) => line.rowId} />
            : <EmptyState icon={PackagePlus} title="No lines yet" description="Choose a product group and variation to add stock." />}
        </Card>
      </fieldset>
      <div className="surface-translucent sticky bottom-0 flex flex-wrap items-center gap-3 border-t border-border p-4">
        {error && <Alert className="w-full" variant="destructive" title={draft.receiptAttempt && !draft.receiptAttempt.rejected ? "Receipt not confirmed" : "Stock not received"} onDismiss={() => setError("")}>{error}</Alert>}
        {draft.persistenceError && <Alert className="w-full" variant="destructive">{draft.persistenceError}</Alert>}
        {draft.loadError && <LoadError compact title="Draft could not be loaded" error={draft.loadError} onRetry={draft.retryLoad} />}
        {draft.receiptAttempt && !busy && <Alert className="w-full" variant="warning">
          {draft.receiptAttempt.rejected
            ? "Stock was not received. Restore this draft for editing before trying again."
            : "Receipt outcome is unconfirmed. Retry this same receipt to check it without posting stock twice."}
        </Alert>}
        {blockReason && <span role="status" className="mr-auto text-sm text-muted-foreground">{blockReason}</span>}
        {draft.dirty && !draft.receiptAttempt && <Button type="button" variant="outline" loading={holding} disabled={busy || cleaning || draft.write.blocked || !!draft.draftError || !!draft.loadError}
          onClick={holdDraft}>Hold draft</Button>}
        {!draft.receiptAttempt && (draft.dirty || draft.draftError) && <Button type="button" variant="ghost" disabled={busy || holding || draft.write.blocked} loading={cleaning} onClick={() => setDiscardOpen(true)}>Discard draft</Button>}
        {!draft.receiptAttempt && <Button type="button" variant="secondary" icon={Printer} disabled={!!blockReason || busy || holding || cleaning} onClick={() => void submit(true)}>Receive &amp; queue labels</Button>}
        <Button type="button" icon={Save} shortcut="F9" loading={busy} disabled={!!blockReason || busy || holding || cleaning} onClick={() => void submit(false)}>
          {draft.receiptAttempt?.rejected ? "Retry restoring draft" : draft.receiptAttempt ? "Retry same receipt" : "Receive stock"}
        </Button>
      </div>
      <InwardDialogs open={dialogs.open} restored={dialogs.restored} captureDialog={captureDialog} onClose={() => dialogs.setOpen(null)}
        vendorName={vendorSearch} onVendorCreated={(vendor) => {
          pickVendor(vendor);
          void invalidateList(qc, "cmd_list_inward_vendors");
        }} onItemCreated={() => {}} />
      <UnsavedChangesModal open={exitOpen} onCancel={() => setExitOpen(false)}
        onSaveDraft={draft.write.blocked || draft.draftError ? undefined : () => {
          setExitOpen(false);
          holdDraft();
        }} onDiscard={() => {
          setExitOpen(false);
          if (draft.write.blocked) { draft.resetDirty(); setHash(exitHref); }
          else discardLocally(true);
        }} />
      <UnsavedChangesModal open={discardOpen} onCancel={() => setDiscardOpen(false)}
        onDiscard={() => { setDiscardOpen(false); discardLocally(false); }} />
    </div>
  );
}

function ReceiptDimensionFields({ line, units, fallback, onChange }: {
  line: InwardPhysicalLine;
  units: ReturnType<typeof dimensionsUnits>;
  fallback: number;
  onChange: (line: InwardPhysicalLine) => void;
}) {
  const dimensions = line.dimensions ?? { length: 0, width: 0, unit_id: fallback };
  return <>
    {(["length", "width"] as const).map((field) => <Field key={field} label={field === "length" ? "Length" : "Width"} htmlFor={`inward-${field}`}>
      <input id={`inward-${field}`} type="number" min={0} step="any" className="input h-10 w-full px-3"
        value={dimensions[field] || ""} onChange={(e) => onChange({ ...line, dimensions: { ...dimensions, [field]: Number(e.target.value) } })} />
    </Field>)}
    <Field label="Dimension unit" htmlFor="inward-dim-unit">
      <Select id="inward-dim-unit" value={String(dimensions.unit_id || "")} options={units.map((unit) => ({ value: String(unit.id), label: unit.code }))}
        onChange={(e) => onChange({ ...line, dimensions: { ...dimensions, unit_id: Number(e.target.value) } })} />
    </Field>
  </>;
}
