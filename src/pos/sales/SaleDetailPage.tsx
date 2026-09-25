import { useState, type ReactNode } from "react";
import { useQuery } from "@tanstack/react-query";
import { Download, FilePenLine, Pencil, Printer, RotateCcw, Share2 } from "lucide-react";
import {
  ActionMenu,
  Badge,
  Button,
  Card,
  EmptyState,
  LoadError,
  Money,
  PageHeader,
  Skeleton,
} from "../../components/ui";
import { getSale, listReturnsPaged } from "../api";
import { safeDownloadSalePdfById, safePrintSaleById, safeShareSalePdfById } from "./printOrDownload";
import { ConvertQuotationDialog, ConvertToFbillDialog } from "./ConvertDialogs";
import { KIND_LABEL, saleStatus } from "./saleStatus";
import { CustomerChip } from "../../domain/customers/CustomerChip";
import { computeLineValue } from "@/lib/cartMath";
import { formatDateTime, formatDateTimeFull } from "../../lib/date";
import { INLINE_ERROR_META } from "../../lib/query";
import { useShortcut } from "../../lib/shortcuts";
import { setHash } from "../../lib/navigate";
import { routes } from "../../lib/routes";
import { withLastQuery } from "../../lib/hooks/useHashQuery";
import type { Sale } from "../types";

export function SaleDetailPage({ id }: { id: number }) {
  const back = { label: "Sales", href: withLastQuery(routes.sales) };
  const query = useQuery({ queryKey: ["sale", id], queryFn: () => getSale(id), meta: INLINE_ERROR_META });

  if (query.data) {
    // A failed refresh keeps the loaded bill on screen, with a note.
    const refreshError = query.isError ? (
      <LoadError compact error={query.error} title="Couldn't refresh" onRetry={() => void query.refetch()} className="px-4 pt-3" />
    ) : null;
    return <SaleDetail sale={query.data} back={back} refreshError={refreshError} />;
  }

  const backButton = (
    <Button type="button" variant="outline" onClick={() => setHash(back.href)}>
      Back to sales
    </Button>
  );
  return (
    <div>
      <PageHeader back={back} title="Sale" />
      {query.isPending ? (
        <div className="grid gap-4 p-4 lg:grid-cols-[minmax(0,1fr)_24rem]" role="status" aria-label="Loading sale">
          <Skeleton variant="card" className="h-64" />
          <Skeleton variant="card" className="h-64" />
        </div>
      ) : query.isError ? (
        // A failed load is not "doesn't exist": the bill is probably fine, so offer Retry.
        <div className="space-y-3 p-4">
          <LoadError error={query.error} title="Couldn't load this sale" onRetry={() => void query.refetch()} />
          {backButton}
        </div>
      ) : (
        <EmptyState
          title={`Bill #${id} doesn't exist`}
          description="It may have been typed or linked wrong."
          primary={backButton}
        />
      )}
    </div>
  );
}

function SaleDetail({
  sale,
  back,
  refreshError,
}: {
  sale: Sale;
  back: { label: string; href: string };
  refreshError: ReactNode;
}) {
  const [busy, setBusy] = useState(false);
  const [dialog, setDialog] = useState<"quotation" | "fbill" | null>(null);
  const isBill = sale.status === "final";
  const isQuotation = sale.status === "quotation";
  const status = saleStatus(sale);

  const run = (action: (saleId: number) => Promise<void>) => {
    if (busy) return;
    setBusy(true);
    void action(sale.id).finally(() => setBusy(false));
  };
  const print = () => run(safePrintSaleById);
  useShortcut({ key: "p", ctrl: true, description: "Print", onMatch: print });

  // Formula lines can't be returned (ADR-013); FBills and quotations have no returns (Q17a).
  const returnable = sale.items.some((l) => l.kind !== "formula" && l.returned_qty < l.qty);
  const hasReturnedLines = sale.items.some((l) => l.returned_qty > 0);
  const lineDiscounts = sale.items.reduce((sum, l) => sum + l.line_discount, 0);

  const meta = [
    KIND_LABEL[sale.status],
    formatDateTimeFull(sale.created_at),
    sale.created_by_name ? `by ${sale.created_by_name}` : null,
    isQuotation && sale.validity_days ? `valid ${sale.validity_days} days` : null,
  ]
    .filter(Boolean)
    .join(" · ");

  // Exactly one filled button, chosen by the record's state.
  let primary: ReactNode;
  if (isQuotation && sale.converted_to_id) {
    const toId = sale.converted_to_id;
    primary = (
      <Button type="button" size="sm" onClick={() => setHash(routes.sale(toId))}>
        Converted to {sale.converted_to_no} →
      </Button>
    );
  } else if (isQuotation) {
    primary = (
      <Button type="button" size="sm" onClick={() => setDialog("quotation")}>
        Convert to bill
      </Button>
    );
  } else if (sale.status === "fbill") {
    primary = (
      <Button type="button" size="sm" icon={Pencil} onClick={() => setHash(routes.editSale(sale.id))}>
        Edit
      </Button>
    );
  }
  const printButton = (
    <Button
      type="button"
      size="sm"
      variant={primary ? "outline" : "default"}
      icon={Printer}
      shortcut="Ctrl+P"
      disabled={busy}
      onClick={print}
    >
      Print
    </Button>
  );

  return (
    <div>
      <PageHeader
        back={back}
        title={sale.no}
        titleAddon={
          <Badge variant={status.variant} size="sm">
            {status.text}
          </Badge>
        }
        description={meta}
        actions={
          <>
            {primary}
            {printButton}
            {isBill ? (
              <span title={returnable ? undefined : "Everything returnable on this bill has been returned"}>
                <Button
                  type="button"
                  size="sm"
                  variant="outline"
                  icon={RotateCcw}
                  disabled={!returnable}
                  onClick={() => setHash(`${routes.newReturn}?preLink=${sale.id}`)}
                >
                  Return items
                </Button>
              </span>
            ) : null}
            <ActionMenu
              label={`More actions for ${sale.no}`}
              actions={[
                { label: "Download PDF", icon: Download, disabled: busy, onSelect: () => run(safeDownloadSalePdfById) },
                { label: "Share", icon: Share2, disabled: busy, onSelect: () => run(safeShareSalePdfById) },
                ...(isBill ? [{ label: "Convert to FBill", icon: FilePenLine, onSelect: () => setDialog("fbill") }] : []),
              ]}
            />
          </>
        }
      />
      {refreshError}

      <div className="grid gap-4 p-4 lg:grid-cols-[minmax(0,1fr)_24rem]">
        <div className="min-w-0 space-y-4">
          <Card as="section" depth="flat" className="space-y-3 p-4">
            <h2 className="text-sm font-semibold text-foreground">Items ({sale.items.length})</h2>
            <div className="overflow-x-auto">
              <table className="w-full text-sm">
                <thead className="border-b border-border text-left text-xs text-muted-foreground">
                  <tr>
                    <th className="w-8 py-2 text-center font-medium">#</th>
                    <th className="py-2 font-medium">Item</th>
                    <th className="py-2 text-right font-medium">Qty</th>
                    {hasReturnedLines ? <th className="py-2 text-right font-medium">Ret</th> : null}
                    <th className="py-2 text-right font-medium">Rate</th>
                    <th className="py-2 text-right font-medium">Disc</th>
                    <th className="py-2 text-right font-medium">Amount</th>
                  </tr>
                </thead>
                <tbody>
                  {sale.items.length === 0 ? (
                    <tr>
                      <td colSpan={7} className="py-8 text-center text-sm text-muted-foreground">
                        No items on this sale.
                        <div className="mt-1 text-xs">
                          (Header totals <Money paise={sale.total} /> were saved, but the line items did not load.
                          This can happen after a partial data update — try reloading.)
                        </div>
                      </td>
                    </tr>
                  ) : null}
                  {sale.items.map((line, idx) => (
                    <tr key={line.id} className="border-b border-border align-middle">
                      <td className="py-2 text-center text-xs text-muted-foreground tabular-nums">{idx + 1}</td>
                      <td className="py-2">
                        <div className="font-medium text-foreground">{line.display_name}</div>
                        {line.sku_code || line.shade_note ? (
                          <div className="text-xs text-muted-foreground">
                            {line.sku_code ? <span className="font-mono">{line.sku_code}</span> : null}
                            {line.sku_code && line.shade_note ? " · " : null}
                            {line.shade_note ? `shade ${line.shade_note}` : null}
                          </div>
                        ) : null}
                      </td>
                      <td className="py-2 text-right tabular-nums">
                        {line.qty}
                        {line.unit_type && line.unit_type !== "pcs" ? ` ${line.unit_type}` : ""}
                      </td>
                      {hasReturnedLines ? (
                        <td className="py-2 text-right tabular-nums">{line.returned_qty > 0 ? line.returned_qty : "—"}</td>
                      ) : null}
                      <td className="py-2 text-right">
                        <Money paise={line.price} />
                      </td>
                      <td className="py-2 text-right">
                        {line.line_discount > 0 ? <Money paise={line.line_discount} /> : <span className="text-muted-foreground">—</span>}
                      </td>
                      <td className="py-2 text-right">
                        <Money paise={computeLineValue(line.qty, line.price, line.line_discount)} />
                      </td>
                    </tr>
                  ))}
                </tbody>
              </table>
            </div>
          </Card>

          {isBill ? <ReturnsSection saleId={sale.id} /> : null}
        </div>

        <div className="space-y-4">
          <Card as="section" depth="flat" className="space-y-1 p-4">
            <h2 className="text-sm font-semibold text-foreground">Customer</h2>
            <CustomerChip customerId={sale.customer_id} name={sale.customer_name} />
          </Card>

          <Card as="section" depth="raised" className="space-y-2 bg-surface-raised p-4 text-sm">
            <h2 className="font-semibold text-foreground">Totals</h2>
            {/* sale.subtotal is net of line discounts; show the gross so the rows add up. */}
            <TotalRow label="Subtotal" paise={sale.subtotal + lineDiscounts} />
            {lineDiscounts > 0 ? <TotalRow label="Line discounts" paise={-lineDiscounts} /> : null}
            {sale.bill_discount > 0 ? <TotalRow label="Bill discount" paise={-sale.bill_discount} /> : null}
            <div className="flex items-center justify-between gap-3 border-t border-border pt-2 font-medium">
              <span className="text-foreground">Total</span>
              <Money paise={sale.total} className="text-foreground" />
            </div>
            {isQuotation ? null : (
              <>
                <TotalRow label="Paid" paise={sale.paid_amount} />
                {sale.payment_modes.length > 0 ? (
                  <p className="text-right text-xs text-muted-foreground">
                    {sale.payment_modes.map((m, i) => (
                      <span key={`${m.mode}-${i}`}>
                        {i > 0 ? " · " : null}
                        <span className="capitalize">{m.mode}</span> <Money paise={m.amount} />
                      </span>
                    ))}
                  </p>
                ) : null}
                <div className="flex items-center justify-between gap-3 font-medium">
                  <span className="text-foreground">Balance due</span>
                  <Money paise={sale.total - sale.paid_amount} balance="receivable" />
                </div>
              </>
            )}
          </Card>

          {sale.converted_from_id || sale.converted_to_id ? (
            <Card as="section" depth="flat" className="space-y-1 p-4 text-sm">
              <h2 className="font-semibold text-foreground">Links</h2>
              {sale.converted_from_id ? (
                <a className="block text-primary hover:underline" href={routes.sale(sale.converted_from_id)}>
                  Converted from {sale.converted_from_no} →
                </a>
              ) : null}
              {sale.converted_to_id ? (
                <a className="block text-primary hover:underline" href={routes.sale(sale.converted_to_id)}>
                  Converted to {sale.converted_to_no} →
                </a>
              ) : null}
            </Card>
          ) : null}
        </div>
      </div>

      <ConvertQuotationDialog
        sale={dialog === "quotation" ? sale : null}
        onClose={() => setDialog(null)}
        onConverted={(newId) => {
          setDialog(null);
          setHash(routes.sale(newId));
        }}
      />
      <ConvertToFbillDialog sale={dialog === "fbill" ? sale : null} onClose={() => setDialog(null)} />
    </div>
  );
}

function TotalRow({ label, paise }: { label: string; paise: number }) {
  return (
    <div className="flex items-center justify-between gap-3">
      <span className="text-muted-foreground">{label}</span>
      <Money paise={paise} className="text-foreground" />
    </div>
  );
}

function ReturnsSection({ saleId }: { saleId: number }) {
  // Under the returns list key, so saving a return (invalidateList) refreshes it.
  const returns = useQuery({
    queryKey: ["list", "cmd_list_sale_returns_paged", { sale_id: saleId }],
    queryFn: () =>
      listReturnsPaged({ limit: 100, offset: 0, sort_field: "created_at", sort_dir: "asc", filters: { sale_id: saleId } }),
    meta: INLINE_ERROR_META,
  });
  const retry = () => void returns.refetch();

  return (
    <Card as="section" depth="flat" className="space-y-2 p-4">
      <h2 className="text-sm font-semibold text-foreground">Returns against this bill</h2>
      {returns.isPending ? (
        <Skeleton className="h-5 w-full" />
      ) : returns.data === undefined ? (
        <LoadError compact error={returns.error} title="Returns unavailable" onRetry={retry} />
      ) : returns.data.rows.length === 0 ? (
        <p className="text-sm text-muted-foreground">No returns</p>
      ) : (
        <ul className="divide-y divide-border text-sm">
          {returns.data.rows.map((r) => (
            <li key={r.id}>
              <a
                href={routes.saleReturn(r.id)}
                className="flex items-center gap-3 py-2 hover:bg-surface-sunken"
              >
                <span className="font-mono text-foreground">{r.no}</span>
                <span className="text-muted-foreground">{formatDateTime(r.created_at)}</span>
                <span className="ml-auto">
                  refund <Money paise={r.refund_total} />
                </span>
              </a>
            </li>
          ))}
        </ul>
      )}
      {returns.isError && returns.data ? (
        <LoadError compact error={returns.error} title="Couldn't refresh" onRetry={retry} />
      ) : null}
    </Card>
  );
}
