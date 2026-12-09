// New inward (template C): bill strip, scan row, entry pad, lines and a sticky
// save footer. The receiving state lives in `useInwardDraft`; the
// create-on-the-fly vendor and item dialogs live in `InwardDialogs`.
import { useEffect, useMemo, useRef, useState } from "react";
import { flushSync } from "react-dom";
import { useQueries, useQuery, useQueryClient } from "@tanstack/react-query";
import { PackagePlus, Printer, Save } from "lucide-react";
import {
  Alert,
  Badge,
  Button,
  Card,
  cn,
  Combobox,
  DatePicker,
  EmptyState,
  Field,
  KbdHint,
  MoneyInput,
  MoneyStatic,
  PageHeader,
  Select,
  UnsavedChangesModal,
} from "../../components/ui";
import { ItemSearchInput, itemToSearchHit } from "@/components/ui/ItemSearchInput";
import { ConfirmDialog } from "../../shell/components/ConfirmDialog";
import { seedLabels } from "../../barcodes/seed";
import { listLocations } from "../../domain/locations/api";
import { getItem } from "../../domain/items/api";
import { listPurchaseUnits } from "../../domain/units/api";
import { listVendors } from "../../domain/vendors/api";
import type { Vendor } from "../../domain/types";
import { createInward, outstandingReport } from "../api";
import { isDecimalUnit } from "../sales/useSaleDraft";
import { useUnitPrecision } from "../../lib/unitPrecision";
import { localYyyymmdd, todayLocalYyyymmdd } from "../../lib/date";
import { extractError } from "../../lib/extractError";
import { toast } from "../../lib/feedback/toast";
import { formatQty } from "../../lib/format/qty";
import { withLastQuery } from "../../lib/hooks/useHashQuery";
import { formatRupeesFromPaise } from "../../lib/money";
import { setHash } from "../../lib/navigate";
import {
  invalidateList,
  invalidateListMetrics,
  invalidateStockViews,
  invalidateVendorViews,
} from "../../lib/query/invalidateList";
import { routes } from "../../lib/routes";
import { takeUiLease, useSecurity } from "../../lib/security/state";
import { InterruptedWriteNotice } from "../../lib/security/appLock";
import type { InwardEditorDialog } from "../../lib/security/idleCheckpoint";
import { hasRejectedMoneyEdit } from "../../lib/moneyEdit";
import { isModalOpen, useShortcut } from "../../lib/shortcuts";
import { useGlobalShortcuts } from "../../lib/shortcuts/useGlobalShortcuts";
import { setPref } from "../../lib/storage";
import { isAppError } from "../../lib/types";
import { InwardDialogs, useInwardDialogs } from "./InwardDialogs";
import { baseQty, lineTotalPaise, mrpChanged, toInwardLines, useInwardDraft } from "./useInwardDraft";
import { setNavGuardActions } from "../hooks";

type VendorOption = { kind: "none" } | { kind: "vendor"; vendor: Vendor } | { kind: "add" };

const NO_UNITS: never[] = [];
const SCAN = '[data-shortcut="scan"]';

function focusFirst(selector: string): boolean {
  const el = document.querySelector<HTMLElement>(selector);
  el?.focus();
  return el != null;
}

export default function InwardPage() {
  const precisionOf = useUnitPrecision();
  const queryClient = useQueryClient();
  const isOwner = useSecurity((s) => s.session.user?.role === "owner");
  const vendorsQ = useQuery({ queryKey: ["vendors"], queryFn: () => listVendors() });
  const locationsQ = useQuery({ queryKey: ["locations"], queryFn: () => listLocations(false) });
  const unitsQ = useQuery({ queryKey: ["purchase-units"], queryFn: () => listPurchaseUnits(false) });
  // Per-vendor dues for the picker; invalidateVendorViews refreshes it after an inward or payment.
  const duesQ = useQuery({
    queryKey: ["list-metrics", "vendor_outstanding_report"],
    queryFn: outstandingReport,
  });

  const captureDialog = useRef<(() => InwardEditorDialog | null) | null>(null);
  const draft = useInwardDraft({
    purchaseUnits: unitsQ.data ?? NO_UNITS, isOwner, captureDialog: () => captureDialog.current?.() ?? null,
  });
  const { entry, lines } = draft;
  const retainedItemIds = [...new Set(draft.memory ? [...draft.memory.lines, draft.memory.entry].map((line) => line.item_id).filter(Boolean) : [])];
  const retainedItems = useQueries({
    queries: retainedItemIds.map((id) => ({ queryKey: ["idle-resumed-item", id], queryFn: () => getItem(id) })),
  });
  const referencedItems = retainedItems.filter((_, i) =>
    entry.item_id === retainedItemIds[i] || lines.some((line) => line.item_id === retainedItemIds[i]),
  );
  const unavailableItems = referencedItems.filter((record) => record.isError || record.data === null || record.data?.is_active === false);
  const pendingItems = referencedItems.some((record) => record.isPending);
  const editing = draft.editingIndex != null;
  const dialogs = useInwardDialogs(draft.memory?.dialog);

  const [vendorQuery, setVendorQuery] = useState("");
  const { locationId, setLocationId } = draft;
  const [busy, setBusy] = useState(false);
  const [saveError, setSaveError] = useState<string | null>(null);
  const [duplicate, setDuplicate] = useState<{ message: string; print: boolean } | null>(null);
  const [confirmClear, setConfirmClear] = useState(false);
  const [showExitModal, setShowExitModal] = useState(false);
  const [lineFocus, setLineFocus] = useState(0);
  const [today, setToday] = useState(todayLocalYyyymmdd);

  useEffect(() => {
    let rollover: number;
    function refreshToday() {
      window.clearTimeout(rollover);
      const now = new Date();
      setToday(localYyyymmdd(now));
      const midnight = new Date(now);
      midnight.setHours(24, 0, 0, 0);
      rollover = window.setTimeout(refreshToday, midnight.getTime() - now.getTime());
    }
    refreshToday();
    window.addEventListener("focus", refreshToday);
    return () => {
      window.clearTimeout(rollover);
      window.removeEventListener("focus", refreshToday);
    };
  }, []);

  const vendors = vendorsQ.data ?? [];
  const vendor = typeof draft.vendorId === "number" ? vendors.find((v) => v.id === draft.vendorId) : undefined;
  const vendorPicked = draft.vendorId === null || vendor != null;
  const dues = useMemo(
    () => new Map((duesQ.data?.vendors ?? []).map((v) => [v.vendor_id, v.outstanding])),
    [duesQ.data],
  );
  // Like CustomerPicker: nothing is pickable while vendors load, and "No vendor"
  // heads the empty list only, so typing a name and pressing Enter picks the match.
  const vendorOptions = useMemo<VendorOption[]>(() => {
    if (vendorsQ.isPending) return [];
    const q = vendorQuery.trim().toLowerCase();
    const matches = (vendorsQ.data ?? [])
      .filter((v) => !q || [v.name, v.phone].some((f) => f?.toLowerCase().includes(q)))
      .slice(0, 8);
    return [
      ...(q ? [] : [{ kind: "none" } as const]),
      ...matches.map((v) => ({ kind: "vendor" as const, vendor: v })),
      { kind: "add" },
    ];
  }, [vendorsQ.isPending, vendorsQ.data, vendorQuery]);

  const locations = locationsQ.data ?? [];
  const location = locations.find((l) => l.id === locationId) ?? (draft.memory && locationId !== null ? undefined : locations[0]);
  const canSaveDraft = !draft.write.blocked && entry.item_id === 0 && !draft.raw.pending;

  const failedLoads = [
    { q: vendorsQ, what: "vendors" },
    { q: locationsQ, what: "locations" },
    { q: unitsQ, what: "packages" },
  ].filter((f) => f.q.isError);

  const blockReason =
    draft.write.blocked ? "Check the inward records first"
    : unavailableItems.length ? "Review items that could not be verified before saving"
    : pendingItems ? "Checking resumed items…"
    : lines.length === 0 ? "Add at least one item"
    : entry.item_id > 0 ? "Add or cancel the line in the pad"
    : !vendorPicked ? "Pick a vendor, or No vendor"
    : !location ? "Pick a location"
    : null;

  const exitHref = withLastQuery(routes.inward);
  const leave = () => setHash(exitHref);
  function requestExit() {
    if (draft.isDirty) setShowExitModal(true);
    else leave();
  }

  // Save/discard cores shared by the page exit dialog and the app-wide nav guard.
  // Write now: leaving unmounts autosave and cancels its pending 2 s save.
  async function persistInwardDraft() {
    const live = takeUiLease();
    await draft.saveDraftNow();
    if (live()) draft.resetDirty();
  }

  async function discardInwardDraft() {
    draft.resetDirty();
    if (!draft.write.blocked) await draft.resetDraft();
  }

  // ponytail: no dep array — the guard always needs the latest lines closure.
  useEffect(() => {
    setNavGuardActions({ saveDraft: canSaveDraft ? persistInwardDraft : undefined, discard: discardInwardDraft });
    return () => setNavGuardActions(null);
  });

  // The scanner is live on arrival; nothing waits on the loads above.
  useEffect(() => {
    focusFirst(SCAN);
  }, []);

  function focusVendor() {
    if (!focusFirst("#inward-vendor")) focusFirst("#inward-vendor-clear");
  }
  useShortcut({ key: "F2", allowInInputs: true, description: "Scan or search item", onMatch: () => focusFirst(SCAN) });
  useShortcut({ key: "F3", allowInInputs: true, description: "Vendor", onMatch: focusVendor });
  useShortcut({ key: "k", ctrl: true, allowInInputs: true, description: "Vendor", onMatch: focusVendor });
  useShortcut({ key: "F9", allowInInputs: true, description: "Save inward", onMatch: () => void submit(false) });
  useGlobalShortcuts({ onSave: () => { if (!isModalOpen()) void submit(false); } });

  function pickVendor(option: VendorOption) {
    if (option.kind === "add") {
      dialogs.setOpen("vendor");
      return;
    }
    draft.setVendorId(option.kind === "none" ? null : option.vendor.id);
    setVendorQuery("");
    focusFirst("#inward-bill-no");
  }

  function clearVendor() {
    flushSync(() => draft.setVendorId(undefined));
    focusFirst("#inward-vendor");
  }

  async function submit(print: boolean, allowDuplicate = false) {
    if (busy || blockReason || !location) return;
    const write = draft.write.begin();
    if (!write) return;
    setBusy(true);
    setSaveError(null);
    try {
      const res = await createInward({
        vendor_id: draft.vendorId ?? null,
        date: isOwner ? draft.billDate : null,
        bill_number: draft.billNumber.trim() || null,
        notes: draft.notes.trim() || null,
        allow_duplicate_bill: allowDuplicate,
        lines: toInwardLines(lines, location.id),
      });
      if (!write.live()) return;
      setPref("inward:lastVendor", draft.vendorId ?? null);
      setPref("inward:lastLocation", location.id);
      draft.resetDirty();
      void draft.resetDraft();
      void invalidateList(queryClient, "cmd_list_purchases_paged");
      void invalidateListMetrics(queryClient, "cmd_purchase_period_summary");
      void invalidateStockViews(queryClient);
      void invalidateVendorViews(queryClient);
      const href = routes.inwardEntry(res.id);
      toast.success({ message: `Inward ${res.purchase_number} saved`, href });
      if (print) {
        await seedLabels(lines.map((l) => ({ item_id: l.item_id, qty: baseQty(l) })), `Inward ${res.purchase_number}`, write.live);
      }
      if (!write.live()) return;
      // Labels open #/barcodes; otherwise (or if nothing could be labelled) the new inward.
      if (window.location.hash === routes.newInward) setHash(href);
    } catch (e) {
      if (!write.live()) return;
      if (isAppError(e) && e.existing_id != null) setDuplicate({ message: extractError(e), print });
      else setSaveError(extractError(e));
    } finally {
      write.finish();
      if (write.live()) setBusy(false);
    }
  }

  function onPadKeyDown(e: React.KeyboardEvent) {
    if (e.key !== "Escape") return;
    // Esc in the pad drops the pad only; it must not reach the page's Esc = back.
    e.preventDefault();
    e.stopPropagation();
    draft.cancelEdit();
    draft.raw.clear();
    focusFirst(SCAN);
  }

  /** Lines table keys (roving tabindex): ↑/↓ move, Enter loads the row into
   *  the pad, Delete removes it. */
  function onLineKeyDown(e: React.KeyboardEvent<HTMLTableRowElement>, idx: number) {
    if (e.target !== e.currentTarget) return; // the row's own Remove button
    const focusRow = (i: number) => document.querySelectorAll<HTMLElement>('[data-testid="inward-line"]')[i]?.focus();
    if (e.key === "ArrowDown") focusRow(idx + 1);
    else if (e.key === "ArrowUp") focusRow(idx - 1);
    else if (e.key === "Enter") {
      flushSync(() => { draft.raw.clear(); draft.startEdit(idx); });
      focusFirst("#inward-qty");
    } else if (e.key === "Delete") {
      flushSync(() => draft.removeLine(lines[idx].row_id));
      if (idx < lines.length - 1) focusRow(idx);
      else if (idx > 0) focusRow(idx - 1);
      else focusFirst(SCAN);
    } else return;
    e.preventDefault();
  }

  const unit = entry.unit_type;
  const n = lines.length;

  return (
    <div>
      <PageHeader back={{ label: "Inward", href: exitHref, onBack: requestExit }} title="New inward" accent="green" />

      <div className="space-y-4 p-4">
        {unavailableItems.length > 0 && (
          <Alert variant="warning">
            Some resumed items are unavailable. Remove missing lines or{" "}
            <Button type="button" variant="ghost" onClick={() => unavailableItems.forEach((item) => void item.refetch())}>Retry</Button>
          </Alert>
        )}
        {failedLoads.length > 0 ? (
          <Alert variant="warning">
            Couldn't load {failedLoads.map((f) => f.what).join(", ")}.{" "}
            <button type="button" className="underline" onClick={() => failedLoads.forEach((f) => void f.q.refetch())}>
              Retry
            </button>
          </Alert>
        ) : null}

        {draft.restored ? (
          <Alert variant="info">
            Draft restored from your previous session.{" "}
            <button type="button" className="underline" onClick={draft.discardRestored}>
              Start fresh
            </button>
          </Alert>
        ) : null}

        <Card as="section" depth="flat" aria-label="Bill" className="grid gap-3 p-4 md:grid-cols-2 xl:grid-cols-[minmax(16rem,2fr)_repeat(3,minmax(9rem,1fr))_minmax(10rem,1.5fr)]">
          <div>
            <div className="mb-1 flex items-center gap-2 text-sm font-medium text-foreground">
              Vendor<span aria-hidden="true" className="text-destructive">*</span>
              <KbdHint keys="F3" />
            </div>
            {vendorPicked ? (
              <div className="flex h-10 items-center gap-2 rounded-md border border-border px-3 text-sm">
                <span className="min-w-0 truncate">
                  {vendor ? (
                    <>
                      <span className="font-medium text-foreground">{vendor.name}</span>
                      <VendorDetail vendor={vendor} due={dues.get(vendor.id)} />
                    </>
                  ) : (
                    <span className="text-muted-foreground">No vendor</span>
                  )}
                </span>
                <button
                  id="inward-vendor-clear"
                  type="button"
                  aria-label="Clear vendor"
                  className="ml-auto text-muted-foreground hover:text-foreground"
                  onClick={clearVendor}
                >
                  ×
                </button>
              </div>
            ) : (
              <Combobox
                id="inward-vendor"
                label="Vendor"
                placeholder="Search vendor by name or phone"
                query={vendorQuery}
                onQueryChange={setVendorQuery}
                options={vendorOptions}
                optionKey={(o) => (o.kind === "vendor" ? o.vendor.id : o.kind)}
                renderOption={(o) =>
                  o.kind === "none" ? (
                    <span className="text-muted-foreground">No vendor</span>
                  ) : o.kind === "add" ? (
                    <span className="font-medium text-primary">
                      + Add vendor{vendorQuery.trim() ? ` "${vendorQuery.trim()}"` : ""}
                    </span>
                  ) : (
                    <>
                      <span className="font-medium text-foreground">{o.vendor.name}</span>
                      <VendorDetail vendor={o.vendor} due={dues.get(o.vendor.id)} />
                    </>
                  )
                }
                onPick={pickVendor}
                status={
                  vendorsQ.isPending ? (
                    <p className="border-t border-border px-3 py-2 text-sm text-muted-foreground">Loading vendors…</p>
                  ) : null
                }
              />
            )}
          </div>
          <Field label="Vendor bill no" htmlFor="inward-bill-no">
            <input
              id="inward-bill-no"
              className="input h-10 w-full px-3"
              value={draft.billNumber}
              onChange={(e) => draft.setBillNumber(e.target.value)}
              autoComplete="off"
            />
          </Field>
          <Field label="Bill date" htmlFor={isOwner ? undefined : "inward-bill-date"}>
            {isOwner ? (
              <DatePicker value={draft.billDate} onChange={draft.setBillDate} maxDate={today} />
            ) : (
              <input id="inward-bill-date" className="input h-10 w-full px-3" value={today} readOnly />
            )}
          </Field>
          <Field label="Location" htmlFor="inward-location">
            <Select
              id="inward-location"
              value={location ? String(location.id) : ""}
              onChange={(e) => setLocationId(Number(e.target.value))}
              options={locations.map((l) => ({ value: String(l.id), label: l.name }))}
              placeholder={locationsQ.isPending ? "Loading…" : "No locations"}
              disabled={locations.length === 0}
            />
          </Field>
          <Field label="Notes" htmlFor="inward-notes">
            <input
              id="inward-notes"
              className="input h-10 w-full px-3"
              value={draft.notes}
              onChange={(e) => draft.setNotes(e.target.value)}
              placeholder="Notes / batch…"
            />
          </Field>
        </Card>

        <Card as="section" depth="flat" className="space-y-3 p-4">
          <div className="flex items-center gap-2">
            <h2 className="text-sm font-semibold text-foreground">
              Items · {n} line{n === 1 ? "" : "s"}
            </h2>
            <KbdHint keys="F2" />
            <span className="ml-auto text-xs text-muted-foreground">
              Tab through fields · Enter to {editing ? "update" : "add"}
            </span>
          </div>
          <div className="flex gap-2">
            <div className="min-w-0 flex-1">
              <ItemSearchInput
                onPick={(hit) => {
                  if (!("kind" in hit)) {
                    draft.raw.clear();
                    void draft.selectItem(hit);
                  }
                }}
                allowOutOfStock
                acceptFormula={false}
                // A cashier's cost is ₹0 on every hit; MRP is what they can read.
                display={{ priceField: isOwner ? "cost" : "retail", showBrand: true }}
                onCreateItem={() => dialogs.setOpen("item")}
                scanEnabled={!dialogs.anyOpen}
              />
            </div>
            <Button variant="secondary" icon={PackagePlus} data-testid="inward-new-item" onClick={() => dialogs.setOpen("item")}>
              New item
            </Button>
          </div>

          {entry.item_id > 0 ? (
            <form
              data-testid="inward-entry"
              onSubmit={(e) => {
                e.preventDefault();
                if (!pendingItems && !unavailableItems.length && !hasRejectedMoneyEdit(e.currentTarget)) draft.commitEntry();
              }}
              onKeyDown={onPadKeyDown}
              className="space-y-3 rounded-lg border border-border bg-muted/30 p-3"
            >
              <div className="flex flex-wrap items-center gap-2 text-sm">
                <span className="font-medium text-foreground">{entry.item_name}</span>
                {entry.sku_code ? <span className="text-muted-foreground">· {entry.sku_code}</span> : null}
                <Badge variant="muted">{unit}</Badge>
                {editing ? <Badge variant="info">Editing</Badge> : null}
                <button type="button" className="ml-auto text-xs underline" onClick={() => { draft.raw.clear(); draft.cancelEdit(); }}>
                  {editing ? "Cancel edit" : "Cancel"}
                </button>
              </div>
              <div className="grid items-start gap-3 sm:grid-cols-4 lg:grid-cols-[repeat(6,minmax(0,1fr))_auto]">
                <Field label="Package" htmlFor="inward-pkg">
                  <Select
                    id="inward-pkg"
                    size="sm"
                    value={String(entry.purchase_unit_id ?? "")}
                    onChange={(e) => {
                      const v = Number(e.target.value);
                      if (v > 0) draft.setEntryPackaging(v);
                    }}
                    options={draft.entryPkgOptions.map((o) => ({ value: String(o.purchase_unit_id), label: o.label }))}
                    placeholder={unit}
                    disabled={draft.entryPkgOptions.length === 0}
                  />
                </Field>
                <Field label="Quantity" htmlFor="inward-qty">
                  <input
                    id="inward-qty"
                    type="number"
                    autoFocus
                    min={0}
                    step={isDecimalUnit(unit, precisionOf) ? 0.001 : 1}
                    inputMode={isDecimalUnit(unit, precisionOf) ? "decimal" : "numeric"}
                    className="input h-9 w-full px-3"
                    value={entry.qty}
                    onChange={(e) => draft.setEntryQty(Number(e.target.value))}
                  />
                </Field>
                <Field
                  label="Per package"
                  htmlFor="inward-per-pkg"
                  hint={`= ${formatQty(baseQty(entry), unit)}`}
                >
                  <input
                    id="inward-per-pkg"
                    type="number"
                    min={1}
                    step={isDecimalUnit(unit, precisionOf) ? 0.001 : 1}
                    className="input h-9 w-full px-3"
                    value={entry.qty_per_purchase_unit}
                    onChange={(e) => draft.setEntryQtyPerPkg(Number(e.target.value))}
                  />
                </Field>
                <Field label={`Cost / ${unit}`}>
                  <MoneyInput ariaLabel={`Cost per ${unit}`} raw={draft.raw.slot("cost")} value={entry.cost_price} onChange={draft.setEntryCost} />
                </Field>
                <Field label={`MRP / ${unit}`} hint={isOwner ? undefined : "Only the owner can change MRP"}>
                  <MoneyInput
                    ariaLabel={`MRP per ${unit}`}
                    raw={draft.raw.slot("retail")}
                    value={entry.retail_price}
                    onChange={draft.setEntryRetail}
                    required={isOwner}
                    disabled={!isOwner}
                  />
                </Field>
                <div>
                  <span className="mb-1 block text-sm font-medium text-foreground">Line total</span>
                  <MoneyStatic paise={draft.entryAmountPaise} className="block py-1.5 font-semibold" aria-live="polite" />
                </div>
                <Button type="submit" size="sm" icon={PackagePlus} shortcut="Enter" className="justify-self-start sm:mt-6">
                  {editing ? "Update line" : "Add to inward"}
                </Button>
              </div>
              {draft.zeroCostWarned ? (
                <p role="alert" className="text-sm text-warning">
                  Cost is ₹0 — press Enter again to add
                </p>
              ) : null}
            </form>
          ) : null}

          {n === 0 ? (
            <EmptyState icon={PackagePlus} title="No items yet — scan or search an item" />
          ) : (
            <div className="overflow-x-auto">
            <table className="w-full text-sm">
              <thead className="text-left text-xs text-muted-foreground">
                <tr>
                  <th className="py-2 pr-3 font-medium">Item</th>
                  <th className="py-2 pr-3 font-medium">Package</th>
                  <th className="py-2 pr-3 text-right whitespace-nowrap font-medium">Qty</th>
                  <th className="py-2 pr-3 text-right whitespace-nowrap font-medium">Cost / unit</th>
                  <th className="py-2 pr-3 text-right whitespace-nowrap font-medium">Amount</th>
                  <th className="py-2 pr-3 text-right whitespace-nowrap font-medium">MRP</th>
                  <th className="py-2 pr-3" aria-label="Remove" />
                </tr>
              </thead>
              <tbody>
                {lines.map((l, idx) => (
                  <tr
                    key={l.row_id}
                    data-testid="inward-line"
                    tabIndex={idx === Math.min(lineFocus, n - 1) ? 0 : -1}
                    onFocus={() => setLineFocus(idx)}
                    onKeyDown={(e) => onLineKeyDown(e, idx)}
                    onClick={() => { draft.raw.clear(); draft.startEdit(idx); }}
                    title="Click or Enter to edit, Delete to remove"
                    className={cn(
                      "cursor-pointer border-t border-border hover:bg-muted/50",
                      draft.highlightedRowId === l.row_id && "bg-success/10",
                      draft.editingIndex === idx && "bg-muted",
                    )}
                  >
                    <td className="py-2 pr-3">
                      <span className="font-medium text-foreground">{l.item_name}</span>
                      {l.sku_code ? <span className="text-muted-foreground"> · {l.sku_code}</span> : null}
                      {draft.highlightedRowId === l.row_id ? <Badge variant="success" className="ml-2">Added</Badge> : null}
                      {mrpChanged(l) ? <Badge variant="warning" className="ml-2">MRP updated</Badge> : null}
                    </td>
                    <td className="py-2 pr-3">
                      <Badge variant="muted">{draft.pkgLabelForLine(l)}</Badge>
                    </td>
                    <td className="py-2 pr-3 text-right whitespace-nowrap tabular-nums">
                      {formatQty(baseQty(l), l.unit_type)}
                      {l.qty_per_purchase_unit !== 1 ? (
                        <span className="block text-xs text-muted-foreground">
                          {l.qty} × {l.qty_per_purchase_unit}
                        </span>
                      ) : null}
                    </td>
                    <td className="py-2 pr-3 text-right whitespace-nowrap"><MoneyStatic paise={l.cost_price} /></td>
                    <td className="py-2 pr-3 text-right whitespace-nowrap"><MoneyStatic paise={lineTotalPaise(l)} /></td>
                    <td className="py-2 pr-3 text-right whitespace-nowrap"><MoneyStatic paise={l.retail_price} /></td>
                    <td className="py-2 pr-3 text-right whitespace-nowrap">
                      <Button
                        variant="ghost"
                        size="sm"
                        aria-label={`Remove ${l.item_name}`}
                        onClick={(e) => {
                          e.stopPropagation();
                          draft.removeLine(l.row_id);
                        }}
                      >
                        ×
                      </Button>
                    </td>
                  </tr>
                ))}
              </tbody>
            </table>
            </div>
          )}
        </Card>
      </div>

      <div className="surface-translucent sticky bottom-0 z-10 space-y-2 border-t border-border px-4 py-3">
        {saveError ? (
          <Alert variant="destructive" title="Inward not saved" onDismiss={() => setSaveError(null)}>
            {saveError}
          </Alert>
        ) : null}
        {draft.write.blocked && <InterruptedWriteNotice />}
        <div className="flex flex-wrap items-center gap-x-4 gap-y-2 text-sm">
          <span className="text-muted-foreground">
            {n} line{n === 1 ? "" : "s"}
          </span>
          <span className="flex items-center gap-1.5" data-testid="inward-total">
            <span className="text-muted-foreground">Total</span>
            <MoneyStatic paise={draft.total} className="font-semibold" />
          </span>
          {n > 0 ? (
            <Button variant="ghost" size="sm" onClick={() => setConfirmClear(true)}>
              Clear all…
            </Button>
          ) : null}
          <span className="ml-auto flex flex-wrap items-center gap-3">
            {blockReason ? <span className="text-xs text-muted-foreground">{blockReason}</span> : null}
            <Button
              variant="secondary"
              size="lg"
              icon={Printer}
              data-testid="inward-save-batch-print"
              disabled={blockReason !== null || busy}
              onClick={() => void submit(true)}
            >
              Save &amp; print labels
            </Button>
            <Button
              size="lg"
              icon={Save}
              shortcut="F9"
              data-testid="inward-submit"
              loading={busy}
              disabled={blockReason !== null || busy}
              onClick={() => void submit(false)}
            >
              Save
            </Button>
          </span>
        </div>
      </div>

      <InwardDialogs
        open={dialogs.open}
        restored={dialogs.restored}
        captureDialog={captureDialog}
        onClose={() => dialogs.setOpen(null)}
        vendorName={vendorQuery.trim()}
        onVendorCreated={(v) => {
          queryClient.setQueryData<Vendor[]>(["vendors"], (old) => [...(old ?? []), v]);
          draft.setVendorId(v.id);
          setVendorQuery("");
        }}
        onItemCreated={(it) => void draft.selectItem(itemToSearchHit(it))}
      />

      <ConfirmDialog
        open={confirmClear}
        title="Clear all lines?"
        body={`Removes all ${n} line${n === 1 ? "" : "s"} and the saved draft. The vendor and bill details stay.`}
        confirmLabel="Clear all"
        destructive
        onConfirm={() => {
          setConfirmClear(false);
          draft.clearLines();
          draft.raw.clear();
          setSaveError(null);
          focusFirst(SCAN);
        }}
        onCancel={() => setConfirmClear(false)}
      />

      <ConfirmDialog
        open={duplicate != null}
        title="Bill already entered"
        body={duplicate ? `${duplicate.message}. Save this inward anyway?` : undefined}
        confirmLabel="Save anyway"
        onConfirm={() => {
          const print = duplicate?.print ?? false;
          setDuplicate(null);
          void submit(print, true);
        }}
        onCancel={() => setDuplicate(null)}
      />

      <UnsavedChangesModal
        open={showExitModal}
        onSaveDraft={canSaveDraft ? () => {
          setShowExitModal(false);
          const live = takeUiLease();
          void persistInwardDraft().then(() => { if (live()) leave(); }, (e: unknown) => { if (live()) toast.error(extractError(e)); });
        } : undefined}
        onDiscard={() => {
          setShowExitModal(false);
          const live = takeUiLease();
          void discardInwardDraft().then(() => { if (live()) leave(); });
        }}
        onCancel={() => setShowExitModal(false)}
      />
    </div>
  );
}

/** " · phone · ₹due" after a vendor's name; the due is left out when
 *  it is zero or couldn't be loaded. */
function VendorDetail({ vendor, due }: { vendor: Vendor; due: number | undefined }) {
  return (
    <span className="text-muted-foreground">
      {vendor.phone ? ` · ${vendor.phone}` : ""}
      {due != null && due > 0 ? ` · ${formatRupeesFromPaise(due)} due` : ""}
    </span>
  );
}
