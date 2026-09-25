import { useQuery } from "@tanstack/react-query";

import { Badge, LoadError, Money, Skeleton } from "../../components/ui";
import { toTitleCase } from "../../lib/format/titleCase";
import { INLINE_ERROR_META } from "../../lib/query";
import { routes } from "../../lib/routes";
import { getCustomer } from "../ipc";
import { customerOutstanding } from "./api";

interface Props {
  customerId: number | null;
  /** Shown until the customer loads (the name saved on the record). */
  name?: string | null;
}

/** The party on a bill or return: name, phone, badges, balance due and a link to the ledger. */
export function CustomerChip({ customerId, name }: Props) {
  const customer = useQuery({
    queryKey: ["customer", customerId],
    queryFn: () => getCustomer(customerId as number),
    enabled: customerId !== null,
    meta: INLINE_ERROR_META,
  });
  const outstanding = useQuery({
    queryKey: ["customer-outstanding", customerId],
    queryFn: () => customerOutstanding(customerId as number),
    enabled: customerId !== null,
    meta: INLINE_ERROR_META,
  });

  if (customerId === null) return <p className="text-sm text-muted-foreground">Walk-in</p>;
  const c = customer.data;
  const href = routes.customer(customerId);

  return (
    <div className="space-y-1 text-sm">
      <div className="flex flex-wrap items-center gap-2">
        <a href={href} className="font-medium text-foreground underline-offset-2 hover:underline">
          {toTitleCase(c?.name ?? name ?? `Customer #${customerId}`)}
        </a>
        {c?.is_flagged ? <Badge variant="warning" size="sm">Flagged</Badge> : null}
        {c && !c.is_active ? <Badge variant="muted" size="sm">Archived</Badge> : null}
      </div>
      {c?.phone ? <p className="font-mono text-xs text-muted-foreground">{c.phone}</p> : null}
      {customer.error ? <LoadError error={customer.error} compact onRetry={() => void customer.refetch()} /> : null}
      <div className="flex items-center justify-between gap-2">
        <span className="text-muted-foreground">Balance due</span>
        {outstanding.data ? (
          <Money paise={outstanding.data.outstanding} balance="receivable" />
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
