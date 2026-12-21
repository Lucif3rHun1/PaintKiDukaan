import { useState } from "react";
import { useQuery, useQueryClient } from "@tanstack/react-query";
import { Alert, Button, InlineDialog, MoneyStatic } from "../../components/ui";
import { ConfirmDialog } from "../../shell/components/ConfirmDialog";
import { PaymentStrip } from "./PaymentStrip";
import { canConvertQuotation, isFlagged } from "./useSaleDraft";
import { convertQuotation, convertToFbill } from "../api";
import { getCustomer } from "../../domain/ipc";
import {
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
import { useDialogWrite } from "../../lib/useWriteIntent";
import { useClaimedWrite } from "../../lib/useClaimedWrite";
import type { PaymentSplit, Sale } from "../types";

interface ConvertQuotationDialogProps {
  /** The quotation to convert; null keeps the dialog closed. */
  readonly sale: Sale | null;
  readonly onClose: () => void;
  readonly onConverted: (newId: number) => void;
}

/** Quotation → bill. Used by the POS recent list and the sale detail page. */
export function ConvertQuotationDialog({ sale, onClose, onConverted }: ConvertQuotationDialogProps) {
  const write = useDialogWrite();
  return (
    <InlineDialog
      open={sale !== null}
      onClose={onClose}
      dismissible={!write.busy}
      title="Convert to bill"
      description={
        sale ? `${sale.no} · ${sale.customer_name ? toTitleCase(sale.customer_name) : "Walk-in"}` : undefined
      }
      size="sm"
    >
      {/* Keyed so each quotation starts from a fresh tender. */}
      {sale ? <ConvertQuotationForm key={sale.id} sale={sale} onClose={onClose} onConverted={onConverted} write={write} /> : null}
    </InlineDialog>
  );
}

function ConvertQuotationForm({ sale, onClose, onConverted, write }: ConvertQuotationDialogProps & {
  sale: Sale; write: ReturnType<typeof useDialogWrite>;
}) {
  const queryClient = useQueryClient();
  // The tender is chosen here, not assumed: hardcoding a full cash payment put
  // money in the drawer report that was never taken.
  const [splits, setSplits] = useState<PaymentSplit[]>([{ mode: "cash", amount: sale.total }]);
  const [ack, setAck] = useState(false);
  const intent = useClaimedWrite(() => Promise.all([
    invalidateSaleDetails(queryClient), invalidateStockViews(queryClient), invalidateCustomerViews(queryClient),
  ]));
  const { busy } = write;
  // Until this loads (or if it fails) the flag state is unknown: ack stays
  // false, so the server guard rejects a flagged customer rather than waving one through.
  const customer = useQuery({
    queryKey: ["customer", sale.customer_id],
    queryFn: () => getCustomer(sale.customer_id as number),
    enabled: sale.customer_id !== null,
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
    void write.submit(async (live) => {
      const result = await intent.run("cmd_convert_quotation", sale.id, {
        quotation_id: sale.id,
        paid_amount: modes.reduce((sum, p) => sum + p.amount, 0),
        payment_modes: modes,
        acknowledge_flag: ack,
      }, convertQuotation);
      if (!result || !live()) return;
      toast.success(`Quotation ${sale.no} converted to a bill`);
      // Converting deducts stock and mints a bill — same invalidations the
      // create path runs, plus the quotation's own detail (now converted).
      void invalidateStockViews(queryClient);
      void invalidateList(queryClient, "cmd_list_sales_paged");
      void invalidateListMetrics(queryClient, "cmd_sales_period_summary");
      void invalidateSaleDetails(queryClient);
      void invalidateCustomerViews(queryClient);
      onConverted(result.value);
    }, (error) => toast.error(extractError(error)));
  }

  return (
    <div className="space-y-3 text-sm">
      {intent.dialog}
      <div className="grid grid-cols-[1fr_8rem] items-center gap-3 text-base font-semibold">
        <span>Total</span>
        <MoneyStatic paise={sale.total} className="text-base font-semibold" />
      </div>
      <fieldset disabled={busy} className="min-w-0 space-y-3">
        <PaymentStrip total={sale.total} splits={splits} onChange={setSplits} paid={paid} balance={balance} />
      </fieldset>
      {flagged ? (
        <Alert title="Flagged customer">
          This customer is flagged. Acknowledge before converting.
          <label className="mt-2 flex items-center gap-2 text-sm">
            <input type="checkbox" disabled={busy} checked={ack} onChange={(e) => setAck(e.target.checked)} />
            I have verified the customer and wish to proceed.
          </label>
        </Alert>
      ) : null}
      {sale.customer_id === null && balance !== 0 ? (
        <p className="text-xs text-muted-foreground">Walk-in bills must be paid in full.</p>
      ) : null}
      <div className="flex justify-end gap-2 pt-1">
        <Button type="button" variant="secondary" onClick={onClose} disabled={busy}>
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
  const write = useDialogWrite();
  const intent = useClaimedWrite(() => Promise.all([
    invalidateSaleDetails(queryClient), invalidateList(queryClient, "cmd_list_sales_paged"),
  ]), sale?.id);

  function convert(s: Sale) {
    void write.submit(async (live) => {
      const result = await intent.run("cmd_convert_to_fbill", s.id, s.id, convertToFbill);
      if (!result || !live()) return;
      onClose();
      toast.success(`FBill created from ${s.no}`);
      void invalidateDashboard(queryClient);
      void invalidateList(queryClient, "cmd_list_sales_paged");
      void invalidateListMetrics(queryClient, "cmd_sales_period_summary");
      void invalidateSaleDetails(queryClient);
      setHash(routes.editSale(result.value));
    }, (e) => toast.error(`Convert failed: ${extractError(e)}`));
  }

  return (
    <>
      <ConfirmDialog
        open={sale !== null}
        title="Convert to FBill?"
        body={sale ? `Creates an FBill copy of ${sale.no}; original unchanged.` : undefined}
        confirmLabel="Convert"
        busy={write.busy}
        onConfirm={() => {
          if (sale) void convert(sale);
        }}
        onCancel={onClose}
      />
      {intent.dialog}
    </>
  );
}
