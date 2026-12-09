// Vendor list — template A: header with count, one summary line, then the
// table with search and filters kept in the hash query. A row opens the
// vendor's ledger page. Paying and archiving are the owner's.

import { useEffect, useMemo, useState } from "react";
import { useQuery, useQueryClient } from "@tanstack/react-query";
import { Archive, Banknote, Truck } from "lucide-react";

import { ActionMenu, Badge, Button, DataList, EmptyState, InlineDialog, Money, PageHeader, SummaryLine } from "../../components/ui";
import type { ColumnDef } from "../../components/ui";
import { ConfirmDialog } from "../../shell/components/ConfirmDialog";
import { toast } from "../../lib/feedback/toast";
import { extractError } from "../../lib/extractError";
import { invalidateVendorViews, useServerListQuery } from "../../lib/query";
import { useHashQuery } from "../../lib/hooks/useHashQuery";
import { setHash } from "../../lib/navigate";
import { routes } from "../../lib/routes";
import { useIdleCheckpoint } from "../../lib/security/useIdleCheckpoint";
import { useShortcut } from "../../lib/shortcuts";
import { useNewOpener } from "../../lib/shortcuts/newActions";
import { useFocusShortcut } from "../../lib/shortcuts/useFocusShortcut";
import { toTitleCase } from "../../lib/format/titleCase";
import { listVendorMetrics, listVendorsPaged, updateVendor, type VendorListRow } from "./api";
import { VendorForm } from "./VendorForm";
import { PartyPaymentDialog, useIdlePaymentTarget } from "../customers/PaymentForm";

interface Props {
  role: "owner" | "cashier" | "stocker";
}

const PAGE_SIZE = 25;

export function VendorList({ role }: Props) {
  const isOwner = role === "owner";
  const queryClient = useQueryClient();
  const [query, setQuery] = useHashQuery({ q: "", dues: "", archived: "" });
  const resume = useIdleCheckpoint("vendor", routes.vendors);
  const payment = useIdlePaymentTarget(routes.vendors);
  const [creating, setCreating] = useState(isOwner && resume !== null);
  const [payTarget, setPayTarget] = useState<{ id: number; name?: string } | null>(
    isOwner && payment?.partyKind === "vendor" && payment.saleId === null ? { id: payment.partyId } : null,
  );
  const [archiveTarget, setArchiveTarget] = useState<VendorListRow | null>(null);

  const metrics = useQuery({
    queryKey: ["list-metrics", "cmd_vendor_metrics"],
    queryFn: listVendorMetrics,
    enabled: isOwner,
  });

  const filters = useMemo(() => ({
    ...(query.dues ? { has_balance: true } : {}),
    ...(query.archived ? { include_inactive: true } : {}),
  }), [query.dues, query.archived]);

  const list = useServerListQuery<VendorListRow>({
    endpoint: "cmd_list_vendors_paged",
    pageSize: PAGE_SIZE,
    initialSort: { field: "name", dir: "asc" },
    initialSearch: query.q,
    filters,
    clientFn: listVendorsPaged,
  });

  useEffect(() => {
    setQuery({ q: list.debouncedSearch });
  }, [list.debouncedSearch, setQuery]);

  async function toggleArchive(v: VendorListRow) {
    try {
      await updateVendor(v.id, { is_active: !v.is_active });
      toast.success(v.is_active ? `${toTitleCase(v.name)} archived` : `${toTitleCase(v.name)} restored`);
      void invalidateVendorViews(queryClient);
    } catch (e) {
      toast.error(extractError(e));
    }
  }

  const columns = useMemo<ColumnDef<VendorListRow>[]>(() => [
    {
      id: "name",
      header: "Name",
      flex: true,
      minWidth: "12rem",
      sortField: "name",
      sortable: true,
      cell: (v) => (
        <div className="flex min-w-0 items-center gap-2">
          <span className="truncate font-medium text-foreground" title={toTitleCase(v.name)}>{toTitleCase(v.name)}</span>
          {!v.is_active ? <Badge variant="muted" size="sm">Archived</Badge> : null}
        </div>
      ),
    },
    {
      id: "phone",
      header: "Phone",
      width: "8rem",
      sortField: "phone",
      sortable: true,
      cell: (v) => <span className="font-mono text-xs text-muted-foreground">{v.phone ?? "—"}</span>,
    },
    {
      id: "payable",
      header: "Payable",
      width: "8.5rem",
      align: "right",
      sortField: "outstanding_paise",
      sortable: true,
      cell: (v) => <Money paise={v.outstanding_paise} balance="payable" />,
    },
  ], []);

  const rowActions = (v: VendorListRow) => (
    <div className="flex items-center gap-1">
      <Button type="button" size="xs" variant="outline" icon={Banknote} onClick={() => setPayTarget(v)}>
        Pay
      </Button>
      <ActionMenu
        label={`Actions for ${v.name}`}
        items={[{ label: v.is_active ? "Archive" : "Restore", icon: Archive, danger: v.is_active, onSelect: () => setArchiveTarget(v) }]}
      />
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
  useNewOpener("vendors", () => { if (isOwner) setCreating(true); });
  useShortcut({ key: "F6", scope: "page", description: "New vendor", onMatch: () => { if (isOwner) setCreating(true); } });

  const m = isOwner ? metrics.data : undefined;
  const narrowed = query.dues !== "" || query.archived !== "";
  const clearFilters = () => {
    list.setSearch("");
    setQuery({ q: "", dues: "", archived: "" });
  };
  const toggle = (key: "dues" | "archived") => setQuery({ [key]: query[key] ? "" : "1" });

  return (
    <div className="flex min-h-0 flex-1 flex-col gap-3">
      <PageHeader
        title="Vendors"
        titleAddon={list.isLoading || list.error ? null : <Badge variant="muted" size="sm">{list.total}</Badge>}
        actions={isOwner ? (
          <Button type="button" size="sm" icon={Truck} onClick={() => setCreating(true)} shortcut="F6">
            New vendor
          </Button>
        ) : null}
      />

      {isOwner && (
        <SummaryLine
          loading={metrics.isLoading}
          error={metrics.error}
          onRetry={() => void metrics.refetch()}
          segments={m ? [
            { label: "Vendors", value: m.active },
            { label: "Payable", value: <Money paise={m.payable_total} /> },
            { label: "With dues", value: m.with_dues_count },
          ] : []}
        />
      )}

      <DataList
        source={list}
        columns={columns}
        keyExtractor={(v) => v.id}
        searchPlaceholder="Search name or phone…"
        fill
        onRowClick={(v) => setHash(routes.vendor(v.id))}
        rowClassName={(v) => (v.is_active ? "" : "opacity-60")}
        rowActions={isOwner ? rowActions : undefined}
        emptyState={({ hasActiveFilter }) =>
          hasActiveFilter || narrowed ? (
            <EmptyState
              title="No vendors match"
              description="Try clearing your search or filters."
              primary={<Button type="button" variant="outline" onClick={clearFilters}>Clear filters</Button>}
            />
          ) : isOwner ? (
            <EmptyState
              icon={Truck}
              title="No vendors yet"
              description="Add the suppliers you buy from to track what the shop owes them."
              primary={<Button type="button" variant="outline" icon={Truck} onClick={() => setCreating(true)}>New vendor</Button>}
            />
          ) : (
            <EmptyState icon={Truck} title="No vendors yet" description="Ask the owner to add suppliers." />
          )
        }
        toolbar={
          <>
            <div role="group" aria-label="Filter" className="inline-flex gap-0.5 rounded-md border border-border p-0.5">
              <Button type="button" size="xs" variant={query.dues ? "secondary" : "ghost"} aria-pressed={query.dues === "1"} onClick={() => toggle("dues")}>
                Has balance
              </Button>
              <Button type="button" size="xs" variant={query.archived ? "secondary" : "ghost"} aria-pressed={query.archived === "1"} onClick={() => toggle("archived")}>
                Show archived{m ? ` (${m.inactive})` : ""}
              </Button>
            </div>
          </>
        }
      />

      <InlineDialog open={creating} onClose={() => setCreating(false)} title="New vendor" size="md">
        {creating ? (
          <VendorForm
            onSaved={(v) => {
              setCreating(false);
              void invalidateVendorViews(queryClient);
              toast.success(`${toTitleCase(v.name)} added`);
              setHash(routes.vendor(v.id));
            }}
            onCancel={() => setCreating(false)}
          />
        ) : null}
      </InlineDialog>

      <PartyPaymentDialog kind="vendor" selection={payTarget} host={routes.vendors} onClose={() => setPayTarget(null)} />

      <ConfirmDialog
        open={archiveTarget !== null}
        title={archiveTarget?.is_active ? "Archive this vendor?" : "Restore this vendor?"}
        body={archiveTarget?.is_active
          ? `${archiveTarget.name} will be hidden from the inward picker. Inward bills and payments are kept.`
          : `${archiveTarget?.name ?? ""} will show in the inward picker again.`}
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
