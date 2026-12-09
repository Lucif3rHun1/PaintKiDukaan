// Inward detail — template B: read-only view of a past inward, with links to
// its vendor and to each item. Cost figures are owner only.

import { useState, type ReactNode } from "react";
import { useQuery } from "@tanstack/react-query";
import { Plus, Printer } from "lucide-react";

import { Button, Card, EmptyState, LoadError, Money, PageHeader, Skeleton } from "../../components/ui";
import { getPurchase } from "../api";
import type { Purchase } from "../types";
import { vendorOutstanding } from "../../domain/vendors/api";
import { listBrands } from "../../domain/items/api";
import { formatItemName } from "../../domain/items/display";
import { seedLabels } from "../../barcodes/seed";
import { formatDateTimeFull, formatYyyymmdd } from "../../lib/date";
import { formatQty } from "../../lib/format/qty";
import { useShortcut } from "../../lib/shortcuts";
import { useSecurity } from "../../lib/security/state";
import { setHash } from "../../lib/navigate";
import { routes } from "../../lib/routes";
import { withLastQuery } from "../../lib/hooks/useHashQuery";

export function InwardDetailPage({ id }: { id: number }) {
  const back = { label: "Inward", href: withLastQuery(routes.inward) };
  // Inwards never change after they are saved, so nothing invalidates this key.
  const query = useQuery({ queryKey: ["purchase", id], queryFn: () => getPurchase(id) });

  if (query.data) {
    const refreshError = query.isError ? (
      <LoadError compact error={query.error} title="Couldn't refresh" onRetry={() => void query.refetch()} className="px-4 pt-3" />
    ) : null;
    return <InwardDetail purchase={query.data} back={back} refreshError={refreshError} />;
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
}: {
  purchase: Purchase;
  back: { label: string; href: string };
  refreshError: ReactNode;
}) {
  // The backend zeroes cost below owner; hide those columns rather than show ₹0.
  const isOwner = useSecurity((s) => s.session.user?.role === "owner");
  // Until brands load (or if they fail) names show without the brand.
  const brands = useQuery({ queryKey: ["brands"], queryFn: listBrands }).data ?? [];
  const [busy, setBusy] = useState(false);
  const printLabels = () => {
    if (busy || p.items.length === 0) return;
    setBusy(true);
    void seedLabels(p.items, p.purchase_number).finally(() => setBusy(false));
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
        description={meta}
        actions={
          <>
            <Button
              type="button"
              size="sm"
              variant="outline"
              icon={Printer}
              shortcut="Ctrl+P"
              disabled={busy || p.items.length === 0}
              onClick={printLabels}
            >
              Print labels
            </Button>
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
                  {isOwner ? (
                    <>
                      <th className="py-2 pr-3 text-right whitespace-nowrap font-medium">Cost/u</th>
                      <th className="py-2 pr-3 text-right whitespace-nowrap font-medium">Amount</th>
                    </>
                  ) : null}
                </tr>
              </thead>
              <tbody>
                {p.items.length === 0 ? (
                  <tr>
                    <td colSpan={isOwner ? 5 : 3} className="py-8 text-center text-sm text-muted-foreground">
                      No items in this inward.
                    </td>
                  </tr>
                ) : null}
                {p.items.map((line, idx) => (
                  <tr key={`${line.item_id}-${idx}`} className="border-b border-border align-middle">
                    <td className="py-2 pr-3 text-center text-xs text-muted-foreground tabular-nums">{idx + 1}</td>
                    <td className="py-2 pr-3">
                      <a href={routes.item(line.item_id)} className="font-medium text-foreground underline-offset-2 hover:underline">
                        {formatItemName({ name: line.item_name, brand_id: line.brand_id }, brands)}
                      </a>
                      <div className="font-mono text-xs text-muted-foreground">{line.sku_code}</div>
                    </td>
                    <td className="py-2 pr-3 text-right whitespace-nowrap tabular-nums">
                      {formatQty(line.qty, line.unit)}
                      {line.purchase_unit_label ? (
                        <span className="block text-xs text-muted-foreground">
                          {line.purchase_unit_label}
                          {line.qty_per_purchase_unit && line.qty_per_purchase_unit !== 1
                            ? ` · ${+(line.qty / line.qty_per_purchase_unit).toFixed(3)} × ${line.qty_per_purchase_unit}`
                            : ""}
                        </span>
                      ) : null}
                    </td>
                    {isOwner ? (
                      <>
                        <td className="py-2 pr-3 text-right whitespace-nowrap">
                          <Money paise={line.unit_price_paise} />
                        </td>
                        <td className="py-2 pr-3 text-right whitespace-nowrap">
                          <Money paise={line.line_total_paise} />
                        </td>
                      </>
                    ) : null}
                  </tr>
                ))}
              </tbody>
            </table>
          </div>
        </Card>

        <div className="space-y-4">
          <Card as="section" depth="flat" className="space-y-2 p-4 text-sm">
            <h2 className="font-semibold text-foreground">Vendor</h2>
            {p.vendor_id !== null ? (
              <VendorBlock vendorId={p.vendor_id} name={p.vendor_name} />
            ) : (
              <p className="text-muted-foreground">No vendor</p>
            )}
            <dl className="space-y-1 border-t border-border pt-2">
              <Fact label="Vendor bill" value={p.bill_number} />
              <Fact label="Bill date" value={formatYyyymmdd(p.date)} />
              <Fact label="Location" value={p.location_name} />
              <Fact label="Notes" value={p.notes} />
            </dl>
          </Card>

          <Card as="section" depth="raised" className="space-y-2 bg-surface-raised p-4 text-sm">
            <h2 className="font-semibold text-foreground">Totals</h2>
            <div className="flex items-center justify-between gap-3">
              <span className="text-muted-foreground">Lines</span>
              <span className="tabular-nums text-foreground">{p.line_count}</span>
            </div>
            <div className="flex items-center justify-between gap-3 border-t border-border pt-2 font-medium">
              <span className="text-foreground">Total</span>
              <Money paise={p.total} className="text-foreground" />
            </div>
          </Card>
        </div>
      </div>
    </div>
  );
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
