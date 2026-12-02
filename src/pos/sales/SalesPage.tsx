import { useEffect, useRef, useState } from "react";
import { useQuery, useQueryClient } from "@tanstack/react-query";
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
import { isFlagged, saleBlockReason, useSaleDraft, type SaleKind } from "./useSaleDraft";
import { toast } from "../../lib/feedback/toast";
import { extractError } from "../../lib/extractError";
import {
  invalidateCustomerViews,
  invalidateList,
  invalidateListMetrics,
  invalidateSaleDetails,
  invalidateStockViews,
} from "@/lib/query/invalidateList";
import { useSecurity } from "../../lib/security/state";
import { isModalOpen, useShortcut } from "../../lib/shortcuts";
import { setNavGuardActions } from "../hooks";
import { useGlobalShortcuts } from "../../lib/shortcuts/useGlobalShortcuts";
import { editSale } from "../../domain/ipc";
import { createSale, deleteHeldBill, getSale, parkSale } from "../api";
import { formatRupeesFromPaise } from "../../lib/money";
import { commitPendingMoneyEdit, hasRejectedMoneyEdit } from "../../lib/moneyEdit";
import { todayLocalYyyymmdd } from "../../lib/date";
import { printSale } from "./printOrDownload";
import { KIND_LABEL } from "./saleStatus";
import type { NewSale, Sale } from "../types";
import { listSaleUnits } from "../../domain/units/api";
import { setHash } from "../../lib/navigate";
import { routes } from "../../lib/routes";
import { withLastQuery } from "../../lib/hooks/useHashQuery";

interface SalesPageProps {
  user: { id: number; name: string; role: "owner" | "cashier" | "stocker" };
  /** Edit an existing FBill instead of starting a new sale. */
  editSaleId?: number;
  /** Resume a held bill: its cart loads here, and saving or holding it again replaces the held bill. */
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
  printSale(sale).catch((e: unknown) => toast.warning(`Receipt not printed: ${extractError(e)}`));
}

export default function SalesPage({ user, editSaleId, heldId }: SalesPageProps) {
  const queryClient = useQueryClient();
  const canOwner = useSecurity((s) => s.session.user?.role === "owner");
  const dialogs = useSaleDialogs();
  const draft = useSaleDraft({ editSaleId, heldId });
  const {
    kind, setKind, customer, setCustomer, lines, billDiscount, setBillDiscount, splits, setSplits,
    validityDays, setValidityDays, walkIn, setWalkIn, ackFlag, setAckFlag,
    subtotal, lineDiscountTotal, total, paid, balance, isDirty, resetDirty, editLoad,
  } = draft;
  const editMode = editSaleId != null;
  const exitHref = editMode ? routes.sale(editSaleId) : heldId != null ? routes.heldBills : withLastQuery(routes.sales);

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

  useEffect(() => {
    if (pickerFocus > 0) document.getElementById("customer-search")?.focus();
  }, [pickerFocus]);

  const customLines = lines.filter((l) => l.item_id === null && l.formula_id === null);
  const customLineNames = customLines.map((l) => l.item_name || "untitled").join(", ");
  const flagged = isFlagged(customer);
  const blockReason = saleBlockReason({
    kind,
    lines,
    total,
    balance,
    hasCustomer: customer !== null,
    flaggedUnacknowledged: flagged && !ackFlag,
    splits,
  });

  const leave = () => setHash(exitHref);
  function requestExit() {
    if (isDirty) setShowExitModal(true);
    else leave();
  }

  function changeCustomer() {
    setCustomer(null);
    setWalkIn(false);
    setAckFlag(false);
    setPickerFocus((n) => n + 1);
  }

  async function submit(print: boolean) {
    if (busy || blockReason) return;
    // A rejected amount was never written through: saving it would write the
    // previous amount instead of the one on screen.
    if (hasRejectedMoneyEdit(pageRef.current)) return;
    setBusy(true);
    setSaveError(null);
    const finalSplits = kind === "quotation" ? [] : splits.filter((s) => s.amount > 0);
    const finalPaid = finalSplits.reduce((sum, s) => sum + s.amount, 0);
    try {
      if (editMode) {
        await editSale({
          sale_id: editSaleId,
          lines: lines.map((l) => ({
            kind: l.kind,
            item_id: l.item_id,
            formula_id: l.formula_id,
            display_name: l.item_name ?? null,
            qty: l.qty,
            price: l.price,
            unit_type: l.unit_type,
            line_discount: l.line_discount,
            shade_note: l.shade_note ?? null,
          })),
          bill_discount: billDiscount,
          customer_id: customer?.id ?? null,
          paid_amount: finalPaid,
          payment_modes: finalSplits,
        });
        toast.success("FBill updated");
        void invalidateList(queryClient, "cmd_list_sales_paged");
        void invalidateListMetrics(queryClient, "cmd_sales_period_summary");
        void invalidateSaleDetails(queryClient);
        void draft.resetDraft();
        resetDirty();
        leave();
        return;
      }
      const payload: NewSale = {
        customer_id: customer?.id ?? null,
        kind,
        date: todayLocalYyyymmdd(),
        bill_discount: billDiscount,
        paid_amount: finalPaid,
        payment_modes: finalSplits,
        validity_days: kind === "quotation" ? validityDays : null,
        acknowledge_flag: ackFlag,
        lines,
      };
      const id = await createSale(payload);
      if (heldId != null) await releaseHeld(heldId);
      // Saved: clear for the next customer and go back to the scanner.
      draft.resetCart();
      void draft.resetDraft();
      resetDirty();
      void invalidateStockViews(queryClient);
      void invalidateListMetrics(queryClient, "cmd_sales_period_summary");
      void invalidateCustomerViews(queryClient);
      if (heldId != null) setHash(routes.newSale);
      focusFirst('[data-shortcut="scan"]');
      const sale = await getSale(id).catch(() => null);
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
      setSaveError(extractError(e));
    } finally {
      setBusy(false);
    }
  }
  submitRef.current = submit;

  /** A resumed held bill is replaced once its new sale or hold is saved. A failed delete leaves a duplicate to clear. */
  async function releaseHeld(id: number) {
    await deleteHeldBill(id).catch(() => toast.warning("Saved, but the held bill is still listed. Delete it under Held bills."));
  }

  /** Park the cart as a held bill: no tender, the cart clears for the next customer. */
  async function holdBill() {
    if (busy || lines.length === 0) return;
    if (hasRejectedMoneyEdit(pageRef.current)) return;
    setBusy(true);
    setSaveError(null);
    try {
      await parkSale({
        customer_id: customer?.id ?? null,
        kind: "held",
        date: todayLocalYyyymmdd(),
        bill_discount: billDiscount,
        paid_amount: 0,
        payment_modes: [],
        validity_days: null,
        acknowledge_flag: ackFlag,
        lines,
      });
      if (heldId != null) await releaseHeld(heldId);
      draft.resetCart();
      void draft.resetDraft();
      resetDirty();
      toast.success("Bill held");
      if (heldId != null) setHash(routes.newSale);
      focusFirst('[data-shortcut="scan"]');
    } catch (e) {
      setSaveError(extractError(e));
    } finally {
      setBusy(false);
    }
  }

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
    void submitRef.current(false);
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
    if (k === kind) return;
    // FBill custom lines have no catalogue item, so they can't move to a bill or quotation.
    if (kind === "fbill" && customLines.length > 0) {
      setPendingTabSwitch(k);
      setShowExitModal(true);
      return;
    }
    setKind(k);
  }

  function handleSaveDraftAndExit() {
    setShowExitModal(false);
    if (pendingTabSwitch) {
      toast.info(`Removed ${customLines.length} custom line${customLines.length === 1 ? "" : "s"}: ${customLineNames}`);
      draft.dropCustomLines();
      setKind(pendingTabSwitch);
      setPendingTabSwitch(null);
      return;
    }
    void persistSaleDraft().then(leave);
  }

  function handleDiscardAndExit() {
    setShowExitModal(false);
    if (pendingTabSwitch) {
      draft.clearLines();
      setKind(pendingTabSwitch);
      setPendingTabSwitch(null);
      return;
    }
    void discardSaleDraft().then(leave);
  }

  // The app-wide nav guard runs these same cores for sidebar/hash/quit nav.
  // No save action in edit mode: an FBill being edited is already saved, and
  // the test suite locks that (no Save as Draft, Discard keeps the counter's draft).
  async function persistSaleDraft() {
    resetDirty();
    await draft.saveDraftNow();
  }

  async function discardSaleDraft() {
    resetDirty();
    await draft.resetDraft();
  }

  // ponytail: no dep array — the guard always needs the latest cart closure.
  useEffect(() => {
    setNavGuardActions(
      editMode ? { discard: discardSaleDraft } : { saveDraft: persistSaleDraft, discard: discardSaleDraft },
    );
    return () => setNavGuardActions(null);
  });

  function handleClearAll() {
    setConfirmClear(false);
    draft.resetCart();
    void draft.resetDraft();
    resetDirty();
    setSaveError(null);
    focusFirst('[data-shortcut="scan"]');
  }

  const title = editMode ? "Edit FBill" : `New ${KIND_LABEL[kind]}`;
  const saveLabel = editMode ? "Update FBill" : `Save ${KIND_LABEL[kind].toLowerCase()}`;
  const newOutstanding = outstanding.data ? outstanding.data.outstanding + balance : null;

  return (
    <div ref={pageRef}>
      <PageHeader
        back={{ label: editMode ? "Bill" : "Sales", href: exitHref, onBack: requestExit }}
        title={title}
        titleAddon={
          editMode ? null : (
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
            {!editMode && (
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
                  <Button type="button" variant="ghost" size="sm" onClick={() => setConfirmClear(true)}>
                    Clear all…
                  </Button>
                ) : null}
              </span>
            </div>
            <ItemSearchInput
              onPick={draft.handleItemPick}
              onCreateItem={canOwner ? () => dialogs.setOpen("item") : undefined}
              requirePrice
              display={{ showBrand: true }}
              scanEnabled={!dialogs.anyOpen}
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
                    Back to bill
                  </Button>
                </div>
              </Alert>
            ) : (
              <Cart
                lines={lines}
                kind={kind}
                canOwner={canOwner}
                saleUnits={activeUnits}
                onUpdateLine={draft.updateLine}
                onRemoveLine={draft.removeLine}
                onQtyChange={draft.handleQtyChange}
                onAmountChange={draft.handleAmountChange}
                onSetLastUsedUnit={draft.setLastUsedUnit}
              />
            )}
          </Card>
        </div>

        <div className="space-y-4 xl:sticky xl:top-4 xl:self-start">
          <Card as="section" depth="flat" className="space-y-3 p-4">
            <div className="flex items-center gap-2">
              <h2 className="text-sm font-semibold text-foreground">Customer</h2>
              <KbdHint keys="F3" />
              {customer || walkIn ? (
                <Button id="customer-change" type="button" variant="ghost" size="sm" className="ml-auto" onClick={changeCustomer}>
                  Change
                </Button>
              ) : null}
            </div>
            {customer ? (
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
              <span className="text-muted-foreground">Subtotal</span>
              <MoneyStatic paise={subtotal} />
              {lineDiscountTotal > 0 ? (
                <>
                  <span className="text-muted-foreground">Line discounts</span>
                  <MoneyStatic paise={-lineDiscountTotal} tone="destructive" />
                </>
              ) : null}
              <span className="text-muted-foreground">Bill discount</span>
              <MoneyInput value={billDiscount} onChange={(v) => setBillDiscount(Math.max(0, v))} min={0} disabled={!canOwner} zeroLabel="-" />
              <span className="text-base font-semibold text-foreground">Total</span>
              <MoneyStatic paise={total} className="text-base font-semibold" />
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
              <PaymentStrip total={total} splits={splits} onChange={setSplits} paid={paid} balance={balance} />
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
                disabled={blockReason !== null}
                onClick={() => void submit(false)}
              >
                {saveLabel}
              </Button>
              {kind !== "quotation" && !editMode ? (
                <Button
                  type="button"
                  size="lg"
                  variant="outline"
                  disabled={busy || lines.length === 0}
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
                  disabled={busy || blockReason !== null}
                  onClick={() => void submit(true)}
                >
                  Save &amp; print
                </Button>
              ) : null}
            </div>
            {blockReason ? (
              <p className="text-xs text-muted-foreground">{blockReason}</p>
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

      <SaleDialogs
        open={dialogs.open}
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
        onSaveDraft={editMode ? undefined : handleSaveDraftAndExit}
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
