// Return detail — template B: read-only view of a past return, with links to
// its bill and customer.

import { useState, type ReactNode } from "react";
import { useQuery } from "@tanstack/react-query";
import { Printer, Receipt } from "lucide-react";

import { Button, Card, EmptyState, LoadError, Money, PageHeader, Skeleton } from "../../components/ui";
import { getSaleReturn } from "../../domain/ipc";
import type { SaleReturn } from "../../domain/types";
import { CustomerChip } from "../../domain/customers/CustomerChip";
import { formatDateTimeFull, formatYyyymmdd, todayLocalYyyymmdd } from "../../lib/date";
import { useShortcut } from "../../lib/shortcuts";
import { setHash } from "../../lib/navigate";
import { routes } from "../../lib/routes";
import { withLastQuery } from "../../lib/hooks/useHashQuery";
import { useSecurity } from "../../lib/security/state";
import { safePrintReturnById } from "./printOrDownload";
import { paymentModeLabel } from "./SplitPayment";
import { savedRefundAmount } from "./refundable";
import { snapshotQuantity } from "./rates";

export function ReturnDetailPage({ id }: { id: number }) {
  const back = { label: "Returns", href: withLastQuery(routes.returns) };
  // Returns never change after they are saved, so nothing invalidates this key.
  const query = useQuery({ queryKey: ["sale-return", id], queryFn: () => getSaleReturn(id) });

  if (query.data) {
    const refreshError = query.isError ? (
      <LoadError compact error={query.error} title="Couldn't refresh" onRetry={() => void query.refetch()} className="px-4 pt-3" />
    ) : null;
    return <ReturnDetail ret={query.data} back={back} refreshError={refreshError} />;
  }

  const backButton = (
    <Button type="button" variant="outline" onClick={() => setHash(back.href)}>
      Back to returns
    </Button>
  );
  return (
    <div>
      <PageHeader back={back} title="Return" />
      {query.isPending ? (
        <div className="grid gap-4 p-4 lg:grid-cols-[minmax(0,1fr)_24rem]" role="status" aria-label="Loading return">
          <Skeleton variant="card" className="h-64" />
          <Skeleton variant="card" className="h-64" />
        </div>
      ) : query.isError ? (
        <div className="space-y-3 p-4">
          <LoadError error={query.error} title="Couldn't load this return" onRetry={() => void query.refetch()} />
          {backButton}
        </div>
      ) : (
        <EmptyState
          title={`Return #${id} doesn't exist`}
          description="It may have been typed or linked wrong."
          primary={backButton}
        />
      )}
    </div>
  );
}

function ReturnDetail({
  ret,
  back,
  refreshError,
}: {
  ret: SaleReturn;
  back: { label: string; href: string };
  refreshError: ReactNode;
}) {
  const role = useSecurity((state) => state.session.user?.role);
  const canOpenBill = role === "owner" || (role === "cashier" && ret.sale_date === todayLocalYyyymmdd());
  const [busy, setBusy] = useState(false);
  const print = () => {
    if (busy) return;
    setBusy(true);
    void safePrintReturnById(ret.id).finally(() => setBusy(false));
  };
  useShortcut({ key: "p", ctrl: true, description: "Print", onMatch: print });

  const meta = [
    formatDateTimeFull(ret.created_at),
    ret.created_by_name ? `by ${ret.created_by_name}` : null,
    ret.reason ? `Reason: ${ret.reason}` : null,
  ]
    .filter(Boolean)
    .join(" · ");

  return (
    <div>
      <PageHeader
        back={back}
        title={ret.no}
        description={meta}
        actions={
          <>
            <Button type="button" size="sm" icon={Printer} shortcut="Ctrl+P" disabled={busy} onClick={print}>
              Print
            </Button>
            {canOpenBill ? (
              <Button type="button" size="sm" variant="outline" icon={Receipt} onClick={() => setHash(routes.sale(ret.sale_id))}>
                Open bill
              </Button>
            ) : null}
          </>
        }
      />
      {refreshError}

      <div className="grid gap-4 p-4 lg:grid-cols-[minmax(0,1fr)_24rem]">
        <Card as="section" depth="flat" className="min-w-0 space-y-3 p-4">
          <h2 className="text-sm font-semibold text-foreground">Items ({ret.lines.length})</h2>
          <div className="overflow-x-auto">
            <table className="w-full text-sm">
              <thead className="border-b border-border text-left text-xs text-muted-foreground">
                <tr>
                  <th className="w-8 py-2 text-center font-medium">#</th>
                  <th className="py-2 pr-3 font-medium">Item</th>
                  <th className="py-2 pr-3 text-right whitespace-nowrap font-medium">Qty</th>
                  <th className="py-2 pr-3 text-right whitespace-nowrap font-medium">Rate</th>
                  <th className="py-2 pr-3 text-right whitespace-nowrap font-medium">Refund</th>
                </tr>
              </thead>
              <tbody>
                {ret.lines.length === 0 ? (
                  <tr>
                    <td colSpan={5} className="py-8 text-center text-sm text-muted-foreground">
                      No items in this return.
                    </td>
                  </tr>
                ) : null}
                {ret.lines.map((line, idx) => {
                  const amount = savedRefundAmount(line);
                  return (
                    <tr key={`${line.sale_item_id}-${idx}`} className="border-b border-border align-middle">
                      <td className="py-2 pr-3 text-center text-xs text-muted-foreground tabular-nums">{idx + 1}</td>
                      <td className="py-2 pr-3">
                        {line.item_id !== null ? (
                          <a href={routes.item(line.item_id)} className="font-medium text-foreground underline-offset-2 hover:underline">
                            {line.item_name}
                          </a>
                        ) : (
                          <div className="font-medium text-foreground">{line.item_name}</div>
                        )}
                        {line.shade_note ? (
                          <div className="text-xs text-muted-foreground">shade {line.shade_note}</div>
                        ) : null}
                      </td>
                      <td className="py-2 pr-3 text-right whitespace-nowrap tabular-nums">
                        {(() => {
                          const { qty, unit, basis } = snapshotQuantity(line);
                          return `${qty}${unit === "pcs" ? "" : ` ${unit}`}${basis ? ` (${basis})` : ""}`;
                        })()}
                      </td>
                      <td className="py-2 pr-3 text-right whitespace-nowrap">
                        <Money paise={line.refund_paise} />
                      </td>
                      <td className="py-2 pr-3 text-right whitespace-nowrap">
                        {amount === undefined ? "Unavailable" : <Money paise={amount} />}
                      </td>
                    </tr>
                  );
                })}
              </tbody>
            </table>
          </div>
        </Card>

        <div className="space-y-4">
          <Card as="section" depth="flat" className="space-y-2 p-4">
            <h2 className="text-sm font-semibold text-foreground">Bill &amp; customer</h2>
            <p className="text-sm">
              {canOpenBill ? (
                <a className="font-mono text-primary hover:underline" href={routes.sale(ret.sale_id)}>
                  {ret.sale_no}
                </a>
              ) : <span className="font-mono">{ret.sale_no}</span>}
              {ret.sale_date ? <span className="text-muted-foreground"> · billed {formatYyyymmdd(ret.sale_date)}</span> : null}
            </p>
            <CustomerChip customerId={ret.customer_id} name={ret.customer_name} />
          </Card>

          <Card as="section" depth="raised" className="space-y-2 bg-surface-raised p-4 text-sm">
            <h2 className="font-semibold text-foreground">Refund</h2>
            {ret.payment_modes.map((m, i) => (
              <div key={`${m.mode}-${i}`} className="flex items-center justify-between gap-3">
                <span className="text-muted-foreground">{paymentModeLabel(m.mode)}</span>
                <Money paise={m.amount} className="text-foreground" />
              </div>
            ))}
            <div className="flex items-center justify-between gap-3 border-t border-border pt-2 font-medium">
              <span className="text-foreground">Total refunded</span>
              <Money paise={ret.refund_total} className="text-foreground" />
            </div>
          </Card>
        </div>
      </div>
    </div>
  );
}
