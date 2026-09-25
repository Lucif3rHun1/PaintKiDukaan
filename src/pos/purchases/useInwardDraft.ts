// The inward (stock receiving) state machine: bill header, entry pad,
// committed lines, packaging, totals, autosave and draft restore. Kept out of
// InwardPage so the money and quantity math is testable without the page.
//
// Money is integer paise. The authority is Rust `purchase_total` in
// `src-tauri/src/commands/purchases.rs` — `sum(round(qty * unit_price))` over
// lines whose qty is already expanded to base units. `lineTotalPaise` below is
// that same expression for one line, and `toInwardLines` is what expands it.
import { useCallback, useEffect, useMemo, useRef, useState } from "react";
import { useAutosave, useDirtyForm } from "../hooks";
import { isDecimalUnit } from "../sales/useSaleDraft";
import { lastCost, saveDraft } from "../api";
import { getItemPackaging, setItemPackaging } from "../../domain/units/api";
import { formatHitName } from "../../domain/items/display";
import { todayLocalYyyymmdd } from "../../lib/date";
import { toast } from "../../lib/feedback/toast";
import { extractError } from "../../lib/extractError";
import { getPref } from "../../lib/storage";
import type { InwardLine, ItemSearchHit } from "../types";
import type { ItemPurchasePackaging, PurchaseUnit } from "../../domain/types";

const DRAFT_KEY = "purchase";

export interface DraftLine {
  row_id: string;
  item_id: number;
  /** "Brand · Name", captured from the search hit. */
  item_name: string;
  sku_code: string;
  qty: number;
  unit_type: "pcs" | "mtr" | "kg";
  unit_code: string;
  cost_price: number;
  retail_price: number;
  /** The item's MRP when picked; a different `retail_price` is written back. */
  last_retail: number | null;
  purchase_unit_id: number | null;
  qty_per_purchase_unit: number;
}

/** `undefined`: not picked yet. `null`: "No vendor" (opening stock, cash buy). */
type InwardVendor = number | null | undefined;

export interface PurchaseDraftData {
  readonly draftLines?: DraftLine[];
  readonly vendorId?: number | null;
  readonly billNumber?: string;
  readonly billDate?: string;
  readonly notes?: string;
}

export interface PkgOption {
  purchase_unit_id: number;
  qty_per_purchase_unit: number;
  label: string;
}

function isRecord(value: unknown): value is Record<string, unknown> {
  return typeof value === "object" && value !== null;
}

function isDraftLine(value: unknown): value is DraftLine {
  if (!isRecord(value)) return false;
  const ut = value.unit_type;
  return (
    typeof value.row_id === "string" &&
    typeof value.item_id === "number" &&
    typeof value.qty === "number" &&
    (ut === "pcs" || ut === "mtr" || ut === "kg") &&
    typeof value.unit_code === "string" &&
    typeof value.cost_price === "number" &&
    typeof value.retail_price === "number" &&
    (typeof value.last_retail === "number" || value.last_retail === null)
  );
}

/** Fill fields missing from drafts saved by older versions of this page. */
function migrateDraftLine(line: DraftLine & { retail_overridden?: boolean }): DraftLine {
  return {
    ...line,
    item_name: line.item_name ?? `Item #${line.item_id}`,
    sku_code: line.sku_code ?? "",
    purchase_unit_id: line.purchase_unit_id ?? null,
    qty_per_purchase_unit: line.qty_per_purchase_unit ?? 1,
    // Older drafts kept `last_retail` null and flagged an MRP edit instead;
    // an unflagged line still has the item's MRP, so it must not write it back.
    last_retail: line.retail_overridden === false ? line.retail_price : line.last_retail,
  };
}

const optionalString = (v: unknown) => (typeof v === "string" ? v : undefined);

export function parsePurchaseDraft(dataJson: string): PurchaseDraftData | null {
  const parsed: unknown = JSON.parse(dataJson);
  if (!isRecord(parsed)) return null;
  return {
    draftLines: Array.isArray(parsed.draftLines)
      ? parsed.draftLines.filter(isDraftLine).map(migrateDraftLine)
      : undefined,
    vendorId:
      typeof parsed.vendorId === "number" || parsed.vendorId === null
        ? parsed.vendorId
        : undefined,
    billNumber: optionalString(parsed.billNumber),
    billDate: optionalString(parsed.billDate),
    notes: optionalString(parsed.notes),
  };
}

export function newRowId(): string {
  return `r${Date.now().toString(36)}${Math.random().toString(36).slice(2, 8)}`;
}

export function emptyEntry(): DraftLine {
  return {
    row_id: newRowId(),
    item_id: 0,
    item_name: "",
    sku_code: "",
    qty: 1,
    unit_type: "pcs",
    unit_code: "",
    cost_price: 0,
    retail_price: 0,
    last_retail: null,
    purchase_unit_id: null,
    qty_per_purchase_unit: 1,
  };
}

/** Quantity in base units = purchase units x units per package. */
export function baseQty(l: Pick<DraftLine, "qty" | "qty_per_purchase_unit">): number {
  return l.qty * l.qty_per_purchase_unit;
}

/** Line total in paise = base qty x cost per base unit. Mirrors Rust `purchase_total`. */
export function lineTotalPaise(l: Pick<DraftLine, "qty" | "qty_per_purchase_unit" | "cost_price">): number {
  return Math.round(baseQty(l) * l.cost_price);
}

/** The MRP was changed on this line, so saving writes it to the item. */
export function mrpChanged(l: Pick<DraftLine, "retail_price" | "last_retail">): boolean {
  return l.retail_price > 0 && l.retail_price !== l.last_retail;
}

/** The wire payload for `create_inward`: quantities expanded to base units,
 *  every line at the one location the delivery was received at. */
export function toInwardLines(lines: readonly DraftLine[], locationId: number): InwardLine[] {
  return lines
    .filter((l) => l.item_id > 0)
    .map((l) => ({
      item_id: l.item_id,
      qty: baseQty(l),
      unit_type: l.unit_type,
      unit_price_paise: l.cost_price,
      location_id: locationId,
      purchase_unit_id: l.purchase_unit_id,
      qty_per_purchase_unit: l.purchase_unit_id ? l.qty_per_purchase_unit : null,
      ...(mrpChanged(l) ? { retail_price_paise: l.retail_price } : {}),
    }));
}

interface UseInwardDraftOptions {
  purchaseUnits: readonly PurchaseUnit[];
  /** Owner: prefill the last purchase cost and allow MRP changes. */
  isOwner: boolean;
}

export function useInwardDraft({ purchaseUnits, isOwner }: UseInwardDraftOptions) {
  const [lines, setLines] = useState<DraftLine[]>([]);
  const [entry, setEntry] = useState<DraftLine>(emptyEntry);
  const [editingIndex, setEditingIndex] = useState<number | null>(null);
  const [highlightedRowId, setHighlightedRowId] = useState<string | null>(null);
  const [zeroCostWarned, setZeroCostWarned] = useState(false);
  // "New inward" from a vendor's page opens `#/inward/new?vendor=<id>`.
  const [vendorId, setVendorId] = useState<InwardVendor>(() => {
    const fromLink = Number(new URLSearchParams(window.location.hash.split("?")[1]).get("vendor"));
    return fromLink > 0 ? fromLink : (getPref<number | null>("inward:lastVendor", null) ?? undefined);
  });
  const [billNumber, setBillNumber] = useState("");
  const [billDate, setBillDate] = useState(todayLocalYyyymmdd);
  const [notes, setNotes] = useState("");
  const [restored, setRestored] = useState(false);
  const [itemPackagingMap, setItemPackagingMap] = useState<Map<number, ItemPurchasePackaging[]>>(new Map());

  useEffect(() => {
    if (!highlightedRowId) return;
    const timer = setTimeout(() => setHighlightedRowId(null), 1600);
    return () => clearTimeout(timer);
  }, [highlightedRowId]);

  // ---- Autosave ----
  const draftData = useMemo<PurchaseDraftData>(
    () => ({ draftLines: lines, vendorId, billNumber, billDate, notes }),
    [lines, vendorId, billNumber, billDate, notes],
  );

  const { isDirty, markDirty, resetDirty } = useDirtyForm();
  const { draft: savedDraft, loading: draftLoading, status: draftStatus, resetDraft } =
    useAutosave(DRAFT_KEY, draftData);

  useEffect(() => {
    if (draftLoading) return;
    if (lines.length > 0 || notes.trim() !== "" || billNumber.trim() !== "") markDirty();
  }, [lines, notes, billNumber, draftLoading, markDirty]);

  // Only the list's "Draft · Open" (`#/inward/new?restore=1`) brings the draft
  // back, once; New inward starts empty. The query is dropped so a reload or
  // the post-save check in InwardPage sees plain `#/inward/new`.
  const [restoreRequested] = useState(() => window.location.hash.includes("restore=1"));
  useEffect(() => {
    window.history.replaceState(null, "", window.location.pathname + window.location.hash.split("?")[0]);
  }, []);
  const restoreChecked = useRef(false);
  useEffect(() => {
    if (draftLoading || restoreChecked.current) return;
    restoreChecked.current = true;
    if (!restoreRequested || !savedDraft || lines.length > 0) return;
    try {
      const data = parsePurchaseDraft(savedDraft.data_json);
      if (!data) { void resetDraft(); return; }
      if (data.draftLines) setLines(data.draftLines);
      if (data.vendorId !== undefined) setVendorId(data.vendorId);
      if (data.billNumber !== undefined) setBillNumber(data.billNumber);
      if (data.billDate) setBillDate(data.billDate);
      if (data.notes !== undefined) setNotes(data.notes);
      setRestored(true);
    } catch {
      void resetDraft();
    }
  }, [savedDraft, draftLoading, restoreRequested]);

  useEffect(() => {
    window.dispatchEvent(new CustomEvent("paintkiduakan:page-badge", {
      detail: { status: draftStatus, draft: savedDraft },
    }));
    return () => {
      window.dispatchEvent(new CustomEvent("paintkiduakan:page-badge", {
        detail: { status: "idle", draft: null },
      }));
    };
  }, [draftStatus, savedDraft]);

  /** Save the draft right now (leaving the page), not on the autosave timer. */
  const saveDraftNow = useCallback(
    () => saveDraft(DRAFT_KEY, JSON.stringify(draftData)).then(() => undefined),
    [draftData],
  );

  // ---- Totals ----
  const total = useMemo(() => lines.reduce((s, l) => s + lineTotalPaise(l), 0), [lines]);
  const entryAmountPaise = lineTotalPaise(entry);

  // ---- Packaging ----
  const entryPkgOptions = useMemo<PkgOption[]>(() => {
    if (entry.item_id <= 0) return [];
    const itemPkgs = itemPackagingMap.get(entry.item_id);
    if (itemPkgs && itemPkgs.length > 0) {
      return itemPkgs.map((pkg) => ({
        purchase_unit_id: pkg.purchase_unit_id,
        qty_per_purchase_unit: pkg.qty_per_purchase_unit,
        label:
          pkg.purchase_unit_label ??
          purchaseUnits.find((pu) => pu.id === pkg.purchase_unit_id)?.label ??
          `Unit #${pkg.purchase_unit_id}`,
      }));
    }
    // No configured packaging → every active purchase unit at factor 1.
    return purchaseUnits
      .filter((pu) => pu.is_active)
      .map((pu) => ({ purchase_unit_id: pu.id, qty_per_purchase_unit: 1, label: pu.label }));
  }, [entry.item_id, itemPackagingMap, purchaseUnits]);

  const pkgLabelForLine = useCallback(
    (l: DraftLine): string => {
      if (l.purchase_unit_id) {
        const pu = purchaseUnits.find((p) => p.id === l.purchase_unit_id);
        if (pu) return pu.label;
      }
      return l.unit_code || "pcs";
    },
    [purchaseUnits],
  );

  /** Load the picked search hit into the pad. Everything the pad needs is on
   *  the hit, so any item in the catalogue can be received, not just a page. */
  const selectItem = useCallback(
    async (hit: ItemSearchHit) => {
      const itemId = hit.id;
      const unitType: DraftLine["unit_type"] =
        hit.sell_unit === "mtr" || hit.sell_unit === "kg" ? hit.sell_unit : "pcs";
      setZeroCostWarned(false);
      setEntry((e) => ({
        ...e,
        item_id: itemId,
        item_name: formatHitName(hit),
        sku_code: hit.sku_code,
        unit_code: hit.unit_code,
        unit_type: unitType,
        qty: isDecimalUnit(unitType) ? e.qty : Math.max(1, Math.round(e.qty)),
        cost_price: hit.cost_paise,
        retail_price: hit.retail_price_paise,
        last_retail: hit.retail_price_paise,
        purchase_unit_id: null,
        qty_per_purchase_unit: 1,
      }));
      const [lastCostPaise, packaging] = await Promise.all([
        // Owner-only command; a cashier types the cost.
        isOwner ? lastCost(itemId).catch(() => null) : null,
        getItemPackaging(itemId).catch(() => [] as ItemPurchasePackaging[]),
      ]);
      setItemPackagingMap((prev) => new Map(prev).set(itemId, packaging));
      const defaultPkg = packaging[0];
      setEntry((e) =>
        e.item_id === itemId
          ? {
              ...e,
              // Don't overwrite a cost typed while this was loading.
              cost_price: lastCostPaise != null && e.cost_price === hit.cost_paise ? lastCostPaise : e.cost_price,
              purchase_unit_id: defaultPkg?.purchase_unit_id ?? null,
              qty_per_purchase_unit: defaultPkg?.qty_per_purchase_unit ?? 1,
            }
          : e,
      );
    },
    [isOwner],
  );

  // Local-only. The chosen packaging is persisted in `commitEntry`, so arrowing
  // through the <Select> doesn't write server state on every keystroke.
  const setEntryPackaging = useCallback(
    (purchaseUnitId: number) => {
      const option = entryPkgOptions.find((o) => o.purchase_unit_id === purchaseUnitId);
      setEntry((p) => ({
        ...p,
        purchase_unit_id: purchaseUnitId,
        qty_per_purchase_unit: option?.qty_per_purchase_unit ?? 1,
      }));
    },
    [entryPkgOptions],
  );

  const setEntryQty = useCallback((raw: number) => {
    setEntry((p) => ({
      ...p,
      // 2.5 pcs is not a thing; kg and mtr take decimals. Floors at 0, not 1,
      // so clearing the field while typing still works.
      qty: isDecimalUnit(p.unit_type) ? Math.max(0, raw) : Math.max(0, Math.round(raw)),
    }));
  }, []);

  const setEntryQtyPerPkg = useCallback((raw: number) => {
    setEntry((p) => ({ ...p, qty_per_purchase_unit: Math.max(1, raw || 1) }));
  }, []);

  const setEntryCost = useCallback((costPaise: number) => {
    setZeroCostWarned(false);
    setEntry((p) => ({ ...p, cost_price: costPaise }));
  }, []);

  const setEntryRetail = useCallback((retailPaise: number) => {
    setEntry((p) => ({ ...p, retail_price: retailPaise }));
  }, []);

  const persistEntryPackaging = useCallback((entryToSave: DraftLine) => {
    const { item_id: itemId, purchase_unit_id: pkgId, item_name: name } = entryToSave;
    if (itemId <= 0 || !pkgId) return;
    void setItemPackaging(itemId, pkgId, entryToSave.qty_per_purchase_unit)
      .then(() => getItemPackaging(itemId))
      .then((pkgs) => setItemPackagingMap((prev) => new Map(prev).set(itemId, pkgs)))
      .catch((e: unknown) => {
        toast.error(`Failed to save packaging for ${name}: ${extractError(e)}`);
      });
  }, []);

  /** Push the entry pad into the line list (or update the line being edited).
   *  A ₹0 cost needs a second Enter: it books stock at no cost. */
  const commitEntry = useCallback((): boolean => {
    if (entry.item_id === 0) {
      toast.warning("Pick an item first");
      return false;
    }
    if (entry.qty <= 0) {
      toast.warning("Quantity must be positive");
      return false;
    }
    // Only the owner can set an MRP, so only the owner can be made to.
    if (isOwner && entry.retail_price <= 0) {
      toast.warning("MRP must be greater than zero");
      return false;
    }
    if (entry.cost_price === 0 && !zeroCostWarned) {
      setZeroCostWarned(true);
      return false;
    }
    setZeroCostWarned(false);
    if (editingIndex != null) {
      setLines((p) => p.map((l, i) => (i === editingIndex ? entry : l)));
      setEditingIndex(null);
    } else {
      const rowId = newRowId();
      setLines((p) => [...p, { ...entry, row_id: rowId }]);
      setHighlightedRowId(rowId);
    }
    persistEntryPackaging(entry);
    setEntry(emptyEntry());
    // Back to the scanner so the next line needs no mouse and no F2.
    document.querySelector<HTMLInputElement>('[data-shortcut="scan"]')?.focus();
    return true;
  }, [entry, editingIndex, zeroCostWarned, isOwner, persistEntryPackaging]);

  const startEdit = useCallback(
    (index: number) => {
      const line = lines[index];
      if (!line) return;
      setEditingIndex(index);
      setZeroCostWarned(false);
      setEntry(line);
      if (!itemPackagingMap.has(line.item_id)) {
        void getItemPackaging(line.item_id)
          .then((pkgs) => setItemPackagingMap((prev) => new Map(prev).set(line.item_id, pkgs)))
          .catch(() => { /* packaging fetch failed; non-critical */ });
      }
    },
    [lines, itemPackagingMap],
  );

  /** Esc in the pad: drop the pad (and any edit), never the lines. */
  const cancelEdit = useCallback(() => {
    setEditingIndex(null);
    setZeroCostWarned(false);
    setEntry(emptyEntry());
  }, []);

  const removeLine = useCallback((rowId: string) => {
    const idx = lines.findIndex((x) => x.row_id === rowId);
    if (idx === -1) return;
    setLines((p) => p.filter((x) => x.row_id !== rowId));
    setEditingIndex((cur) => {
      if (cur === null) return cur;
      if (cur === idx) return null;
      return cur > idx ? cur - 1 : cur;
    });
  }, [lines]);

  /** "Clear all…": drop every line and the pad, keep the bill header. */
  const clearLines = useCallback(() => {
    setLines([]);
    cancelEdit();
    void resetDraft();
    resetDirty();
  }, [cancelEdit, resetDraft, resetDirty]);

  /** "Start fresh" on the restored-draft banner. */
  const discardRestored = useCallback(() => {
    setLines([]);
    setVendorId(undefined);
    setBillNumber("");
    setBillDate(todayLocalYyyymmdd());
    setNotes("");
    void resetDraft();
    setRestored(false);
  }, [resetDraft]);

  return {
    // header
    vendorId, setVendorId,
    billNumber, setBillNumber,
    billDate, setBillDate,
    notes, setNotes,
    // lines
    lines, entry, editingIndex, highlightedRowId, zeroCostWarned,
    total, entryAmountPaise,
    entryPkgOptions, pkgLabelForLine, setEntryPackaging,
    selectItem, setEntryQty, setEntryQtyPerPkg, setEntryCost, setEntryRetail,
    commitEntry, startEdit, cancelEdit, removeLine, clearLines,
    // draft / dirty
    restored, discardRestored,
    resetDraft, saveDraftNow,
    isDirty, resetDirty,
  };
}
