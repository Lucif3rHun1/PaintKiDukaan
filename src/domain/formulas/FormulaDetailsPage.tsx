// Shade formula page — template B: header with the owner's actions, one details
// band, then every final sale of this shade (date range + search), newest first.

import { useMemo, useState } from "react";
import { useQuery, useQueryClient } from "@tanstack/react-query";
import { Archive, Copy, Paintbrush, Pencil, RotateCcw } from "lucide-react";

import {
  ActionMenu,
  Badge,
  Button,
  DataList,
  DatePicker,
  EmptyState,
  InlineDialog,
  LoadError,
  Money,
  PageHeader,
  Skeleton,
  recordLinkClass,
  type ColumnDef,
  UnsavedChangesModal,
  useUnsavedCloseGuard,
} from "../../components/ui";
import { ConfirmDialog } from "../../shell/components/ConfirmDialog";
import { formatDateForDisplay } from "../../lib/date";
import { toast } from "../../lib/feedback/toast";
import { extractError } from "../../lib/extractError";
import { formatQtyNumber } from "../../lib/format/qty";
import { withLastQuery } from "../../lib/hooks/useHashQuery";
import { setHash } from "../../lib/navigate";
import { invalidateFormulaViews, useServerListQuery } from "../../lib/query";
import { routes } from "../../lib/routes";
import { useShortcut } from "../../lib/shortcuts";
import { useFocusShortcut } from "../../lib/shortcuts/useFocusShortcut";
import type { Role } from "../../lib/security/state";
import { useIdleCheckpoint } from "../../lib/security/useIdleCheckpoint";
import { deactivateFormula, getFormula, listFormulaSalesPaged, reactivateFormula, type FormulaSaleRow } from "./api";
import { FormulaForm } from "./FormulaForm";

const SALES_COLUMNS: ColumnDef<FormulaSaleRow>[] = [
  {
    id: "sale_date",
    header: "Date",
    width: "7rem",
    cell: (r) => <span className="whitespace-nowrap text-xs text-muted-foreground">{formatDateForDisplay(r.sale_date)}</span>,
    sortField: "sale_date",
    sortable: true,
  },
  {
    id: "sale_no",
    header: "Invoice",
    width: "8rem",
    cell: (r) => (
      <a href={routes.sale(r.sale_id)} onClick={(e) => e.stopPropagation()} className={recordLinkClass}>
        {r.sale_no}
      </a>
    ),
    sortField: "sale_no",
    sortable: true,
  },
  {
    id: "customer",
    header: "Customer",
    flex: true,
    minWidth: "10rem",
    cell: (r) =>
      r.customer_name ? <span className="truncate">{r.customer_name}</span> : <span className="text-muted-foreground">Walk-in</span>,
    searchable: true,
  },
  { id: "qty", header: "Qty", width: "5rem", align: "right", cell: (r) => <span className="tabular-nums">{formatQtyNumber(r.qty)}</span>, sortField: "qty", sortable: true },
  { id: "price", header: "Price", width: "7rem", align: "right", cell: (r) => <Money paise={r.price} />, sortField: "price", sortable: true },
  {
    id: "line_discount",
    header: "Disc",
    width: "6rem",
    align: "right",
    cell: (r) => (r.line_discount ? <Money paise={r.line_discount} /> : <span className="text-muted-foreground">—</span>),
  },
  { id: "line_total", header: "Total", width: "7rem", align: "right", cell: (r) => <Money paise={r.line_total} />, sortField: "line_total", sortable: true },
  {
    id: "shade_note",
    header: "Shade note",
    width: "12rem",
    cell: (r) => <span className="truncate text-muted-foreground" title={r.shade_note ?? undefined}>{r.shade_note}</span>,
  },
];

export function FormulaDetailsPage({ id, role }: { id: number; role: Role }) {
  const qc = useQueryClient();
  const isOwner = role === "owner";
  const resume = useIdleCheckpoint("formula", routes.formula(id));
  const [editing, setEditing] = useState(isOwner && resume !== null);
  // The edit form has no restorable draft: close guard is Discard + Cancel only.
  const editGuard = useUnsavedCloseGuard();
  const closeEditing = () => {
    editGuard.clearDirty();
    setEditing(false);
  };
  const requestCloseEditing = () => editGuard.requestClose(closeEditing);
  const [confirmArchive, setConfirmArchive] = useState(false);
  const [fromDate, setFromDate] = useState("");
  const [toDate, setToDate] = useState("");

  const formulaQ = useQuery({ queryKey: ["formula", id, role], queryFn: () => getFormula(id) });
  const filters = useMemo(
    () => ({ formula_id: id, from_date: fromDate || undefined, to_date: toDate || undefined }),
    [id, fromDate, toDate],
  );
  const sales = useServerListQuery<FormulaSaleRow>({
    endpoint: "cmd_list_formula_sales_paged",
    pageSize: 50,
    initialSort: { field: "sold_at", dir: "desc" },
    filters,
    enabled: isOwner,
    clientFn: listFormulaSalesPaged,
  });

  const formula = formulaQ.data?.id === id ? formulaQ.data : undefined;
  const back = { label: "Formulas", href: withLastQuery(routes.formulas) };
  const canEdit = isOwner && !!formula?.is_active;

  useFocusShortcut({ key: "F2", selector: '[data-shortcut="search"]', description: "Focus search" });
  useShortcut({ key: "F4", scope: "page", description: "Edit formula", onMatch: () => { if (canEdit) setEditing(true); } });
  useShortcut({
    key: "F5",
    scope: "page",
    description: "Refresh",
    onMatch: () => {
      void formulaQ.refetch();
      if (isOwner) void sales.refetch();
    },
  });

  const setActive = (active: boolean) => {
    if (!formula) return;
    setConfirmArchive(false);
    (active ? reactivateFormula(id) : deactivateFormula(id))
      .then(() => {
        toast.success(`${formula.id_code} ${active ? "restored" : "archived"}`);
        void invalidateFormulaViews(qc);
      })
      .catch((e) => toast.error(extractError(e)));
  };

  const copyId = async () => {
    if (!formula) return;
    try {
      await navigator.clipboard.writeText(formula.id_code);
      toast.success(`Copied ${formula.id_code}`);
    } catch {
      toast.error("Failed to copy — clipboard not available");
    }
  };

  if (formulaQ.isLoading) {
    return (
      <div className="flex min-h-0 flex-1 flex-col gap-3">
        <PageHeader back={back} title="Formula" />
        <Skeleton variant="card" className="h-16" />
        {isOwner ? <Skeleton variant="card" className="h-64" /> : null}
      </div>
    );
  }

  if (!formula) {
    return (
      <div className="flex min-h-0 flex-1 flex-col gap-3">
        <PageHeader back={back} title="Formula" />
        {formulaQ.error ? (
          <LoadError error={formulaQ.error} title="Couldn't load this formula" onRetry={() => void formulaQ.refetch()} />
        ) : (
          <EmptyState
            icon={Paintbrush}
            title="Formula not found"
            description={`Formula #${id} doesn't exist.`}
            primary={<Button type="button" variant="outline" onClick={() => setHash(back.href)}>Back to formulas</Button>}
          />
        )}
      </div>
    );
  }

  const base =
    formula.base_item_id != null ? (
      <a href={routes.item(formula.base_item_id)} className={recordLinkClass}>
        {formula.base_item_name ?? "With base"}
      </a>
    ) : formula.with_base ? "With base" : "No base";
  const details: [string, React.ReactNode][] = [
    ["Price", <Money key="p" paise={formula.retail_price_paise} />],
    ["Base", base],
  ];
  if (isOwner) {
    details.push(
      ["Sales", formula.sales_count],
      ["Last sold", formula.last_sold_at != null ? formatDateForDisplay(formula.last_sold_at) : "Never"],
    );
  }
  details.push(["Created", formatDateForDisplay(formula.created_at)]);
  const hasDates = !!(fromDate || toDate);

  return (
    <div className="flex min-h-0 flex-1 flex-col gap-3 overflow-auto">
      <PageHeader
        back={back}
        title={formula.name ? `${formula.id_code} — ${formula.name}` : formula.id_code}
        titleAddon={<Badge variant={formula.is_active ? "success" : "muted"} size="sm">{formula.is_active ? "Active" : "Inactive"}</Badge>}
        actions={
          <>
            <Button type="button" size="sm" variant="outline" icon={Copy} onClick={() => void copyId()}>
              Copy ID
            </Button>
            {canEdit ? (
              <Button type="button" size="sm" variant="outline" icon={Pencil} shortcut="F4" onClick={() => setEditing(true)}>
                Edit
              </Button>
            ) : null}
            {isOwner ? (
              <ActionMenu
                label="More actions"
                items={[
                  formula.is_active
                    ? { label: "Archive", icon: Archive, danger: true, onSelect: () => setConfirmArchive(true) }
                    : { label: "Restore", icon: RotateCcw, onSelect: () => setActive(true) },
                ]}
              />
            ) : null}
          </>
        }
      />

      {formulaQ.error ? (
        <LoadError compact error={formulaQ.error} title="Couldn't refresh" onRetry={() => void formulaQ.refetch()} />
      ) : null}

      <section aria-label="Details" className="rounded-md border border-border p-4">
        <dl className="grid grid-cols-2 gap-x-6 gap-y-1 text-sm lg:grid-cols-5">
          {details.map(([label, value]) => (
            <div key={label} className="min-w-0">
              <dt className="text-xs text-muted-foreground">{label}</dt>
              <dd className="truncate text-foreground">{value}</dd>
            </div>
          ))}
        </dl>
      </section>

      {isOwner ? (
        <section aria-label="Sales" className="flex min-h-[20rem] flex-1 flex-col gap-2">
          <DataList
            source={sales}
            columns={SALES_COLUMNS}
            keyExtractor={(r) => r.line_id}
            searchPlaceholder="Search invoice or customer…"
            caption={`Sales of shade ${formula.id_code}`}
            fill
            onRowClick={(r) => setHash(routes.sale(r.sale_id))}
            emptyState={() => (
              <EmptyState
                title={hasDates ? "No sales in this period" : "No sales yet"}
                primary={
                  hasDates ? (
                    <Button type="button" variant="outline" onClick={() => { setFromDate(""); setToDate(""); }}>
                      Clear dates
                    </Button>
                  ) : undefined
                }
              />
            )}
            toolbar={
              <div className="flex items-center gap-2 text-xs text-muted-foreground">
                From
                <DatePicker value={fromDate} onChange={setFromDate} placeholder="Any" maxDate={toDate || undefined} />
                To
                <DatePicker value={toDate} onChange={setToDate} placeholder="Any" />
              </div>
            }
          />
        </section>
      ) : null}

      <InlineDialog open={editing && canEdit} onClose={requestCloseEditing} title={`Edit ${formula.id_code}`} size="md">
        {editing && canEdit ? (
          <FormulaForm
            key={id}
            initial={formula}
            onDirty={editGuard.markDirty}
            onCancel={requestCloseEditing}
            onSaved={() => {
              closeEditing();
              void invalidateFormulaViews(qc);
            }}
          />
        ) : null}
      </InlineDialog>

      <UnsavedChangesModal
        open={editGuard.guardOpen}
        onDiscard={editGuard.discardAndClose}
        onCancel={editGuard.keepEditing}
      />

      <ConfirmDialog
        open={confirmArchive}
        title="Archive formula?"
        body={`${formula.id_code} will be hidden from the sales page search. Existing invoices keep the line.`}
        confirmLabel="Archive"
        destructive
        onConfirm={() => setActive(false)}
        onCancel={() => setConfirmArchive(false)}
      />
    </div>
  );
}
