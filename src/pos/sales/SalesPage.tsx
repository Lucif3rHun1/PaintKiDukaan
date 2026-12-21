import { useEffect, useRef, useState } from "react";
import { useQueries, useQuery, useQueryClient } from "@tanstack/react-query";
import { Lock, PackagePlus, Paintbrush, Plus, Printer, Save, Users } from "lucide-react";
import {
  Alert,
  Button,
  Card,
  Field,
  KbdHint,
  MoneyInput,
  MoneyStatic,
  PageHeader,
  Skeleton,
  TabsLegacy,
  UnsavedChangesModal,
} from "../../components/ui";
import { ItemSearchInput, itemToSearchHit } from "@/components/ui/ItemSearchInput";
import { ConfirmDialog } from "../../shell/components/ConfirmDialog";
import { CustomerChip } from "../../domain/customers/CustomerChip";
import { customerOutstanding } from "../../domain/customers/api";
import { CustomerPicker } from "./CustomerPicker";
import { Cart } from "./Cart";
import { PaymentStrip } from "./PaymentStrip";
import { SaleDialogs, useSaleDialogs } from "./SaleDialogs";
import { hasMeaningfulDraftContent, isFlagged, saleBlockReason, useSaleDraft, type SaleKind } from "./useSaleDraft";
import { toast } from "../../lib/feedback/toast";
import { extractError } from "../../lib/extractError";
import {
  invalidateCustomerViews,
  invalidateHeldBills,
  invalidateList,
  invalidateListMetrics,
  invalidateSaleDetails,
  invalidateStockViews,
} from "@/lib/query/invalidateList";
import { takeUiLease, useSecurity } from "../../lib/security/state";
import { InterruptedWriteNotice } from "../../lib/security/appLock";
import type { SaleEditorDialog } from "../../lib/security/idleCheckpoint";
import { isModalOpen, useShortcut } from "../../lib/shortcuts";
import { setNavGuardActions } from "../hooks";
import { useGlobalShortcuts } from "../../lib/shortcuts/useGlobalShortcuts";
import { editSale, getFormula, previewCartTotal } from "../../domain/ipc";
import { getItem } from "../../domain/items/api";
import { hasGroupedProjection } from "../../domain/items/groupedApi";
import { convertHeldToFinal, createSale, getSale, parkSale } from "../api";
import { formatRupeesFromPaise } from "../../lib/money";
import { commitPendingMoneyEdit, hasRejectedMoneyEdit } from "../../lib/moneyEdit";
import { useClaimedWrite } from "../../lib/useClaimedWrite";
import { printSale } from "./printOrDownload";
import { KIND_LABEL } from "./saleStatus";
import type { NewSale, Sale } from "../types";
import { listSaleUnits } from "../../domain/units/api";
import { setHash } from "../../lib/navigate";
import { routes } from "../../lib/routes";
import { withLastQuery } from "../../lib/hooks/useHashQuery";
import { resolveSaleLineRate, saleWireLine, variationQuantity, type SaleCartLine } from "./rates";
import { quantityForms, wholeQuantityError } from "./cartMath";

interface SalesPageProps {
  user: { id: number; name: string; role: "owner" | "cashier" | "stocker" };
  /** Edit an existing FBill instead of starting a new sale. */
  editSaleId?: number;
  /** Resume a held bill: saving consumes it and creates a final bill. */
  heldId?: number;
}

const KIND_TABS = (Object.keys(KIND_LABEL) as SaleKind[]).map((id) => ({ id, label: KIND_LABEL[id] }));

/** Focuses (and selects) the first element matching `selector`; false when there is none. */
function focusFirst(selector: string): boolean {
  const el = document.querySelector<HTMLElement>(selector);
  el?.focus();
  if (el instanceof HTMLInputElement) el.select();
  return el != null;
}

/** Failure only warns: the bill is already saved. */
function printReceipt(sale: Sale) {
  const live = takeUiLease();
  printSale(sale, live).catch((e: unknown) => {
    if (live()) toast.warning(`Receipt not printed: ${extractError(e)}`);
  });
}

export default function SalesPage(props: SalesPageProps) {
  // A different held ID must not inherit the previous cart while it loads.
  return <SaleForm key={props.heldId ?? `edit:${props.editSaleId ?? "new"}`} {...props} />;
}

function SaleForm({ user, editSaleId, heldId }: SalesPageProps) {
  const queryClient = useQueryClient();
  const canOwner = useSecurity((s) => s.session.user?.role === "owner");
  const captureDialog = useRef<(() => SaleEditorDialog | null) | null>(null);
  const draft = useSaleDraft({ editSaleId, heldId, captureDialog: () => captureDialog.current?.() ?? null });
  const claimed = useClaimedWrite(async () => {
    draft.retryEditLoad();
    await Promise.all([invalidateHeldBills(queryClient), invalidateCustomerViews(queryClient), invalidateStockViews(queryClient)]);
  });
  const retainedDialog = draft.memory?.dialog;
  const dialogs = useSaleDialogs(
    retainedDialog && (canOwner || retainedDialog.kind === "customer" && user.role === "cashier") ? retainedDialog : null,
  );
  const {
    kind: draftKind, setKind, customer, setCustomer, lines, billDiscount, setBillDiscount, splits, setSplits,
    validityDays, setValidityDays, walkIn, setWalkIn, ackFlag, setAckFlag,
    lineDiscountTotal, paid, isDirty, resetDirty, editLoad,
  } = draft;
  const editMode = editSaleId != null;
  const resumeMode = heldId != null;
  const kind = resumeMode ? "final" : draftKind;
  const canSaveDraft = !draft.write.blocked && !draft.raw.pending && !editMode && !resumeMode && hasMeaningfulDraftContent(lines);
  const exitHref = editMode ? routes.sale(editSaleId) : resumeMode ? routes.heldBills : withLastQuery(routes.sales);

  const [busy, setBusy] = useState(false);
  const [saveError, setSaveError] = useState<string | null>(null);
  const [lastSaved, setLastSaved] = useState<Sale | null>(null);
  const [showExitModal, setShowExitModal] = useState(false);
  const [pendingTabSwitch, setPendingTabSwitch] = useState<SaleKind | null>(null);
  const [confirmClear, setConfirmClear] = useState(false);
  // Bumped to move focus into the customer picker once it has rendered.
  const [pickerFocus, setPickerFocus] = useState(0);
  // The page owns every amount field: the cart, the bill discount, the tenders.
  const pageRef = useRef<HTMLDivElement>(null);
  // The shortcut commits the pending amount first, so the save has to read the
  // state of the render that commit produced — not the closure it was made in.
  const submitRef = useRef<(print: boolean) => void>(() => {});
  // A pending shortcut save: the amount still being typed is committed, then
  // the bill is saved once the state has settled.
  const [savePending, setSavePending] = useState(false);
  const saveTarget = useRef<string | null>(null);
  // The tender that tracks the total is refilled by SplitPayment's own effect,
  // one render after the total changes. A shortcut saves in the render the
  // amount is committed, so it waits one more render for that refill.
  const [settleTick, setSettleTick] = useState(0);
  const settlingRef = useRef(false);

  const saleUnits = useQuery({ queryKey: ["sale-units"], queryFn: () => listSaleUnits() });
  const activeUnits = (saleUnits.data ?? []).filter((u) => u.is_active);
  const outstanding = useQuery({
    queryKey: ["customer-outstanding", customer?.id],
    queryFn: () => customerOutstanding(customer!.id),
    enabled: customer != null,
  });
  const resumedItemIds = [...new Set([
    ...(draft.memory?.lines.flatMap((line) => line.item_id == null ? [] : [line.item_id]) ?? []),
    ...lines.flatMap((line) => line.item_id != null && (line.sale_item_id != null || line.require_resolved_rate && line.sell_unit_id == null)
      ? [line.item_id] : []),
  ])];
  const resumedFormulaIds = [...new Set(draft.memory?.lines.flatMap((line) => line.formula_id == null ? [] : [line.formula_id]))];
  const restoredItems = useQueries({
    queries: resumedItemIds.map((id) => ({ queryKey: ["idle-resumed-item", id], queryFn: () => getItem(id) })),
  });
  const restoredFormulas = useQueries({
    queries: resumedFormulaIds.map((id) => ({ queryKey: ["idle-resumed-formula", id], queryFn: () => getFormula(id) })),
  });
  const rateItemIds = [...new Set(lines.flatMap((line) =>
    line.item_id == null || (line.sale_item_id != null && line.rate_milli_paise != null) ? [] : [line.item_id]))];
  const rates = useQueries({
    queries: rateItemIds.map((id) => ({
      queryKey: ["sale-line-rate", id, customer?.id ?? null, draft.rateRevision],
      queryFn: () => resolveSaleLineRate(id, customer?.id ?? null),
      enabled: !draft.customerPending,
      retry: false,
      staleTime: 0,
      gcTime: 0,
      refetchOnMount: "always",
    })),
  });
  const lineRates = lines.map((line) => {
    const query = line.item_id == null ? undefined : rates[rateItemIds.indexOf(line.item_id)];
    return !draft.customerPending && query?.isSuccess && !query.isFetching ? query.data : undefined;
  });
  const cartLines = lines.map((line, index): SaleCartLine => {
    const item = line.item_id == null ? null : restoredItems[resumedItemIds.indexOf(line.item_id)]?.data;
    const rate = lineRates[index];
    return {
      ...(item && hasGroupedProjection(item) ? variationQuantity(item) : {}),
      ...line,
      ...(item && { current_qty_at_add: item.current_qty, min_stock_at_add: item.min_stock }),
      ...(rate && { basis_unit_id: rate.basis_unit_id, basis_unit_label: rate.basis_unit_label,
        basis_unit_code: rate.basis_unit_code, measure: rate.measure, has_catalogue_rate: rate.has_catalogue_rate }),
    };
  });

  useEffect(() => {
    if (pickerFocus > 0) document.getElementById("customer-search")?.focus();
  }, [pickerFocus]);

  const customLines = lines.filter((l) => l.item_id === null && l.formula_id === null);
  const customLineNames = customLines.map((l) => l.item_name || "untitled").join(", ");
  const flagged = isFlagged(customer);
  const restoredRecords = [
    ...restoredItems.filter((_, i) => lines.some((line) => line.item_id === resumedItemIds[i])),
    ...restoredFormulas.filter((_, i) => lines.some((line) => line.formula_id === resumedFormulaIds[i])),
  ];
  const missingRecord = restoredRecords.some((record) => record.isError || record.data === null || record.data?.is_active === false);
  const checkingRecords = restoredRecords.some((record) => record.isPending);
  const lineIssues = cartLines.map((line, index) => {
    const qtyError = wholeQuantityError(line, line.qty, line.unit_type);
    if (qtyError) return qtyError;
    if (kind === "final" && line.measure != null && line.sale_item_id == null && line.current_qty_at_add != null) {
      const { basis } = quantityForms(line, line.qty, line.unit_type);
      if (basis > line.current_qty_at_add + 1e-9) return "Insufficient stock for this quantity.";
    }
    const rate = lineRates[index];
    const fixedRate = line.explicit_rate || (line.sale_item_id != null && line.rate_milli_paise != null);
    if (line.editing_rate_basis && line.editing_rate_basis !== (fixedRate ? line.rate_basis : rate?.rate_basis)) {
      return `Enter price for line ${index + 1}.`;
    }
    if (fixedRate) {
      return line.rate_milli_paise === 0 && !canOwner ? "Enter a rate above ₹0." : null;
    }
    if (line.kind === "item" && line.item_id == null) return `Enter price for line ${index + 1}.`;
    if (rate && (!rate.has_catalogue_rate || !rate.rate_milli_paise)) return `Enter price for line ${index + 1}.`;
    return null;
  });
  const rateError = rates.some((rate) => rate.isError);
  const rateLoading = rates.some((rate) => rate.isPending || rate.isFetching);
  const wireLines = lines.map(saleWireLine);
  const previewKey = ["sale-cart-preview", customer?.id ?? null, draft.rateRevision, billDiscount, wireLines] as const;
  const requestIdentity = JSON.stringify(previewKey);
  const latestRequest = useRef(requestIdentity);
  latestRequest.current = requestIdentity;
  const previewEnabled = lines.length > 0 && !draft.customerPending && !editLoad.loading && !editLoad.error
    && !checkingRecords && !missingRecord && !draft.unitIssue && !lineIssues.some(Boolean) && !rateLoading && !rateError;
  const previewQuery = useQuery({
    queryKey: previewKey,
    queryFn: () => previewCartTotal(wireLines, billDiscount, customer?.id ?? null),
    enabled: previewEnabled,
    placeholderData: (previous, query) => query?.queryKey[1] === previewKey[1] && query.queryKey[2] === draft.rateRevision
      ? previous : undefined,
    staleTime: 0,
    retry: false,
    gcTime: 0,
  });
  const preview = previewEnabled && previewQuery.isSuccess && !previewQuery.isPlaceholderData && !previewQuery.isFetching ? previewQuery.data : undefined;
  const previewPending = previewEnabled && !preview && !previewQuery.isError;
  const total = preview?.cart_total_paise ?? 0;
  const tenderTotal = lines.length > 0 ? previewQuery.data?.cart_total_paise ?? total : 0;
  const balance = total - paid;
  const blockReason = draft.customerPending ? "Verify the customer before saving."
    : missingRecord ? "Review items that could not be verified before saving."
    : draft.unitIssue ?? (checkingRecords ? "Checking resumed items…" : null)
    ?? lineIssues.find(Boolean)
    ?? (rateError ? "Couldn't check current rates." : rateLoading ? "Checking current rates…" : null)
    ?? (previewQuery.isError ? extractError(previewQuery.error) : previewPending ? "Checking totals…" : null)
    ?? saleBlockReason({
    kind,
    lines: lines.map((line, index) => ({ ...line, rate_milli_paise: preview?.lines[index]?.rate_milli_paise ?? line.rate_milli_paise })),
    total,
    balance,
    hasCustomer: customer !== null,
    flaggedUnacknowledged: flagged && !ackFlag,
    splits,
    canOwner,
  });
  const canSubmit = !draft.write.blocked && blockReason === null && preview != null;

  const leave = () => setHash(exitHref);
  function requestExit() {
    if (draft.write.active.current) return;
    if (isDirty) setShowExitModal(true);
    else leave();
  }

  function changeCustomer() {
    if (editLoad.loading) return;
    setCustomer(null);
    setWalkIn(false);
    setAckFlag(false);
    setPickerFocus((n) => n + 1);
  }

  async function submit(print: boolean) {
    if (busy || !canSubmit) return;
    // A rejected amount was never written through: saving it would write the
    // previous amount instead of the one on screen.
    if (hasRejectedMoneyEdit(pageRef.current)) return;
    const write = draft.write.begin();
    if (!write) return;
    setBusy(true);
    setSaveError(null);
    const finalSplits = kind === "quotation" ? [] : splits.filter((s) => s.amount > 0);
    const finalPaid = finalSplits.reduce((sum, s) => sum + s.amount, 0);
    try {
      if (editMode) {
        const result = await claimed.run("cmd_edit_sale", editSaleId, {
          sale_id: editSaleId,
          lines: wireLines,
          bill_discount: billDiscount,
          customer_id: customer?.id ?? null,
          paid_amount: finalPaid,
          payment_modes: finalSplits,
        }, editSale);
        if (!result || !write.live()) return;
        toast.success("FBill updated");
        void invalidateList(queryClient, "cmd_list_sales_paged");
        void invalidateListMetrics(queryClient, "cmd_sales_period_summary");
        void invalidateSaleDetails(queryClient);
        void draft.resetDraft();
        resetDirty();
        leave();
        return;
      }
      // Rust supplies the posting date. Midnight must not change an unchanged retry.
      const payload: NewSale = {
        customer_id: customer?.id ?? null,
        kind,
        bill_discount: billDiscount,
        paid_amount: finalPaid,
        payment_modes: finalSplits,
        validity_days: kind === "quotation" ? validityDays : null,
        acknowledge_flag: ackFlag,
        lines: wireLines,
      };
      const id = resumeMode
        ? (await claimed.run("cmd_convert_held_to_final", heldId, { held_id: heldId, sale: { ...payload, kind: "final" } }, convertHeldToFinal))?.value
        : await draft.intent.run(payload, createSale, draft.saveDraftNow);
      if (id == null || !write.live()) return;
      if (resumeMode) void invalidateHeldBills(queryClient);
      // Saved: clear for the next customer and go back to the scanner.
      draft.resetCart();
      if (!resumeMode) void draft.resetDraft();
      resetDirty();
      void invalidateStockViews(queryClient);
      void invalidateListMetrics(queryClient, "cmd_sales_period_summary");
      void invalidateCustomerViews(queryClient);
      if (resumeMode) setHash(routes.newSale);
      focusFirst('[data-shortcut="scan"]');
      const sale = await getSale(id).catch(() => null);
      if (!write.live()) return;
      setLastSaved(sale);
      toast.success({
        message: sale ? `${sale.no} saved · ${formatRupeesFromPaise(sale.total)}` : `${KIND_LABEL[kind]} saved`,
        href: routes.sale(id),
      });
      if (print) {
        if (sale) printReceipt(sale);
        else toast.warning("Receipt not printed: couldn't load the saved bill");
      }
    } catch (e) {
      // The cart stays as it was, so the cashier can fix the cause and save again.
      if (write.live()) setSaveError(extractError(e));
    } finally {
      write.finish();
      if (write.live()) setBusy(false);
    }
  }
  submitRef.current = submit;

  /** Park the cart as a held bill: no tender, the cart clears for the next customer. */
  async function holdBill() {
    if (resumeMode || busy || !preview) return;
    if (hasRejectedMoneyEdit(pageRef.current)) return;
    const write = draft.write.begin();
    if (!write) return;
    setBusy(true);
    setSaveError(null);
    try {
      await draft.intent.run({
        customer_id: customer?.id ?? null,
        kind: "held",
        bill_discount: billDiscount,
        paid_amount: 0,
        payment_modes: [],
        validity_days: null,
        acknowledge_flag: ackFlag,
        lines: wireLines,
      }, parkSale, draft.saveDraftNow);
      if (!write.live()) return;
      void invalidateHeldBills(queryClient);
      draft.resetCart();
      void draft.resetDraft();
      resetDirty();
      toast.success("Bill held");
      focusFirst('[data-shortcut="scan"]');
    } catch (e) {
      if (write.live()) setSaveError(extractError(e));
    } finally {
      write.finish();
      if (write.live()) setBusy(false);
    }
  }

  /** F9 / Ctrl+S: commit the amount still being typed, then save it. */
  function saveFromShortcut() {
    if (draft.write.blocked || draft.write.active.current || busy || draft.unitIssue || draft.customerPending || checkingRecords || editLoad.loading) return;
    commitPendingMoneyEdit(pageRef.current);
    saveTarget.current = latestRequest.current;
    setSavePending(true);
  }

  useEffect(() => {
    if (!savePending) return;
    if (saveTarget.current !== requestIdentity) {
      settlingRef.current = false;
      setSavePending(false);
      return;
    }
    if (previewPending || rateLoading && !rateError) return;
    if (!settlingRef.current) {
      settlingRef.current = true;
      setSettleTick((n) => n + 1);
      return;
    }
    settlingRef.current = false;
    setSavePending(false);
    void submitRef.current(false);
  }, [savePending, settleTick, splits, total, previewPending, rateLoading, rateError, requestIdentity]);

  useShortcut({
    key: "F2",
    allowInInputs: true,
    description: "Scan or search item",
    onMatch: () => focusFirst('[data-shortcut="scan"]'),
  });
  useShortcut({
    key: "F3",
    allowInInputs: true,
    description: "Customer",
    // A chosen customer is only cleared through Change, never by a stray F3.
    onMatch: () => (customer ? focusFirst("#customer-change") : changeCustomer()),
  });
  useShortcut({
    key: "F7",
    allowInInputs: true,
    description: "Payment",
    onMatch: () => focusFirst("[data-payment-amount] input") || focusFirst("[data-payment-modes] button"),
  });
  useShortcut({ key: "F9", allowInInputs: true, description: "Save", onMatch: () => saveFromShortcut() });
  useGlobalShortcuts({ onSave: () => { if (!isModalOpen()) saveFromShortcut(); } });

  function handleKindChange(next: string) {
    const k = next as SaleKind;
    if (draft.write.active.current || resumeMode || k === kind) return;
    // FBill custom lines have no catalogue item, so they can't move to a bill or quotation.
    if (kind === "fbill" && customLines.length > 0) {
      setPendingTabSwitch(k);
      setShowExitModal(true);
      return;
    }
    if (k === "quotation") draft.raw.clear((key) => key.startsWith("tender:"));
    setKind(k);
  }

  function handleSaveDraftAndExit() {
    if (pendingTabSwitch) {
      setShowExitModal(false);
      toast.info(`Removed ${customLines.length} custom line${customLines.length === 1 ? "" : "s"}: ${customLineNames}`);
      draft.dropCustomLines();
      draft.raw.clear();
      setKind(pendingTabSwitch);
      setPendingTabSwitch(null);
      return;
    }
    const live = takeUiLease();
    void persistSaleDraft().then(() => {
      if (!live()) return;
      setShowExitModal(false);
      leave();
    }).catch((e) => { if (live()) toast.error(extractError(e)); });
  }

  function handleDiscardAndExit() {
    setShowExitModal(false);
    if (pendingTabSwitch) {
      draft.clearLines();
      draft.raw.clear();
      setKind(pendingTabSwitch);
      setPendingTabSwitch(null);
      return;
    }
    const live = takeUiLease();
    void discardSaleDraft().then(() => { if (live()) leave(); });
  }

  // The app-wide nav guard runs these same cores for sidebar/hash/quit nav.
  // No save action in edit mode: an FBill being edited is already saved, and
  // the test suite locks that (no Save as Draft, Discard keeps the counter's draft).
  async function persistSaleDraft() {
    if (draft.write.active.current) throw new Error("Wait for the bill to finish saving.");
    const live = takeUiLease();
    await draft.saveDraftNow();
    if (live()) resetDirty();
  }

  async function discardSaleDraft() {
    if (draft.write.active.current) throw new Error("Wait for the bill to finish saving.");
    resetDirty();
    if (!draft.write.blocked) await draft.resetDraft();
  }

  // ponytail: no dep array — the guard always needs the latest cart closure.
  useEffect(() => {
    setNavGuardActions(
      canSaveDraft ? { saveDraft: persistSaleDraft, discard: discardSaleDraft } : { discard: discardSaleDraft },
    );
    return () => setNavGuardActions(null);
  });

  function handleClearAll() {
    if (draft.write.active.current) return;
    setConfirmClear(false);
    draft.resetCart();
    draft.raw.clear();
    void draft.resetDraft();
    resetDirty();
    setSaveError(null);
    focusFirst('[data-shortcut="scan"]');
  }

  const title = editMode ? "Edit FBill" : resumeMode ? "Resume held bill" : `New ${KIND_LABEL[kind]}`;
  const saveLabel = editMode ? "Update FBill" : `Save ${KIND_LABEL[kind].toLowerCase()}`;
  const newOutstanding = outstanding.data ? outstanding.data.outstanding + balance : null;

  return (
    <div ref={pageRef}>
      <PageHeader
        back={{ label: editMode ? "Bill" : resumeMode ? "Held bills" : "Sales", href: exitHref, onBack: requestExit }}
        title={title}
        description={resumeMode ? "Save a final bill to replace this held bill. You can’t hold it again or change the bill type." : undefined}
        titleAddon={
          editMode || resumeMode ? null : (
            <TabsLegacy
              ariaLabel="Sale type"
              value={kind}
              onChange={handleKindChange}
              items={KIND_TABS.map((t) => ({
                ...t,
                icon: kind === "fbill" && customLines.length > 0 && t.id !== kind ? Lock : undefined,
              }))}
            />
          )
        }
        actions={
          <>
            {!editMode && !resumeMode && (
              <Button type="button" variant="ghost" size="sm" onClick={() => setHash(routes.heldBills)}>
                Held bills
              </Button>
            )}
            <Button type="button" variant="secondary" size="sm" icon={PackagePlus} disabled={!canOwner} onClick={() => dialogs.setOpen("item")}>
              Item
            </Button>
            <Button type="button" variant="secondary" size="sm" icon={Paintbrush} disabled={!canOwner} onClick={() => dialogs.setOpen("formula")}>
              Shade
            </Button>
          </>
        }
      />

      <div className="grid gap-4 p-4 xl:grid-cols-[minmax(0,2fr)_minmax(20rem,1fr)]">
        <div className="min-w-0 space-y-4">
          <Card as="section" depth="flat" className="space-y-3 p-4">
            <div className="flex items-center gap-2">
              <h2 className="text-sm font-semibold text-foreground">
                Cart{lines.length > 0 ? ` · ${lines.length} line${lines.length === 1 ? "" : "s"}` : ""}
              </h2>
              <span className="ml-auto flex gap-2">
                {kind === "fbill" ? (
                  <Button type="button" variant="secondary" size="sm" icon={Plus} onClick={draft.addCustomLine}>
                    Custom line
                  </Button>
                ) : null}
                {lines.length > 0 ? (
                  <Button type="button" variant="ghost" size="sm" disabled={busy} onClick={() => setConfirmClear(true)}>
                    Clear all…
                  </Button>
                ) : null}
              </span>
            </div>
            <ItemSearchInput
              onPick={draft.handleItemPick}
              groupedSale
              onCreateItem={canOwner ? () => dialogs.setOpen("item") : undefined}
              display={{ showBrand: true }}
              scanEnabled={!dialogs.anyOpen && !confirmClear && !showExitModal && !busy && !draft.write.blocked && !editLoad.loading}
            />
            {saleUnits.isError && kind === "fbill" ? (
              <Alert variant="warning">
                Couldn't load units for custom lines.{" "}
                <button type="button" className="underline" onClick={() => void saleUnits.refetch()}>
                  Retry
                </button>
              </Alert>
            ) : null}
            {editLoad.loading ? (
              <div className="space-y-2" aria-label="Loading bill">
                {[0, 1, 2].map((i) => (
                  <Skeleton key={i} className="h-10 w-full" />
                ))}
              </div>
            ) : editLoad.error ? (
              <Alert variant="destructive" title="Couldn't load the bill">
                <p>{editLoad.error}</p>
                <div className="mt-2 flex gap-2">
                  <Button type="button" size="sm" variant="secondary" onClick={draft.retryEditLoad}>
                    Retry
                  </Button>
                  <Button type="button" size="sm" variant="ghost" onClick={leave}>
                    {resumeMode ? "Back to held bills" : "Back to bill"}
                  </Button>
                </div>
              </Alert>
            ) : (
              <Cart
                key={draft.rateRevision}
                lines={cartLines}
                kind={kind}
                canOwner={canOwner}
                saleUnits={activeUnits}
                onUpdateLine={draft.updateLine}
                onRemoveLine={(i) => {
                  draft.raw.rekey((key) => {
                    if (!key.startsWith("line:")) return key;
                    const [, index, field] = key.split(":");
                    const row = Number(index);
                    return row === i ? null : row < i ? key : `line:${row - 1}:${field}` as typeof key;
                  });
                  draft.removeLine(i);
                }}
                onQtyChange={draft.handleQtyChange}
                onAmountChange={draft.handleAmountChange}
                onSetLastUsedUnit={draft.setLastUsedUnit}
                moneySlot={draft.raw.slot}
                previewLines={preview?.lines}
                checkingTotals={previewPending || rateLoading && !rateError || checkingRecords}
                rates={lineRates}
                lineIssues={lineIssues}
                onChangeEnteredUnit={(index, unit, id) => draft.changeEnteredUnit(index, unit, id, cartLines[index])}
              />
            )}
          </Card>
        </div>

        <div className="space-y-4 xl:sticky xl:top-4 xl:self-start">
          <Card as="section" depth="flat" className="space-y-3 p-4">
            <div className="flex items-center gap-2">
              <h2 className="text-sm font-semibold text-foreground">Customer</h2>
              <KbdHint keys="F3" />
              {customer || walkIn || draft.customerPending ? (
                <Button id="customer-change" type="button" variant="ghost" size="sm" className="ml-auto" disabled={editLoad.loading} onClick={changeCustomer}>
                  Change
                </Button>
              ) : null}
            </div>
            {draft.customerPending ? (
              draft.customerError ? (
                <Alert variant="warning">
                  {draft.customerError}{" "}
                  <Button type="button" variant="ghost" onClick={draft.retryEditLoad}>Retry</Button>
                </Alert>
              ) : <Skeleton aria-label="Checking customer" className="h-10 w-full" />
            ) : customer ? (
              <CustomerChip customerId={customer.id} name={customer.name} />
            ) : walkIn ? (
              <p className="flex items-center gap-2 text-sm">
                <Users className="size-4 text-muted-foreground" aria-hidden="true" />
                <span className="font-medium text-foreground">Walk-in</span>
                <span className="text-muted-foreground">No customer selected</span>
              </p>
            ) : (
              <CustomerPicker
                id="customer-search"
                onPick={(c) => {
                  setCustomer(c);
                  setAckFlag(false);
                }}
                onWalkIn={() => setWalkIn(true)}
                onCreate={() => dialogs.setOpen("customer")}
              />
            )}
            {flagged ? (
              <Alert variant="warning" title="Flagged customer">
                <p>This customer is flagged. Acknowledge before saving.</p>
                <label className="mt-2 flex items-center gap-2">
                  <input type="checkbox" checked={ackFlag} onChange={(e) => setAckFlag(e.target.checked)} />
                  I have verified the customer and wish to proceed.
                </label>
              </Alert>
            ) : null}
          </Card>

          <Card as="section" depth="raised" className="space-y-3 bg-surface-raised p-4 text-sm">
            <div className="grid grid-cols-[1fr_8rem] items-center gap-3">
              <span className="text-muted-foreground">{lineDiscountTotal > 0 ? "Subtotal after line discounts" : "Subtotal"}</span>
              {preview ? <MoneyStatic paise={preview.cart_subtotal_paise} /> : previewPending || rateLoading
                ? <Skeleton aria-label="Loading subtotal" className="h-5" /> : <span>—</span>}
              {lineDiscountTotal > 0 ? (
                <>
                  <span className="text-muted-foreground">Line discounts</span>
                  <MoneyStatic paise={-lineDiscountTotal} tone="destructive" />
                </>
              ) : null}
              <span className="text-muted-foreground">Bill discount</span>
              <MoneyInput ariaLabel="Bill discount" raw={draft.raw.slot("discount")} value={billDiscount} onChange={(v) => setBillDiscount(Math.max(0, v))} min={0} disabled={!canOwner} zeroLabel="-" />
              <span className="text-base font-semibold text-foreground">Total</span>
              {preview ? <MoneyStatic paise={total} className="text-base font-semibold" /> : previewPending || rateLoading
                ? <Skeleton aria-label="Loading total" className="h-5" /> : <span>—</span>}
            </div>

            {kind === "quotation" ? (
              <Field label="Validity (days)" htmlFor="quotation-validity">
                <input
                  id="quotation-validity"
                  type="number"
                  min={1}
                  step={1}
                  inputMode="numeric"
                  value={validityDays}
                  onChange={(e) => setValidityDays(Math.max(1, Math.round(Number(e.target.value)) || 1))}
                  className="input h-10 w-24 px-3"
                />
              </Field>
            ) : (
              <PaymentStrip total={tenderTotal} splits={splits} onChange={setSplits} paid={paid} balance={tenderTotal - paid} moneySlot={(mode) => draft.raw.slot(`tender:${mode}`)} preserveInitialSplits={draft.memory != null} />
            )}

            {draft.write.blocked && <InterruptedWriteNotice />}
            {rateError && <Alert variant="warning">Couldn't check current rates.{" "}
              <Button type="button" variant="ghost" onClick={() => rates.filter((rate) => rate.isError).forEach((rate) => void rate.refetch())}>Retry</Button>
            </Alert>}
            {previewEnabled && previewQuery.isError && <Alert variant="destructive">Couldn't preview this bill.{" "}
              <Button type="button" variant="ghost" onClick={() => void previewQuery.refetch()}>Retry</Button>
            </Alert>}
            {missingRecord && (
              <Alert variant="warning">
                Some resumed items are unavailable. Remove missing lines or{" "}
                <Button type="button" variant="ghost" onClick={() => restoredRecords.forEach((record) => void record.refetch())}>Retry</Button>
              </Alert>
            )}
            {saveError ? (
              <Alert variant="destructive" title={`${KIND_LABEL[kind]} not saved`} onDismiss={() => setSaveError(null)}>
                {saveError}
              </Alert>
            ) : null}
            <div className="flex flex-wrap gap-2">
              <Button
                type="button"
                size="lg"
                icon={Save}
                shortcut="F9"
                loading={busy}
                disabled={!canSubmit}
                onClick={() => void submit(false)}
              >
                {saveLabel}
              </Button>
              {kind !== "quotation" && !editMode && !resumeMode ? (
                <Button
                  type="button"
                  size="lg"
                  variant="outline"
                  disabled={busy || draft.write.blocked || !preview}
                  onClick={() => void holdBill()}
                >
                  Hold
                </Button>
              ) : null}
              {kind !== "quotation" && !editMode ? (
                <Button
                  type="button"
                  size="lg"
                  variant="secondary"
                  icon={Printer}
                  disabled={busy || !canSubmit}
                  onClick={() => void submit(true)}
                >
                  Save &amp; print
                </Button>
              ) : null}
            </div>
            {blockReason ? (
              <p role="status" className="text-xs text-muted-foreground">{blockReason}</p>
            ) : kind === "final" && balance > 0 ? (
              <p className="text-xs text-warning">
                Will save with {formatRupeesFromPaise(balance)} as balance due
                {newOutstanding !== null ? ` · new outstanding ${formatRupeesFromPaise(newOutstanding)}` : ""}
              </p>
            ) : null}
          </Card>

          {lastSaved ? (
            <Card as="section" depth="flat" className="flex flex-wrap items-center gap-x-3 gap-y-2 p-3 text-sm" aria-label="Last saved">
              <span className="text-muted-foreground">Last saved</span>
              <span className="font-medium text-foreground">{lastSaved.no}</span>
              <MoneyStatic paise={lastSaved.total} className="font-medium" />
              {lastSaved.customer_name ? <span className="text-muted-foreground">{lastSaved.customer_name}</span> : null}
              <span className="ml-auto flex gap-2">
                <Button type="button" variant="ghost" size="sm" icon={Printer} onClick={() => printReceipt(lastSaved)}>
                  Print again
                </Button>
                <Button type="button" variant="secondary" size="sm" onClick={() => setHash(routes.sale(lastSaved.id))}>
                  Open
                </Button>
              </span>
            </Card>
          ) : null}
        </div>
      </div>

      {claimed.dialog}
      <SaleDialogs
        open={dialogs.open}
        restored={dialogs.restored}
        captureDialog={captureDialog}
        onClose={() => dialogs.setOpen(null)}
        role={user.role}
        onCustomerCreated={(c) => {
          setCustomer(c);
          setWalkIn(false);
        }}
        onItemCreated={(item) => draft.handleItemPick(itemToSearchHit(item))}
        onFormulaCreated={draft.addFormulaLine}
      />
      <ConfirmDialog
        open={confirmClear}
        title="Clear the cart?"
        body={`Removes all ${lines.length} line${lines.length === 1 ? "" : "s"}, the customer, the payments and the saved draft.`}
        confirmLabel="Clear all"
        destructive
        onConfirm={handleClearAll}
        onCancel={() => setConfirmClear(false)}
      />
      <UnsavedChangesModal
        open={showExitModal}
        // An FBill being edited is already saved: Update it or Discard the edits.
        onSaveDraft={canSaveDraft || pendingTabSwitch ? handleSaveDraftAndExit : undefined}
        onDiscard={handleDiscardAndExit}
        onCancel={() => {
          setShowExitModal(false);
          setPendingTabSwitch(null);
        }}
        description={
          pendingTabSwitch
            ? `${customLineNames} can't transfer. "Save as Draft" keeps the catalogued items and removes ${customLines.length === 1 ? "it" : "them"}; "Discard" clears the whole cart.`
            : undefined
        }
      />
    </div>
  );
}
