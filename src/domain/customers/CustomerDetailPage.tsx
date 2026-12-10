// Customer detail — template D: header with the party's actions, balance
// metrics, then the period ledger (Opening b/f, records with a running
// balance, Closing). Each block loads and fails on its own.

import { useMemo, useState } from "react";
import { useQuery, useQueryClient } from "@tanstack/react-query";
import { Archive, Banknote, Flag, Landmark, Pencil, Plus, Receipt, UserX, Wallet } from "lucide-react";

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
  UnsavedChangesModal,
  useUnsavedCloseGuard,
} from "../../components/ui";
import { extractError } from "../../lib/extractError";
import { toast } from "../../lib/feedback/toast";
import { toTitleCase } from "../../lib/format/titleCase";
import { fyStartLocal, todayLocalYyyymmdd } from "../../lib/date";
import { useHashQuery, withLastQuery } from "../../lib/hooks/useHashQuery";
import { setHash } from "../../lib/navigate";
import { invalidateCustomerViews } from "../../lib/query";
import { recordHref, reportBack, routes } from "../../lib/routes";
import { useIdleCheckpoint } from "../../lib/security/useIdleCheckpoint";
import { useShortcut } from "../../lib/shortcuts";
import { paymentModeLabel } from "../../pos/sales/SplitPayment";
import { getCustomer } from "../ipc";
import type { CustomerLedgerRow, CustomerUpdate } from "../types";
import { customerOutstanding, fetchCustomerLedger, updateCustomer } from "./api";
import { CustomerForm } from "./CustomerForm";
import { PaymentForm, useIdlePaymentTarget } from "./PaymentForm";

interface Props {
  id: number;
  role: "owner" | "cashier" | "stocker";
}

const KIND_LABEL: Record<CustomerLedgerRow["kind"], string> = { sale: "Bill", return: "Return", payment: "Payment" };

export function CustomerDetailPage({ id, role }: Props) {
  const isOwner = role === "owner";
  const queryClient = useQueryClient();
  const [period, setPeriod] = useHashQuery({ from: fyStartLocal(), to: todayLocalYyyymmdd(), ref: "" });
  const resume = useIdleCheckpoint("customer", routes.customer(id));
  const payment = useIdlePaymentTarget(routes.customer(id));
  const [dialog, setDialog] = useState<"edit" | "pay" | null>(() => {
    if (role === "stocker") return null;
    if (resume) return "edit";
    return payment?.partyKind === "customer" && payment.partyId === id && payment.saleId === null ? "pay" : null;
  });
  // The edit form has no restorable draft: close guard is Discard + Cancel only.
  const editGuard = useUnsavedCloseGuard();
  const closeEdit = () => {
    editGuard.clearDirty();
    setDialog(null);
  };
  const requestCloseEdit = () => editGuard.requestClose(closeEdit);

  const customerQ = useQuery({ queryKey: ["customer", id], queryFn: () => getCustomer(id) });
  const outstandingQ = useQuery({
    queryKey: ["customer-outstanding", id],
    queryFn: () => customerOutstanding(id),
  });
  const ledgerQ = useQuery({
    queryKey: ["customer-ledger", id, period.from, period.to],
    queryFn: () => fetchCustomerLedger(id, period.from, period.to),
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

  const customer = customerQ.data?.id === id ? customerQ.data : undefined;
  const billed = ownerLedger?.rows.reduce((sum, r) => sum + (r.kind === "sale" ? r.debit_paise : 0), 0);
  const back = reportBack(period.ref, { label: "Customers", href: withLastQuery(routes.customers) });
  const newSale = () => setHash(`${routes.newSale}?customer=${id}`);

  useShortcut({ key: "F4", scope: "page", description: "Edit customer", onMatch: () => { if (customer) setDialog("edit"); } });
  useShortcut({ key: "F6", scope: "page", description: "New sale for this customer", onMatch: newSale });
  useShortcut({ key: "F7", scope: "page", description: "Record payment", onMatch: () => { if (customer) setDialog("pay"); } });

  async function update(patch: CustomerUpdate, done: string) {
    try {
      await updateCustomer(id, patch);
      toast.success(done);
      void invalidateCustomerViews(queryClient);
    } catch (e) {
      toast.error(extractError(e));
    }
  }

  if (customerQ.isLoading) {
    return (
      <div className="flex min-h-0 flex-1 flex-col gap-3">
        <PageHeader back={back} title="Customer" />
        <div className="grid grid-cols-2 gap-3 lg:grid-cols-4">
          {(isOwner ? [0, 1, 2, 3] : [0]).map((i) => <Skeleton key={i} variant="card" className="h-24" />)}
        </div>
        {isOwner ? <Skeleton variant="card" className="h-64" /> : null}
      </div>
    );
  }

  if (!customer) {
    return (
      <div className="flex min-h-0 flex-1 flex-col gap-3">
        <PageHeader back={back} title="Customer" />
        {customerQ.error ? (
          <LoadError error={customerQ.error} title="Couldn't load this customer" onRetry={() => void customerQ.refetch()} />
        ) : (
          <EmptyState
            icon={UserX}
            title="Customer not found"
            description={`Customer #${id} doesn't exist.`}
            primary={<Button type="button" variant="outline" onClick={() => setHash(back.href)}>Back to customers</Button>}
          />
        )}
      </div>
    );
  }

  const name = toTitleCase(customer.name);
  const o = outstandingQ.data;
  const metricState = { loading: outstandingQ.isLoading, error: outstandingQ.error, onRetry: () => void outstandingQ.refetch() };

  return (
    <div className="flex min-h-0 flex-1 flex-col gap-3">
      <PageHeader
        back={back}
        title={name}
        titleAddon={
          <span className="flex items-center gap-1">
            {customer.type_name ? <Badge variant="outline" size="sm">{customer.type_name}</Badge> : null}
            {customer.is_flagged ? <Badge variant="warning" size="sm">Flagged</Badge> : null}
            {!customer.is_active ? <Badge variant="muted" size="sm">Archived</Badge> : null}
          </span>
        }
        description={customer.phone}
        actions={
          <>
            <Button type="button" size="sm" variant="outline" icon={Pencil} shortcut="F4" onClick={() => setDialog("edit")}>
              Edit
            </Button>
            <Button type="button" size="sm" variant="outline" icon={Plus} shortcut="F6" onClick={newSale}>
              New sale
            </Button>
            <Button type="button" size="sm" icon={Banknote} shortcut="F7" onClick={() => setDialog("pay")}>
              Record payment
            </Button>
            {isOwner ? (
              <ActionMenu
                label="More actions"
                items={[
                  {
                    label: customer.is_flagged ? "Unflag" : "Flag",
                    icon: Flag,
                    onSelect: () => void update({ is_flagged: !customer.is_flagged }, customer.is_flagged ? `${name} unflagged` : `${name} flagged`),
                  },
                  {
                    label: customer.is_active ? "Archive" : "Restore",
                    icon: Archive,
                    danger: customer.is_active,
                    onSelect: () => void update({ is_active: !customer.is_active }, customer.is_active ? `${name} archived` : `${name} restored`),
                  },
                ]}
              />
            ) : null}
          </>
        }
      />

      {customerQ.error ? (
        <LoadError compact error={customerQ.error} title="Couldn't refresh" onRetry={() => void customerQ.refetch()} />
      ) : null}

      <div className="grid grid-cols-2 gap-3 lg:grid-cols-4">
        <MetricCard icon={Wallet} label="Balance due" tone={o && o.outstanding > 0 ? "destructive" : "success"} {...metricState}>
          {o ? <Money paise={o.outstanding} balance="receivable" /> : null}
        </MetricCard>
        {isOwner ? (
          <>
            <MetricCard
              icon={Receipt}
              label="Billed"
              footer="Gross bills in this period"
              loading={ledgerQ.isLoading}
              error={ledgerQ.error}
              onRetry={() => void ledgerQ.refetch()}
            >
              {billed != null ? <Money paise={billed} /> : null}
            </MetricCard>
            <MetricCard
              icon={Banknote}
              label="Received"
              tone="success"
              footer={o ? <>At counter <Money paise={o.received_counter} /> · Payments <Money paise={o.received_khata} /></> : null}
              {...metricState}
            >
              {o ? <Money paise={o.received_counter + o.received_khata} /> : null}
            </MetricCard>
            <MetricCard icon={Landmark} label="Opening" tone="info" footer="Before the first bill" {...metricState}>
              {o ? <Money paise={o.opening_balance_paise} balance="receivable" /> : null}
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
                headers={["Date", "Type", "Ref", "Particulars", "Mode", "Billed", "Received", "Balance"]}
                numericCsvColumns={["Billed", "Received", "Balance"]}
                rows={ledger ? ledgerExportRows(ledger) : []}
                filename={`ledger-${customer.phone}-${period.from || "start"}-${period.to || "today"}`}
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
            creditLabel="Received"
            balance="receivable"
            caption={`Ledger for ${name}`}
            empty={
              <div className="flex items-center justify-center gap-3 p-4 text-sm text-muted-foreground">
                No bills or payments in this period
                <Button type="button" size="sm" variant="outline" icon={Plus} onClick={newSale}>New sale</Button>
              </div>
            }
          />
        </section>
      ) : null}

      {customer.notes ? (
        <p className="text-sm text-muted-foreground">
          <span className="font-medium text-foreground">Notes: </span>
          {customer.notes}
        </p>
      ) : null}

      {/* Mounted only while open: a fresh form each time, so a flag change or a
          saved payment never leaves stale values behind. */}
      <InlineDialog open={dialog === "edit"} onClose={requestCloseEdit} title="Edit customer" size="md">
        {dialog === "edit" ? (
          <CustomerForm
            key={id}
            initial={customer}
            onDirty={editGuard.markDirty}
            role={role}
            onSaved={(c) => {
              closeEdit();
              void invalidateCustomerViews(queryClient);
              toast.success(`${toTitleCase(c.name)} saved`);
            }}
            onCancel={requestCloseEdit}
          />
        ) : null}
      </InlineDialog>

      <UnsavedChangesModal
        open={editGuard.guardOpen}
        onDiscard={editGuard.discardAndClose}
        onCancel={editGuard.keepEditing}
      />

      <InlineDialog open={dialog === "pay"} onClose={() => setDialog(null)} title={`Record payment · ${name}`} size="md">
        {dialog === "pay" ? (
          <PaymentForm customer={customer} onSaved={() => setDialog(null)} onCancel={() => setDialog(null)} />
        ) : null}
      </InlineDialog>
    </div>
  );
}
