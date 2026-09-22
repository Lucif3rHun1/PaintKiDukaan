/**
 * VendorList — searchable list with outstanding + role-gated Pay action.
 * Renders via <DataList> server source (cmd_list_vendors_paged).
 */
import { useCallback, useEffect, useMemo, useState } from "react";
import { Archive, Banknote, CircleCheck, Phone, Truck } from "lucide-react";
import { useQuery, useQueryClient } from "@tanstack/react-query";

import { ActionMenu, Button, DataList, EmptyState, MetricCard, Money } from '../../components/ui';
import type { ColumnDef } from "../../components/ui";
import { ConfirmDialog } from "../../shell/components/ConfirmDialog";
import { toast } from "../../lib/feedback/toast";
import { invalidateList, invalidateListMetrics } from "../../lib/query/invalidateList";
import { listVendorsPaged, listVendorMetrics, updateVendor } from "./api";
import { outstandingReport } from "../../pos/api";
import { type Vendor } from "../types";
import { extractError } from "../../lib/extractError";
import { useShortcut } from "../../lib/shortcuts";
import { useFocusShortcut } from "../../lib/shortcuts/useFocusShortcut";
import { toTitleCase } from "../../lib/format/titleCase";
import { canDo } from "../../lib/security/acl";
import { Skeleton } from "boneyard-js/react";

interface Props {
  onSelect?: (v: Vendor) => void;
  onCreate?: () => void;
  onRecordPayment?: (v: Vendor) => void;
  refreshKey?: number;
  role: "owner" | "cashier" | "stocker";
}

const PAGE_SIZE = 25;

export function VendorList({
  onSelect,
  onCreate,
  onRecordPayment,
  refreshKey,
  role,
}: Props) {
  const canEdit = role === "owner";
  const queryClient = useQueryClient();
  const [archiveConfirmVendor, setArchiveConfirmVendor] = useState<Vendor | null>(null);

  const vendorMetrics = useQuery({
    queryKey: ["list-metrics", "cmd_vendor_metrics"],
    queryFn: listVendorMetrics,
  });

  const handleArchive = useCallback(async (vendor: Vendor) => {
    try {
      await updateVendor(vendor.id, { is_active: !vendor.is_active });
      toast.success(vendor.is_active ? "Archived" : "Restored");
      void invalidateList(queryClient, "cmd_list_vendors_paged");
      void vendorMetrics.refetch();
    } catch (e) {
      toast.error(extractError(e));
    }
  }, [queryClient, vendorMetrics]);

  const serverSource = useMemo(() => ({
    endpoint: "cmd_list_vendors_paged",
    pageSize: PAGE_SIZE,
    initialSort: { field: "name", dir: "asc" as const },
    clientFn: listVendorsPaged,
  }), []);

  // Payables live in the query cache, not component state, so a vendor payment
  // can invalidate them. Held outside, they only ever refreshed on a count change.
  const outstandingQuery = useQuery({
    queryKey: ["list-metrics", "vendor_outstanding_report"],
    queryFn: outstandingReport,
  });
  const outstandings = useMemo(() => {
    const map: Record<number, number> = {};
    for (const v of outstandingQuery.data?.vendors ?? []) {
      map[v.vendor_id] = v.outstanding;
    }
    return map;
  }, [outstandingQuery.data]);

  // App.tsx bumps refreshKey after create/edit/payment. useServerListQuery does
  // not put it in the query key, so the bump has to invalidate the cache itself.
  useEffect(() => {
    if (!refreshKey) return;
    void invalidateList(queryClient, "cmd_list_vendors_paged");
    void invalidateListMetrics(queryClient, "cmd_vendor_metrics");
    void invalidateListMetrics(queryClient, "vendor_outstanding_report");
  }, [refreshKey, queryClient]);

  function handlePay(v: Vendor) {
    if (onRecordPayment) {
      onRecordPayment(v);
      return;
    }
    toast.info(`No payment handler available for ${v.name}`);
  }

  const canCreate = onCreate && (role === "owner" || role === "stocker");
  const canPay = canDo(role, "create_vendor_payment") && onRecordPayment;

  const columns = useMemo<ColumnDef<Vendor>[]>(() => {
    const cols: ColumnDef<Vendor>[] = [
      {
        id: "name",
        header: "Name",
        flex: true,
        minWidth: "12rem",
        maxWidth: "16rem",
        cell: (v) => (
          <span className="truncate font-medium text-foreground" title={toTitleCase(v.name)}>{toTitleCase(v.name)}</span>
        ),
        sortField: "name",
        sortable: true,
        searchable: true,
      },
      {
        id: "phone",
        header: "Phone",
        width: "8rem",
        cell: (v) =>
          v.phone ? (
            <span className="inline-flex items-center gap-1 truncate font-mono text-xs text-muted-foreground" title={v.phone}>
              <Phone className="h-3 w-3 shrink-0" />
              <span className="truncate">{v.phone}</span>
            </span>
          ) : (
            <span className="text-muted-foreground">—</span>
          ),
        sortField: "phone",
        sortable: true,
      },
      {
        id: "opening",
        header: "Opening",
        width: "8rem",
        align: "right",
        cell: (v) => <Money paise={v.opening_balance ?? 0} muted />,
        sortField: "opening_balance_paise",
        sortable: true,
      },
      {
        id: "outstanding",
        header: "Outstanding",
        width: "8rem",
        align: "right",
        cell: (v) =>
          v.id in outstandings ? (
            <Money
              paise={outstandings[v.id]}
              negative={outstandings[v.id] < 0}
            />
          ) : (
            <span className="text-xs text-muted-foreground">…</span>
          ),
      },
    ];

    if (canEdit) {
      cols.push({
        id: "actions",
        header: "",
        width: "3.5rem",
        align: "right",
        cell: (v) => (
          <ActionMenu
            label={`Actions for ${v.name}`}
            items={[
              { label: v.is_active ? "Archive" : "Restore", icon: Archive, danger: v.is_active, onSelect: () => setArchiveConfirmVendor(v) },
            ]}
          />
        ),
      });
    }

    if (canPay) {
      cols.push({
        id: "action",
        header: "",
        width: "5rem",
        align: "right",
        cell: (v) => (
          <Button
            type="button"
            size="sm"
            variant="secondary"
            icon={Banknote}
            onClick={() => handlePay(v)}
          >
            Pay
          </Button>
        ),
      });
    }

    return cols;
  }, [canPay, canEdit, outstandings]);

  const rowClassName = (v: Vendor) => (v.is_active ? "" : "opacity-60");

  useFocusShortcut({ key: "F2", selector: '[data-shortcut="search"]', description: "Focus search" });
  useShortcut({
    key: "F5",
    scope: "page",
    description: "Refresh list",
    onMatch: () => {
      void vendorMetrics.refetch();
    },
  });
  useShortcut({
    key: "F6",
    scope: "page",
    description: "New vendor",
    onMatch: () => {
      if (canCreate && onCreate) onCreate();
    },
  });

  return (
  <Skeleton name="vendors-list" loading={vendorMetrics.isLoading} select="viewport" className="min-h-0 flex-1 [&>[data-boneyard-content]]:h-full">
    <div className="flex h-full min-h-0 flex-col gap-3">
      <div className="grid grid-cols-2 gap-3 sm:grid-cols-3">
        <MetricCard icon={Truck} label="Total">
          {vendorMetrics.data?.total ?? "—"}
        </MetricCard>
        <MetricCard icon={CircleCheck} label="Active" tone="success">
          {vendorMetrics.data?.active ?? "—"}
        </MetricCard>
        <MetricCard icon={Archive} label="Inactive">
          {vendorMetrics.data?.inactive ?? "—"}
        </MetricCard>
      </div>

      <DataList
        source={serverSource}
        columns={columns}
        keyExtractor={(v) => v.id}
        searchPlaceholder="Search by name or phone…"
        emptyState={({ hasActiveFilter }) => (
          <EmptyState
            icon={Truck}
            title={hasActiveFilter ? "No matches" : "No vendors yet"}
            description={
              hasActiveFilter
                ? "Nothing matches your search. Try a different query."
                : "Add the first vendor to start receiving stock and tracking payables."
            }
            primary={
              canCreate ? (
                <Button type="button" onClick={onCreate} icon={Truck}>
                  Add Vendor
                </Button>
              ) : undefined
            }
          />
        )}
        onRowClick={onSelect ? (v) => onSelect(v) : undefined}
        rowClassName={rowClassName}
        actions={
          canCreate ? (
            <Button type="button" variant="primary" size="sm" icon={Truck} onClick={onCreate} shortcut="F6">
              New Vendor
            </Button>
          ) : null
        }
        fill
        className="surface-sunken shadow-none"
      />

      <ConfirmDialog
        open={archiveConfirmVendor !== null}
        title={archiveConfirmVendor?.is_active ? "Archive this vendor?" : "Restore this vendor?"}
        body={archiveConfirmVendor?.is_active ? `${archiveConfirmVendor.name} will be hidden from search. Existing records are kept.` : `${archiveConfirmVendor?.name} will be visible again.`}
        confirmLabel={archiveConfirmVendor?.is_active ? "Archive" : "Restore"}
        destructive={archiveConfirmVendor?.is_active ?? false}
        onConfirm={() => { if (archiveConfirmVendor) { void handleArchive(archiveConfirmVendor); setArchiveConfirmVendor(null); } }}
        onCancel={() => setArchiveConfirmVendor(null)}
      />
    </div>
  </Skeleton>
  );
}
