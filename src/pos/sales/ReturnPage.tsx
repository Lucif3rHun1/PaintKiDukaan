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
  Skeleton,
  UnsavedChangesModal,
} from "../../components/ui";
import { ItemSearchInput, type ScopeItem } from "@/components/ui/ItemSearchInput";
import { ConfirmDialog } from "../../shell/components/ConfirmDialog";
import { createSalesReturn } from "../../domain/ipc";
import type { FormulaSearchHit } from "../../domain/types";
import { getSale, saveDraft } from "../api";
import { useAutosave, useDirtyForm, setNavGuardActions } from "../hooks";
import type { ItemSearchHit, PaymentMode, PaymentSplit, Sale, SaleItem } from "../types";
import { computeLineValue } from "../../lib/cartMath";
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
import { useSecurity } from "../../lib/security/state";
import { isModalOpen, useShortcut } from "../../lib/shortcuts";
import { useGlobalShortcuts } from "../../lib/shortcuts/useGlobalShortcuts";
import { getPref } from "../../lib/storage";
import { InvoiceSearchInput } from "./InvoiceSearchInput";
import { autoRefundSplits, netUnitRate, returnableQty, returnBlockReason } from "./refundable";
import { SplitPayment } from "./SplitPayment";
import { clampQty, isDecimalUnit } from "./useSaleDraft";

const DRAFT_KEY = "return";
/** Returns remember their own refund mode, apart from the sale's payment mode. */
const PREF_KEY = "return:lastPaymentMode";

/** One bill line's return: `price` is the refund per unit, in paise. */
type Line = { sale_item_id: number; qty: number; price: number };

/** Older drafts carry `sale_id` on each line instead of at the top. */
interface ReturnDraftData {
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
  const current = prev.find((l) => l.sale_item_id === item.id) ?? { sale_item_id: item.id, qty: 0, price: netUnitRate(item) };
  return [...prev.filter((l) => l.sale_item_id !== item.id), { ...current, ...patch }];
}

function withUnit(qty: number, unit: string) {
  return unit === "pcs" ? String(qty) : `${qty} ${unit}`;
}

export default function ReturnPage() {
  const queryClient = useQueryClient();
  const canOwner = useSecurity((s) => s.session.user?.role === "owner");
  const [entry] = useState(() => {
    const p = new URLSearchParams(window.location.hash.split("?")[1] ?? "");
    return { preLink: Number(p.get("preLink")) || null, restore: p.get("restore") === "1" };
  });
  const [saleId, setSaleId] = useState<number | null>(entry.preLink);
  const [lines, setLines] = useState<Line[]>([]);
  // null: the tenders follow the return total; set once the cashier edits them.
  const [editedSplits, setEditedSplits] = useState<PaymentSplit[] | null>(null);
  const [refundMode] = useState(() => {
    const mode = getPref<PaymentMode>(PREF_KEY, "cash");
    return mode === "balance" ? "cash" : mode;
  });
  const [reason, setReason] = useState("");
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

  const rows = (sale?.items ?? []).map((item) => {
    const avail = returnableQty(item);
    const maxRate = netUnitRate(item);
    const line = lines.find((l) => l.sale_item_id === item.id);
    return { item, avail, maxRate, qty: Math.min(line?.qty ?? 0, avail), price: Math.min(line?.price ?? maxRate, maxRate) };
  });
  const picked = rows.filter((r) => r.qty > 0);
  const total = picked.reduce((sum, r) => sum + computeLineValue(r.qty, r.price, 0), 0);
  const units = Math.round(picked.reduce((sum, r) => sum + r.qty, 0) * 1000) / 1000;
  const allReturned = rows.length > 0 && rows.every((r) => r.avail === 0) && rows.some((r) => r.item.returned_qty > 0);
  const splits = editedSplits ?? (sale ? autoRefundSplits(total, sale, refundMode) : []);
  const assigned = splits.reduce((sum, s) => sum + s.amount, 0);
  const blockReason = sale
    ? returnBlockReason({ total, splits, paid: sale.paid_amount, billTotal: sale.total, pinMissing: !canOwner && ownerPin.trim() === "" })
    : "Pick a bill";

  const draftData = useMemo(
    () => (saleId == null ? null : { sale_id: saleId, lines: lines.filter((l) => l.qty > 0), paymentSplits: editedSplits, reason }),
    [saleId, lines, editedSplits, reason],
  );
  const { draft, status: draftStatus, resetDraft } = useAutosave(DRAFT_KEY, draftData);

  const restored = useRef(false);
  useEffect(() => {
    if (!entry.restore || restored.current || !draft) return;
    restored.current = true;
    try {
      const data = JSON.parse(draft.data_json) as ReturnDraftData;
      setSaleId(data.sale_id ?? data.lines?.find((l) => l.sale_id)?.sale_id ?? null);
      setLines((data.lines ?? []).map((l) => ({ sale_item_id: l.sale_item_id, qty: l.qty, price: l.price })));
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

  const dirty = lines.some((l) => l.qty > 0) || reason.trim() !== "";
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
    if (r.item.item_id == null) continue;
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
    if (dirty) setShowExitModal(true);
    else leave();
  }

  // Save/discard cores shared by the page exit dialog and the app-wide nav guard.
  async function persistReturnDraft() {
    await saveDraft(DRAFT_KEY, JSON.stringify(draftData));
    resetDirty();
  }

  async function discardReturnDraft() {
    resetDirty();
    await resetDraft();
  }

  // ponytail: no dep array — the guard always needs the latest lines closure.
  useEffect(() => {
    setNavGuardActions({ saveDraft: persistReturnDraft, discard: discardReturnDraft });
    return () => setNavGuardActions(null);
  });

  function setLine(item: SaleItem, patch: Partial<Line>) {
    setLines((prev) => upsertLine(prev, item, patch));
  }

  function pickBill(s: Sale) {
    setSaleId(s.id);
    setLines([]);
    setEditedSplits(null);
  }

  function changeBill() {
    setConfirmChange(false);
    setSaleId(null);
    setLines([]);
    setEditedSplits(null);
    setReason("");
    setSaveError(null);
    void resetDraft();
  }

  // A scan only ever adds 1 to a row; it never saves.
  function handleScan(hit: ItemSearchHit | FormulaSearchHit) {
    if (!sale || ("kind" in hit && hit.kind === "formula")) return;
    const matches = rows.filter((r) => r.item.item_id === hit.id);
    if (!matches.some((r) => r.qty < r.avail)) {
      toast.warning(matches.length > 0 ? `No more ${hit.name} left to return on ${sale.no}` : `${hit.name} isn't on ${sale.no}`);
      return;
    }
    // Counted from the latest lines: two barcode scans can land before a re-render.
    setLines((prev) => {
      const qtyOf = (item: SaleItem) => prev.find((l) => l.sale_item_id === item.id)?.qty ?? 0;
      const row = matches.find((r) => qtyOf(r.item) < r.avail);
      return row ? upsertLine(prev, row.item, { qty: Math.min(row.avail, clampQty(row.item.unit_type, qtyOf(row.item) + 1)) }) : prev;
    });
  }

  async function submit() {
    if (busy || blockReason !== null || !sale) return;
    // A rejected amount was never written through: saving it would write the
    // previous amount instead of the one on screen.
    if (hasRejectedMoneyEdit(pageRef.current)) return;
    setBusy(true);
    setSaveError(null);
    try {
      const id = await createSalesReturn({
        sale_id: sale.id,
        lines: picked.map((r) => ({ sale_item_id: r.item.id, qty: r.qty, refund_paise: r.price })),
        payment_modes: splits.filter((s) => s.amount > 0),
        reason: reason.trim() || undefined,
        owner_pin: ownerPin,
      });
      resetDirty();
      void resetDraft();
      void invalidateStockViews(queryClient);
      void invalidateList(queryClient, "cmd_list_sale_returns_paged");
      void invalidateListMetrics(queryClient, "cmd_sale_returns_period_summary");
      // A return lowers its bill's total, which the sales summary shows.
      void invalidateListMetrics(queryClient, "cmd_sales_period_summary");
      void invalidateCustomerViews(queryClient);
      toast.success(`Return saved · ${formatRupeesFromPaise(total)}`);
      setHash(routes.saleReturn(id));
    } catch (e) {
      // Everything stays as it was, so the cashier can fix the cause and save again.
      setSaveError(extractError(e));
    } finally {
      setBusy(false);
    }
  }
  submitRef.current = submit;

  /** F9 / Ctrl+S: commit the amount still being typed, then save it. */
  function saveFromShortcut() {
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
              <p className="flex flex-wrap items-center gap-x-2 gap-y-1 text-sm">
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
              </p>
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
                    acceptFormula={false}
                    allowOutOfStock
                    scope={{ kind: "linked_invoices", itemsByItemId: scopeItems }}
                  />
                  <div className="overflow-x-auto">
                    <table className="w-full text-sm">
                      <thead className="border-b border-border text-left text-xs text-muted-foreground">
                        <tr>
                          <th className="py-2 font-medium">Item</th>
                          <th className="py-2 pl-3 text-right font-medium">Sold</th>
                          <th className="py-2 pl-3 text-right font-medium">Ret'd</th>
                          <th className="py-2 pl-3 text-right font-medium">Avail</th>
                          <th className="py-2 pl-3 font-medium">Return</th>
                          <th className="py-2 pl-3 font-medium">Rate</th>
                          <th className="py-2 pl-3 text-right font-medium">Refund</th>
                        </tr>
                      </thead>
                      <tbody>
                        {rows.map((r) => (
                          <tr
                            key={r.item.id}
                            className={cn("border-b border-border align-middle", r.qty === 0 ? "text-muted-foreground" : "text-foreground")}
                          >
                            <td className="py-2">
                              <div className="font-medium">{r.item.display_name}</div>
                              {r.item.shade_note ? <div className="text-xs text-muted-foreground">shade {r.item.shade_note}</div> : null}
                            </td>
                            <td className="py-2 pl-3 text-right tabular-nums">{withUnit(r.item.qty, r.item.unit_type)}</td>
                            <td className="py-2 pl-3 text-right tabular-nums">{r.item.returned_qty || "—"}</td>
                            <td className="py-2 pl-3 text-right tabular-nums">{r.avail}</td>
                            {r.item.kind === "formula" ? (
                              <td colSpan={3} className="py-2 pl-3 text-xs" title="A tinted (formula) line can't go back to stock">
                                not returnable (formula)
                              </td>
                            ) : (
                              <>
                                <td className="py-2 pl-3">
                                  <QtyInput
                                    value={r.qty}
                                    min={0}
                                    max={r.avail}
                                    step={isDecimalUnit(r.item.unit_type) ? 0.001 : 1}
                                    disabled={r.avail === 0}
                                    ariaLabel={`Return qty for ${r.item.display_name}`}
                                    onChange={(v) =>
                                      setLine(r.item, { qty: v <= 0 ? 0 : Math.min(r.avail, clampQty(r.item.unit_type, v)) })
                                    }
                                  />
                                </td>
                                <td className="py-2 pl-3">
                                  <MoneyInput
                                    className="w-28"
                                    value={r.price}
                                    min={0}
                                    disabled={!canOwner || r.avail === 0}
                                    onChange={(v) => setLine(r.item, { price: Math.min(r.maxRate, Math.max(0, v)) })}
                                  />
                                </td>
                                <td className="py-2 pl-3 text-right">
                                  <MoneyStatic paise={computeLineValue(r.qty, r.price, 0)} />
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
                <MoneyStatic paise={total} className="text-base font-semibold" />
              </div>
              <SplitPayment
                total={total}
                splits={splits}
                onChange={setEditedSplits}
                balanceTenderAvailable={sale.customer_id != null}
                prefKey={PREF_KEY}
              />
              <p className="text-xs text-muted-foreground">
                Paid back at most {formatRupeesFromPaise(sale.paid_amount)} (paid on this bill) · refund at most{" "}
                {formatRupeesFromPaise(sale.total)} (bill total)
                {sale.customer_id != null ? ` · Dues adjusts ${sale.customer_name}'s balance` : null}
              </p>
              {total > 0 && assigned === total ? (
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
              <MoneyStatic paise={total} className="font-semibold" />
            </span>
            <span className="flex items-center gap-1.5">
              <span className="text-muted-foreground">Refund</span>
              <MoneyStatic paise={assigned} className="font-semibold" />
              {total > 0 && assigned === total ? <Check className="size-4 text-success" aria-label="Tenders match" /> : null}
            </span>
            <span className="ml-auto flex flex-wrap items-center gap-3">
              {blockReason ? <span className="text-xs text-muted-foreground">{blockReason}</span> : null}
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
        onSaveDraft={() => {
          setShowExitModal(false);
          void persistReturnDraft().then(leave, (e: unknown) => toast.error(extractError(e)));
        }}
        onDiscard={() => {
          setShowExitModal(false);
          void discardReturnDraft().then(leave);
        }}
        onCancel={() => setShowExitModal(false)}
      />
    </div>
  );
}
