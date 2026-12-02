// The sale cart state machine: lines, discounts, totals, autosave and draft
// restore. Extracted from SalesPage so the money math is testable without
// mounting the page. Money is authoritative in Rust
// (`src-tauri/src/commands/sales/helpers.rs`); the mirror lives in
// `src/lib/cartMath.ts` and is composed here, never reimplemented.
import { useCallback, useEffect, useMemo, useRef, useState } from "react";
import { cartSubtotal, cartTotal, type CartMathLine } from "@/lib/cartMath";
import { useAutosave, useDirtyForm } from "../hooks";
import { getHeldBill, getSale, saveDraft } from "../api";
import { getCustomer } from "../../domain/ipc";
import { toast } from "../../lib/feedback/toast";
import { extractError } from "../../lib/extractError";
import { formatHitName } from "../../domain/items/display";
import type { CartLine, ItemSearchHit, PaymentSplit } from "../types";
import type { Customer, Formula, FormulaSearchHit } from "../../domain/types";

export type SaleKind = "quotation" | "final" | "fbill";

// ---- Unit-aware helpers ----
export function isDecimalUnit(unitType: string): boolean {
  return unitType === "mtr" || unitType === "kg";
}

export function clampQty(unitType: string, raw: number): number {
  if (isDecimalUnit(unitType)) {
    return Math.max(0.001, Math.round(raw * 1000) / 1000);
  }
  return Math.max(1, Math.round(raw));
}

export function hasMeaningfulDraftContent(lines: readonly CartLine[]): boolean {
  return lines.some(
    (l) =>
      l.item_id != null ||
      l.formula_id != null ||
      (l.item_name ?? l.display_name ?? "").trim().length > 0,
  );
}

export function isFlagged(c: Customer | null | undefined): boolean {
  return !!c && (c.is_flagged === true || c.is_active === false);
}

/**
 * Mirror of the server rules `convert_quotation` enforces before it mints a
 * bill (`src-tauri/src/commands/sales/{quotation,helpers}.rs`): the tender may
 * not exceed the total, a walk-in pays in full, and a flagged customer needs
 * an explicit acknowledgement. Used to disable Convert instead of
 * round-tripping a rejection. All amounts are paise.
 */
export function canConvertQuotation(q: {
  total: number;
  paid: number;
  hasCustomer: boolean;
  flagged: boolean;
  acknowledged: boolean;
}): boolean {
  const balance = q.total - q.paid;
  if (balance < 0) return false;
  if (!q.hasCustomer && balance !== 0) return false;
  if (q.flagged && !q.acknowledged) return false;
  return true;
}

function toMathLine(l: CartLine): CartMathLine {
  return {
    qty: l.qty,
    unitPricePaise: l.price,
    lineDiscountPaise: l.line_discount,
  };
}

function formulaLabel(f: { id_code: string; name: string | null }): string {
  return f.name ? `${f.id_code} — ${f.name}` : f.id_code;
}

/**
 * Why Save is disabled, or null when the cart can be saved. Mirrors the
 * server's create/edit rules so the cashier sees the real cause.
 */
export function saleBlockReason(s: {
  kind: SaleKind;
  lines: readonly CartLine[];
  total: number;
  balance: number;
  hasCustomer: boolean;
  flaggedUnacknowledged: boolean;
  splits?: readonly PaymentSplit[];
}): string | null {
  if (s.lines.length === 0) return "Add at least one item";
  if (s.lines.every((l) => l.qty <= 0)) return "Add at least one item with qty above 0";
  if (s.kind === "fbill" && s.lines.some((l) => l.price <= 0)) return "Every FBill line needs a rate above ₹0";
  if (s.total <= 0) return "The total must be above ₹0";
  if (s.flaggedUnacknowledged) return "Acknowledge the flagged customer to save";
  if (s.splits?.some((p) => p.amount <= 0)) return "Set every payment amount above ₹0 or remove it";
  if (s.kind !== "quotation" && !s.hasCustomer && s.balance > 0) return "Walk-in customers must pay in full";
  return null;
}

interface UseSaleDraftOptions {
  /** When set, hydrate the cart from an existing sale (edit mode). */
  editSaleId?: number;
  /** When set, hydrate the cart from a held bill (resume). */
  heldId?: number;
}

export function useSaleDraft({ editSaleId, heldId }: UseSaleDraftOptions) {
  const [kind, setKind] = useState<SaleKind>("final");
  const [customer, setCustomer] = useState<Customer | null>(null);
  const [lines, setLines] = useState<CartLine[]>([]);
  const [billDiscount, setBillDiscount] = useState(0);
  const [splits, setSplits] = useState<PaymentSplit[]>([]);
  const [validityDays, setValidityDays] = useState(7);
  const [walkIn, setWalkIn] = useState(true);
  const [ackFlag, setAckFlag] = useState(false);
  const [lastUsedUnit, setLastUsedUnit] = useState("pcs");

  // ---- Edit mode hydration ----
  const [editLoad, setEditLoad] = useState({ loading: editSaleId != null || heldId != null, error: null as string | null });
  const [editAttempt, setEditAttempt] = useState(0);
  const retryEditLoad = useCallback(() => setEditAttempt((n) => n + 1), []);
  useEffect(() => {
    if (!editSaleId && !heldId) return;
    let cancelled = false;
    setEditLoad({ loading: true, error: null });
    (async () => {
      // A held bill has no payments yet and carries no FBill kind: it resumes as a final bill.
      const source = heldId
        ? await getHeldBill(heldId).then((h) => h && { customer_id: h.customer_id, items: h.lines, bill_discount: h.bill_discount, payment_modes: [] as PaymentSplit[], status: "final" })
        : await getSale(editSaleId!).then((s) => s && { customer_id: s.customer_id, items: s.items, bill_discount: s.bill_discount, payment_modes: (s.payment_modes ?? []) as PaymentSplit[], status: s.status });
      if (!source) throw new Error(`${heldId ? "Held bill" : "Bill"} #${heldId ?? editSaleId} doesn't exist.`);
      // Loaded before the cart shows: saving an FBill whose customer failed to
      // load would silently turn it into a walk-in bill.
      const c = source.customer_id ? await getCustomer(source.customer_id) : null;
      if (cancelled) return;
      setKind(source.status as SaleKind);
      setLines(
        source.items.map((item) => ({
          kind: item.kind as "item" | "formula",
          item_id: item.item_id,
          formula_id: item.formula_id,
          item_name: item.display_name,
          display_name: item.display_name,
          qty: item.qty,
          price: item.price,
          unit_type: item.unit_type,
          line_discount: item.line_discount,
          shade_note: item.shade_note ?? null,
        })),
      );
      setBillDiscount(source.bill_discount);
      setSplits(source.payment_modes);
      if (c) {
        setCustomer(c);
        setWalkIn(false);
      }
      setEditLoad({ loading: false, error: null });
    })().catch((e: unknown) => {
      if (!cancelled) setEditLoad({ loading: false, error: extractError(e) });
    });
    return () => { cancelled = true; };
  }, [editSaleId, heldId, editAttempt]);

  // ---- Autosave ----
  const draftData = useMemo(() => ({
    kind,
    customerId: customer?.id ?? null,
    lines,
    billDiscount,
    splits,
    validityDays,
    ackFlag,
  }), [kind, customer, lines, billDiscount, splits, validityDays, ackFlag]);

  const { isDirty, markDirty, resetDirty } = useDirtyForm();
  // One key for the cart, not one per tab. The draft payload already carries
  // `kind` and restore replays it, so keying on `kind` only meant that
  // switching Bill <-> Quotation re-keyed the autosave while the cart stayed
  // put -- persisting a Bill's cart under the quotation key.
  // An FBill edit or a resumed held bill keeps no draft (nothing restores one) and its own key, so
  // Update, Discard and Save never delete the counter's parked "sale" cart.
  const draftKey = editSaleId != null ? `sale-edit-${editSaleId}` : heldId != null ? `sale-held-${heldId}` : "sale";
  const { draft, loading: draftLoading, status: draftStatus, resetDraft } =
    useAutosave(draftKey, editSaleId != null || heldId != null ? null : draftData);

  const restoringRef = useRef(false);
  useEffect(() => {
    if (restoringRef.current) return;
    if (!draftLoading && draftData.lines.length > 0) markDirty();
  }, [draftData, draftLoading, markDirty]);

  const draftRestored = useRef(false);
  useEffect(() => {
    if (draftRestored.current) return;
    const inHash = window.location.hash;
    if (!inHash.includes("restore=1") || !draft || draftLoading || lines.length > 0) return;
    draftRestored.current = true;
    restoringRef.current = true;
    window.history.replaceState(null, "", window.location.pathname + inHash.split("?")[0]);
    try {
      const data = JSON.parse(draft.data_json);
      if (data.kind) setKind(data.kind);
      if (data.lines) setLines(data.lines);
      if (data.billDiscount != null) setBillDiscount(data.billDiscount);
      if (data.splits) setSplits(data.splits);
      if (data.validityDays != null) setValidityDays(data.validityDays);
      if (data.ackFlag != null) setAckFlag(data.ackFlag);
      if (data.customerId != null) {
        setWalkIn(false);
        getCustomer(data.customerId)
          .then((c) => { if (c) setCustomer(c); })
          .catch(() => { /* customer fetch failed; non-critical on restore */ });
      }
      setTimeout(() => { restoringRef.current = false; }, 0);
    } catch {
      restoringRef.current = false;
      void resetDraft();
    }
  }, [draft, draftLoading]);

  // "New sale" from a customer's page opens `#/sales/new?customer=<id>`.
  useEffect(() => {
    const [path, qs = ""] = window.location.hash.slice(1).split("?");
    const id = Number(new URLSearchParams(qs).get("customer"));
    if (!id) return;
    window.history.replaceState(null, "", `${window.location.pathname}#${path}`);
    getCustomer(id)
      .then((c) => {
        if (c) {
          setCustomer(c);
          setWalkIn(false);
        }
      })
      .catch(() => { /* the cashier can still pick the customer by hand */ });
  }, []);

  useEffect(() => {
    window.dispatchEvent(new CustomEvent("paintkiduakan:page-badge", {
      detail: { status: draftStatus, draft },
    }));
    return () => {
      window.dispatchEvent(new CustomEvent("paintkiduakan:page-badge", {
        detail: { status: "idle", draft: null },
      }));
    };
  }, [draftStatus, draft]);

  /**
   * Write the cart now instead of waiting for the 2 s autosave debounce.
   * "Save as Draft" navigates away, and that unmount cancels the timer — so
   * the button has to write here or it saves nothing.
   */
  const saveDraftNow = useCallback(async () => {
    if (!hasMeaningfulDraftContent(lines)) return;
    try {
      await saveDraft(draftKey, JSON.stringify(draftData));
    } catch (e: unknown) {
      toast.error(extractError(e));
    }
  }, [draftData, draftKey, lines]);

  // ---- Computed totals ----
  const mathLines = useMemo(() => lines.map(toMathLine), [lines]);
  const subtotal = useMemo(() => cartSubtotal(mathLines), [mathLines]);
  const total = useMemo(() => cartTotal(mathLines, billDiscount), [mathLines, billDiscount]);
  const lineDiscountTotal = useMemo(
    () => lines.reduce((s, l) => s + l.line_discount, 0),
    [lines],
  );
  const paid = useMemo(() => splits.reduce((s, p) => s + p.amount, 0), [splits]);
  const balance = total - paid;

  // ---- Per-line mutations ----
  const updateLine = useCallback((index: number, patch: Partial<CartLine>) => {
    setLines((prev) => prev.map((l, i) => (i === index ? { ...l, ...patch } : l)));
  }, []);

  const removeLine = useCallback((index: number) => {
    setLines((prev) => prev.filter((_, i) => i !== index));
  }, []);

  const addCustomLine = useCallback(() => {
    setLines((prev) => [
      ...prev,
      {
        kind: "item" as const,
        item_id: null,
        formula_id: null,
        item_name: "",
        display_name: "",
        qty: 1,
        price: 0,
        unit_type: lastUsedUnit,
        line_discount: 0,
        shade_note: null,
      },
    ]);
  }, [lastUsedUnit]);

  const handleQtyChange = useCallback((index: number, rawQty: number) => {
    setLines((prev) =>
      prev.map((l, i) => (i === index ? { ...l, qty: clampQty(l.unit_type, rawQty) } : l)),
    );
  }, []);

  const handleAmountChange = useCallback((index: number, amountPaise: number) => {
    setLines((prev) =>
      prev.map((l, i) => {
        if (i !== index) return l;
        if (!isDecimalUnit(l.unit_type) || l.price <= 0) return l;
        return { ...l, qty: clampQty(l.unit_type, amountPaise / l.price) };
      }),
    );
  }, []);

  const addFormulaLine = useCallback((f: Formula) => {
    setLines((prev) => [
      ...prev,
      {
        kind: "formula" as const,
        item_id: null,
        formula_id: f.id,
        item_name: formulaLabel(f),
        display_name: formulaLabel(f),
        qty: 1,
        price: f.retail_price_paise,
        unit_type: "pcs",
        line_discount: 0,
        shade_note: null,
      },
    ]);
  }, []);

  // ponytail: uses functional setLines to avoid stale closure on rapid picks
  const handleItemPick = useCallback(
    (hit: ItemSearchHit | FormulaSearchHit) => {
      const isFormula = "kind" in hit && hit.kind === "formula";
      // Q29: an unpriced item (a stocker create saves retail ₹0) can't be picked until the owner prices it.
      // Checked at pick only: save still takes a ₹0 line on a non-FBill bill (older bills, drafts).
      if (!isFormula && hit.retail_price_paise <= 0) {
        toast.warning("No retail price yet: the owner must price this item before it can be sold");
        return;
      }
      if (isFormula && kind === "fbill" && hit.retail_price_paise <= 0) {
        toast.warning("Price must be greater than zero");
        return;
      }
      if (isFormula) {
        const label = formulaLabel(hit);
        setLines((prev) => [
          ...prev,
          {
            kind: "formula" as const,
            item_id: null,
            formula_id: hit.id,
            item_name: label,
            display_name: label,
            qty: 1,
            price: hit.retail_price_paise,
            unit_type: "pcs",
            line_discount: 0,
            shade_note: null,
          },
        ]);
        return;
      }
      const item = hit as ItemSearchHit;
      setLines((prev) => {
        const existing = prev.findIndex(
          (l) => l.kind === "item" && l.item_id === item.id,
        );
        if (existing !== -1) {
          return prev.map((l, i) => (i === existing ? { ...l, qty: l.qty + 1 } : l));
        }
        return [
          ...prev,
          {
            kind: "item" as const,
            item_id: item.id,
            formula_id: null,
            item_name: formatHitName(item),
            display_name: formatHitName(item),
            in_stock_at_add: item.current_qty > 0,
            current_qty_at_add: item.current_qty,
            min_stock_at_add: item.min_stock,
            qty: 1,
            price: item.retail_price_paise,
            unit_type: item.sell_unit || "pcs",
            line_discount: 0,
            shade_note: null,
          },
        ];
      });
    },
    [kind],
  );

  // ---- Bulk resets ----
  /** Esc / post-save: back to an empty walk-in cart, customer cleared. */
  const resetCart = useCallback(() => {
    setCustomer(null);
    setWalkIn(true);
    setLines([]);
    setBillDiscount(0);
    setSplits([]);
    setAckFlag(false);
  }, []);

  /** Tab-switch discard: drop the cart, keep the customer. */
  const clearLines = useCallback(() => {
    setLines([]);
    setSplits([]);
    // The bill discount belongs to the cart it was entered on. Leaving it set
    // carried a discount from a discarded bill onto the next customer's.
    setBillDiscount(0);
  }, []);

  /** Tab-switch save: custom (unlinked) lines can't transfer to a Bill. */
  const dropCustomLines = useCallback(() => {
    setLines((prev) => prev.filter((l) => l.item_id !== null || l.formula_id !== null));
  }, []);

  return {
    // state
    kind, setKind,
    customer, setCustomer,
    lines,
    billDiscount, setBillDiscount,
    splits, setSplits,
    validityDays, setValidityDays,
    walkIn, setWalkIn,
    ackFlag, setAckFlag,
    lastUsedUnit, setLastUsedUnit,
    // totals
    subtotal, lineDiscountTotal, total, paid, balance,
    // line ops
    updateLine, removeLine, addCustomLine, addFormulaLine,
    handleQtyChange, handleAmountChange, handleItemPick,
    resetCart, clearLines, dropCustomLines,
    // draft / dirty
    resetDraft, saveDraftNow,
    editLoad, retryEditLoad,
    isDirty, resetDirty,
  };
}
