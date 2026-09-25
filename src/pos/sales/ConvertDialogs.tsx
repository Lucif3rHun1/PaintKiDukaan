import { useState } from "react";
import { useQuery, useQueryClient } from "@tanstack/react-query";
import { Alert, Button, InlineDialog, MoneyStatic } from "../../components/ui";
import { ConfirmDialog } from "../../shell/components/ConfirmDialog";
import { PaymentStrip } from "./PaymentStrip";
import { canConvertQuotation, isFlagged } from "./useSaleDraft";
import { convertQuotation, convertToFbill } from "../api";
import { getCustomer } from "../../domain/ipc";
import {
  INLINE_ERROR_META,
  invalidateCustomerViews,
  invalidateDashboard,
  invalidateList,
  invalidateListMetrics,
  invalidateSaleDetails,
  invalidateStockViews,
} from "../../lib/query";
import { toTitleCase } from "../../lib/format/titleCase";
import { extractError } from "../../lib/extractError";
import { toast } from "../../lib/feedback/toast";
import { setHash } from "../../lib/navigate";
import { routes } from "../../lib/routes";
import type { PaymentSplit, Sale } from "../types";

interface ConvertQuotationDialogProps {
  /** The quotation to convert; null keeps the dialog closed. */
  readonly sale: Sale | null;
  readonly onClose: () => void;
  readonly onConverted: (newId: number) => void;
}

/** Quotation → bill. Used by the POS recent list and the sale detail page. */
export function ConvertQuotationDialog({ sale, onClose, onConverted }: ConvertQuotationDialogProps) {
  return (
    <InlineDialog
      open={sale !== null}
      onClose={onClose}
      title="Convert to bill"
      description={
        sale ? `${sale.no} · ${sale.customer_name ? toTitleCase(sale.customer_name) : "Walk-in"}` : undefined
      }
      size="sm"
    >
      {/* Keyed so each quotation starts from a fresh tender. */}
      {sale ? <ConvertQuotationForm key={sale.id} sale={sale} onClose={onClose} onConverted={onConverted} /> : null}
    </InlineDialog>
  );
}

function ConvertQuotationForm({ sale, onClose, onConverted }: ConvertQuotationDialogProps & { sale: Sale }) {
  const queryClient = useQueryClient();
  // The tender is chosen here, not assumed: hardcoding a full cash payment put
  // money in the drawer report that was never taken.
  const [splits, setSplits] = useState<PaymentSplit[]>([{ mode: "cash", amount: sale.total }]);
  const [ack, setAck] = useState(false);
  const [busy, setBusy] = useState(false);
  // Until this loads (or if it fails) the flag state is unknown: ack stays
  // false, so the server guard rejects a flagged customer rather than waving one through.
  const customer = useQuery({
    queryKey: ["customer", sale.customer_id],
    queryFn: () => getCustomer(sale.customer_id as number),
    enabled: sale.customer_id !== null,
    meta: INLINE_ERROR_META,
  });
  const flagged = isFlagged(customer.data);
  const paid = splits.reduce((sum, p) => sum + p.amount, 0);
  const balance = sale.total - paid;
  const canConvert = canConvertQuotation({
    total: sale.total,
    paid,
    hasCustomer: sale.customer_id !== null,
    flagged,
    acknowledged: ack,
  });

  function confirm() {
    if (!canConvert || busy) return;
    const modes = splits.filter((s) => s.amount > 0);
    setBusy(true);
    convertQuotation({
      quotation_id: sale.id,
      paid_amount: modes.reduce((sum, p) => sum + p.amount, 0),
      payment_modes: modes,
      acknowledge_flag: ack,
    })
      .then((newId) => {
        toast.success(`Quotation ${sale.no} converted to a bill`);
        // Converting deducts stock and mints a bill — same invalidations the
        // create path runs, plus the quotation's own detail (now converted).
        void invalidateStockViews(queryClient);
        void invalidateList(queryClient, "cmd_list_sales_paged");
        void invalidateListMetrics(queryClient, "cmd_sales_period_summary");
        void invalidateSaleDetails(queryClient);
        void invalidateCustomerViews(queryClient);
        onConverted(newId);
      })
      .catch((e: unknown) => toast.error(extractError(e)))
      .finally(() => setBusy(false));
  }

  return (
    <div className="space-y-3 text-sm">
      <div className="grid grid-cols-[1fr_8rem] items-center gap-3 text-base font-semibold">
        <span>Total</span>
        <MoneyStatic paise={sale.total} className="text-base font-semibold" />
      </div>
      <PaymentStrip total={sale.total} splits={splits} onChange={setSplits} paid={paid} balance={balance} />
      {flagged ? (
        <Alert title="Flagged customer">
          This customer is flagged. Acknowledge before converting.
          <label className="mt-2 flex items-center gap-2 text-sm">
            <input type="checkbox" checked={ack} onChange={(e) => setAck(e.target.checked)} />
            I have verified the customer and wish to proceed.
          </label>
        </Alert>
      ) : null}
      {sale.customer_id === null && balance !== 0 ? (
        <p className="text-xs text-muted-foreground">Walk-in bills must be paid in full.</p>
      ) : null}
      <div className="flex justify-end gap-2 pt-1">
        <Button type="button" variant="secondary" onClick={onClose}>
          Cancel
        </Button>
        <Button type="button" variant="primary" loading={busy} disabled={!canConvert || busy} onClick={confirm}>
          Convert
        </Button>
      </div>
    </div>
  );
}

/** Final bill → FBill copy, confirmed first. Lands on the new FBill's editor. */
export function ConvertToFbillDialog({ sale, onClose }: { readonly sale: Sale | null; readonly onClose: () => void }) {
  const queryClient = useQueryClient();

  async function convert(s: Sale) {
    onClose();
    try {
      const newId = await convertToFbill(s.id);
      toast.success(`FBill created from ${s.no}`);
      void invalidateDashboard(queryClient);
      void invalidateList(queryClient, "cmd_list_sales_paged");
      void invalidateListMetrics(queryClient, "cmd_sales_period_summary");
      void invalidateSaleDetails(queryClient);
      setHash(routes.editSale(newId));
    } catch (e) {
      toast.error(`Convert failed: ${extractError(e)}`);
    }
  }

  return (
    <ConfirmDialog
      open={sale !== null}
      title="Convert to FBill?"
      body={sale ? `Creates an FBill copy of ${sale.no}; original unchanged.` : undefined}
      confirmLabel="Convert"
      onConfirm={() => {
        if (sale) void convert(sale);
      }}
      onCancel={onClose}
    />
  );
}
