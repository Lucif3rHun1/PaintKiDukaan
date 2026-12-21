// Held bills: parked carts waiting for a customer. Resume loads one back into the
// counter (#/sales/held/:id); Delete removes it after confirmation.

import { useMemo, useState } from "react";
import { useQuery, useQueryClient } from "@tanstack/react-query";
import { Pause, Play, Trash2 } from "lucide-react";

import { Badge, Button, DataList, EmptyState, Money, PageHeader } from "../../components/ui";
import type { ColumnDef } from "../../components/ui";
import { ConfirmDialog } from "../../shell/components/ConfirmDialog";
import { toast } from "../../lib/feedback/toast";
import { extractError } from "../../lib/extractError";
import { setHash } from "../../lib/navigate";
import { HELD_BILLS_QUERY_KEY, invalidateHeldBills } from "../../lib/query/invalidateList";
import { routes } from "../../lib/routes";
import { useDialogWrite } from "../../lib/useWriteIntent";
import { useClaimedWrite } from "../../lib/useClaimedWrite";
import { deleteHeldBill, listHeldBills } from "../api";
import type { HeldBill } from "../types";

export function HeldBillsPage() {
  const queryClient = useQueryClient();
  const list = useQuery({ queryKey: HELD_BILLS_QUERY_KEY, queryFn: listHeldBills });
  const [pending, setPending] = useState<HeldBill | null>(null);
  const write = useDialogWrite();
  const intent = useClaimedWrite(() => invalidateHeldBills(queryClient), pending?.id);

  function remove() {
    if (!pending) return;
    void write.submit(async (live) => {
      const result = await intent.run("cmd_delete_held_bill", pending.id, pending.id, deleteHeldBill);
      if (!result || !live()) return;
      setPending(null);
      toast.success("Held bill deleted");
      void invalidateHeldBills(queryClient);
    }, (error) => toast.error(extractError(error)));
  }

  const columns = useMemo<ColumnDef<HeldBill>[]>(
    () => [
      {
        id: "no",
        header: "Held No",
        width: "8rem",
        cell: (b) => <span className="font-mono tabular-nums text-foreground">{b.no}</span>,
      },
      {
        id: "customer",
        header: "Customer",
        flex: true,
        minWidth: "8rem",
        cell: (b) =>
          b.customer_name ? (
            <span className="block truncate text-foreground" title={b.customer_name}>{b.customer_name}</span>
          ) : (
            <span className="text-muted-foreground">Walk-in</span>
          ),
      },
      {
        id: "lines",
        header: "Lines",
        width: "5rem",
        align: "right",
        cell: (b) => <span className="tabular-nums text-foreground">{b.line_count}</span>,
      },
      {
        id: "total",
        header: "Total",
        width: "7rem",
        align: "right",
        cell: (b) => <Money paise={b.total} />,
      },
    ],
    [],
  );

  const count = list.data?.length ?? 0;

  return (
    <div className="flex min-h-0 flex-1 flex-col gap-3">
      <PageHeader
        back={{ label: "Sales", href: routes.newSale }}
        title="Held bills"
        titleAddon={list.isLoading || list.error ? null : <Badge variant="muted" size="sm">{count}</Badge>}
      />

      <DataList
        source={{ data: list.data ?? [], loading: list.isLoading, error: list.error, refetch: () => void list.refetch() }}
        columns={columns}
        keyExtractor={(b) => b.id}
        fill
        rowActions={(b) => (
          <div className="flex justify-end gap-2">
            <Button type="button" size="sm" variant="secondary" icon={Play} onClick={() => setHash(routes.heldBill(b.id))}>
              Resume {b.no}
            </Button>
            <Button type="button" size="sm" variant="ghost" icon={Trash2} onClick={() => setPending(b)} aria-label={`Delete ${b.no}`} />
          </div>
        )}
        emptyState={() => (
          <EmptyState
            icon={Pause}
            title="No held bills"
            description="Hold a bill from the counter to keep it for the next customer."
            primary={
              <Button type="button" variant="outline" onClick={() => setHash(routes.newSale)}>
                Go to counter
              </Button>
            }
          />
        )}
      />

      <ConfirmDialog
        open={pending != null}
        title={`Delete ${pending?.no ?? "held bill"}?`}
        body="The held bill is removed for good. Its items are not added to the counter."
        confirmLabel="Delete"
        destructive
        busy={write.busy}
        onConfirm={remove}
        onCancel={() => setPending(null)}
      />
      {intent.dialog}
    </div>
  );
}
