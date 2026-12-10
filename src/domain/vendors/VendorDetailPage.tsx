// Vendor detail — template D: header with the vendor's actions, payable
// metrics, then the period ledger (Opening b/f, inward bills and payments with
// a running payable, Closing). Each block loads and fails on its own.

import { useMemo, useState } from "react";
import { useQuery, useQueryClient } from "@tanstack/react-query";
import { Archive, Banknote, Landmark, PackagePlus, Pencil, Receipt, UserX, Wallet } from "lucide-react";

import {
  ActionMenu,
  Badge,
  Button,
  DownloadMenu,
  EmptyState,
  InlineDialog,
  LedgerTable,
  LoadError,
  MetricCard,
  Money,
  PageHeader,
  PeriodDropdown,
  Skeleton,
  ledgerExportRows,
  type LedgerData,
} from "../../components/ui";
import { extractError } from "../../lib/extractError";
import { toast } from "../../lib/feedback/toast";
import { toTitleCase } from "../../lib/format/titleCase";
import { fyStartLocal, todayLocalYyyymmdd } from "../../lib/date";
import { useHashQuery, withLastQuery } from "../../lib/hooks/useHashQuery";
import { setHash } from "../../lib/navigate";
import { invalidateVendorViews } from "../../lib/query";
import { recordHref, reportBack, routes } from "../../lib/routes";
import { useShortcut } from "../../lib/shortcuts";
import { paymentModeLabel } from "../../pos/sales/SplitPayment";
import type { VendorLedger } from "../types";
import { fetchVendorLedger, getVendor, updateVendor, vendorOutstanding } from "./api";
import { VendorForm } from "./VendorForm";
import { PaymentForm, useIdlePaymentTarget } from "../customers/PaymentForm";
import { useIdleCheckpoint } from "../../lib/security/useIdleCheckpoint";

interface Props {
  id: number;
  role: "owner" | "cashier" | "stocker";
}

const KIND_LABEL: Record<VendorLedger["rows"][number]["kind"], string> = { purchase: "Inward", payment: "Payment" };

export function VendorDetailPage({ id, role }: Props) {
  const isOwner = role === "owner";
  const queryClient = useQueryClient();
  const [period, setPeriod] = useHashQuery({ from: fyStartLocal(), to: todayLocalYyyymmdd(), ref: "" });
  const resume = useIdleCheckpoint("vendor", routes.vendor(id));
  const payment = useIdlePaymentTarget(routes.vendor(id));
  const [dialog, setDialog] = useState<"edit" | "pay" | null>(() => {
    if (!isOwner) return null;
    if (resume) return "edit";
    return payment?.partyKind === "vendor" && payment.partyId === id && payment.saleId === null ? "pay" : null;
  });

  const vendorQ = useQuery({ queryKey: ["vendor", id], queryFn: () => getVendor(id) });
  const outstandingQ = useQuery({
    queryKey: ["vendor-outstanding", id],
    queryFn: () => vendorOutstanding(id),
  });
  const ledgerQ = useQuery({
    queryKey: ["vendor-ledger", id, period.from, period.to],
    queryFn: () => fetchVendorLedger(id, period.from, period.to),
    enabled: isOwner,
  });

  const ownerLedger = isOwner ? ledgerQ.data : undefined;
  const ledger = useMemo<LedgerData | undefined>(() => {
    const l = ownerLedger;
    if (!l) return undefined;
    return {
      opening: l.opening_balance_paise,
      closing: l.closing_balance_paise,
      entries: l.rows.map((r) => ({
        key: `${r.kind}-${r.source_id}`,
        date: r.date,
        type: KIND_LABEL[r.kind],
        ref: r.ref_no,
        href: recordHref(r.kind, r.source_id),
        particulars: r.particulars,
        mode: r.mode ? paymentModeLabel(r.mode) : null,
        debit: r.debit_paise,
        credit: r.credit_paise,
        balance: r.balance_paise,
        recordedBy: r.recorded_by,
      })),
    };
  }, [ownerLedger]);

  const vendor = vendorQ.data?.id === id ? vendorQ.data : undefined;
  const back = reportBack(period.ref, { label: "Vendors", href: withLastQuery(routes.vendors) });
  const newInward = () => setHash(`${routes.newInward}?vendor=${id}`);

  useShortcut({ key: "F4", scope: "page", description: "Edit vendor", onMatch: () => { if (vendor && isOwner) setDialog("edit"); } });
  useShortcut({ key: "F6", scope: "page", description: "New inward from this vendor", onMatch: () => { if (isOwner) newInward(); } });
  useShortcut({ key: "F7", scope: "page", description: "Pay vendor", onMatch: () => { if (vendor && isOwner) setDialog("pay"); } });

  async function toggleArchive(active: boolean, name: string) {
    try {
      await updateVendor(id, { is_active: !active });
      toast.success(active ? `${name} archived` : `${name} restored`);
      void invalidateVendorViews(queryClient);
    } catch (e) {
      toast.error(extractError(e));
    }
  }

  if (vendorQ.isLoading) {
    return (
      <div className="flex min-h-0 flex-1 flex-col gap-3">
        <PageHeader back={back} title="Vendor" />
        <div className="grid grid-cols-2 gap-3 lg:grid-cols-4">
          {(isOwner ? [0, 1, 2, 3] : [0]).map((i) => <Skeleton key={i} variant="card" className="h-24" />)}
        </div>
        {isOwner ? <Skeleton variant="card" className="h-64" /> : null}
      </div>
    );
  }

  if (!vendor) {
    return (
      <div className="flex min-h-0 flex-1 flex-col gap-3">
        <PageHeader back={back} title="Vendor" />
        {vendorQ.error ? (
          <LoadError error={vendorQ.error} title="Couldn't load this vendor" onRetry={() => void vendorQ.refetch()} />
        ) : (
          <EmptyState
            icon={UserX}
            title="Vendor not found"
            description={`Vendor #${id} doesn't exist.`}
            primary={<Button type="button" variant="outline" onClick={() => setHash(back.href)}>Back to vendors</Button>}
          />
        )}
      </div>
    );
  }

  const name = toTitleCase(vendor.name);
  const o = outstandingQ.data;
  const metricState = { loading: outstandingQ.isLoading, error: outstandingQ.error, onRetry: () => void outstandingQ.refetch() };

  return (
    <div className="flex min-h-0 flex-1 flex-col gap-3">
      <PageHeader
        back={back}
        title={name}
        titleAddon={!vendor.is_active ? <Badge variant="muted" size="sm">Archived</Badge> : null}
        description={vendor.phone ?? undefined}
        actions={
          <>
            {isOwner ? (
              <Button type="button" size="sm" variant="outline" icon={Pencil} shortcut="F4" onClick={() => setDialog("edit")}>
                Edit
              </Button>
            ) : null}
            <Button type="button" size="sm" variant={isOwner ? "outline" : undefined} icon={PackagePlus} shortcut={isOwner ? "F6" : undefined} onClick={newInward}>
              New inward
            </Button>
            {isOwner ? (
              <>
                <Button type="button" size="sm" icon={Banknote} shortcut="F7" onClick={() => setDialog("pay")}>
                  Pay vendor
                </Button>
                <ActionMenu
                  label="More actions"
                  items={[
                    {
                      label: vendor.is_active ? "Archive" : "Restore",
                      icon: Archive,
                      danger: vendor.is_active,
                      onSelect: () => void toggleArchive(vendor.is_active, name),
                    },
                  ]}
                />
              </>
            ) : null}
          </>
        }
      />

      {vendorQ.error ? (
        <LoadError compact error={vendorQ.error} title="Couldn't refresh" onRetry={() => void vendorQ.refetch()} />
      ) : null}

      <div className="grid grid-cols-2 gap-3 lg:grid-cols-4">
        <MetricCard icon={Wallet} label="Payable" tone={o && o.outstanding > 0 ? "warning" : "success"} {...metricState}>
          {o ? <Money paise={o.outstanding} balance="payable" /> : null}
        </MetricCard>
        {isOwner ? (
          <>
            <MetricCard icon={Receipt} label="Purchases" footer="All inward bills" {...metricState}>
              {o ? <Money paise={o.total_purchases} /> : null}
            </MetricCard>
            <MetricCard icon={Banknote} label="Paid" tone="success" footer="All payments" {...metricState}>
              {o ? <Money paise={o.total_payments} /> : null}
            </MetricCard>
            <MetricCard icon={Landmark} label="Opening" tone="info" footer="Before the first inward" {...metricState}>
              {o ? <Money paise={o.opening_balance} balance="payable" /> : null}
            </MetricCard>
          </>
        ) : null}
      </div>

      {isOwner ? (
        <section aria-label="Ledger" className="flex min-h-0 flex-1 flex-col gap-2">
          <div className="flex items-center justify-between gap-2">
            <h2 className="text-sm font-semibold text-foreground">Ledger</h2>
            <div className="flex items-center gap-2">
              <PeriodDropdown value={period} onChange={(from, to) => setPeriod({ from, to })} allowCustom />
              <DownloadMenu
                label="Export"
                headers={["Date", "Type", "Ref", "Particulars", "Mode", "Billed", "Paid", "Payable"]}
                numericCsvColumns={["Billed", "Paid", "Payable"]}
                rows={ledger ? ledgerExportRows(ledger) : []}
                filename={`vendor-ledger-${id}-${period.from || "start"}-${period.to || "today"}`}
                title={`Ledger · ${name}`}
                subtitle={`${period.from || "Start"} to ${period.to || "today"}`}
                onError={(e) => toast.error(extractError(e))}
              />
            </div>
          </div>
          <LedgerTable
            ledger={ledger}
            loading={ledgerQ.isLoading}
            error={ledgerQ.error}
            onRetry={() => void ledgerQ.refetch()}
            debitLabel="Billed"
            creditLabel="Paid"
            balance="payable"
            caption={`Ledger for ${name}`}
            empty={
              <div className="flex items-center justify-center gap-3 p-4 text-sm text-muted-foreground">
                No inward bills or payments in this period
                <Button type="button" size="sm" variant="outline" icon={PackagePlus} onClick={newInward}>New inward</Button>
              </div>
            }
          />
        </section>
      ) : null}

      {vendor.notes ? (
        <p className="whitespace-pre-wrap text-sm text-muted-foreground">
          <span className="font-medium text-foreground">Notes: </span>
          {vendor.notes}
        </p>
      ) : null}

      {/* Mounted only while open: a fresh form each time. */}
      <InlineDialog open={dialog === "edit"} onClose={() => setDialog(null)} title="Edit vendor" size="md">
        {dialog === "edit" ? (
          <VendorForm
            initial={vendor}
            onSaved={(v) => {
              setDialog(null);
              void invalidateVendorViews(queryClient);
              toast.success(`${toTitleCase(v.name)} saved`);
            }}
            onCancel={() => setDialog(null)}
          />
        ) : null}
      </InlineDialog>

      <InlineDialog open={dialog === "pay"} onClose={() => setDialog(null)} title={`Pay vendor · ${name}`} size="md">
        {dialog === "pay" ? (
          <PaymentForm vendor={vendor} onSaved={() => setDialog(null)} onCancel={() => setDialog(null)} />
        ) : null}
      </InlineDialog>
    </div>
  );
}
