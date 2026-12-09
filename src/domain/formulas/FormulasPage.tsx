// Shade formulas list — template A: header with count, one counts line, then the
// table with search and the status filter kept in the hash query. A row opens the
// formula's page; creating happens on #/formulas/new.

import { useEffect, useMemo } from "react";
import { useQuery } from "@tanstack/react-query";
import { Paintbrush, Plus } from "lucide-react";

import {
  Badge,
  Button,
  DataList,
  EmptyState,
  Money,
  PageHeader,
  SummaryLine,
  recordLinkClass,
  type ColumnDef,
} from "../../components/ui";
import { formatDateForDisplay } from "../../lib/date";
import { useServerListQuery } from "../../lib/query";
import { useHashQuery } from "../../lib/hooks/useHashQuery";
import { setHash } from "../../lib/navigate";
import { routes } from "../../lib/routes";
import { useShortcut } from "../../lib/shortcuts";
import { useFocusShortcut } from "../../lib/shortcuts/useFocusShortcut";
import type { Role } from "../../lib/security/state";
import { listFormulaMetrics, listFormulasPaged, type Formula } from "./api";

const PAGE_SIZE = 50;
const FILTERS: [string, string][] = [["all", "All"], ["active", "Active"], ["inactive", "Inactive"]];

export function FormulasPage({ role }: { role: Role }) {
  const canEdit = role === "owner";
  const [query, setQuery] = useHashQuery({ q: "", filter: "all" });
  const filter = query.filter === "active" || query.filter === "inactive" ? query.filter : "all";

  const metrics = useQuery({
    queryKey: ["list-metrics", "cmd_formula_metrics"],
    queryFn: listFormulaMetrics,
  });

  const filters = useMemo(() => (filter === "all" ? {} : { active: filter === "active" }), [filter]);
  const list = useServerListQuery<Formula>({
    endpoint: "cmd_list_formulas_paged",
    pageSize: PAGE_SIZE,
    initialSort: { field: "id_code", dir: "asc" },
    initialSearch: query.q,
    filters,
    role,
    clientFn: listFormulasPaged,
  });

  useEffect(() => {
    setQuery({ q: list.debouncedSearch });
  }, [list.debouncedSearch, setQuery]);

  useFocusShortcut({ key: "F2", selector: '[data-shortcut="search"]', description: "Focus search" });
  useShortcut({
    key: "F5",
    scope: "page",
    description: "Refresh list",
    onMatch: () => {
      void list.refetch();
      void metrics.refetch();
    },
  });
  useShortcut({ key: "F6", scope: "page", description: "New formula", onMatch: () => { if (canEdit) setHash(routes.newFormula); } });

  const columns: ColumnDef<Formula>[] = [
    {
      id: "id_code",
      header: "Shade ID",
      width: "8rem",
      cell: (f) => <span className="font-mono tabular-nums text-foreground">{f.id_code}</span>,
      sortField: "id_code",
      sortable: true,
    },
    {
      id: "name",
      header: "Name",
      flex: true,
      minWidth: "12rem",
      maxWidth: "20rem",
      cell: (f) => (f.name ? <span className="truncate text-foreground">{f.name}</span> : <span className="text-muted-foreground">—</span>),
      sortField: "name",
      sortable: true,
      searchable: true,
    },
    {
      id: "base",
      header: "Base",
      width: "14rem",
      cell: (f) =>
        f.base_item_id != null ? (
          <a href={routes.item(f.base_item_id)} onClick={(e) => e.stopPropagation()} className={`truncate ${recordLinkClass}`}>
            {f.base_item_name ?? "With base"}
          </a>
        ) : (
          <span className="text-muted-foreground">—</span>
        ),
    },
    {
      id: "retail_price",
      header: "Price",
      width: "7rem",
      align: "right",
      cell: (f) => <Money paise={f.retail_price_paise} />,
    },
    {
      id: "sales_count",
      header: "Sales",
      width: "5rem",
      align: "right",
      cell: (f) => <span className="tabular-nums text-muted-foreground">{f.sales_count}</span>,
      sortField: "sales_count",
      sortable: true,
    },
    {
      id: "last_sold_at",
      header: "Last sold",
      width: "8rem",
      cell: (f) => (
        <span className="whitespace-nowrap text-xs text-muted-foreground">
          {f.last_sold_at != null ? formatDateForDisplay(f.last_sold_at) : "—"}
        </span>
      ),
      sortField: "last_sold_at",
      sortable: true,
    },
    {
      id: "is_active",
      header: "Status",
      width: "6rem",
      align: "center",
      cell: (f) =>
        f.is_active ? <Badge variant="success" size="sm">Active</Badge> : <Badge variant="muted" size="sm">Inactive</Badge>,
    },
  ];

  const m = metrics.data;
  const clearFilters = () => {
    list.setSearch("");
    setQuery({ q: "", filter: "all" });
  };

  return (
    <div className="flex min-h-0 flex-1 flex-col gap-3">
      <PageHeader
        title="Shade formulas"
        titleAddon={list.isLoading || list.error ? null : <Badge variant="muted" size="sm">{list.total}</Badge>}
        actions={
          canEdit ? (
            <Button type="button" size="sm" icon={Plus} shortcut="F6" onClick={() => setHash(routes.newFormula)}>
              New formula
            </Button>
          ) : null
        }
      />

      <SummaryLine
        loading={metrics.isLoading}
        error={metrics.error}
        onRetry={() => void metrics.refetch()}
        segments={m ? [
          { label: "Total", value: m.total },
          { label: "Active", value: m.active },
          { label: "Inactive", value: m.inactive },
        ] : []}
      />

      <DataList
        source={list}
        columns={canEdit ? columns : columns.filter(({ id }) => id !== "sales_count" && id !== "last_sold_at")}
        keyExtractor={(f) => f.id}
        searchPlaceholder="Search by shade ID or name…"
        fill
        onRowClick={(f) => setHash(routes.formula(f.id))}
        emptyState={({ hasActiveFilter }) =>
          hasActiveFilter || filter !== "all" ? (
            <EmptyState
              title="No formulas match"
              description="Try clearing your search or filter."
              primary={<Button type="button" variant="outline" onClick={clearFilters}>Clear filters</Button>}
            />
          ) : (
            <EmptyState
              icon={Paintbrush}
              title="No formulas yet"
              description={
                canEdit
                  ? "Create a shade mix — each formula gets a unique ID like 8827 that cashiers search at the counter."
                  : "No formulas yet — ask the owner to add one."
              }
              primary={canEdit ? <Button type="button" variant="outline" icon={Plus} onClick={() => setHash(routes.newFormula)}>New formula</Button> : undefined}
            />
          )
        }
        toolbar={
          <div role="group" aria-label="Status" className="inline-flex gap-0.5 rounded-md border border-border p-0.5">
            {FILTERS.map(([value, label]) => (
              <Button
                key={value}
                type="button"
                size="xs"
                variant={filter === value ? "secondary" : "ghost"}
                aria-pressed={filter === value}
                onClick={() => setQuery({ filter: value })}
              >
                {label}
              </Button>
            ))}
          </div>
        }
      />
    </div>
  );
}
