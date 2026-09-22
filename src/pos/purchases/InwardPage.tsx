// Inward (purchase) page — single-column layout with sticky toolbar.
// Entry pad at top (search → packaging → qty → cost → amount → retail → Enter)
// pushes a read-only line into the draft. Save finalizes all accumulated lines.
//
// The receiving state machine lives in `useInwardDraft`; the create-on-the-fly
// dialogs live in `InwardDialogs`. This file is layout + save/print wiring.

import { useCallback, useEffect, useMemo, useState } from "react";
import { useQueryClient } from "@tanstack/react-query";
import { ArrowLeft, PackagePlus, Printer, Truck, X } from "lucide-react";
import { invalidateList, invalidateStockViews } from "@/lib/query/invalidateList";
import { Alert, Badge, EmptyState, Select, Skeleton } from "../../components/ui";

import { Button, Money, MoneyInput, PageHeader } from "../../components/ui";
import { UnsavedChangesModal } from "../../components/ui/UnsavedChangesModal";
import { toast } from "../../lib/feedback/toast";
import { extractError } from "../../lib/extractError";
import { useShortcut } from "../../lib/shortcuts";
import { useFormShortcuts } from "../../lib/shortcuts/useFormShortcuts";
import { useGlobalShortcuts } from "../../lib/shortcuts/useGlobalShortcuts";
import { useFocusShortcut } from "../../lib/shortcuts/useFocusShortcut";
import { getSetting, listBrands, listItems, previewNextBarcode, updateItem } from "../../domain/items/api";
import { loadString } from "../../shell/routes/settings/components/SettingsFields";
import type { Brand } from "../../domain/types";
import { formatItemName } from "../../domain/items/display";
import type { BatchLabel } from "../print";
import { useLabelBatchSeed, type SeedRow } from "../../barcodes/seed";
import { listLocations } from "../../domain/locations/api";
import { listVendors } from "../../domain/vendors/api";
import { outstandingReport } from "../api";
import type { FormulaSearchHit, Item, Location, Vendor, PurchaseUnit } from "../../domain/types";
import { createInward, deleteDraft, listPurchases } from "../api";
import { listPurchaseUnits } from "../../domain/units/api";
import { PageBadgeCtx } from "../hooks";
import { formatRupeesFromPaise } from "../../lib/money";
import { formatDateForDisplay } from "../../lib/date";
import { ItemSearchInput } from "@/components/ui/ItemSearchInput";
import type { ItemSearchHit, NewPurchase, Purchase, PurchaseCreated } from "../types";
import { setHash } from "../../lib/navigate";
import { getPref, setPref } from "../../lib/storage";
import { Skeleton as BoneSkeleton } from "boneyard-js/react";
import { InwardDialogs, useInwardDialogs } from "./InwardDialogs";
import { baseQty, lineTotalPaise, retailOverrides, toInwardLines, useInwardDraft } from "./useInwardDraft";

interface Props {
  user: { id: number; name: string; role: "owner" | "cashier" | "stocker" };
  onExit?: () => void;
}

export default function InwardPage({ user: _user, onExit }: Props) {
  const queryClient = useQueryClient();
  const [recent, setRecent] = useState<Purchase[]>([]);
  const [recentError, setRecentError] = useState<string | null>(null);
  const [reloadKey, setReloadKey] = useState(0);
  const [status, setStatus] = useState<string | null>(null);

  const [items, setItems] = useState<Item[]>([]);
  const [brands, setBrands] = useState<Brand[]>([]);
  const [vendors, setVendors] = useState<Vendor[]>([]);
  const [locations, setLocations] = useState<Location[]>([]);
  const [defaultLocationId, setDefaultLocationId] = useState<number>(0);
  const [purchaseUnits, setPurchaseUnits] = useState<PurchaseUnit[]>([]);
  const [vendorOutstandings, setVendorOutstandings] = useState<Record<number, number>>({});
  const [initialLoading, setInitialLoading] = useState(true);

  const [busy, setBusy] = useState(false);
  const [vendorQuery, setVendorQuery] = useState("");
  const [vendorMenuOpen, setVendorMenuOpen] = useState(false);
  const [showExitModal, setShowExitModal] = useState(false);

  const dialogs = useInwardDialogs();
  const draft = useInwardDraft({ items, brands, purchaseUnits, defaultLocationId });
  const {
    lines, entry, editingIndex, highlightedRowId,
    vendorId, setVendorId,
    notes, setNotes,
    total, entryAmountPaise,
    entryPkgOptions, pkgLabelForLine, setEntryPackaging,
    selectItem, setEntryQty, setEntryQtyPerPkg, setEntryCost, setEntryRetail,
    commitEntry, startEdit, cancelEdit, removeLine,
    savedDraft, draftStatus, isDirty, resetDirty,
  } = draft;

  useEffect(() => {
    if (!status) return;
    const timer = setTimeout(() => setStatus(null), 4000);
    return () => clearTimeout(timer);
  }, [status]);

  useEffect(() => {
    setRecentError(null);
    Promise.allSettled([
      listPurchases().then((d) => setRecent(d ?? [])),
      listItems({ limit: 200 }).then((rows) => setItems(rows)),
      listVendors().then((d) => setVendors(d ?? [])),
      listLocations(false).then((locs) => {
        setLocations(locs);
        const savedLoc = getPref<number>("inward:lastLocation", 0);
        const loc = savedLoc > 0 && locs.some((l) => l.id === savedLoc)
          ? savedLoc
          : locs[0]?.id ?? 0;
        setDefaultLocationId(loc);
      }),
      listPurchaseUnits(false).then((pus) => setPurchaseUnits(pus)),
      listBrands().then((d) => setBrands(d ?? [])),
    ]).then(([purchases, itemsResult, vendorsResult, locationsResult, purchaseUnitsResult]) => {
      setInitialLoading(false);
      if (purchases.status === "rejected") {
        console.error("[InwardPage] failed to load recent purchases", purchases.reason);
        const msg = extractError(purchases.reason);
        setRecentError(msg);
        toast.error(`Failed to load recent inwards: ${msg}`);
      }
      if (itemsResult.status === "rejected") {
        console.error("[InwardPage] failed to load items", itemsResult.reason);
        setItems([]);
        toast.error(`Failed to load items: ${extractError(itemsResult.reason)}`);
      }
      if (vendorsResult.status === "rejected") {
        console.error("[InwardPage] failed to load vendors", vendorsResult.reason);
        setVendors([]);
        toast.error(`Failed to load vendors: ${extractError(vendorsResult.reason)}`);
      }
      if (locationsResult.status === "rejected") {
        console.error("[InwardPage] failed to load locations", locationsResult.reason);
        setLocations([]);
        toast.error(`Failed to load locations: ${extractError(locationsResult.reason)}`);
      }
      if (purchaseUnitsResult.status === "rejected") {
        console.error("[InwardPage] failed to load purchase units", purchaseUnitsResult.reason);
        toast.error(`Failed to load purchase units: ${extractError(purchaseUnitsResult.reason)}`);
      }
    });
  }, [reloadKey]);

  useEffect(() => {
    if (vendors.length === 0) return;
    outstandingReport()
      .then((report) => {
        const map: Record<number, number> = {};
        for (const v of report.vendors) map[v.vendor_id] = v.outstanding;
        setVendorOutstandings(map);
      })
      .catch((e: unknown) => {
        console.error("[InwardPage] failed to load outstanding report", e);
        setVendorOutstandings({});
      });
  }, [vendors]);

  const filteredVendors = useMemo(() => {
    const q = vendorQuery.trim().toLowerCase();
    if (!q) return vendors;
    return vendors.filter((v) =>
      `${v.name} ${v.phone ?? ""} ${v.contact_person ?? ""}`.toLowerCase().includes(q),
    );
  }, [vendors, vendorQuery]);

  const handleInwardItemPick = useCallback((hit: ItemSearchHit | FormulaSearchHit) => {
    if ("kind" in hit && hit.kind === "formula") return;
    void selectItem(hit.id);
  }, [selectItem]);

  function itemName(id: number): string {
    const item = items.find((i) => i.id === id);
    if (!item) return id > 0 ? `#${id}` : "—";
    return item.sku_code ? `${formatItemName(item, brands)} · ${item.sku_code}` : formatItemName(item, brands);
  }

  function itemSellUnit(id: number): string {
    const item = items.find((i) => i.id === id);
    return item?.sell_unit || "pcs";
  }

  async function submit(): Promise<PurchaseCreated | null> {
    // Save is reachable from the button, F9 and Ctrl+S — without this guard a
    // second press mid-IPC books the whole delivery a second time.
    if (busy) return null;
    const inwardLines = toInwardLines(lines);
    if (inwardLines.length === 0) {
      toast.warning("Pick at least one item before saving");
      return null;
    }
    const req: NewPurchase = { vendor_id: vendorId, notes: notes || null, lines: inwardLines };
    setBusy(true);
    try {
      const res = await toast.promise(createInward(req), {
        loading: "Saving inward…",
        success: (r) => `Inward #${r.id} saved`,
        error: (e) => extractError(e),
      });
      const results = await Promise.allSettled(
        retailOverrides(lines).map((l) =>
          updateItem(l.item_id, { retail_price_paise: l.retail_price }),
        ),
      );
      const failures = results.filter((r): r is PromiseRejectedResult => r.status === "rejected");
      if (failures.length > 0) {
        const msgs = failures.map((r) => extractError(r.reason)).join("; ");
        toast.error(`Failed to update retail price for ${failures.length} item(s): ${msgs}`);
      }
      setStatus(`Inward #${res.id} saved`);
      setPref("inward:lastVendor", vendorId);
      setPref("inward:lastLocation", defaultLocationId);
      draft.clearAfterSave();
      setRecent(await listPurchases());
      void invalidateList(queryClient, "cmd_list_purchases_paged");
      void invalidateStockViews(queryClient);
      setHash('#/inward');
      return res;
    } catch (e) {
      setStatus(`Error: ${extractError(e)}`);
      return null;
    } finally {
      setBusy(false);
    }
  }

  async function handleSaveAndBatchPrint() {
    const filled = lines.filter((l) => l.item_id > 0);
    if (filled.length === 0) {
      toast.warning("Pick at least one item before saving");
      return;
    }
    const res = await submit();
    if (!res) return;

    const shopName = await loadString(getSetting, "shop_name", "");
    const seedRows: SeedRow[] = [];
    let nextId = 1;
    for (const line of filled) {
      const item = items.find((i) => i.id === line.item_id);
      if (!item) continue;
      let barcode = item.barcode;
      if (!barcode) {
        try {
          barcode = await previewNextBarcode(item.brand_id ?? null, item.name);
          await updateItem(item.id, { barcode });
        } catch (e) {
          console.warn(`[InwardPage] failed to generate barcode for ${item.name}:`, e);
          continue;
        }
      }
      const count = Math.max(1, baseQty(line));
      const labelName = formatItemName(item, brands);
      const label: BatchLabel = {
        barcode,
        line1: shopName || undefined,
        line2: labelName,
        sku: item.sku_code ?? undefined,
      };
      for (let i = 0; i < count; i++) {
        seedRows.push({ id: nextId++, label: { ...label }, itemId: item.id, itemName: labelName });
      }
    }
    if (seedRows.length === 0) {
      toast.warning("No labels to print — all items missing barcodes");
      return;
    }
    useLabelBatchSeed.getState().setSeed(seedRows, `Inward #${res.id}`);
    setHash("#/barcodes");
  }

  useFormShortcuts({
    // The entry pad is a native <form onSubmit>; Enter belongs to it, not save.
    submitOnEnter: false,
    onSubmit: () => void submit(),
    onCancel: () => {
      if (lines.length === 0) return;
      draft.clearLines();
      setStatus("Draft cleared");
    },
  });

  useShortcut({
    key: "k",
    ctrl: true,
    meta: true,
    scope: "page",
    description: "Add vendor",
    onMatch: () => dialogs.setOpen("vendor"),
  });

  useFocusShortcut({
    key: "F2",
    selector: "[data-shortcut='scan']",
    description: "Focus entry pad item search",
  });

  useGlobalShortcuts({ onSave: () => void submit() });

  function handleExit() {
    if (!onExit) return;
    if (isDirty) {
      setShowExitModal(true);
    } else {
      onExit();
    }
  }

  function handleSaveDraftAndExit() {
    resetDirty();
    setShowExitModal(false);
    onExit?.();
  }

  function handleDiscardAndExit() {
    resetDirty();
    setShowExitModal(false);
    void deleteDraft("purchase");
    onExit?.();
  }

  return (
  <BoneSkeleton name="inward-form" loading={false} select="viewport">
    <PageBadgeCtx.Provider value={{ status: draftStatus, draft: savedDraft }}>
    <div className="space-y-4">
      <PageHeader
        title="New Inward"
        description="Receive incoming stock, update costs, and prepare barcode labels from one draft."
        accent="green"
        actions={
          onExit ? (
          <Button
            type="button"
            variant="ghost"
            size="sm"
            icon={ArrowLeft}
            onClick={handleExit}
            className="!h-8 !px-2 !text-xs"
          >
            Back to inward
          </Button>
          ) : null
        }
      />

      {draft.restored && (
        <Alert variant="info" className="mb-4">
          <span>Draft restored from your previous session.</span>
          <button
            onClick={draft.discardRestored}
            className="ml-2 text-sm underline hover:no-underline"
          >
            Start fresh
          </button>
        </Alert>
      )}

      <div className="sticky top-0 z-10 flex flex-wrap items-center gap-3 rounded-lg border border-border surface-translucent px-4 py-2.5">

        {/* Vendor typeahead — search + add combined into one input */}
        <div className="relative min-w-[200px] flex-1 sm:flex-none sm:w-64">
          <Truck className="pointer-events-none absolute left-2 top-1/2 h-3.5 w-3.5 -translate-y-1/2 text-muted-foreground" />
          <input
            type="text"
            value={vendorId != null ? vendors.find((v) => v.id === vendorId)?.name ?? vendorQuery : vendorQuery}
            onFocus={() => setVendorMenuOpen(true)}
            onBlur={() => setTimeout(() => setVendorMenuOpen(false), 150)}
            onChange={(e) => {
              setVendorQuery(e.target.value);
              setVendorId(null);
              setVendorMenuOpen(true);
            }}
            onKeyDown={(e) => {
              if (e.key === "Enter" && vendorId == null && vendorQuery.trim().length > 0) {
                e.preventDefault();
                e.stopPropagation();
                const exact = vendors.find(
                  (v) => v.name.toLowerCase() === vendorQuery.trim().toLowerCase(),
                );
                if (exact) {
                  setVendorId(exact.id);
                  setVendorQuery("");
                  setVendorMenuOpen(false);
                } else {
                  dialogs.setOpen("vendor");
                  setVendorMenuOpen(false);
                }
              }
            }}
            placeholder={vendorId != null ? "" : "Search or add vendor…"}
            className="input h-8 w-full pl-7 pr-7 text-xs"
            aria-label="Vendor"
            data-testid="vendor-input"
          />
          {vendorId != null ? (
            <button
              type="button"
              onClick={() => {
                setVendorId(null);
                setVendorQuery("");
              }}
              className="absolute right-1.5 top-1/2 -translate-y-1/2 rounded p-1 text-muted-foreground outline-none transition-colors hover:bg-muted hover:text-foreground focus-visible:ring-2 focus-visible:ring-ring focus-visible:ring-offset-2 focus-visible:ring-offset-card"
              aria-label="Clear vendor"
            >
              <X className="h-3 w-3" />
            </button>
          ) : (
            <svg
              className="pointer-events-none absolute right-2 top-1/2 h-3.5 w-3.5 -translate-y-1/2 text-muted-foreground"
              viewBox="0 0 20 20"
              fill="currentColor"
              aria-hidden="true"
            >
              <path d="M5.5 7.5l4.5 5 4.5-5z" />
            </svg>
          )}
          {vendorMenuOpen && filteredVendors.length > 0 ? (
            <div className="absolute left-0 right-0 top-full z-20 mt-1 max-h-60 overflow-y-auto rounded-md border border-border bg-card shadow-overlay">
              {filteredVendors.slice(0, 8).map((v) => {
                const outstanding = vendorOutstandings[v.id] ?? 0;
                const parts = [v.name];
                if (v.contact_person) parts.push(v.contact_person);
                if (v.phone) parts.push(v.phone);
                if (outstanding > 0) parts.push(`${formatRupeesFromPaise(outstanding)} due`);
                return (
                  <button
                    key={v.id}
                    type="button"
                    onMouseDown={(e) => {
                      e.preventDefault();
                      setVendorId(v.id);
                      setVendorQuery("");
                      setVendorMenuOpen(false);
                    }}
                    className="flex w-full items-center justify-between gap-2 border-b border-border/50 px-3 py-1.5 text-left text-xs outline-none transition-colors hover:bg-muted focus-visible:bg-muted focus-visible:ring-2 focus-visible:ring-inset focus-visible:ring-ring"
                  >
                    <span className="text-foreground">{parts.join(" · ")}</span>
                  </button>
                );
              })}
            </div>
          ) : null}
        </div>

        <div className="h-5 w-px bg-border" />

        {/* Notes */}
        <input
          type="text"
          value={notes}
          onChange={(e) => setNotes(e.target.value)}
          placeholder="Notes / batch…"
          className="input h-8 w-36 flex-1 px-2 text-xs sm:w-48"
        />

        {/* Total */}
        <span className="text-sm font-semibold text-foreground" data-testid="inward-total">
          <Money paise={total} />
        </span>

        {/* New item — global, beside Save */}
        <Button
          type="button"
          variant="secondary"
          size="sm"
          icon={PackagePlus}
          onClick={() => dialogs.setOpen("item")}
          className="!h-8 !px-3 !text-xs"
          data-testid="inward-new-item"
        >
          New item
        </Button>

        {/* Save & batch print */}
        <Button
          type="button"
          variant="secondary"
          size="sm"
          icon={Printer}
          onClick={() => void handleSaveAndBatchPrint()}
          disabled={lines.length === 0 || busy}
          loading={busy}
          className="!h-8 !px-3 !text-xs"
          data-testid="inward-save-batch-print"
        >
          Save &amp; batch print
        </Button>

        {/* Save */}
        <Button
          type="button"
          onClick={() => void submit()}
          disabled={lines.length === 0 || busy}
          loading={busy}
          shortcut="F9"
          className="!h-8 !px-3 !text-xs"
          data-testid="inward-submit"
        >
          Save
        </Button>
      </div>

      {status && (
        <p className="rounded-md bg-primary/10 px-3 py-1.5 text-xs text-primary">{status}</p>
      )}

      {/* ── Entry pad + accumulated lines ───────────────────── */}
      <section className="rounded-lg border border-border bg-card">
        <div className="flex items-center justify-between border-b border-border px-4 py-2.5">
          <h2 className="text-lg font-semibold text-foreground">
            Items{" "}
            {lines.length > 0 && (
              <span className="text-muted-foreground">
                · {lines.length} line{lines.length !== 1 ? "s" : ""}
              </span>
            )}
          </h2>
          <span className="hidden text-xs text-muted-foreground sm:inline">
            Tab through fields · {editingIndex != null ? "Enter to update" : "Enter to add"}
          </span>
        </div>
        {!initialLoading && (
          <div className="border-b border-border px-4 py-2">
            <ItemSearchInput
              onPick={handleInwardItemPick}
              allowOutOfStock
              display={{ priceField: "cost", showBrand: true }}
              onCreateItem={() => dialogs.setOpen("item")}
              acceptFormula={false}
              scanEnabled={!dialogs.anyOpen}
            />
          </div>
        )}

        {/* ── Entry form card (when item selected) ── */}
        {entry.item_id > 0 && (
          <form
            className="border-b border-primary/20 bg-primary/5 px-4 py-3"
            data-testid="inward-entry"
            onSubmit={(event) => {
              event.preventDefault();
              commitEntry();
            }}
          >
            <div className="mb-3 flex items-center justify-between">
              <div className="flex min-w-0 flex-wrap items-center gap-2">
                <p className="truncate text-sm font-semibold text-foreground">{itemName(entry.item_id)}</p>
                {editingIndex != null && <Badge variant="info">Editing</Badge>}
                <Badge variant="muted">{itemSellUnit(entry.item_id)}</Badge>
              </div>
              {editingIndex != null && (
                <button
                  type="button"
                  onClick={cancelEdit}
                  className="text-xs text-muted-foreground underline hover:text-foreground"
                >
                  Cancel edit
                </button>
              )}
            </div>

            <div className="grid grid-cols-2 gap-3 sm:grid-cols-3 lg:grid-cols-6">
              <div>
                <label className="mb-1 block text-xs font-medium text-muted-foreground">Package</label>
                <Select
                  value={String(entry.purchase_unit_id ?? "")}
                  onChange={(e) => {
                    const v = Number(e.target.value);
                    if (v > 0) setEntryPackaging(v);
                  }}
                  size="sm"
                  disabled={entryPkgOptions.length === 0}
                  options={entryPkgOptions.map((o) => ({ value: String(o.purchase_unit_id), label: o.label }))}
                  className="!h-9"
                />
              </div>

              <div>
                <label className="mb-1 block text-xs font-medium text-muted-foreground">Quantity</label>
                <input
                  autoFocus
                  type="number"
                  min={0}
                  step={entry.unit_type === "pcs" ? 1 : 0.001}
                  value={entry.qty}
                  onChange={(e) => setEntryQty(Number(e.target.value))}
                  className="h-9 w-full rounded border border-border bg-card px-2 text-right text-sm tabular-nums outline-none transition-colors duration-fast focus:border-primary focus:ring-2 focus:ring-primary/20 motion-reduce:transition-none"
                />
              </div>

              <div>
                <label className="mb-1 block text-xs font-medium text-muted-foreground">Qty/pkg</label>
                <input
                  type="number"
                  min={1}
                  step={1}
                  value={entry.qty_per_purchase_unit}
                  onChange={(e) => setEntryQtyPerPkg(Number(e.target.value))}
                  className="h-9 w-full rounded border border-border bg-card px-2 text-right text-sm tabular-nums outline-none transition-colors duration-fast focus:border-primary focus:ring-2 focus:ring-primary/20 motion-reduce:transition-none"
                />
              </div>

              <div>
                <label className="mb-1 block text-xs font-medium text-muted-foreground">Cost/unit (₹)</label>
                <MoneyInput
                  value={entry.cost_price}
                  onChange={setEntryCost}
                  className="[&_input]:h-9"
                />
              </div>

              <div>
                <label className="mb-1 block text-xs font-medium text-muted-foreground">Total</label>
                <div className="surface-raised flex h-9 items-center justify-end rounded-md border border-primary/20 px-2 text-base font-semibold tabular-nums" aria-live="polite">
                  <Money paise={entryAmountPaise} className="text-primary" />
                </div>
              </div>

              <div>
                <label className="mb-1 block text-xs font-medium text-muted-foreground">MRP/unit (₹)</label>
                <MoneyInput
                  value={entry.retail_price}
                  onChange={setEntryRetail}
                  required
                  className="[&_input]:h-9 [&_input]:border-success/40 [&_input]:bg-success/5"
                />
              </div>
            </div>

            <div className="mt-3">
              <Button
                size="sm"
                type="submit"
                icon={PackagePlus}
                shortcut="Enter"
                className="h-10 w-full"
              >
                {editingIndex != null ? "Update inward line" : "Add to inward"}
              </Button>
            </div>
          </form>
        )}

        {/* ── Committed lines table ── */}
        {lines.length > 0 && (
          <div className="overflow-x-auto">
            <table className="w-full text-sm">
              <thead className="text-left text-xs uppercase text-muted-foreground">
                <tr className="border-b border-border">
                  <th className="px-4 py-2 font-medium">Item</th>
                  <th className="px-3 py-2 font-medium">Package</th>
                  <th className="px-3 py-2 text-right font-medium">Qty</th>
                  <th className="px-3 py-2 text-right font-medium">Cost/Unit</th>
                  <th className="px-3 py-2 text-right font-medium">Amount</th>
                  <th className="px-3 py-2 text-right font-medium">MRP</th>
                  <th className="px-3 py-2 w-10"></th>
                </tr>
              </thead>
              <tbody>
                {initialLoading ? (
                  <tr>
                    <td colSpan={7} className="px-4 py-4">
                      <div role="status" aria-live="polite" className="space-y-2">
                        <Skeleton className="h-9 w-full" />
                        <Skeleton className="h-9 w-11/12" />
                      </div>
                    </td>
                  </tr>
                ) : (
                  lines.map((l, idx) => (
                    <tr
                      key={l.row_id}
                      onClick={() => startEdit(idx)}
                      className={`group cursor-pointer border-b border-border align-top transition-colors duration-slow hover:bg-muted/60 motion-reduce:transition-none ${
                        highlightedRowId === l.row_id ? "bg-success/10" : ""
                      }`}
                      data-testid="inward-line"
                      title="Click to edit"
                    >
                      <td className="px-4 py-2">
                        <div className="flex flex-wrap items-center gap-2">
                          <p className="text-sm font-medium text-foreground">{itemName(l.item_id)}</p>
                          {highlightedRowId === l.row_id && <Badge variant="success">Added</Badge>}
                          <span className="ml-auto hidden text-xs text-muted-foreground opacity-0 transition-opacity duration-fast group-hover:opacity-100 motion-reduce:transition-none lg:inline">
                            Click to edit
                          </span>
                        </div>
                      </td>
                      <td className="px-3 py-2">
                        <span className="inline-block rounded bg-muted px-1.5 py-0.5 text-xs text-muted-foreground">
                          {pkgLabelForLine(l)}
                        </span>
                      </td>
                      <td className="px-3 py-2 text-right text-sm tabular-nums text-foreground">
                        <div>{baseQty(l)}</div>
                        {l.qty_per_purchase_unit !== 1 ? (
                          <div className="text-xs text-muted-foreground">{l.qty} × {l.qty_per_purchase_unit}</div>
                        ) : null}
                      </td>
                      <td className="px-3 py-2 text-right text-sm tabular-nums text-foreground">
                        <Money paise={l.cost_price} />
                      </td>
                      <td className="px-3 py-2 text-right text-sm tabular-nums font-medium text-foreground">
                        <Money paise={lineTotalPaise(l)} />
                      </td>
                      <td className="px-3 py-2 text-right text-sm tabular-nums text-foreground">
                        <Money paise={l.retail_price} />
                      </td>
                      <td className="px-3 py-2 text-center">
                        <Button
                          variant="ghost"
                          size="sm"
                          type="button"
                          onClick={(e) => { e.stopPropagation(); removeLine(l.row_id); }}
                          aria-label={`Remove ${itemName(l.item_id)}`}
                          className="text-muted-foreground hover:bg-destructive/10 hover:text-destructive"
                        >
                          ×
                        </Button>
                      </td>
                    </tr>
                  ))
                )}
              </tbody>
            </table>
          </div>
        )}

        {!initialLoading && lines.length === 0 && entry.item_id <= 0 && (
          <div className="px-4 py-6">
            <EmptyState
              icon={PackagePlus}
              title="No items yet"
              description="Search or scan an item above to start adding inward stock."
            />
          </div>
        )}
      </section>

      {/* ── Recent inwards ──────────────────────────────────── */}
      {recentError ? (
        <section className="rounded-lg border border-border bg-card">
          <div className="border-b border-border px-4 py-2.5">
            <h2 className="text-lg font-semibold text-foreground">Recent inwards</h2>
          </div>
          <div className="px-4 py-6">
            <EmptyState
              icon={Truck}
              title="Couldn't load recent inwards"
              description={recentError}
              primary={
                <Button type="button" onClick={() => setReloadKey((k) => k + 1)}>
                  Retry
                </Button>
              }
            />
          </div>
        </section>
      ) : recent.length > 0 ? (
        <section className="rounded-lg border border-border bg-card">
          <div className="border-b border-border px-4 py-2.5">
          <h2 className="text-lg font-semibold text-foreground">Recent inwards</h2>
          </div>
          <div className="overflow-x-auto">
            <table className="w-full text-sm">
              <thead className="text-left text-xs uppercase text-muted-foreground">
                <tr className="border-b border-border">
                  <th className="px-4 py-2 font-medium">#</th>
                  <th className="px-3 py-2 font-medium">Date</th>
                  <th className="px-3 py-2 font-medium">Vendor</th>
                  <th className="px-3 py-2 text-right font-medium">Lines</th>
                  <th className="px-3 py-2 text-right font-medium">Total</th>
                </tr>
              </thead>
              <tbody>
                {recent.map((p) => (
                  <tr
                    key={p.id}
                    className="border-b border-border transition-colors hover:bg-muted/60"
                  >
                    <td className="px-4 py-1.5 text-foreground tabular-nums">{p.id}</td>
                    <td className="px-3 py-1.5 text-muted-foreground">
                      {formatDateForDisplay(p.date)}
                    </td>
                    <td className="px-3 py-1.5 text-foreground">
                      {p.vendor_name ?? <span className="text-muted-foreground">—</span>}
                    </td>
                    <td className="px-3 py-1.5 text-right text-muted-foreground tabular-nums">
                      {p.items.length}
                    </td>
                    <td className="px-3 py-1.5 text-right text-foreground">
                      <Money paise={p.total} />
                    </td>
                  </tr>
                ))}
              </tbody>
            </table>
          </div>
        </section>
      ) : null}

      <InwardDialogs
        open={dialogs.open}
        onClose={() => dialogs.setOpen(null)}
        onVendorCreated={(v) => {
          setVendors((prev) => [...prev, v].sort((a, b) => a.name.localeCompare(b.name)));
          setVendorId(v.id);
          setVendorQuery("");
        }}
        onItemCreated={(it) => {
          setItems((prev) => [...prev, it].sort((a, b) => a.name.localeCompare(b.name)));
          void selectItem(it.id);
        }}
      />

      <UnsavedChangesModal
        open={showExitModal}
        onSaveDraft={handleSaveDraftAndExit}
        onDiscard={handleDiscardAndExit}
        onCancel={() => setShowExitModal(false)}
      />

    </div>
    </PageBadgeCtx.Provider>
  </BoneSkeleton>
  );
}
