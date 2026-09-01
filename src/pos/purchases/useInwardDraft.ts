// The inward (stock receiving) state machine: entry pad, committed lines,
// packaging, totals, autosave and draft restore. Extracted from InwardPage so
// the money and quantity math is testable without mounting the page.
//
// Money is integer paise. The authority is Rust `purchase_total` in
// `src-tauri/src/commands/purchases.rs` — `sum(round(qty * unit_price))` over
// lines whose qty is already expanded to base units. `lineTotalPaise` below is
// that same expression for one line, and `toInwardLines` is what expands it.
import { useCallback, useEffect, useMemo, useState } from "react";
import { useAutosave, useDirtyForm } from "../hooks";
import { isDecimalUnit } from "../sales/useSaleDraft";
import { lastCost, lastRetail } from "../api";
import { getItemPackaging, setItemPackaging } from "../../domain/units/api";
import { toast } from "../../lib/feedback/toast";
import { extractError } from "../../lib/extractError";
import { formatItemName } from "../../domain/items/display";
import { getPref } from "../../lib/storage";
import type { InwardLine } from "../types";
import type {
  Brand,
  Item,
  ItemPurchasePackaging,
  PurchaseUnit,
} from "../../domain/types";

export interface DraftLine {
  row_id: string;
  item_id: number;
  qty: number;
  unit_type: "pcs" | "mtr" | "kg";
  unit_code: string;
  cost_price: number;
  retail_price: number;
  last_retail: number | null;
  retail_overridden: boolean;
  location_id: number;
  item_query: string;
  purchase_unit_id: number | null;
  qty_per_purchase_unit: number;
}

export interface PurchaseDraftData {
  readonly draftLines?: DraftLine[];
  readonly vendorId?: number | null;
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
  const validUnitType = ut === "pcs" || ut === "mtr" || ut === "kg";
  return (
    typeof value.row_id === "string" &&
    typeof value.item_id === "number" &&
    typeof value.qty === "number" &&
    validUnitType &&
    typeof value.unit_code === "string" &&
    typeof value.cost_price === "number" &&
    typeof value.retail_price === "number" &&
    (typeof value.last_retail === "number" || value.last_retail === null) &&
    typeof value.retail_overridden === "boolean" &&
    typeof value.location_id === "number" &&
    typeof value.item_query === "string"
  );
}

/** Fill packaging fields missing from drafts saved before packaging existed. */
function migrateDraftLine(line: DraftLine): DraftLine {
  return {
    ...line,
    purchase_unit_id: line.purchase_unit_id ?? null,
    qty_per_purchase_unit: line.qty_per_purchase_unit ?? 1,
  };
}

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
    notes: typeof parsed.notes === "string" ? parsed.notes : undefined,
  };
}

export function newRowId(): string {
  return `r${Date.now().toString(36)}${Math.random().toString(36).slice(2, 8)}`;
}

export function emptyEntry(locationId: number): DraftLine {
  return {
    row_id: newRowId(),
    item_id: 0,
    qty: 1,
    unit_type: "pcs",
    unit_code: "",
    cost_price: 0,
    retail_price: 0,
    last_retail: null,
    retail_overridden: false,
    location_id: locationId,
    item_query: "",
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

/** The wire payload for `create_inward`: quantities expanded to base units. */
export function toInwardLines(lines: readonly DraftLine[]): InwardLine[] {
  return lines
    .filter((l) => l.item_id > 0)
    .map((l) => ({
      item_id: l.item_id,
      qty: baseQty(l),
      unit_type: l.unit_type === "mtr" || l.unit_type === "kg" ? l.unit_type : "pcs",
      unit_price_paise: l.cost_price,
      location_id: l.location_id,
    }));
}

/**
 * Lines whose MRP the cashier typed over and which therefore have to be
 * written back to the item master. An untouched line, or one retyped to the
 * value it already had, is not an override.
 */
export function retailOverrides(lines: readonly DraftLine[]): DraftLine[] {
  return lines.filter(
    (l) =>
      l.item_id > 0 &&
      l.retail_overridden &&
      l.retail_price > 0 &&
      (l.last_retail == null || l.retail_price !== l.last_retail),
  );
}

interface UseInwardDraftOptions {
  /** Catalogue rows already loaded by the page — used for cost/unit defaults. */
  items: Item[];
  /** Only needed to name an item in the packaging-save failure toast. */
  brands: Brand[];
  purchaseUnits: PurchaseUnit[];
  defaultLocationId: number;
}

export function useInwardDraft({
  items,
  brands,
  purchaseUnits,
  defaultLocationId,
}: UseInwardDraftOptions) {
  const [lines, setLines] = useState<DraftLine[]>([]);
  const [entry, setEntry] = useState<DraftLine>(() => emptyEntry(0));
  const [editingIndex, setEditingIndex] = useState<number | null>(null);
  const [highlightedRowId, setHighlightedRowId] = useState<string | null>(null);
  const [vendorId, setVendorId] = useState<number | null>(() => getPref<number | null>("inward:lastVendor", null));
  const [notes, setNotes] = useState("");
  const [restored, setRestored] = useState(false);
  const [itemPackagingMap, setItemPackagingMap] = useState<Map<number, ItemPurchasePackaging[]>>(new Map());

  // Locations load after mount; adopt the default while the pad is still empty.
  useEffect(() => {
    setEntry((e) => (e.item_id === 0 ? emptyEntry(defaultLocationId) : e));
  }, [defaultLocationId]);

  useEffect(() => {
    if (!highlightedRowId) return;
    const timer = setTimeout(() => setHighlightedRowId(null), 1600);
    return () => clearTimeout(timer);
  }, [highlightedRowId]);

  // ---- Autosave ----
  const draftData = useMemo(
    () => ({ draftLines: lines, vendorId, notes }),
    [lines, vendorId, notes],
  );

  const { isDirty, markDirty, resetDirty } = useDirtyForm();
  const { draft: savedDraft, loading: draftLoading, status: draftStatus, resetDraft } =
    useAutosave("purchase", draftData);

  // Dirty on any field, lines OR notes.
  useEffect(() => {
    if (draftLoading) return;
    if (draftData.draftLines.length > 0 || notes.trim() !== "") markDirty();
  }, [draftData, draftLoading, notes, markDirty]);

  useEffect(() => {
    if (!savedDraft || draftLoading || lines.length > 0) return;
    try {
      const data = parsePurchaseDraft(savedDraft.data_json);
      if (!data) { void resetDraft(); return; }
      if (data.draftLines) setLines(data.draftLines);
      if (data.vendorId !== undefined) setVendorId(data.vendorId);
      if (data.notes !== undefined) setNotes(data.notes);
      setRestored(true);
    } catch {
      void resetDraft();
    }
  }, [savedDraft, draftLoading]);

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

  const selectItem = useCallback(
    async (itemId: number) => {
      if (itemId <= 0) return;
      const item = items.find((i) => i.id === itemId);
      const rawSell = item?.sell_unit;
      const sellUnit: "pcs" | "mtr" | "kg" =
        rawSell === "mtr" ? "mtr" : rawSell === "kg" ? "kg" : "pcs";
      setEntry((e) => ({
        ...e,
        item_id: itemId,
        unit_code: item?.unit_code ?? "",
        unit_type: sellUnit,
        purchase_unit_id: null,
        qty_per_purchase_unit: 1,
      }));
      if (!item) return;
      const [lastCostPaise, lastRetailPaise, packaging] = await Promise.all([
        lastCost(itemId).catch(() => null),
        lastRetail(itemId).catch(() => null),
        getItemPackaging(itemId).catch(() => [] as ItemPurchasePackaging[]),
      ]);
      setItemPackagingMap((prev) => new Map(prev).set(itemId, packaging));
      const defaultPkg = packaging[0];
      setEntry((e) =>
        e.item_id === itemId
          ? {
              ...e,
              cost_price: lastCostPaise != null ? lastCostPaise : item.cost_paise,
              retail_price:
                e.retail_overridden && e.retail_price > 0
                  ? e.retail_price
                  : lastRetailPaise != null
                    ? lastRetailPaise
                    : item.retail_price_paise,
              last_retail: lastRetailPaise,
              // Keep the flag whenever the typed price is kept above. Resetting
              // it unconditionally still showed the new MRP but dropped it from
              // retailOverrides, so it was never written to the item master.
              retail_overridden: e.retail_overridden && e.retail_price > 0,
              purchase_unit_id: defaultPkg?.purchase_unit_id ?? null,
              qty_per_purchase_unit: defaultPkg?.qty_per_purchase_unit ?? 1,
            }
          : e,
      );
    },
    [items],
  );

  // Local-only. The chosen packaging is persisted in `commitEntry`, so arrowing
  // through the <Select> no longer writes server state (and fires a toast) on
  // every keystroke.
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
      // Whole units cannot be received fractionally -- 2.5 pcs is not a thing,
      // and nothing downstream rejects it (Rust only guards qty <= 0). Unlike
      // the sales cart this floors at 0, not 1, so clearing the field while
      // typing still works.
      qty: isDecimalUnit(p.unit_type) ? Math.max(0, raw) : Math.max(0, Math.round(raw)),
    }));
  }, []);

  const setEntryQtyPerPkg = useCallback((raw: number) => {
    setEntry((p) => ({ ...p, qty_per_purchase_unit: Math.max(1, raw || 1) }));
  }, []);

  const setEntryCost = useCallback((costPaise: number) => {
    setEntry((p) => ({ ...p, cost_price: costPaise }));
  }, []);

  const setEntryRetail = useCallback((retailPaise: number) => {
    setEntry((p) => ({ ...p, retail_price: retailPaise, retail_overridden: true }));
  }, []);

  const persistEntryPackaging = useCallback(
    (entryToSave: DraftLine) => {
      const itemId = entryToSave.item_id;
      const pkgId = entryToSave.purchase_unit_id;
      if (itemId <= 0 || !pkgId) return;
      const foundItem = items.find((i) => i.id === itemId);
      const itemNameVal = foundItem ? formatItemName(foundItem, brands) : "item";
      void setItemPackaging(itemId, pkgId, entryToSave.qty_per_purchase_unit)
        .then(() => getItemPackaging(itemId))
        .then((pkgs) => setItemPackagingMap((prev) => new Map(prev).set(itemId, pkgs)))
        .catch((e: unknown) => {
          toast.error(`Failed to save packaging for ${itemNameVal}: ${extractError(e)}`);
        });
    },
    [items, brands],
  );

  /** Push the entry pad into the line list (or update the line being edited). */
  const commitEntry = useCallback((): boolean => {
    if (entry.item_id === 0) {
      toast.warning("Pick an item first");
      return false;
    }
    if (entry.qty <= 0) {
      toast.warning("Quantity must be positive");
      return false;
    }
    if (entry.retail_price <= 0) {
      toast.warning("Retail price must be greater than zero");
      return false;
    }
    if (editingIndex != null) {
      setLines((p) => {
        const next = [...p];
        next[editingIndex] = { ...entry, item_query: "" };
        return next;
      });
      setEditingIndex(null);
    } else {
      const rowId = newRowId();
      setLines((p) => [...p, { ...entry, row_id: rowId, item_query: "" }]);
      setHighlightedRowId(rowId);
    }
    persistEntryPackaging(entry);
    setEntry(emptyEntry(defaultLocationId));
    // Back to the scanner so the next line needs no mouse and no F2.
    document.querySelector<HTMLInputElement>('[data-shortcut="scan"]')?.focus();
    return true;
  }, [entry, editingIndex, defaultLocationId, persistEntryPackaging]);

  const startEdit = useCallback(
    (index: number) => {
      const line = lines[index];
      if (!line) return;
      setEditingIndex(index);
      setEntry({ ...line, item_query: "" });
      if (line.item_id > 0 && !itemPackagingMap.has(line.item_id)) {
        void getItemPackaging(line.item_id)
          .then((pkgs) => setItemPackagingMap((prev) => new Map(prev).set(line.item_id, pkgs)))
          .catch(() => { /* packaging fetch failed; non-critical */ });
      }
    },
    [lines, itemPackagingMap],
  );

  const cancelEdit = useCallback(() => {
    setEditingIndex(null);
    setEntry(emptyEntry(defaultLocationId));
  }, [defaultLocationId]);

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

  /** Esc: drop every accumulated line and the entry pad, keep vendor + notes. */
  const clearLines = useCallback(() => {
    setLines([]);
    setEditingIndex(null);
    setEntry(emptyEntry(defaultLocationId));
    void resetDraft();
  }, [defaultLocationId, resetDraft]);

  /** Post-save: the inward is on the server, so the draft is spent. */
  const clearAfterSave = useCallback(() => {
    setLines([]);
    setNotes("");
    void resetDraft();
    resetDirty();
  }, [resetDraft, resetDirty]);

  /** "Start fresh" on the restored-draft banner. */
  const discardRestored = useCallback(() => {
    setLines([]);
    setVendorId(null);
    setNotes("");
    void resetDraft();
    setRestored(false);
  }, [resetDraft]);

  return {
    // state
    lines, entry, editingIndex, highlightedRowId,
    vendorId, setVendorId,
    notes, setNotes,
    // money
    total, entryAmountPaise,
    // packaging
    entryPkgOptions, pkgLabelForLine, setEntryPackaging,
    // entry pad
    selectItem, setEntryQty, setEntryQtyPerPkg, setEntryCost, setEntryRetail,
    commitEntry, startEdit, cancelEdit, removeLine,
    // bulk
    clearLines, clearAfterSave,
    // draft / dirty
    restored, discardRestored,
    savedDraft, draftStatus, resetDraft,
    isDirty, resetDirty,
  };
}
