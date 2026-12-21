// Inward detail — template B: read-only view of a past inward, with links to
// its vendor and to each item. Cost figures are owner only.

import { useState, type ReactNode } from "react";
import { useQuery, useQueryClient } from "@tanstack/react-query";
import { Plus, Printer } from "lucide-react";

import { Alert, Button, Card, DatePicker, EmptyState, Field, InlineDialog, LoadError, Money, PageHeader, Skeleton } from "../../components/ui";
import { completeInward, getPurchase, reverseInwardPayment, updateInwardHeader, voidInward } from "../api";
import type { InwardHeaderPatch, InwardReceipt, InwardReceiptPayment } from "../types";
import { vendorOutstanding } from "../../domain/vendors/api";
import { listBrands } from "../../domain/items/api";
import { formatItemName } from "../../domain/items/display";
import { invalidateGroupedInventory, rateInput } from "../../domain/items/groupedApi";
import { seedLabels } from "../../barcodes/seed";
import { formatDateTimeFull, formatYyyymmdd, todayLocalYyyymmdd } from "../../lib/date";
import { extractError } from "../../lib/extractError";
import { invalidateList, invalidateListMetrics, invalidateVendorViews } from "../../lib/query/invalidateList";
import { formatQty } from "../../lib/format/qty";
import { useShortcut } from "../../lib/shortcuts";
import { useSecurity } from "../../lib/security/state";
import { useIdleWrite } from "../../lib/security/useIdleCheckpoint";
import { useClaimedWrite } from "../../lib/useClaimedWrite";
import { setHash } from "../../lib/navigate";
import { routes } from "../../lib/routes";
import { withLastQuery } from "../../lib/hooks/useHashQuery";
import { InwardCosting } from "./InwardCosting";
import { InwardStatusBadge } from "./InwardStatusBadge";

export function InwardDetailPage({ id }: { id: number }) {
  const back = { label: "Inward", href: withLastQuery(routes.inward) };
  const query = useQuery({ queryKey: ["purchase", id], queryFn: () => getPurchase(id) });

  if (query.data) {
    const refreshError = query.isError ? (
      <LoadError compact error={query.error} title="Couldn't refresh" onRetry={() => void query.refetch()} className="px-4 pt-3" />
    ) : null;
    return <InwardDetail key={id} purchase={query.data} back={back} refreshError={refreshError} reload={query.refetch} />;
  }

  const backButton = (
    <Button type="button" variant="outline" onClick={() => setHash(back.href)}>
      Back to inwards
    </Button>
  );
  return (
    <div>
      <PageHeader back={back} title="Inward" />
      {query.isPending ? (
        <div className="grid gap-4 p-4 lg:grid-cols-[minmax(0,1fr)_24rem]" role="status" aria-label="Loading inward">
          <Skeleton variant="card" className="h-64" />
          <Skeleton variant="card" className="h-64" />
        </div>
      ) : query.isError ? (
        <div className="space-y-3 p-4">
          <LoadError error={query.error} title="Couldn't load this inward" onRetry={() => void query.refetch()} />
          {backButton}
        </div>
      ) : (
        <EmptyState
          title={`Inward #${id} doesn't exist`}
          description="It may have been typed or linked wrong."
          primary={backButton}
        />
      )}
    </div>
  );
}

function InwardDetail({
  purchase: p,
  back,
  refreshError,
  reload,
}: {
  purchase: InwardReceipt;
  back: { label: string; href: string };
  refreshError: ReactNode;
  reload: () => Promise<unknown>;
}) {
  const role = useSecurity((s) => s.session.user?.role);
  const isOwner = role === "owner";
  const qc = useQueryClient();
  const write = useIdleWrite();
  // Until brands load (or if they fail) names show without the brand.
  const brands = useQuery({ queryKey: ["brands"], queryFn: listBrands }).data ?? [];
  const [printing, setPrinting] = useState(false);
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState("");
  const [action, setAction] = useState<"cost" | "header" | "void" | InwardReceiptPayment | null>(null);
  const intent = useClaimedWrite(reload, action);
  const labelLines = p.status === "cancelled" ? [] : p.items.filter((line) => line.piece_qty > 0)
    .map((line) => ({ item_id: line.item_id, qty: line.piece_qty }));
  const showCost = isOwner && p.status !== "received";
  const pendingPayment = p.payments?.some((payment) => payment.reversed_at == null);
  const open = (next: typeof action) => { setError(""); setAction(next); };
  const close = () => { if (!busy) open(null); };

  async function mutate(run: () => Promise<unknown>, stock = false, financial = false) {
    if (!isOwner || busy) return;
    const operation = write.begin();
    if (!operation) return;
    setBusy(true);
    setError("");
    try {
      const result = await run();
      if (!result || !operation.live()) return;
      void invalidateList(qc, "cmd_list_purchases_paged");
      void invalidateListMetrics(qc, "cmd_purchase_period_summary");
      if (stock) void invalidateGroupedInventory(qc);
      if (financial) void invalidateVendorViews(qc);
      await reload();
      if (operation.live()) open(null);
    } catch (e) {
      if (operation.live()) setError(extractError(e));
    } finally {
      operation.finish();
      if (operation.live()) setBusy(false);
    }
  }
  const printLabels = () => {
    if (printing || !labelLines.length) return;
    setPrinting(true);
    void seedLabels(labelLines, p.purchase_number).finally(() => setPrinting(false));
  };
  useShortcut({ key: "p", ctrl: true, description: "Print labels", onMatch: printLabels });
  useShortcut({ key: "F6", scope: "page", description: "New inward", onMatch: () => setHash(routes.newInward) });

  const meta = [`Received ${formatDateTimeFull(p.created_at)}`, p.created_by_name ? `by ${p.created_by_name}` : null]
    .filter(Boolean)
    .join(" · ");

  return (
    <div>
      <PageHeader
        back={back}
        title={p.purchase_number}
        titleAddon={<InwardStatusBadge status={p.status} />}
        description={meta}
        actions={
          <>
            <Button
              type="button"
              size="sm"
              variant="outline"
              icon={Printer}
              shortcut="Ctrl+P"
              disabled={printing || labelLines.length === 0}
              onClick={printLabels}
            >
              Queue labels
            </Button>
            {isOwner && p.status === "received" && <Button type="button" size="sm" onClick={() => open("cost")}>Complete costing</Button>}
            {isOwner && p.status !== "cancelled" && <>
              <Button type="button" variant="outline" size="sm" onClick={() => open("header")}>Edit header</Button>
              <Button type="button" variant="outline" size="sm" onClick={() => open("void")}>Void inward</Button>
            </>}
            <Button type="button" size="sm" icon={Plus} shortcut="F6" onClick={() => setHash(routes.newInward)}>
              New inward
            </Button>
          </>
        }
      />
      {refreshError}

      <div className="grid gap-4 p-4 lg:grid-cols-[minmax(0,1fr)_24rem]">
        <Card as="section" depth="flat" className="min-w-0 space-y-3 p-4">
          <h2 className="text-sm font-semibold text-foreground">Items ({p.items.length})</h2>
          <div className="overflow-x-auto">
            <table className="w-full text-sm">
              <thead className="border-b border-border text-left text-xs text-muted-foreground">
                <tr>
                  <th className="w-8 py-2 text-center font-medium">#</th>
                  <th className="py-2 pr-3 font-medium">Item</th>
                  <th className="py-2 pr-3 text-right whitespace-nowrap font-medium">Qty</th>
                  {showCost ? (
                    <>
                      <th className="py-2 pr-3 text-right whitespace-nowrap font-medium">Cost rate</th>
                      <th className="py-2 pr-3 text-right whitespace-nowrap font-medium">Amount</th>
                    </>
                  ) : null}
                </tr>
              </thead>
              <tbody>
                {p.items.length === 0 ? (
                  <tr>
                    <td colSpan={showCost ? 5 : 3} className="py-8 text-center text-sm text-muted-foreground">
                      No items in this inward.
                    </td>
                  </tr>
                ) : null}
                {p.items.map((line, idx) => {
                  const basisPrefix = `${line.basis_unit_label} / `;
                  const sellLabel = line.measure_unit_label?.startsWith(basisPrefix)
                    ? line.measure_unit_label.slice(basisPrefix.length)
                    : undefined;
                  const sellUnit = sellLabel === "Piece" ? "pc" : sellLabel || "sell units";
                  const showPieceQty = line.measure != null && (
                    line.piece_qty !== line.entered_qty ||
                    (sellLabel !== line.entered_unit_label && sellUnit !== line.entered_unit_code)
                  );
                  return <tr key={line.id} className="border-b border-border align-middle">
                    <td className="py-2 pr-3 text-center text-xs text-muted-foreground tabular-nums">{idx + 1}</td>
                    <td className="py-2 pr-3">
                      <a href={routes.item(line.item_id)} className="font-medium text-foreground underline-offset-2 hover:underline">
                        {formatItemName({ name: line.item_name, brand_id: line.brand_id }, brands)}
                      </a>
                      <div className="font-mono text-xs text-muted-foreground">{line.sku_code}</div>
                    </td>
                    <td className="py-2 pr-3 text-right whitespace-nowrap tabular-nums">
                      {formatQty(line.entered_qty, line.entered_unit_code)}
                       {(line.entered_unit_id !== line.basis_unit_id || line.entered_qty !== line.basis_qty) &&
                         <span className="block text-xs text-muted-foreground">{formatQty(line.basis_qty, line.basis_unit_code)} in stock</span>}
                       {showPieceQty && <>
                         {" "}<span className="block text-xs text-muted-foreground">{formatQty(line.piece_qty, sellUnit)}</span>
                       </>}
                    </td>
                    {showCost ? (
                      <>
                        <td className="py-2 pr-3 text-right whitespace-nowrap">
                          {line.cost_rate_milli == null ? "Unknown" : `₹${rateInput(line.cost_rate_milli)} / ${line.cost_basis === "per_piece" ? "piece" : line.basis_unit_code}`}
                        </td>
                        <td className="py-2 pr-3 text-right whitespace-nowrap">
                          {line.line_total_paise == null ? "—" : <Money paise={line.line_total_paise} />}
                        </td>
                      </>
                    ) : null}
                  </tr>;
                })}
              </tbody>
            </table>
          </div>
        </Card>

        <div className="space-y-4">
          <Card as="section" depth="flat" className="space-y-2 p-4 text-sm">
            <h2 className="font-semibold text-foreground">Vendor</h2>
            {p.vendor_id !== null && isOwner ? (
              <VendorBlock vendorId={p.vendor_id} name={p.vendor_name} />
            ) : (
              <p className="text-muted-foreground">{p.vendor_name ?? "No vendor"}</p>
            )}
            <dl className="space-y-1 border-t border-border pt-2">
              <Fact label="Vendor bill" value={p.bill_number} />
              <Fact label="Bill date" value={formatYyyymmdd(p.date)} />
              <Fact label="Location" value={p.location_name} />
              <Fact label="Receipt kind" value={{ purchase: "Purchase", free: "Free goods", opening: "Opening stock" }[p.receipt_kind]} />
              <Fact label="Notes" value={p.notes} />
            </dl>
          </Card>

          {p.status === "received" && <Alert variant="info">Stock received. Awaiting owner costing.</Alert>}
          {isOwner && p.total != null && <Card as="section" depth="raised" className="space-y-2 bg-surface-raised p-4 text-sm">
            <h2 className="font-semibold text-foreground">Economics</h2>
            <dl className="space-y-1">
              {[
                ["Subtotal", p.subtotal_paise], ["Bill discount", p.discount_paise],
                ["Freight", p.freight_paise], ["Tax", p.tax_paise], ["Total", p.total],
                ["Paid", p.paid_paise], ["Balance", p.balance_paise],
              ].map(([label, value]) => typeof value === "number" && typeof label === "string" && (
                <div key={label} className="flex justify-between gap-3"><dt>{label}</dt><dd><Money paise={value} /></dd></div>
              ))}
            </dl>
          </Card>}
          {isOwner && !!p.payments?.length && <Card as="section" className="space-y-2 p-4 text-sm">
            <h2 className="font-semibold">Payments</h2>
            <ul className="space-y-2">{p.payments.map((payment) => <li key={payment.id} className="border-t border-border pt-2">
              <div className="flex justify-between gap-2"><span>{payment.mode.toUpperCase()}{payment.reference ? ` · ${payment.reference}` : ""}</span><Money paise={payment.amount_paise} /></div>
              {payment.reversed_at == null
                ? <Button type="button" variant="outline" size="sm" onClick={() => open(payment)}>Reverse payment</Button>
                : <p className="text-muted-foreground">Reversed{payment.reversal_reason ? ` · ${payment.reversal_reason}` : ""}</p>}
            </li>)}</ul>
          </Card>}
        </div>
      </div>
      {isOwner && action === "cost" && <InwardCosting receipt={p} busy={busy} error={error} onClose={close}
        onComplete={(req) => void mutate(() => intent.run("cmd_complete_inward", p.id, req, completeInward), true, true)} />}
      {isOwner && action === "header" && <EditInwardHeader receipt={p} error={error} busy={busy} onClose={close}
        onSave={(patch) => void mutate(() => intent.run("cmd_update_inward_header", p.id, { id: p.id, patch }, (req, requestId) =>
          updateInwardHeader(req.id, req.patch, requestId)))} />}
      {isOwner && action === "void" && <InwardReasonDialog title="Void inward" error={error} busy={busy} onClose={close}
        description={pendingPayment ? "Reverse the active payment first. Void never reverses a payment automatically." : "Reverses the stock posted by this receipt."}
        onConfirm={(reason) => void mutate(() => intent.run("cmd_void_inward", p.id, { id: p.id, reason }, (req, requestId) =>
          voidInward(req.id, req.reason, requestId)), true, true)} />}
      {isOwner && action && typeof action === "object" && <InwardReasonDialog title="Reverse vendor payment" error={error} busy={busy} onClose={close}
        description="Records a payment reversal without voiding the receipt."
        onConfirm={(reason) => void mutate(() => intent.run("cmd_reverse_vendor_payment", action.id, { payment_id: action.id, reason }, (req, requestId) =>
          reverseInwardPayment(req.payment_id, req.reason, requestId)), false, true)} />}
      {intent.dialog}
    </div>
  );
}

function InwardReasonDialog({ title, description, error, busy, onClose, onConfirm }: {
  title: string;
  description: string;
  error: string;
  busy: boolean;
  onClose: () => void;
  onConfirm: (reason: string) => void;
}) {
  const [reason, setReason] = useState("");
  return <InlineDialog open title={title} description={description} onClose={onClose} dismissible={!busy}>
    <form className="space-y-3" onSubmit={(e) => {
      e.preventDefault();
      if (reason.trim() && !busy) onConfirm(reason.trim());
    }}>
      <Field label="Reason" htmlFor="inward-action-reason">
        <textarea id="inward-action-reason" disabled={busy} required maxLength={2000} className="input min-h-20 w-full p-2"
          value={reason} onChange={(e) => setReason(e.target.value)} />
      </Field>
      {error && <Alert variant="destructive">{error}</Alert>}
      <Button type="submit" variant="destructive" disabled={!reason.trim()} loading={busy}>{title}</Button>
    </form>
  </InlineDialog>;
}

function EditInwardHeader({ receipt, busy, error, onClose, onSave }: {
  receipt: InwardReceipt;
  busy: boolean;
  error: string;
  onClose: () => void;
  onSave: (patch: InwardHeaderPatch) => void;
}) {
  const [number, setNumber] = useState(receipt.bill_number ?? "");
  const [date, setDate] = useState(receipt.date);
  const [notes, setNotes] = useState(receipt.notes ?? "");
  const patch = {
    ...(number.trim() !== (receipt.bill_number ?? "") && { bill_number: number.trim() || null }),
    ...(date !== receipt.date && { date }),
    ...(notes.trim() !== (receipt.notes ?? "") && { notes: notes.trim() || null }),
  };
  const changed = Object.keys(patch).length > 0;
  return <InlineDialog open title="Edit inward header" description="Changes record the old and new values. Quantities and stock do not change." onClose={onClose} dismissible={!busy}>
    <form className="space-y-3" onSubmit={(e) => {
      e.preventDefault();
      if (changed && !busy) onSave(patch);
    }}>
      <Field label="Vendor bill no" htmlFor="edit-inward-number" hint={`Current: ${receipt.bill_number ?? "None"}`}>
        <input id="edit-inward-number" disabled={busy} maxLength={250} className="input h-10 w-full px-3" value={number} onChange={(e) => setNumber(e.target.value)} />
      </Field>
      <Field label="Bill date" hint={`Current: ${formatYyyymmdd(receipt.date)}`}>
        <fieldset disabled={busy}><DatePicker value={date} onChange={setDate} maxDate={todayLocalYyyymmdd()} /></fieldset>
      </Field>
      <Field label="Notes" htmlFor="edit-inward-notes" hint={`Current: ${receipt.notes ?? "None"}`}>
        <textarea id="edit-inward-notes" disabled={busy} maxLength={4000} className="input min-h-20 w-full p-2" value={notes} onChange={(e) => setNotes(e.target.value)} />
      </Field>
      {error && <Alert variant="destructive">{error}</Alert>}
      <Button type="submit" disabled={!changed} loading={busy}>Save header</Button>
    </form>
  </InlineDialog>;
}

function Fact({ label, value }: { label: string; value: string | null }) {
  if (!value) return null;
  return (
    <div className="flex items-start justify-between gap-3">
      <dt className="text-muted-foreground">{label}</dt>
      <dd className="text-right text-foreground">{value}</dd>
    </div>
  );
}

/** Vendor name, what the shop owes them and a link to their ledger. */
function VendorBlock({ vendorId, name }: { vendorId: number; name: string | null }) {
  const outstanding = useQuery({
    queryKey: ["vendor-outstanding", vendorId],
    queryFn: () => vendorOutstanding(vendorId),
  });
  const href = routes.vendor(vendorId);
  return (
    <div className="space-y-1">
      <a href={href} className="font-medium text-foreground underline-offset-2 hover:underline">
        {name ?? "Vendor"}
      </a>
      <div className="flex items-center justify-between gap-2">
        <span className="text-muted-foreground">Balance owed</span>
        {outstanding.data ? (
          <Money paise={outstanding.data.outstanding} balance="payable" />
        ) : outstanding.error ? (
          <button type="button" onClick={() => void outstanding.refetch()} className="text-xs text-muted-foreground underline">
            Unavailable · Retry
          </button>
        ) : (
          <Skeleton className="h-4 w-16" />
        )}
      </div>
      <a href={href} className="inline-block text-xs font-medium text-primary underline-offset-2 hover:underline">
        Ledger →
      </a>
    </div>
  );
}
