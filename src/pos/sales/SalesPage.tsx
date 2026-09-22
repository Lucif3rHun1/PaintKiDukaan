// Production sales page — quotation vs final bill, customer picker, item
// search + cart, split payments, recent sales, role-gated pricing.
// The cart state machine lives in `useSaleDraft`; the create-on-the-fly
// dialogs live in `SaleDialogs`. This file is layout + save/print wiring.
import { useCallback, useEffect, useRef, useState, type FormEvent } from "react";
import {
  ArrowLeft,
  Lock,
  PackagePlus,
  Paintbrush,
  Printer,
  Save,
  Users,
  X,
} from "lucide-react";
import {
  Alert,
  Badge,
  Button,
  Card,
  EmptyState,
  InlineDialog,
  Money,
  MoneyInput,
  MoneyStatic,
  Skeleton,
  cn,
} from "../../components/ui";
import { UnsavedChangesModal } from "../../components/ui/UnsavedChangesModal";
import { CustomerAutocomplete } from "./CustomerAutocomplete";
import { ItemSearchInput } from "@/components/ui/ItemSearchInput";
import { Cart } from "./Cart";
import { PaymentStrip } from "./PaymentStrip";
import { SaleDialogs, useSaleDialogs } from "./SaleDialogs";
import { canConvertQuotation, useSaleDraft, type SaleKind } from "./useSaleDraft";
import { toast } from "../../lib/feedback/toast";
import { extractError } from "../../lib/extractError";
import { saleStatus } from "./saleStatus";
import { useQueryClient } from "@tanstack/react-query";
import { invalidateList, invalidateListMetrics, invalidateStockViews } from "@/lib/query/invalidateList";
import { useSecurity } from "../../lib/security/state";
import { useFormShortcuts } from "../../lib/shortcuts/useFormShortcuts";
import { useFocusShortcut } from "../../lib/shortcuts/useFocusShortcut";
import { toTitleCase } from "../../lib/format/titleCase";
import { useGlobalShortcuts } from "../../lib/shortcuts/useGlobalShortcuts";
import { editSale, getCustomer } from "../../domain/ipc";
import {
  convertQuotation,
  createSale,
  deleteDraft,
  getSale,
  listSales,
} from "../api";
import { PageBadgeCtx } from "../hooks";
import { formatRupeesFromPaise } from "../../lib/money";
import { formatDateForDisplay, todayLocalYyyymmdd } from "../../lib/date";
import { ipc } from "../../shell/lib/ipc";
import {
  printSaleReceipt,
  type ReceiptPrintSettings,
} from "./printReceipt";
import { loadString } from "../../shell/routes/settings/components/SettingsFields";
import type { NewSale, PaymentSplit, Sale } from "../types";
import type { Customer, SaleUnit } from "../../domain/types";
import { listSaleUnits } from "../../domain/units/api";
import { setHash } from "../../lib/navigate";

interface Props {
  user: { id: number; name: string; role: "owner" | "cashier" | "stocker" };
  onExit: () => void;
  editSaleId?: number;
}

function isFlagged(c: Customer | null): boolean {
  return !!c && (c.is_flagged === true || c.is_active === false);
}

export default function SalesPage({ user, onExit, editSaleId }: Props) {
  // ponytail: selector avoids re-render on unrelated session/phase changes
  const canOwner = useSecurity((s) => s.session.user?.role === "owner");
  const queryClient = useQueryClient();

  const draft = useSaleDraft({ editSaleId, onLoadFailed: onExit });
  const {
    kind, setKind,
    customer, setCustomer,
    lines,
    billDiscount, setBillDiscount,
    splits, setSplits,
    validityDays, setValidityDays,
    walkIn, setWalkIn,
    ackFlag, setAckFlag,
    subtotal, lineDiscountTotal, total, paid, balance,
    isDirty, resetDirty, resetDraft,
  } = draft;

  const dialogs = useSaleDialogs();

  const [recent, setRecent] = useState<Sale[]>([]);
  const [loadingRecent, setLoadingRecent] = useState(false);
  const shouldPrintAfterSaveRef = useRef(false);
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState<string | null>(null);
  const [saleUnits, setSaleUnits] = useState<SaleUnit[]>([]);

  // Convert-to-invoice confirm. The tender is chosen here, not assumed:
  // hardcoding a full cash payment put money in the drawer report that was
  // never taken.
  const [convertSale, setConvertSale] = useState<Sale | null>(null);
  const [convertSplits, setConvertSplits] = useState<PaymentSplit[]>([]);
  const [convertCustomer, setConvertCustomer] = useState<Customer | null>(null);
  const [convertAck, setConvertAck] = useState(false);

  const [showExitModal, setShowExitModal] = useState(false);
  const [pendingExit, setPendingExit] = useState<(() => void) | null>(null);
  const [pendingTabSwitch, setPendingTabSwitch] = useState<SaleKind | null>(null);
  const editMode = editSaleId != null;

  const clearDraft = useCallback(() => {
    setError(null);
    if (lines.length === 0) return;
    // Esc used to wipe a loaded cart outright, and it fires from any button.
    // Route it through the same confirm the Back button uses.
    setPendingExit(() => draft.resetCart);
    setShowExitModal(true);
  }, [lines.length, draft.resetCart]);

  // ---- Shortcuts ----
  // Form already has native <form onSubmit>, so Enter is handled by the browser —
  // we only wire F9 (save) and Esc (clear draft) here.
  useFormShortcuts({
    onSubmit: () => handleSubmit({ preventDefault: () => {} } as FormEvent),
    onCancel: clearDraft,
    submitOnEnter: false,
  });
  useFocusShortcut({
    key: "F2",
    selector: '[data-shortcut="scan"]',
    description: "Focus scan input",
  });
  useGlobalShortcuts({
    onSave: () => handleSubmit({ preventDefault: () => {} } as FormEvent),
  });

  // ---- Sale units (for FBill custom lines) ----
  useEffect(() => {
    listSaleUnits()
      .then((rows) => setSaleUnits(rows.filter((u) => u.is_active)))
      .catch(() => setSaleUnits([]));
  }, []);

  const customLines = lines.filter((l) => l.item_id === null && l.formula_id === null);
  const customLineNames = customLines
    .map((l) => (l.item_name ?? "").trim() || "untitled")
    .join(", ");

  const convertPaid = convertSplits.reduce((sum, p) => sum + p.amount, 0);
  const convertBalance = (convertSale?.total ?? 0) - convertPaid;
  const canConvert =
    convertSale !== null &&
    canConvertQuotation({
      total: convertSale.total,
      paid: convertPaid,
      hasCustomer: convertSale.customer_id !== null,
      flagged: isFlagged(convertCustomer),
      acknowledged: convertAck,
    });

  // ---- Save sale / quotation ----
  const walkInUnpaid = kind !== "quotation" && customer === null && balance > 0;
  const canSave =
    lines.length > 0 &&
    !lines.every((l) => l.qty <= 0) &&
    !(isFlagged(customer) && !ackFlag) &&
    // Walk-in final bills must be paid in full — no credit allowed.
    !walkInUnpaid &&
    // FBill lines must have a positive price.
    !(kind === "fbill" && lines.some((l) => l.price <= 0)) &&
    // Bill total must be positive.
    total > 0;

  function handleSubmit(event: FormEvent) {
    event.preventDefault();
    if (!canSave || busy) return;
    setBusy(true);
    setError(null);
    const finalSplits =
      kind === "quotation" ? [] : splits.filter((s) => s.amount > 0);
    const finalPaid =
      kind === "quotation" ? 0 : finalSplits.reduce((sum, s) => sum + s.amount, 0);

    if (editMode && editSaleId) {
      editSale({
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
      })
        .then(() => {
          toast.success("FBill updated");
          void invalidateList(queryClient, "cmd_list_sales_paged");
          void invalidateListMetrics(queryClient, "cmd_sales_period_summary");
          resetDraft();
          resetDirty();
          onExit();
        })
        .catch((e: unknown) => {
          setError(extractError(e));
        })
        .finally(() => setBusy(false));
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
    toast
      .promise(createSale(payload), {
        loading: kind === "final" ? "Saving bill…" : kind === "fbill" ? "Saving FBill…" : "Saving quotation…",
        success: (id) => {
          draft.resetCart();
          void refreshRecent();
          void invalidateStockViews(queryClient);
          void invalidateList(queryClient, "cmd_list_sales_paged");
          void invalidateListMetrics(queryClient, "cmd_sales_period_summary");
          void resetDraft();
          resetDirty();
          if (shouldPrintAfterSaveRef.current) {
            shouldPrintAfterSaveRef.current = false;
            void tryPrintReceipt(id);
          }
          // Stay on the page — the cashier's next customer is already waiting.
          // The toast carries a link to the saved bill instead of navigating.
          return {
            message:
              kind === "final"
                ? `Bill #${id} saved`
                : kind === "fbill"
                  ? `FBill #${id} saved`
                  : `Quotation #${id} saved`,
            href: `#/sales/${id}`,
          };
        },
        error: (e: unknown) => extractError(e),
      })
      .catch(() => {
        /* toast already surfaces */
      })
      .finally(() => setBusy(false));
  }

  function handleSaveAndPrint() {
    if (!canSave || busy) return;
    shouldPrintAfterSaveRef.current = true;
    handleSubmit({ preventDefault() {} } as FormEvent);
  }

  /**
   * Build receipt settings from persisted shop info + default receipt printer,
   * then route through `printSaleReceipt` (Windows thermal ESC/POS or PDF).
   *
   * Failures are warnings, not errors — the sale is already saved.
   */
  async function tryPrintReceipt(saleId: number) {
    try {
      const [shopName, shopAddress, shopPhone, shopGstin, printer] =
        await Promise.all([
          loadString(ipc.getSetting, "shop_name", ""),
          loadString(ipc.getSetting, "address", ""),
          loadString(ipc.getSetting, "phone", ""),
          loadString(ipc.getSetting, "gstin", ""),
          ipc.getDefaultPrinter("receipt").catch(() => null),
        ]);
      const sale = await getSale(saleId);
      if (!sale) return;
      const settings: ReceiptPrintSettings = {
        receiptPrinter: printer?.name ?? null,
        receiptPaperSize: printer?.paper_size ?? null,
        receiptHeader: null,
        receiptFooter: null,
        receiptTerms: null,
        shopName: shopName || "PaintKiDukaan",
        shopAddress: shopAddress || undefined,
        shopPhone: shopPhone || undefined,
        shopGstin: shopGstin || undefined,
      };
      const result = await printSaleReceipt(sale, settings);
      if (result.destination === "pdf" && result.devPdfPath) {
        toast.success(`Receipt PDF saved: ${result.devPdfPath}`);
      } else if (result.destination === "thermal") {
        toast.success(`Receipt sent to ${printer?.name ?? "thermal printer"}`);
      }
    } catch (e: unknown) {
      toast.warning(`Receipt not printed: ${extractError(e)}`);
    }
  }

  // ---- Convert quotation ----
  function openConvert(sale: Sale) {
    if (sale.status !== "quotation") return;
    setConvertSale(sale);
    setConvertSplits([{ mode: "cash", amount: sale.total }]);
    setConvertAck(false);
    setConvertCustomer(null);
    if (sale.customer_id) {
      getCustomer(sale.customer_id)
        .then((c) => setConvertCustomer(c))
        // Flag state unknown — leaving `convertAck` false makes the server
        // guard reject a flagged customer rather than wave one through.
        .catch(() => { /* non-critical */ });
    }
  }

  function confirmConvert() {
    const sale = convertSale;
    if (!sale || !canConvert || busy) return;
    const modes = convertSplits.filter((s) => s.amount > 0);
    setBusy(true);
    convertQuotation({
      quotation_id: sale.id,
      paid_amount: modes.reduce((sum, p) => sum + p.amount, 0),
      payment_modes: modes,
      acknowledge_flag: convertAck,
    })
      .then((newId) => {
        setConvertSale(null);
        toast.success(`Quotation ${sale.no} → Bill #${newId}`);
        void refreshRecent();
        // Converting deducts stock and mints a bill — same invalidations the
        // create path runs, not just the dashboard.
        void invalidateStockViews(queryClient);
        void invalidateList(queryClient, "cmd_list_sales_paged");
        void invalidateListMetrics(queryClient, "cmd_sales_period_summary");
      })
      .catch((e: unknown) => toast.error(extractError(e)))
      .finally(() => setBusy(false));
  }

  // ---- Recent sales ----
  const refreshRecent = useCallback(() => {
    setLoadingRecent(true);
    listSales(undefined, undefined, 10)
      .then((d) => setRecent(d ?? []))
      .catch((e: unknown) => setError(extractError(e)))
      .finally(() => setLoadingRecent(false));
  }, []);

  useEffect(() => {
    refreshRecent();
  }, [refreshRecent]);

  function handleSaveDraftAndExit() {
    resetDirty();
    setShowExitModal(false);
    if (pendingTabSwitch) {
      // Custom lines have no catalogue row to carry across. Say which ones
      // went — this used to drop real money off the bill in silence.
      if (customLines.length > 0) {
        toast.info(
          `Removed ${customLines.length} custom ${customLines.length === 1 ? "line" : "lines"}: ${customLineNames}`,
        );
      }
      draft.dropCustomLines();
      setKind(pendingTabSwitch);
      setPendingTabSwitch(null);
      return;
    }
    const exit = pendingExit ?? onExit;
    setPendingExit(null);
    // The 2 s autosave debounce is cancelled by the unmount `exit()` causes,
    // so the draft has to be written here or this button saves nothing.
    void draft.saveDraftNow().then(exit);
  }

  function handleDiscardAndExit() {
    resetDirty();
    setShowExitModal(false);
    if (pendingTabSwitch) {
      draft.clearLines();
      setKind(pendingTabSwitch);
      setPendingTabSwitch(null);
      return;
    }
    const exit = pendingExit ?? onExit;
    setPendingExit(null);
    void deleteDraft(`sale-${kind}`);
    setValidityDays(7);
    exit();
  }

  function handleCancelExit() {
    setShowExitModal(false);
    setPendingExit(null);
    setPendingTabSwitch(null);
  }

  // ---- Render ----
  return (
    <PageBadgeCtx.Provider value={{ status: draft.draftStatus, draft: draft.draft }}>
    <div className="space-y-4">
      {/* Header */}
      <div className="flex flex-wrap items-center gap-3">
        <Button
          type="button"
          variant="ghost"
          size="sm"
          icon={ArrowLeft}
          onClick={() => {
            if (isDirty) {
              setPendingExit(() => onExit);
              setShowExitModal(true);
            } else {
              onExit();
            }
          }}
        >
          Back to sales
        </Button>
        <div className="flex items-center gap-2">
          <h1 className="text-lg font-semibold text-foreground">
            {editMode ? "Edit FBill" : kind === "final" ? "New Bill" : kind === "fbill" ? "New FBill" : "New Quotation"}
          </h1>
        </div>
        <div className="inline-flex rounded-md border border-border bg-card p-0.5 text-sm">
          {(["final", "fbill", "quotation"] as const).map((k) => {
            const hasCustomLines = kind === "fbill" && customLines.length > 0;
            const isGuarded = hasCustomLines && k !== kind;
            return (
              <button
                key={k}
                type="button"
                onClick={() => {
                  if (isGuarded) {
                    setPendingTabSwitch(k);
                    setShowExitModal(true);
                    return;
                  }
                  setKind(k);
                }}
                disabled={editMode}
                aria-pressed={kind === k}
                className={cn(
                  "rounded px-3 py-1 font-medium outline-none transition-colors focus-visible:ring-2 focus-visible:ring-ring focus-visible:ring-offset-2 focus-visible:ring-offset-card",
                  kind === k
                    ? "bg-primary text-primary-foreground"
                    : "text-muted-foreground hover:text-foreground",
                  editMode && "cursor-not-allowed opacity-50",
                )}
              >
                {k === "final" ? "Bill" : k === "fbill" ? "FBill" : "Quotation"}
                {isGuarded ? (
                  <Lock className="ml-1 size-3.5" aria-label="Custom lines must be resolved before switching" />
                ) : null}
              </button>
            );
          })}
        </div>
        <div className="ml-auto flex items-center gap-2">
          <Button
            type="button"
            variant="secondary"
            size="sm"
            icon={PackagePlus}
            onClick={() => dialogs.setOpen("item")}
            disabled={!canOwner}
            title="New item"
          >
            Item
          </Button>
          <Button
            type="button"
            variant="secondary"
            size="sm"
            icon={Paintbrush}
            onClick={() => dialogs.setOpen("formula")}
            disabled={!canOwner}
            title="New formula"
          >
            Shade
          </Button>
        </div>
      </div>

      {error ? (
        <Alert title="Could not load" onDismiss={() => setError(null)}>
          {error}
        </Alert>
      ) : null}

      <form onSubmit={handleSubmit} className="space-y-4">
        <div className="grid gap-4 lg:grid-cols-3">
          {/* Left + middle: customer + cart */}
          <div className="lg:col-span-2 space-y-4">
            <Card depth="flat">
              <Card.Header>
                <h2 className="text-sm font-semibold text-foreground">Customer</h2>
                <p className="mt-0.5 text-xs text-muted-foreground">
                  Walk-in customers are allowed for final bills.
                </p>
              </Card.Header>
              <Card.Body className="space-y-2">
                {customer ? (
                  <div className="flex items-center justify-between gap-3 rounded-md border border-border bg-muted px-3 py-2">
                    <div className="min-w-0 flex-1">
                      <div className="flex flex-wrap items-center gap-1.5 truncate text-sm font-medium text-foreground">
                        <span className="truncate">{toTitleCase(customer.name)}</span>
                        {!customer.is_active ? (
                          <Badge variant="danger" size="sm">Inactive</Badge>
                        ) : null}
                        {customer.is_flagged ? (
                          <Badge variant="warning" size="sm">Flagged</Badge>
                        ) : null}
                      </div>
                      {customer.phone ? (
                        <div className="truncate text-xs text-muted-foreground">{customer.phone}</div>
                      ) : null}
                    </div>
                    <Button
                      type="button"
                      variant="ghost"
                      size="sm"
                      icon={X}
                      onClick={() => {
                        setCustomer(null);
                        setWalkIn(false);
                        setAckFlag(false);
                      }}
                      title="Change customer"
                    >
                      Change
                    </Button>
                  </div>
                ) : walkIn ? (
                  <div className="flex items-center justify-between gap-3 rounded-md border border-border bg-muted px-3 py-2">
                    <div className="min-w-0 flex-1">
                      <div className="flex items-center gap-1.5 text-sm font-medium text-foreground">
                        <Users className="h-4 w-4 text-muted-foreground" aria-hidden="true" />
                        <span>Walk-in</span>
                      </div>
                      <div className="text-xs text-muted-foreground">No customer selected</div>
                    </div>
                    <Button
                      type="button"
                      variant="ghost"
                      size="sm"
                      icon={X}
                      onClick={() => {
                        setWalkIn(false);
                      }}
                      title="Change customer"
                    >
                      Change
                    </Button>
                  </div>
                ) : (
                  <CustomerAutocomplete
                    selectedId={null}
                    selectedCustomer={null}
                    onChange={(_id, c) => setCustomer(c)}
                    onWalkIn={() => setWalkIn(true)}
                    onCreate={() => dialogs.setOpen("customer")}
                    display={{ showBalance: true, showType: true }}
                  />
                )}
                {isFlagged(customer) ? (
                  <Alert title="Flagged customer">
                    This customer is flagged. Acknowledge before saving.
                    <label className="mt-2 flex items-center gap-2 text-sm">
                      <input
                        type="checkbox"
                        checked={ackFlag}
                        onChange={(e) => setAckFlag(e.target.checked)}
                      />
                      I have verified the customer and wish to proceed.
                    </label>
                  </Alert>
                ) : null}
              </Card.Body>
            </Card>

            <Card depth="flat">
              <Card.Header className="flex items-center justify-between">
                <h2 className="text-sm font-semibold text-foreground">Cart</h2>
                <span className="text-xs text-muted-foreground">
                  {lines.length} {lines.length === 1 ? "item" : "items"}
                </span>
              </Card.Header>
              <Card.Body className="space-y-3">
                <div className="flex gap-2">
                  <div className="flex-1">
                    <ItemSearchInput
                      onPick={draft.handleItemPick}
                      onCreateItem={canOwner ? () => dialogs.setOpen("item") : undefined}
                      display={{ showBrand: true }}
                      scanEnabled={!dialogs.anyOpen}
                    />
                  </div>
                  {kind === "fbill" && (
                    <Button
                      type="button"
                      variant="secondary"
                      onClick={draft.addCustomLine}
                      className="shrink-0 h-10 px-3 text-sm"
                    >
                      <PackagePlus className="mr-1 h-3.5 w-3.5" />
                      Custom
                    </Button>
                  )}
                </div>

                <Cart
                  lines={lines}
                  kind={kind}
                  canOwner={canOwner}
                  saleUnits={saleUnits}
                  onUpdateLine={draft.updateLine}
                  onRemoveLine={draft.removeLine}
                  onQtyChange={draft.handleQtyChange}
                  onAmountChange={draft.handleAmountChange}
                  onSetLastUsedUnit={draft.setLastUsedUnit}
                />
              </Card.Body>
            </Card>
          </div>

          {/* Right: bill summary */}
          <div className="space-y-4">
            <Card depth="raised">
              <Card.Header>
                <h2 className="text-sm font-semibold text-foreground">
                  Bill summary
                </h2>
              </Card.Header>
              <Card.Body className="space-y-3 text-sm">
                <div className="grid grid-cols-[1fr_8rem] items-center gap-3">
                  <span className="text-muted-foreground">Subtotal</span>
                  <MoneyStatic paise={subtotal} />
                </div>
                {lineDiscountTotal > 0 ? (
                  <div className="grid grid-cols-[1fr_8rem] items-center gap-3">
                    <span className="text-muted-foreground">Line discounts</span>
                    <MoneyStatic paise={lineDiscountTotal} tone="destructive" />
                  </div>
                ) : null}
                <div className="grid grid-cols-[1fr_8rem] items-center gap-3">
                  <span className="text-muted-foreground">Bill discount</span>
                  <MoneyInput
                    value={billDiscount}
                    onChange={setBillDiscount}
                    disabled={!canOwner}
                    className="w-full"
                  />
                </div>
                <div className="grid grid-cols-[1fr_8rem] items-center gap-3 border-t border-border pt-3 text-base font-semibold">
                  <span>Total</span>
                  <MoneyStatic paise={total} className="font-semibold text-base" />
                </div>

                {kind === "quotation" ? (
                  <label className="flex items-center justify-between gap-3 pt-1">
                    <span className="text-muted-foreground">
                      Validity (days)
                    </span>
                    <input
                      type="number"
                      min={1}
                      value={validityDays}
                      onChange={(e) =>
                        setValidityDays(Math.max(1, Number(e.target.value) || 1))
                      }
                      className="input h-9 w-20 text-right tabular-nums"
                    />
                  </label>
                ) : (
                  <PaymentStrip
                    total={total}
                    splits={splits}
                    onChange={setSplits}
                    paid={paid}
                    balance={balance}
                  />
                )}
              </Card.Body>
              <Card.Footer className="flex flex-col gap-2">
                <Button
                  type="submit"
                  size="lg"
                  icon={Save}
                  loading={busy}
                  disabled={!canSave || busy}
                  className="w-full"
                  shortcut="F9"
                >
                  {editMode ? "Update FBill" : kind === "final" ? "Save bill" : kind === "fbill" ? "Save FBill" : "Save quotation"}
                </Button>
                {(kind === "final" || kind === "fbill") ? (
                  <Button
                    type="button"
                    variant="secondary"
                    size="md"
                    icon={Printer}
                    disabled={!canSave || busy}
                    onClick={handleSaveAndPrint}
                    className="w-full"
                  >
                    Save &amp; print
                  </Button>
                ) : null}
                {!canSave && lines.length > 0 ? (
                  <p className="text-center text-xs text-muted-foreground">
                    {isFlagged(customer) && !ackFlag
                      ? "Acknowledge flagged customer to save"
                      : walkInUnpaid
                        ? "Walk-in customers must be paid in full"
                        : "Add at least one item with qty > 0"}
                  </p>
                ) : kind === "final" && balance > 0 ? (
                  <p className="text-center text-xs text-muted-foreground">
                    Will save with {formatRupeesFromPaise(balance)} as balance due
                  </p>
                ) : null}
              </Card.Footer>
            </Card>

            <Card depth="flat">
              <Card.Header className="flex items-center justify-between">
                <h2 className="text-sm font-semibold text-foreground">
                  Recent bills
                </h2>
                <Button
                  type="button"
                  variant="ghost"
                  size="sm"
                  onClick={refreshRecent}
                  disabled={loadingRecent}
                >
                  Refresh
                </Button>
              </Card.Header>
              <Card.Body className="p-0">
                {loadingRecent ? (
                  <div className="space-y-1 p-3">
                    <Skeleton className="h-12 w-full" />
                    <Skeleton className="h-12 w-full" />
                    <Skeleton className="h-12 w-full" />
                  </div>
                ) : recent.length === 0 ? (
                  <div className="p-6">
                    <EmptyState
                      title="No recent bills"
                      description="Finalised bills and quotations will show up here."
                    />
                  </div>
                ) : (
                  <ul className="divide-y divide-border">
                    {recent.slice(0, 6).map((s) => (
                      <li key={s.id}>
                        <button
                          type="button"
                          onClick={() => (setHash(`#/sales/${s.id}`))}
                          className="flex w-full items-center justify-between gap-2 px-3 py-2 text-left text-sm transition-colors hover:bg-muted/40 focus-visible:bg-muted/40 focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-ring focus-visible:ring-offset-2"
                          aria-label={`Open ${s.status === "fbill" ? "fbill" : s.status === "final" ? "invoice" : "quotation"} ${s.no}`}
                        >
                          <div className="min-w-0">
                            <div className="flex items-center gap-2">
                              <span className="font-mono text-xs text-foreground tabular-nums">
                                {s.no}
                              </span>
                              <Badge
                                variant={saleStatus(s).variant}
                                size="sm"
                              >
                                {saleStatus(s).text}
                              </Badge>
                            </div>
                            <div className="truncate text-xs text-muted-foreground">
                              {s.customer_name ? toTitleCase(s.customer_name) : "Walk-in"} · {formatDateForDisplay(s.date)}
                            </div>
                          </div>
                          <div className="shrink-0 text-right">
                            <Money paise={s.total} muted />
                          </div>
                        </button>
                        {s.status === "quotation" ? (
                          <div className="px-3 pb-2">
                            <button
                              type="button"
                              onClick={() => openConvert(s)}
                              className="rounded px-2 py-0.5 text-xs text-primary hover:bg-primary/10 focus-visible:ring-2 focus-visible:ring-ring focus-visible:ring-offset-2"
                            >
                              Convert to invoice
                            </button>
                          </div>
                        ) : null}
                      </li>
                    ))}
                  </ul>
                )}
              </Card.Body>
            </Card>
          </div>
        </div>
      </form>

      <SaleDialogs
        open={dialogs.open}
        onClose={() => dialogs.setOpen(null)}
        role={user.role}
        onCustomerCreated={setCustomer}
        onFormulaCreated={draft.addFormulaLine}
      />

      <InlineDialog
        open={convertSale !== null}
        onClose={() => setConvertSale(null)}
        title="Convert to invoice"
        description={
          convertSale
            ? `${convertSale.no} · ${convertSale.customer_name ? toTitleCase(convertSale.customer_name) : "Walk-in"}`
            : undefined
        }
        size="sm"
      >
        {convertSale ? (
          <div className="space-y-3 text-sm">
            <div className="grid grid-cols-[1fr_8rem] items-center gap-3 text-base font-semibold">
              <span>Total</span>
              <MoneyStatic paise={convertSale.total} className="text-base font-semibold" />
            </div>
            <PaymentStrip
              total={convertSale.total}
              splits={convertSplits}
              onChange={setConvertSplits}
              paid={convertPaid}
              balance={convertBalance}
            />
            {isFlagged(convertCustomer) ? (
              <Alert title="Flagged customer">
                This customer is flagged. Acknowledge before converting.
                <label className="mt-2 flex items-center gap-2 text-sm">
                  <input
                    type="checkbox"
                    checked={convertAck}
                    onChange={(e) => setConvertAck(e.target.checked)}
                  />
                  I have verified the customer and wish to proceed.
                </label>
              </Alert>
            ) : null}
            {convertSale.customer_id === null && convertBalance !== 0 ? (
              <p className="text-xs text-muted-foreground">
                Walk-in invoices must be paid in full.
              </p>
            ) : null}
            <div className="flex justify-end gap-2 pt-1">
              <Button type="button" variant="secondary" onClick={() => setConvertSale(null)}>
                Cancel
              </Button>
              <Button
                type="button"
                variant="primary"
                loading={busy}
                disabled={!canConvert || busy}
                onClick={confirmConvert}
              >
                Convert
              </Button>
            </div>
          </div>
        ) : null}
      </InlineDialog>

      <UnsavedChangesModal
        open={showExitModal}
        onSaveDraft={handleSaveDraftAndExit}
        onDiscard={handleDiscardAndExit}
        onCancel={handleCancelExit}
        description={
          pendingTabSwitch
            ? `${customLineNames} can't transfer. "Save as Draft" keeps the catalogued items and removes ${customLines.length === 1 ? "it" : "them"}; "Discard" clears the whole cart.`
            : undefined
        }
      />

    </div>
    </PageBadgeCtx.Provider>
  );
}
