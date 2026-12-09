// Customer list — template A: header with count, one summary line, then the
// table with search and filters kept in the hash query. A row opens the
// customer's ledger page.

import { useEffect, useMemo, useState } from "react";
import { useQuery, useQueryClient } from "@tanstack/react-query";
import { Archive, Banknote, UserPlus } from "lucide-react";

import { ActionMenu, Badge, Button, DataList, EmptyState, InlineDialog, Money, PageHeader, SummaryLine, UnsavedChangesModal, useUnsavedCloseGuard } from "../../components/ui";
import type { ColumnDef } from "../../components/ui";
import { ConfirmDialog } from "../../shell/components/ConfirmDialog";
import { toast } from "../../lib/feedback/toast";
import { extractError } from "../../lib/extractError";
import { invalidateCustomerViews, useServerListQuery } from "../../lib/query";
import { useHashQuery } from "../../lib/hooks/useHashQuery";
import { setHash } from "../../lib/navigate";
import { routes } from "../../lib/routes";
import { useIdleCheckpoint } from "../../lib/security/useIdleCheckpoint";
import { useShortcut } from "../../lib/shortcuts";
import { useNewOpener } from "../../lib/shortcuts/newActions";
import { useFocusShortcut } from "../../lib/shortcuts/useFocusShortcut";
import { toTitleCase } from "../../lib/format/titleCase";
import { listCustomerMetrics, listCustomersPaged, updateCustomer, type CustomerListRow } from "./api";
import { CustomerForm } from "./CustomerForm";
import { PartyPaymentDialog, useIdlePaymentTarget } from "./PaymentForm";

interface Props {
  role: "owner" | "cashier" | "stocker";
}

const PAGE_SIZE = 25;

export function CustomerList({ role }: Props) {
  const isOwner = role === "owner";
  const queryClient = useQueryClient();
  const [query, setQuery] = useHashQuery({ q: "", dues: "", flagged: "", archived: "" });
  const resume = useIdleCheckpoint("customer", routes.customers);
  const payment = useIdlePaymentTarget(routes.customers);
  const [creating, setCreating] = useState(role !== "stocker" && resume !== null);
  const [payTarget, setPayTarget] = useState<{ id: number; name?: string } | null>(
    role !== "stocker" && payment?.partyKind === "customer" && payment.saleId === null ? { id: payment.partyId } : null,
  );
  const [archiveTarget, setArchiveTarget] = useState<CustomerListRow | null>(null);
  // The create form has no restorable draft: close guard is Discard + Cancel only.
  const createGuard = useUnsavedCloseGuard();
  const closeCreate = () => {
    createGuard.clearDirty();
    setCreating(false);
  };
  const requestCloseCreate = () => createGuard.requestClose(closeCreate);

  const metrics = useQuery({
    queryKey: ["list-metrics", "cmd_customer_metrics"],
    queryFn: listCustomerMetrics,
    enabled: isOwner,
  });

  const filters = useMemo(() => ({
    ...(query.dues ? { has_balance: true } : {}),
    ...(query.flagged ? { is_flagged: true } : {}),
    ...(query.archived ? { include_inactive: true } : {}),
  }), [query.dues, query.flagged, query.archived]);

  const list = useServerListQuery<CustomerListRow>({
    endpoint: "cmd_list_customers_paged",
    pageSize: PAGE_SIZE,
    initialSort: { field: "name", dir: "asc" },
    initialSearch: query.q,
    filters,
    clientFn: listCustomersPaged,
  });

  useEffect(() => {
    setQuery({ q: list.debouncedSearch });
  }, [list.debouncedSearch, setQuery]);

  async function toggleArchive(c: CustomerListRow) {
    try {
      await updateCustomer(c.id, { is_active: !c.is_active });
      toast.success(c.is_active ? `${toTitleCase(c.name)} archived` : `${toTitleCase(c.name)} restored`);
      void invalidateCustomerViews(queryClient);
    } catch (e) {
      toast.error(extractError(e));
    }
  }

  const columns = useMemo<ColumnDef<CustomerListRow>[]>(() => [
    {
      id: "name",
      header: "Name",
      flex: true,
      minWidth: "12rem",
      sortField: "name",
      sortable: true,
      cell: (c) => (
        <div className="flex min-w-0 items-center gap-2">
          <span className="truncate font-medium text-foreground" title={toTitleCase(c.name)}>{toTitleCase(c.name)}</span>
          {c.is_flagged ? <Badge variant="warning" size="sm">Flagged</Badge> : null}
          {!c.is_active ? <Badge variant="muted" size="sm">Archived</Badge> : null}
        </div>
      ),
    },
    {
      id: "phone",
      header: "Phone",
      width: "8rem",
      sortField: "phone",
      sortable: true,
      cell: (c) => <span className="font-mono text-xs text-muted-foreground">{c.phone}</span>,
    },
    {
      id: "type",
      header: "Type",
      width: "8rem",
      cell: (c) => <span className="truncate text-muted-foreground">{c.type_name ?? "—"}</span>,
    },
    {
      id: "balance",
      header: "Balance due",
      width: "8.5rem",
      align: "right",
      sortField: "outstanding_paise",
      sortable: true,
      cell: (c) => <Money paise={c.outstanding_paise} balance="receivable" />,
    },
  ], []);

  const rowActions = (c: CustomerListRow) => (
    <div className="flex items-center gap-1">
      <Button type="button" size="xs" variant="outline" icon={Banknote} onClick={() => setPayTarget(c)}>
        Pay
      </Button>
      {isOwner ? (
        <ActionMenu
          label={`Actions for ${c.name}`}
          items={[{ label: c.is_active ? "Archive" : "Restore", icon: Archive, danger: c.is_active, onSelect: () => setArchiveTarget(c) }]}
        />
      ) : null}
    </div>
  );

  useFocusShortcut({ key: "F2", selector: '[data-shortcut="search"]', description: "Focus search" });
  useShortcut({
    key: "F5",
    scope: "page",
    description: "Refresh list",
    onMatch: () => {
      void list.refetch();
      if (isOwner) void metrics.refetch();
    },
  });
  useNewOpener("customers", () => setCreating(true));
  useShortcut({ key: "F6", scope: "page", description: "New customer", onMatch: () => setCreating(true) });

  const m = isOwner ? metrics.data : undefined;
  const narrowed = query.dues !== "" || query.flagged !== "" || query.archived !== "";
  const clearFilters = () => {
    list.setSearch("");
    setQuery({ q: "", dues: "", flagged: "", archived: "" });
  };
  const toggle = (key: "dues" | "flagged" | "archived") => setQuery({ [key]: query[key] ? "" : "1" });

  return (
    <div className="flex min-h-0 flex-1 flex-col gap-3">
      <PageHeader
        title="Customers"
        titleAddon={list.isLoading || list.error ? null : <Badge variant="muted" size="sm">{list.total}</Badge>}
        actions={
          <Button type="button" size="sm" icon={UserPlus} onClick={() => setCreating(true)} shortcut="F6">
            New customer
          </Button>
        }
      />

      {isOwner && (
        <SummaryLine
          loading={metrics.isLoading}
          error={metrics.error}
          onRetry={() => void metrics.refetch()}
          segments={m ? [
            { label: "Customers", value: m.active },
            { label: "With dues", value: m.with_dues_count },
            { label: "Receivable", value: <Money paise={m.receivable_total} /> },
            {
              label: "Flagged",
              value: m.flagged ? (
                <button type="button" className="underline underline-offset-2" onClick={() => setQuery({ flagged: "1" })}>
                  {m.flagged}
                </button>
              ) : 0,
            },
          ] : []}
        />
      )}

      <DataList
        source={list}
        columns={columns}
        keyExtractor={(c) => c.id}
        searchPlaceholder="Search name or phone…"
        fill
        onRowClick={(c) => setHash(routes.customer(c.id))}
        rowClassName={(c) => (c.is_active ? "" : "opacity-60")}
        rowActions={rowActions}
        emptyState={({ hasActiveFilter }) =>
          hasActiveFilter || narrowed ? (
            <EmptyState
              title="No customers match"
              description="Try clearing your search or filters."
              primary={<Button type="button" variant="outline" onClick={clearFilters}>Clear filters</Button>}
            />
          ) : (
            <EmptyState
              icon={UserPlus}
              title="No customers yet"
              description="Add a customer to bill on credit and track what they owe."
              primary={<Button type="button" variant="outline" icon={UserPlus} onClick={() => setCreating(true)}>New customer</Button>}
            />
          )
        }
        toolbar={
          <>
            <div role="group" aria-label="Filter" className="inline-flex gap-0.5 rounded-md border border-border p-0.5">
              <Button type="button" size="xs" variant={query.dues ? "secondary" : "ghost"} aria-pressed={query.dues === "1"} onClick={() => toggle("dues")}>
                Has balance
              </Button>
              <Button type="button" size="xs" variant={query.flagged ? "secondary" : "ghost"} aria-pressed={query.flagged === "1"} onClick={() => toggle("flagged")}>
                Flagged
              </Button>
              <Button type="button" size="xs" variant={query.archived ? "secondary" : "ghost"} aria-pressed={query.archived === "1"} onClick={() => toggle("archived")}>
                Show archived{m ? ` (${m.inactive})` : ""}
              </Button>
            </div>
          </>
        }
      />

      <InlineDialog open={creating} onClose={requestCloseCreate} title="New customer" size="md">
        {creating ? (
          <CustomerForm
            role={role}
            onDirty={createGuard.markDirty}
            onSaved={(c) => {
              closeCreate();
              void invalidateCustomerViews(queryClient);
              toast.success(`${toTitleCase(c.name)} added`);
              setHash(routes.customer(c.id));
            }}
            onCancel={requestCloseCreate}
          />
        ) : null}
      </InlineDialog>

      <UnsavedChangesModal
        open={createGuard.guardOpen}
        onDiscard={createGuard.discardAndClose}
        onCancel={createGuard.keepEditing}
      />

      <PartyPaymentDialog kind="customer" selection={payTarget} host={routes.customers} onClose={() => setPayTarget(null)} />

      <ConfirmDialog
        open={archiveTarget !== null}
        title={archiveTarget?.is_active ? "Archive this customer?" : "Restore this customer?"}
        body={archiveTarget?.is_active
          ? `${archiveTarget.name} will be hidden from search. Bills and payments are kept.`
          : `${archiveTarget?.name ?? ""} will show in search again.`}
        confirmLabel={archiveTarget?.is_active ? "Archive" : "Restore"}
        destructive={archiveTarget?.is_active ?? false}
        onConfirm={() => {
          if (archiveTarget) void toggleArchive(archiveTarget);
          setArchiveTarget(null);
        }}
        onCancel={() => setArchiveTarget(null)}
      />
    </div>
  );
}
