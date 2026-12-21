import { useEffect, useMemo, useRef, useState } from "react";
import { useQuery, useQueryClient } from "@tanstack/react-query";
import { Check, Save } from "lucide-react";
import {
  Alert,
  Button,
  Card,
  cn,
  EmptyState,
  Field,
  KbdHint,
  LoadError,
  MoneyInput,
  MoneyStatic,
  PageHeader,
  QtyInput,
  Select,
  Skeleton,
  UnsavedChangesModal,
} from "../../components/ui";
import { ItemSearchInput, type ScopeItem } from "@/components/ui/ItemSearchInput";
import { ConfirmDialog } from "../../shell/components/ConfirmDialog";
import { createSalesReturn } from "../../domain/ipc";
import type { FormulaSearchHit } from "../../domain/types";
import { getSale } from "../api";
import { useAutosave, useDirtyForm, setNavGuardActions } from "../hooks";
import type { CreateSaleReturnLine, ItemSearchHit, PaymentMode, PaymentSplit, Sale, SaleItem } from "../types";
import { formatYyyymmdd } from "../../lib/date";
import { extractError } from "../../lib/extractError";
import { toast } from "../../lib/feedback/toast";
import { withLastQuery } from "../../lib/hooks/useHashQuery";
import { formatRupeesFromPaise } from "../../lib/money";
import { commitPendingMoneyEdit, hasRejectedMoneyEdit } from "../../lib/moneyEdit";
import { setHash } from "../../lib/navigate";
import {
  invalidateCustomerViews,
  invalidateList,
  invalidateListMetrics,
  invalidateStockViews,
} from "../../lib/query/invalidateList";
import { routes } from "../../lib/routes";
import { takeUiLease, useSecurity } from "../../lib/security/state";
import { useWriteIntent, type WriteIntent } from "../../lib/useWriteIntent";
import { InterruptedWriteNotice } from "../../lib/security/appLock";
import { useCommitIdleCheckpoint, useIdleCheckpoint, useIdleWrite, useRawMoney } from "../../lib/security/useIdleCheckpoint";
import type { ReturnMoneyField } from "../../lib/security/idleCheckpoint";
import { isModalOpen, useShortcut } from "../../lib/shortcuts";
import { useGlobalShortcuts } from "../../lib/shortcuts/useGlobalShortcuts";
import { getPref } from "../../lib/storage";
import { stepForPrecision } from "../../lib/unitPrecision";
import { InvoiceSearchInput } from "./InvoiceSearchInput";
import { autoRefundSplits, refundQuote, returnableQty, returnBlockReason, returnQuantityForms, RETURN_QTY_EPSILON } from "./refundable";
import { SplitPayment } from "./SplitPayment";
import { clampQty, quantityPrecisionError, usePosUnitPrecision } from "./useSaleDraft";
import { unitRegistryQuery } from "../../domain/units/api";
import { wholeQuantityError } from "./cartMath";
import { saleNetTotal, snapshotQuantity, snapshotSellLabel, type SnapshotSaleItem } from "./rates";

const DRAFT_KEY = "return";
/** Returns remember their own refund mode, apart from the sale's payment mode. */
const PREF_KEY = "return:lastPaymentMode";

/** An omitted price follows the exact refund cap as quantity changes. */
type Line = { sale_item_id: number; qty: number; price?: number; entered_unit_id?: number };

/** Older drafts carry `sale_id` on each line instead of at the top. */
interface ReturnDraftData {
  intent?: WriteIntent;
  sale_id?: number;
  lines?: Array<Line & { sale_id?: number | null }>;
  paymentSplits?: PaymentSplit[] | null;
  reason?: string;
}

/** Focuses (and selects) the first element matching `selector`; false when there is none. */
function focusFirst(selector: string): boolean {
  const el = document.querySelector<HTMLElement>(selector);
  el?.focus();
  if (el instanceof HTMLInputElement) el.select();
  return el != null;
}

function upsertLine(prev: Line[], item: SaleItem, patch: Partial<Line>): Line[] {
  const current = prev.find((l) => l.sale_item_id === item.id) ?? { sale_item_id: item.id, qty: 0 };
  return [...prev.filter((l) => l.sale_item_id !== item.id), { ...current, ...patch }];
}

export default function ReturnPage() {
  const resume = useIdleCheckpoint("return", DRAFT_KEY);
  const memory = resume?.fields;
  const write = useIdleWrite(memory?.interruptedWrite);
  const intent = useWriteIntent(memory?.intent);
  const raw = useRawMoney<ReturnMoneyField>(memory?.raw);
  const queryClient = useQueryClient();
  const { precisionOf, unitBlockReason } = usePosUnitPrecision();
  const canOwner = useSecurity((s) => s.session.user?.role === "owner");
  const [entry] = useState(() => {
    const p = new URLSearchParams(window.location.hash.split("?")[1] ?? "");
    return { preLink: Number(p.get("preLink")) || null, restore: p.get("restore") === "1" };
  });
  const [saleId, setSaleId] = useState<number | null>(memory ? memory.saleId : entry.preLink);
  const [lines, setLines] = useState<Line[]>(memory?.lines ?? []);
  // null: the tenders follow the return total; set once the cashier edits them.
  const [editedSplits, setEditedSplits] = useState<PaymentSplit[] | null>(memory?.editedSplits ?? null);
  const [refundMode] = useState(() => {
    const mode = getPref<PaymentMode>(PREF_KEY, "cash");
    return mode === "balance" ? "cash" : mode;
  });
  const [reason, setReason] = useState(memory?.reason ?? "");
  const [ownerPin, setOwnerPin] = useState("");
  const [saveError, setSaveError] = useState<string | null>(null);
  const [busy, setBusy] = useState(false);
  const [showExitModal, setShowExitModal] = useState(false);
  const [confirmChange, setConfirmChange] = useState(false);
  const { markDirty, resetDirty } = useDirtyForm();
  // The page owns every amount field: the refund rates and the tenders.
  const pageRef = useRef<HTMLDivElement>(null);
  // The shortcut commits the pending amount first, so the save has to read the
  // state of the render that commit produced — not the closure it was made in.
  const submitRef = useRef<() => void>(() => {});
  // A pending shortcut save: the amount still being typed is committed, then
  // the return is saved once the state has settled.
  const [savePending, setSavePending] = useState(false);
  // A tender that tracks the total follows it: SplitPayment refills it in an
  // effect of its own, one render after the total changes. A shortcut saves in
  // the render the amount is committed, so it waits one more render for that.
  const [settleTick, setSettleTick] = useState(0);
  const settlingRef = useRef(false);

  // The entry query is read once; drop it so a reload doesn't apply it again.
  useEffect(() => {
    window.history.replaceState(null, "", window.location.pathname + window.location.hash.split("?")[0]);
  }, []);

  const saleQuery = useQuery({
    queryKey: ["sale", saleId],
    queryFn: () => getSale(saleId as number),
    enabled: saleId != null,
  });
  const sale = saleId != null && saleQuery.data?.status === "final" ? saleQuery.data : null;
  const unitsQuery = useQuery(unitRegistryQuery);

  const rows = sale ? sale.items.map((item: SnapshotSaleItem) => {
    const line = lines.find((l) => l.sale_item_id === item.id);
    const pieceLabel = item.measure != null ? snapshotSellLabel(item) : undefined;
    const sell = item.measure == null ? undefined : unitsQuery.data?.find((u) =>
      item.sell_unit_id != null ? u.id === item.sell_unit_id : u.label === pieceLabel && u.dimension_class === "count");
    const piece = sell?.dimension_class === "count" && sell.is_sellable ? sell : undefined;
    const shape = {
      ...item,
      sell_unit_code: sell?.code ?? "pc",
      whole_units_only: item.measure != null &&
        (item.whole_units_only !== false || item.sell_unit_id == null || sell?.quantity_precision !== 3),
    };
    const unit = line?.entered_unit_id === item.basis_unit_id && line?.entered_unit_id != null
      ? item.basis_unit_code ?? item.unit_type
      : piece && line?.entered_unit_id === piece.id ? piece.code : item.unit_type;
    const precision = precisionOf(unit);
    const avail = item.kind === "formula" ? 0 : precision === undefined ? undefined : returnableQty(item, precision, unit);
    const requested = line?.qty ?? 0;
    const qty = avail === undefined ? requested : Math.min(requested, avail);
    const basisQty = returnQuantityForms(shape, qty, unit).basis;
    const qtyIssue = wholeQuantityError(shape, requested, unit)
      ?? (qty > 0 && basisQty === 0 ? "Quantity is too small to return to stock." : null);
    const quote = avail === undefined || qtyIssue ? null : refundQuote(item, qty, sale.bill_discount, line?.price, basisQty);
    return { item, precision, avail, requested, qty, quote, unit, shape, piece, qtyIssue, entered_unit_id: line?.entered_unit_id };
  }) : [];
  const picked = rows.filter((r) => r.qty > 0);
  const precisionIssue = rows.map(({ item, avail, precision, requested, unit, qtyIssue }) => {
    if (item.kind === "formula") return null;
    if (requested > 0) return unitBlockReason(unit) ?? quantityPrecisionError(requested, precision) ?? qtyIssue;
    return picked.length === 0 && avail === undefined && item.qty - item.returned_qty > RETURN_QTY_EPSILON
      ? unitBlockReason(item.unit_type) : null;
  }).find(Boolean) ?? null;
  const total = picked.reduce((sum, r) => sum + (r.quote?.amount ?? 0), 0);
  const unavailable = picked.some((r) => !r.quote) || !Number.isSafeInteger(total);
  const units = Math.round(picked.reduce((sum, r) => sum + r.qty, 0) * 1000) / 1000;
  const allReturned = rows.every(({ item }) => item.kind === "formula" || item.qty - item.returned_qty <= RETURN_QTY_EPSILON)
    && rows.some(({ item }) => item.returned_qty > 0);
  const splits = !sale || unavailable || total === 0 ? [] : editedSplits ?? autoRefundSplits(total, sale, refundMode);
  const assigned = splits.reduce((sum, s) => sum + s.amount, 0);
  const changedCaps = memory != null && sale != null && lines.some((line) => {
    const row = rows.find(({ item }) => item.id === line.sale_item_id);
    if (row && row.avail === undefined) return false;
    return line.qty > (row?.avail ?? 0) + RETURN_QTY_EPSILON
      || (line.qty > 0 && line.price != null && row?.quote != null && line.price > row.quote.maxRate);
  });
  const blockReason = write.blocked ? "Check the return records first"
    : !sale ? "Pick a bill"
    : precisionIssue ?? (changedCaps ? "Review the changed return limits"
    : unavailable ? "Refund amount unavailable. Ask the owner to review this return."
    : returnBlockReason({ hasQty: picked.length > 0, total, splits, paid: sale.paid_amount, billTotal: saleNetTotal(sale), pinMissing: !canOwner && ownerPin.trim() === "" }));

  const draftData = useMemo(
    () => (saleId == null ? null : { sale_id: saleId, lines: lines.filter((l) => l.qty > 0), paymentSplits: editedSplits, reason }),
    [saleId, lines, editedSplits, reason],
  );
  const { draft, status: draftStatus, resetDraft, saveNow } =
    useAutosave(DRAFT_KEY, write.blocked ? null : draftData, memory != null, intent.pending);

  const restored = useRef(memory != null);
  useEffect(() => {
    if (!entry.restore || restored.current || !draft) return;
    restored.current = true;
    try {
      const data = JSON.parse(draft.data_json) as ReturnDraftData;
      intent.pending.current = data.intent;
      setSaleId(data.sale_id ?? data.lines?.find((l) => l.sale_id)?.sale_id ?? null);
      setLines((data.lines ?? []).map(({ sale_item_id, qty, price, entered_unit_id }) => ({ sale_item_id, qty, price, entered_unit_id })));
      setEditedSplits(data.paymentSplits?.length ? data.paymentSplits : null);
      setReason(data.reason ?? "");
    } catch {
      void resetDraft();
    }
  }, [draft, entry.restore, resetDraft]);

  useEffect(() => {
    window.dispatchEvent(new CustomEvent("paintkiduakan:page-badge", { detail: { status: draftStatus, draft } }));
  }, [draftStatus, draft]);
  useEffect(
    () => () => {
      window.dispatchEvent(new CustomEvent("paintkiduakan:page-badge", { detail: { status: "idle", draft: null } }));
    },
    [],
  );

  const dirty = saleId != null || lines.length > 0 || editedSplits !== null || reason !== "" || raw.pending || ownerPin !== "";
  const canSaveDraft = !write.blocked && draftData != null && !raw.pending;
  useCommitIdleCheckpoint("return", DRAFT_KEY, resume, () => {
    const interruptedWrite = write.active.current || write.blocked;
    if (!(saleId != null || lines.length > 0 || editedSplits !== null || reason !== "" || interruptedWrite || Object.keys(raw.current.current).length)) return null;
    return {
      saleId, reason, interruptedWrite, raw: raw.current.current, intent: intent.pending.current,
      lines,
      editedSplits: editedSplits?.map(({ mode, amount }) => ({ mode, amount })) ?? null,
    };
  });
  useEffect(() => {
    if (dirty) markDirty();
    else resetDirty();
  }, [dirty, markDirty, resetDirty]);

  const loaded = sale != null;
  useEffect(() => {
    focusFirst(loaded ? '[data-shortcut="scan"]' : "#return-bill-search");
  }, [saleId, loaded]);

  // A bill can carry one item on several lines (two shades): the scan box sees their sum.
  const scopeItems = new Map<number, ScopeItem>();
  for (const r of rows) {
    if (r.item.item_id == null || r.avail === undefined) continue;
    const seen = scopeItems.get(r.item.item_id);
    scopeItems.set(r.item.item_id, {
      bought: (seen?.bought ?? 0) + r.item.qty,
      refundable: (seen?.refundable ?? 0) + r.avail - r.qty,
      retail_price_paise: r.item.price,
      display_name: r.item.display_name,
    });
  }

  const exitHref = withLastQuery(routes.returns);
  const leave = () => setHash(exitHref);
  function requestExit() {
    if (write.active.current) return;
    if (dirty) setShowExitModal(true);
    else leave();
  }

  // Save/discard cores shared by the page exit dialog and the app-wide nav guard.
  async function persistReturnDraft() {
    if (write.active.current) throw new Error("Wait for the return to finish saving.");
    const live = takeUiLease();
    await saveNow();
    if (live()) resetDirty();
  }

  async function discardReturnDraft() {
    if (write.active.current) throw new Error("Wait for the return to finish saving.");
    resetDirty();
    if (!write.blocked) await resetDraft();
  }

  // ponytail: no dep array — the guard always needs the latest lines closure.
  useEffect(() => {
    setNavGuardActions({ saveDraft: canSaveDraft ? persistReturnDraft : undefined, discard: discardReturnDraft });
    return () => setNavGuardActions(null);
  });

  function setLine(item: SaleItem, patch: Partial<Line>) {
    setLines((prev) => upsertLine(prev, item, patch));
  }

  function pickBill(s: Sale) {
    raw.clear();
    setSaleId(s.id);
    setLines([]);
    setEditedSplits(null);
  }

  function changeBill() {
    if (write.active.current) return;
    raw.clear();
    setConfirmChange(false);
    setSaleId(null);
    setLines([]);
    setEditedSplits(null);
    setReason("");
    setSaveError(null);
    if (!write.blocked) void resetDraft();
  }

  // A scan only ever adds 1 to a row; it never saves.
  function handleScan(hit: ItemSearchHit | FormulaSearchHit) {
    if (write.active.current || !sale || ("kind" in hit && hit.kind === "formula")) return;
    const matchingRows = rows.filter((r) => r.item.item_id === hit.id);
    const matches = matchingRows.flatMap((r) =>
      r.avail !== undefined && r.precision !== undefined ? [{ ...r, avail: r.avail, precision: r.precision }] : [],
    );
    if (!matches.some((r) => r.qty < r.avail)) {
      const unknown = matchingRows.find((r) => r.avail === undefined);
      toast.warning((unknown && unitBlockReason(unknown.item.unit_type))
        || (matchingRows.length > 0 ? `No more ${hit.name} left to return on ${sale.no}` : `${hit.name} isn't on ${sale.no}`));
      return;
    }
    // Counted from the latest lines: two barcode scans can land before a re-render.
    setLines((prev) => {
      const qtyOf = (item: SaleItem) => prev.find((l) => l.sale_item_id === item.id)?.qty ?? 0;
      const row = matches.find((r) => qtyOf(r.item) < r.avail);
      if (!row) return prev;
      const step = row.shape.whole_units_only && row.unit === row.item.basis_unit_code ? row.item.measure ?? 1 : 1;
      return upsertLine(prev, row.item, { qty: Math.min(row.avail, clampQty(qtyOf(row.item) + step, row.precision)) });
    });
  }

  async function submit() {
    if (busy || blockReason !== null || !sale) return;
    // A rejected amount was never written through: saving it would write the
    // previous amount instead of the one on screen.
    if (hasRejectedMoneyEdit(pageRef.current)) return;
    const payloadLines: (CreateSaleReturnLine & { entered_unit_id?: number })[] = [];
    for (const r of picked) {
      if (!r.quote) return;
      payloadLines.push({
        sale_item_id: r.item.id,
        qty: r.qty,
        ...(r.entered_unit_id != null ? { entered_unit_id: r.entered_unit_id } : {}),
        refund_paise: r.quote.rate,
        ...(r.quote.exact ? { refund_line_paise: r.quote.amount } : {}),
      });
    }
    const operation = write.begin();
    if (!operation) return;
    setBusy(true);
    setSaveError(null);
    try {
      const id = await intent.run({
        sale_id: sale.id,
        lines: payloadLines,
        payment_modes: splits.filter((s) => s.amount > 0),
        reason: reason.trim() || undefined,
      }, (payload, requestId) => createSalesReturn({ ...payload, owner_pin: ownerPin }, requestId), saveNow);
      if (!operation.live()) return;
      resetDirty();
      void resetDraft();
      void invalidateStockViews(queryClient);
      void invalidateList(queryClient, "cmd_list_sale_returns_paged");
      void invalidateListMetrics(queryClient, "cmd_sale_returns_period_summary");
      // The sales summary reflects the refund; the original bill total stays fixed.
      void invalidateListMetrics(queryClient, "cmd_sales_period_summary");
      void invalidateCustomerViews(queryClient);
      toast.success(`Return saved · ${formatRupeesFromPaise(total)}`);
      setHash(routes.saleReturn(id));
    } catch (e) {
      // Everything stays as it was, so the cashier can fix the cause and save again.
      if (operation.live()) setSaveError(extractError(e));
    } finally {
      operation.finish();
      if (operation.live()) setBusy(false);
    }
  }
  submitRef.current = submit;

  /** F9 / Ctrl+S: commit the amount still being typed, then save it. */
  function saveFromShortcut() {
    if (write.blocked || write.active.current) return;
    commitPendingMoneyEdit(pageRef.current);
    setSavePending(true);
  }

  useEffect(() => {
    if (!savePending) return;
    if (!settlingRef.current) {
      settlingRef.current = true;
      setSettleTick((n) => n + 1);
      return;
    }
    settlingRef.current = false;
    setSavePending(false);
    void submitRef.current();
  }, [savePending, settleTick, splits, total]);

  useShortcut({
    key: "F2",
    allowInInputs: true,
    description: "Scan or search item",
    onMatch: () => focusFirst('[data-shortcut="scan"]'),
  });
  useShortcut({
    key: "F3",
    allowInInputs: true,
    description: "Bill",
    // A picked bill is only cleared through Change, never by a stray F3.
    onMatch: () => focusFirst(saleId == null ? "#return-bill-search" : "#return-bill-change"),
  });
  useShortcut({
    key: "F7",
    allowInInputs: true,
    description: "Refund tenders",
    onMatch: () => focusFirst("[data-payment-amount] input") || focusFirst("[data-payment-modes] button"),
  });
  useShortcut({ key: "F9", allowInInputs: true, description: "Save return", onMatch: () => saveFromShortcut() });
  useGlobalShortcuts({ onSave: () => { if (!isModalOpen()) saveFromShortcut(); } });

  return (
    <div ref={pageRef}>
      <PageHeader back={{ label: "Returns", href: exitHref, onBack: requestExit }} title="New return" accent="red" />

      <div className="grid gap-4 p-4 xl:grid-cols-[minmax(0,2fr)_minmax(20rem,1fr)]">
        <div className="min-w-0 space-y-4">
          <Card as="section" depth="flat" className="space-y-3 overflow-visible p-4">
            <div className="flex items-center gap-2">
              <h2 className="text-sm font-semibold text-foreground">Bill</h2>
              <KbdHint keys="F3" />
              {saleId != null ? (
                <Button
                  id="return-bill-change"
                  disabled={busy}
                  type="button"
                  variant="ghost"
                  size="sm"
                  className="ml-auto"
                  onClick={() => (picked.length > 0 ? setConfirmChange(true) : changeBill())}
                >
                  Change
                </Button>
              ) : null}
            </div>
            {saleId == null ? (
              <InvoiceSearchInput id="return-bill-search" onPick={pickBill} />
            ) : saleQuery.isPending ? (
              <div className="space-y-2" aria-label="Loading bill">
                {[0, 1, 2].map((i) => (
                  <Skeleton key={i} className="h-10 w-full" />
                ))}
              </div>
            ) : saleQuery.isError ? (
              <LoadError error={saleQuery.error} title={`Couldn't load bill #${saleId}`} onRetry={() => void saleQuery.refetch()} compact />
            ) : !saleQuery.data ? (
              <p className="text-sm text-destructive">Bill #{saleId} doesn't exist.</p>
            ) : !sale ? (
              <p className="text-sm text-destructive">{saleQuery.data.no} isn't a final bill, so it can't take a return.</p>
            ) : (
              <div className="flex flex-wrap items-center gap-x-2 gap-y-1 text-sm">
                <Check className="size-4 text-success" aria-hidden="true" />
                <a className="font-mono font-medium text-primary hover:underline" href={routes.sale(sale.id)}>
                  {sale.no}
                </a>
                <span className="text-muted-foreground">· {formatYyyymmdd(sale.date)} ·</span>
                {sale.customer_id != null ? (
                  <a className="text-primary hover:underline" href={routes.customer(sale.customer_id)}>
                    {sale.customer_name}
                  </a>
                ) : (
                  <span className="text-muted-foreground">Walk-in</span>
                )}
                <span className="text-muted-foreground">· Total</span>
                <MoneyStatic paise={sale.total} />
                <span className="text-muted-foreground">· Paid</span>
                <MoneyStatic paise={sale.paid_amount} />
              </div>
            )}
          </Card>

          {sale ? (
            <Card as="section" depth="flat" className="space-y-3 overflow-visible p-4">
              <div className="flex items-center gap-2">
                <h2 className="text-sm font-semibold text-foreground">Items on this bill</h2>
                <KbdHint keys="F2" />
                <span className="text-xs text-muted-foreground">scan to return 1 more</span>
              </div>
              {allReturned ? (
                <EmptyState
                  title="Everything on this bill has already been returned"
                  description={rows.some((r) => r.item.refund_cap_unknown)
                    ? "A prior refund amount is unavailable and needs owner review."
                    : undefined}
                  primary={
                    <Button type="button" variant="secondary" onClick={() => setHash(routes.sale(sale.id))}>
                      Open bill
                    </Button>
                  }
                />
              ) : (
                <>
                  <ItemSearchInput
                    onPick={handleScan}
                    scanEnabled={!confirmChange && !showExitModal && !busy && !write.blocked}
                    acceptFormula={false}
                    allowOutOfStock
                    scope={{ kind: "linked_invoices", itemsByItemId: scopeItems }}
                  />
                  <div className="overflow-x-auto">
                    <table className="w-full text-sm">
                      <thead className="border-b border-border text-left text-xs text-muted-foreground">
                        <tr>
                          <th className="py-2 pr-3 font-medium">Item</th>
                          <th className="py-2 pr-3 pl-3 text-right whitespace-nowrap font-medium">Sold</th>
                          <th className="py-2 pr-3 pl-3 text-right whitespace-nowrap font-medium">Ret'd</th>
                          <th className="py-2 pr-3 pl-3 text-right whitespace-nowrap font-medium">Avail</th>
                          <th className="py-2 pr-3 pl-3 font-medium">Return</th>
                          <th className="py-2 pr-3 pl-3 font-medium">Rate / unit</th>
                          <th className="py-2 pr-3 pl-3 text-right whitespace-nowrap font-medium">Refund</th>
                        </tr>
                      </thead>
                      <tbody>
                        {rows.map((r) => (
                          <tr
                            key={r.item.id}
                            className={cn("border-b border-border align-middle", r.qty === 0 ? "text-muted-foreground" : "text-foreground")}
                          >
                            <td className="py-2 pr-3">
                              <div className="font-medium">{r.item.display_name}</div>
                              {r.item.shade_note ? <div className="text-xs text-muted-foreground">shade {r.item.shade_note}</div> : null}
                              {r.item.refund_cap_unknown ? (
                                <div className="text-xs text-muted-foreground">
                                  Prior refund amount unavailable. Owner review needed{r.item.basis_qty == null ? "; restock only." : "."}
                                </div>
                              ) : null}
                            </td>
                            <td className="py-2 pr-3 pl-3 text-right whitespace-nowrap tabular-nums">
                              {r.item.measure == null ? `${r.item.qty}${["pc", "pcs"].includes(r.item.unit_type) ? "" : ` ${r.item.unit_type}`}` : (() => {
                                const { qty, unit, basis } = snapshotQuantity(r.item);
                                return `${qty} ${unit}${basis ? ` (${basis})` : ""}`;
                              })()}
                            </td>
                            <td className="py-2 pr-3 pl-3 text-right whitespace-nowrap tabular-nums">{r.item.returned_qty || "—"}</td>
                            <td className="py-2 pr-3 pl-3 text-right whitespace-nowrap tabular-nums">{r.avail ?? "—"}</td>
                            {r.item.kind === "formula" ? (
                              <td colSpan={3} className="py-2 pr-3 pl-3 text-xs" title="A tinted (formula) line can't go back to stock">
                                not returnable (formula)
                              </td>
                            ) : (
                              <>
                                <td className="py-2 pr-3 pl-3">
                                  <QtyInput
                                    value={r.qty}
                                    min={0}
                                    max={r.avail}
                                    precision={r.item.measure == null ? r.precision : undefined}
                                    step={r.shape.whole_units_only
                                      ? r.unit === r.item.basis_unit_code ? r.item.measure ?? 1 : 1
                                      : r.precision === undefined ? undefined : stepForPrecision(r.precision)}
                                    disabled={r.avail === 0 || r.precision === undefined}
                                    ariaLabel={`Return qty for ${r.item.display_name}`}
                                    onChange={(v) => {
                                      if (r.avail !== undefined && r.precision !== undefined) {
                                        setLine(r.item, { qty: v <= 0 ? 0 : Math.min(r.avail, r.item.measure == null ? clampQty(v, r.precision) : v) });
                                      }
                                    }}
                                  />
                                  {r.piece && r.item.basis_unit_id != null && r.item.basis_unit_code && (
                                    <Select size="sm" aria-label={`Return unit for ${r.item.display_name}`}
                                      value={r.unit} options={[{ value: r.piece.code, label: r.piece.label }, { value: r.item.basis_unit_code, label: r.item.basis_unit_label ?? r.item.basis_unit_code }]}
                                      disabled={!!r.qtyIssue}
                                      onChange={(event) => {
                                        const value = event.target.value;
                                        const { pieces, basis } = returnQuantityForms(r.shape, r.qty, r.unit);
                                        raw.clear((key) => key === `rate:${r.item.id}`);
                                        setLine(r.item, { entered_unit_id: value === r.item.basis_unit_code ? r.item.basis_unit_id : r.piece!.id,
                                          qty: value === r.item.basis_unit_code ? basis : pieces, price: undefined });
                                      }}
                                    />
                                  )}
                                  {r.avail === undefined ? <p className="text-xs text-muted-foreground">{unitBlockReason(r.unit)}</p> : null}
                                  {r.qtyIssue && <p className="text-xs text-destructive">{r.qtyIssue}</p>}
                                </td>
                                <td className="py-2 pr-3 pl-3">
                                  {r.quote && !r.item.refund_cap_unknown ? (
                                    <label>
                                      <span className="sr-only">Refund rate for {r.item.display_name}</span>
                                      <MoneyInput
                                        raw={raw.slot(`rate:${r.item.id}`)}
                                        className="w-28"
                                        value={r.quote.rate}
                                        min={0}
                                        disabled={!canOwner || r.qty === 0}
                                        onChange={(v) => {
                                          if (r.quote && v !== r.quote.rate) setLine(r.item, { price: Math.min(v, r.quote.maxRate) });
                                        }}
                                      />
                                    </label>
                                  ) : <span aria-label="Refund rate unavailable">—</span>}
                                </td>
                                <td className="py-2 pr-3 pl-3 text-right whitespace-nowrap">
                                  {r.quote ? <MoneyStatic paise={r.quote.amount} /> : "Unavailable"}
                                  {r.quote?.exact === false ? <div className="text-xs text-muted-foreground">Legacy rate</div> : null}
                                </td>
                              </>
                            )}
                          </tr>
                        ))}
                      </tbody>
                    </table>
                  </div>
                </>
              )}
            </Card>
          ) : null}
        </div>

        {sale && !allReturned ? (
          <div className="space-y-4 xl:sticky xl:top-4 xl:self-start">
            <Card as="section" depth="raised" className="space-y-3 bg-surface-raised p-4 text-sm">
              <div className="grid grid-cols-[1fr_8rem] items-center gap-3">
                <h2 className="text-base font-semibold text-foreground">Refund</h2>
                {unavailable ? <span>Unavailable</span> : <MoneyStatic paise={total} className="text-base font-semibold" />}
              </div>
              {!unavailable && (total > 0 || picked.length === 0) ? (
                <SplitPayment
                  total={total}
                  splits={splits}
                  onChange={setEditedSplits}
                  balanceTenderAvailable={sale.customer_id != null}
                  prefKey={PREF_KEY}
                  moneySlot={(mode) => raw.slot(`tender:${mode}`)}
                />
              ) : !unavailable && picked.length > 0 ? <p className="text-sm text-muted-foreground">Restock only. No refund payment needed.</p> : null}
              <p className="text-xs text-muted-foreground">
                Paid back at most {formatRupeesFromPaise(sale.paid_amount)} (paid on this bill) · refund at most{" "}
                {formatRupeesFromPaise(saleNetTotal(sale))} (net bill total)
                {sale.customer_id != null ? ` · Dues adjusts ${sale.customer_name}'s balance` : null}
              </p>
              {!unavailable && total > 0 && assigned === total ? (
                <p className="flex items-center gap-1 text-xs text-success">
                  <Check className="size-3.5" aria-hidden="true" />
                  Tenders match
                </p>
              ) : null}
              <Field label="Reason (optional)" htmlFor="return-reason">
                <textarea
                  id="return-reason"
                  rows={2}
                  value={reason}
                  onChange={(e) => setReason(e.target.value)}
                  placeholder="Damaged tin, wrong shade, customer exchange…"
                  className="input min-h-16 w-full px-3 py-2"
                />
              </Field>
              {!canOwner ? (
                <Field label="Owner PIN" htmlFor="return-owner-pin">
                  <input
                    id="return-owner-pin"
                    disabled={busy}
                    type="password"
                    autoComplete="off"
                    value={ownerPin}
                    onChange={(e) => setOwnerPin(e.target.value)}
                    onKeyDown={(e) => {
                      if (e.key === "Enter") {
                        e.preventDefault();
                        void submit();
                      }
                    }}
                    placeholder="Required to save a return"
                    className="input h-10 w-full px-3"
                  />
                </Field>
              ) : null}
            </Card>
          </div>
        ) : null}
      </div>

      {!allReturned ? (
        <div className="surface-translucent sticky bottom-0 z-10 space-y-2 border-t border-border px-4 py-3">
          {write.blocked && <InterruptedWriteNotice />}
          {changedCaps && (
            <Alert variant="warning" title="Return limits changed">
              Review the bill before saving.{" "}
              <Button type="button" variant="ghost" onClick={() => {
                setLines(picked.map(({ item, qty, quote, entered_unit_id }) => {
                  const old = lines.find((line) => line.sale_item_id === item.id);
                  const price = old?.price != null && quote ? Math.min(old.price, quote.maxRate) : old?.price;
                  return { sale_item_id: item.id, qty, price, entered_unit_id };
                }));
                setEditedSplits(null);
                raw.clear();
              }}>Apply current limits</Button>
            </Alert>
          )}
          {saveError ? (
            <Alert variant="destructive" title="Return not saved" onDismiss={() => setSaveError(null)}>
              {saveError}
            </Alert>
          ) : null}
          <div className="flex flex-wrap items-center gap-x-4 gap-y-2 text-sm">
            <span className="text-muted-foreground">
              {picked.length} item{picked.length === 1 ? "" : "s"} · {units} unit{units === 1 ? "" : "s"}
            </span>
            <span className="flex items-center gap-1.5">
              <span className="text-muted-foreground">Return</span>
              {unavailable ? <span>Unavailable</span> : <MoneyStatic paise={total} className="font-semibold" />}
            </span>
            <span className="flex items-center gap-1.5">
              <span className="text-muted-foreground">Refund</span>
              <MoneyStatic paise={assigned} className="font-semibold" />
              {!unavailable && total > 0 && assigned === total ? <Check className="size-4 text-success" aria-label="Tenders match" /> : null}
            </span>
            <span className="ml-auto flex flex-wrap items-center gap-3">
              {blockReason ? <span role="status" className="text-xs text-muted-foreground">{blockReason}</span> : null}
              <Button
                type="button"
                size="lg"
                icon={Save}
                shortcut="F9"
                loading={busy}
                disabled={blockReason !== null}
                onClick={() => void submit()}
              >
                Save return
              </Button>
            </span>
          </div>
        </div>
      ) : null}

      <ConfirmDialog
        open={confirmChange}
        title="Change the bill?"
        body={`Clears the ${picked.length} line${picked.length === 1 ? "" : "s"} picked from this bill and the saved draft.`}
        confirmLabel="Change bill"
        destructive
        onConfirm={changeBill}
        onCancel={() => setConfirmChange(false)}
      />
      <UnsavedChangesModal
        open={showExitModal}
        onSaveDraft={canSaveDraft ? () => {
          setShowExitModal(false);
          const live = takeUiLease();
          void persistReturnDraft().then(() => { if (live()) leave(); }, (e: unknown) => { if (live()) toast.error(extractError(e)); });
        } : undefined}
        onDiscard={() => {
          setShowExitModal(false);
          const live = takeUiLease();
          void discardReturnDraft().then(() => { if (live()) leave(); });
        }}
        onCancel={() => setShowExitModal(false)}
      />
    </div>
  );
}
