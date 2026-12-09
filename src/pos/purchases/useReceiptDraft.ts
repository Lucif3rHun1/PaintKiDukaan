import { useEffect, useMemo, useRef, useState } from "react";
import { todayLocalYyyymmdd } from "../../lib/date";
import { extractError } from "../../lib/extractError";
import type { CheckpointFields, InwardEditorDialog, InwardPhysicalCheckpoint, InwardPhysicalLine, InwardVariationCheckpoint } from "../../lib/security/idleCheckpoint";
import { takeUiLease, useSecurity } from "../../lib/security/state";
import { useCommitIdleCheckpoint, useIdleCheckpoint, useIdleWrite } from "../../lib/security/useIdleCheckpoint";
import { getPref } from "../../lib/storage";
import { useDirtyForm } from "../hooks";
import type { InwardDimensions, InwardEntryMode, ReceiptKind, ReceiveInward, VendorInwardPreference } from "../types";
import { useInwardPersistence } from "./useInwardPersistence";

const KEY = "purchase";
const EMPTY = { lines: [], entry: null, editingRow: null, kind: "purchase", preference: null } satisfies InwardPhysicalCheckpoint;
const EMPTY_LEGACY = {
  row_id: "", item_id: 0, item_name: "", sku_code: "", qty: 1, unit_type: "", unit_code: "",
  cost_price: 0, retail_price: 0, last_retail: null, purchase_unit_id: null, qty_per_purchase_unit: 1,
};

type Header = { vendorId: number | null | undefined; locationId: number | null; billNumber: string; billDate: string; notes: string };
type ReceiptAttempt = NonNullable<CheckpointFields<"inward">["receiptAttempt"]>;
type PendingReceipt = Pick<ReceiptAttempt, "request" | "queueLabels">;
type SavedReceipt = Header & Omit<InwardPhysicalCheckpoint, "lines"> & { draftLines: InwardPhysicalLine[]; pendingReceipt?: PendingReceipt };

let pending: { attempt: ReceiptAttempt; live: () => boolean } | null = null;
useSecurity.subscribe(() => { if (pending && !pending.live()) pending = null; });

const record = (value: unknown): value is Record<string, unknown> => typeof value === "object" && value !== null;
const identifier = (value: unknown): value is number => typeof value === "number" && Number.isSafeInteger(value) && value > 0;
const number = (value: unknown): value is number => typeof value === "number" && Number.isFinite(value);
const text = (value: unknown) => typeof value === "string" ? value : "";
const mode = (value: unknown): value is InwardEntryMode => value === "pieces" || value === "sqft" || value === "dimensions";
const receiptKind = (value: unknown): ReceiptKind => value === "purchase" || value === "free" || value === "opening" ? value : "purchase";

function readDimensions(value: unknown): InwardDimensions | undefined {
  if (!record(value) || !number(value.length) || !number(value.width) || !(value.unit_id === 0 || identifier(value.unit_id))) return;
  return { length: value.length, width: value.width, unit_id: value.unit_id };
}

function readLine(value: unknown): InwardPhysicalLine {
  if (!record(value) || !number(value.qty)) throw new Error("A draft line is unreadable.");
  if (identifier(value.itemId) && (identifier(value.groupId) || value.groupId === null) && mode(value.mode) && typeof value.rowId === "string") {
    const dimensions = readDimensions(value.dimensions);
    if (value.dimensions != null && !dimensions) throw new Error("Draft dimensions are unreadable.");
    return {
      itemId: value.itemId, groupId: value.groupId, name: text(value.name), rowId: value.rowId, qty: value.qty,
      mode: value.mode, dimensions,
      legacyUnit: typeof value.legacyUnit === "string" ? value.legacyUnit : undefined,
      legacyPackageFactor: number(value.legacyPackageFactor) ? value.legacyPackageFactor : undefined,
    };
  }
  if (identifier(value.item_id) && typeof value.row_id === "string") {
    return {
      itemId: value.item_id, name: text(value.item_name), rowId: value.row_id, qty: value.qty, groupId: null, mode: "pieces",
      legacyUnit: text(value.unit_type), legacyPackageFactor: number(value.qty_per_purchase_unit) ? value.qty_per_purchase_unit : undefined,
    };
  }
  throw new Error("A draft line has no usable item. The original draft was kept.");
}

function readPreference(value: unknown): VendorInwardPreference | null {
  return record(value) && mode(value.entry_mode)
    ? { entry_mode: value.entry_mode, dim_unit_id: identifier(value.dim_unit_id) ? value.dim_unit_id : null }
    : null;
}

function readPending(value: unknown): PendingReceipt | undefined {
  if (value === undefined) return undefined;
  if (!record(value) || !record(value.request) || typeof value.queueLabels !== "boolean") {
    throw new Error("The pending receipt is unreadable.");
  }
  const req = value.request;
  if (!identifier(req.location_id) || !Array.isArray(req.lines) || req.lines.length === 0
    || !(req.receipt_kind === "purchase" || req.receipt_kind === "free" || req.receipt_kind === "opening")) {
    throw new Error("The pending receipt is unreadable.");
  }
  const preference = readPreference(req.vendor_preference);
  const request: ReceiveInward = {
    location_id: req.location_id, receipt_kind: req.receipt_kind,
    ...(req.vendor_id === null || identifier(req.vendor_id) ? { vendor_id: req.vendor_id } : {}),
    ...(req.date === null || typeof req.date === "string" ? { date: req.date } : {}),
    ...(req.notes === null || typeof req.notes === "string" ? { notes: req.notes } : {}),
    ...(req.bill_number === null || typeof req.bill_number === "string" ? { bill_number: req.bill_number } : {}),
    ...(preference && { vendor_preference: preference }),
    lines: req.lines.map((line: unknown) => {
      if (!record(line) || !identifier(line.item_id) || !identifier(line.entered_unit_id) || !number(line.qty) || line.qty <= 0) {
        throw new Error("A pending receipt line is unreadable.");
      }
      const dimensions = readDimensions(line.dimensions);
      if (line.dimensions != null && !dimensions?.unit_id) throw new Error("Pending receipt dimensions are unreadable.");
      return { item_id: line.item_id, entered_unit_id: line.entered_unit_id, qty: line.qty, ...(dimensions && { dimensions }) };
    }),
  };
  if ((req.vendor_id != null && !identifier(req.vendor_id)) || (req.vendor_preference != null && !preference)
    || [req.date, req.notes, req.bill_number].some((field) => field != null && typeof field !== "string")) {
    throw new Error("The pending receipt header is unreadable.");
  }
  return { request, queueLabels: value.queueLabels };
}

export function parseReceiptDraft(json: string): SavedReceipt {
  const saved: unknown = JSON.parse(json);
  if (!record(saved) || !Array.isArray(saved.draftLines)) throw new Error("The inward draft is unreadable.");
  return {
    vendorId: saved.vendorId === null || identifier(saved.vendorId) ? saved.vendorId : undefined,
    locationId: identifier(saved.locationId) ? saved.locationId : null,
    billNumber: text(saved.billNumber), billDate: text(saved.billDate) || todayLocalYyyymmdd(), notes: text(saved.notes),
    draftLines: saved.draftLines.map(readLine),
    entry: saved.entry == null ? null : readLine(saved.entry),
    editingRow: typeof saved.editingRow === "string" ? saved.editingRow : null,
    kind: receiptKind(saved.kind), preference: readPreference(saved.preference), pendingReceipt: readPending(saved.pendingReceipt),
  };
}

export function useReceiptDraft(
  captureDialog: () => InwardEditorDialog | null,
  captureVariation: () => InwardVariationCheckpoint | null = () => null,
  paused = false,
) {
  const resume = useIdleCheckpoint("inward", KEY);
  const memory = resume?.fields;
  const initialAttempt = memory?.receiptAttempt ?? (pending?.live() ? pending.attempt : null);
  const [receiptAttempt, setReceiptAttempt] = useState<ReceiptAttempt | null>(initialAttempt);
  const attemptRef = useRef(receiptAttempt);
  function retainAttempt(next: ReceiptAttempt | null) {
    attemptRef.current = next;
    pending = next ? { attempt: next, live: takeUiLease() } : null;
    setReceiptAttempt(next);
  }
  useEffect(() => {
    if (initialAttempt) pending = { attempt: initialAttempt, live: takeUiLease() };
  }, []);
  const write = useIdleWrite(Boolean(memory?.interruptedWrite && !memory.receiptAttempt));
  const [physical, setPhysical] = useState<InwardPhysicalCheckpoint>(() => memory?.physical ?? (memory ? {
    ...EMPTY, lines: memory.lines.map(readLine), entry: memory.entry.item_id > 0 ? readLine(memory.entry) : null,
    editingRow: memory.editingIndex == null ? null : memory.lines[memory.editingIndex]?.row_id ?? null,
  } : EMPTY));
  const [header, setHeader] = useState<Header>(() => ({
    vendorId: memory ? memory.vendorId : Number(new URLSearchParams(window.location.hash.split("?")[1]).get("vendor"))
      || getPref<number | null>("inward:lastVendor", null) || undefined,
    locationId: memory ? memory.locationId : getPref<number | null>("inward:lastLocation", null),
    billNumber: memory?.billNumber ?? "", billDate: memory?.billDate ?? todayLocalYyyymmdd(), notes: memory?.notes ?? "",
  }));
  const [restore] = useState(() => window.location.hash.includes("restore=1"));
  const memoryHydrated = memory != null && !memory.receiptAttempt?.rejected;
  const restored = useRef(memoryHydrated);
  const [draftError, setDraftError] = useState<string | null>(null);
  const [isRestored, setIsRestored] = useState(false);
  const [edited, setEdited] = useState(memory?.headerEdited ?? false);
  const { lines, ...fields } = physical;
  const data = useMemo<SavedReceipt>(() => ({
    ...header, kind: physical.kind, preference: physical.preference, entry: physical.entry,
    editingRow: physical.editingRow, draftLines: physical.lines,
  }), [header, physical]);
  const dirty = edited || lines.length > 0 || physical.entry !== null;
  const { markDirty, resetDirty } = useDirtyForm();
  const json = useMemo(() => JSON.stringify(data), [data]);
  const persistence = useInwardPersistence(dirty && !write.blocked && !draftError ? json : null, memoryHydrated, paused || receiptAttempt !== null);
  const { draft, loading, loadError, status } = persistence;

  useEffect(() => {
    if (dirty && !receiptAttempt) markDirty(); else resetDirty();
  }, [dirty, receiptAttempt, markDirty, resetDirty]);
  useEffect(() => {
    window.history.replaceState(null, "", window.location.pathname + window.location.hash.split("?")[0]);
  }, []);
  useEffect(() => {
    if (loading || loadError || restored.current) return;
    restored.current = true;
    if (!draft) return;
    try {
      const { draftLines, editingRow, kind, preference, entry, pendingReceipt, ...savedHeader } = parseReceiptDraft(draft.data_json);
      const knownRejected = attemptRef.current?.draftId === draft.id && attemptRef.current?.rejected;
      if (pendingReceipt) {
        if (!identifier(draft.id)) throw new Error("The pending receipt has no valid draft ID.");
        retainAttempt({ ...pendingReceipt, draftId: draft.id, ...(knownRejected && { rejected: true }) });
      } else if (knownRejected) {
        retainAttempt(null);
      }
      if (!restore && !pendingReceipt && !knownRejected) return;
      setHeader(savedHeader);
      setPhysical({ lines: draftLines, editingRow, kind, preference, entry });
      setIsRestored(true);
    } catch (e) {
      setDraftError(extractError(e));
    }
  }, [draft, loadError, loading, restore]);
  useEffect(() => {
    window.dispatchEvent(new CustomEvent("paintkiduakan:page-badge", { detail: { status, draft } }));
  }, [status, draft]);
  useEffect(() => () => {
    window.dispatchEvent(new CustomEvent("paintkiduakan:page-badge", { detail: { status: "idle", draft: null } }));
  }, []);
  useCommitIdleCheckpoint("inward", KEY, resume, () => {
    const interruptedWrite = write.active.current || write.blocked;
    const dialog = captureDialog();
    const quickVariation = captureVariation();
    const receiptAttempt = attemptRef.current ?? undefined;
    if (!dirty && !interruptedWrite && !dialog && !quickVariation && !receiptAttempt) return null;
    return {
      ...header, headerEdited: edited, interruptedWrite, dialog, physical, quickVariation, receiptAttempt,
      lines: [], entry: EMPTY_LEGACY, editingIndex: null, raw: {},
    };
  });

  function clearLocal() {
    setPhysical(EMPTY);
    setEdited(false);
    setDraftError(null);
    setIsRestored(false);
    resetDirty();
  }
  return {
    ...header, ...fields, lines, memory, write, dirty, isRestored, draftError, loading,
    receiptAttempt,
    persistenceError: persistence.error, loadError, retryLoad: persistence.retryLoad,
    updateHeader: (patch: Partial<Header>) => {
      setEdited(true);
      setHeader((prev) => ({ ...prev, ...patch }));
      if ("vendorId" in patch) setPhysical((prev) => ({ ...prev, preference: null }));
    },
    setKind: (kind: ReceiptKind) => { setEdited(true); setPhysical((prev) => ({ ...prev, kind })); },
    setPreference: (preference: VendorInwardPreference) => { setEdited(true); setPhysical((prev) => ({ ...prev, preference })); },
    stage: (entry: InwardPhysicalLine) => setPhysical((prev) => ({ ...prev, entry })),
    edit: (line: InwardPhysicalLine) => setPhysical((prev) => ({ ...prev, entry: line, editingRow: line.rowId })),
    cancel: () => setPhysical((prev) => ({ ...prev, entry: null, editingRow: null })),
    remove: (rowId: string) => setPhysical((prev) => ({ ...prev, lines: prev.lines.filter((line) => line.rowId !== rowId) })),
    commit: () => setPhysical((prev) => {
      if (!prev.entry) return prev;
      const entry = prev.entry;
      return {
        ...prev, entry: null, editingRow: null,
        lines: prev.editingRow ? prev.lines.map((line) => line.rowId === prev.editingRow ? entry : line) : [...prev.lines, entry],
      };
    }),
    saveDraftNow: () => persistence.save(json),
    prepareReceipt: async (request: ReceiveInward, queueLabels: boolean) => {
      const live = takeUiLease();
      const pendingReceipt = { request, queueLabels };
      const saved = await persistence.save(JSON.stringify({ ...data, pendingReceipt }), true);
      if (!live()) return null;
      if (!identifier(saved?.id)) throw new Error("The server did not return a valid inward draft ID.");
      const attempt = { ...pendingReceipt, draftId: saved.id };
      retainAttempt(attempt);
      return attempt;
    },
    rejectReceipt: async (attempt: ReceiptAttempt) => {
      const live = takeUiLease();
      retainAttempt({ ...attempt, rejected: true });
      await persistence.clearRejected(attempt.draftId);
      if (live()) retainAttempt(null);
    },
    finalizeReceipt: () => {
      retainAttempt(null);
      persistence.consumed();
      clearLocal();
    },
    resetDraft: persistence.remove, resetDirty, clearLocal,
  };
}
