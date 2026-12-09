import * as React from "react";
import {
  useCallback,
  useEffect,
  useMemo,
  useRef,
  useState,
  type KeyboardEvent,
  type ReactNode,
} from "react";
import { useVirtualizer } from "@tanstack/react-virtual";
import { ChevronDown, ChevronUp, ChevronsUpDown, X } from "lucide-react";

import { cn } from "./cn";
import { Button } from "./Button";
import { EmptyState } from "./EmptyState";
import { LoadError } from "./LoadError";
import { SkeletonRow } from "./SkeletonRow";
import { SearchInput } from "./SearchInput";
import { PaginationControls } from "./PaginationControls";
import type { Role, SortDirection } from "../../domain/types";
import { useServerListQuery, type UseServerListQueryResult } from "../../lib/query/useServerListQuery";
import { useMediaQuery } from "../../lib/hooks/useMediaQuery";

export type { SortDirection } from "../../domain/types";

export type DataListRole = Role;

export interface ColumnDef<T> {
  id?: string;
  header: ReactNode;
  cell: (row: T, index: number) => ReactNode;
  className?: string;
  width?: string;
  /**
   * If true, column flexes to fill remaining space (1fr equivalent).
   * Mutually exclusive with `width`. Use for the primary text column.
   */
  flex?: boolean;
  /**
   * Minimum width when `flex` is true. Defaults to "0".
   */
  minWidth?: string;
  /**
   * Maximum width when `flex` is true. Caps growth so the column
   * doesn't swallow all remaining space on wide screens.
   */
  maxWidth?: string;
  align?: "left" | "right" | "center";
  sortable?: boolean;
  sortField?: string;
  searchable?: boolean;
  visible?: (ctx: { row?: T; role?: DataListRole }) => boolean;
  checkbox?: boolean;
}

export interface GroupAccessor<T> {
  key: (row: T) => string;
  label: (key: string) => ReactNode;
  level?: 1 | 2;
}

export interface DataListSelection<T> {
  selected: Set<string | number>;
  onChange: (next: Set<string | number>) => void;
  keyOf: (row: T) => string | number;
  selectAllMode?: "page" | "filtered";
}

export interface DataListServerSource<T> {
  endpoint: string;
  pageSize?: number;
  initialSort?: { field: string; dir: SortDirection } | null;
  initialSearch?: string;
  debounceMs?: number;
  filters?: Record<string, unknown>;
  enabled?: boolean;
  role?: DataListRole;
  clientFn?: (args: import("../../domain/types").ListQuery) => Promise<T[] | import("../../domain/types").ListPage<T>>;
  clientPaged?: boolean;
}

export interface DataListClientSource<T> {
  data: T[];
  loading?: boolean;
  error?: Error | null;
  search?: string;
  onSearchChange?: (next: string) => void;
  page?: number;
  pageSize?: number;
  totalItems?: number;
  totalPages?: number;
  onPageChange?: (next: number) => void;
  sortField?: string | null;
  sortDir?: SortDirection | null;
  onSortChange?: (field: string | null, dir: SortDirection | null) => void;
  refetch?: () => void;
}

/** A `useServerListQuery` result is accepted as-is when the page needs its total, search or refetch. */
export type DataListSource<T> = DataListServerSource<T> | DataListClientSource<T> | UseServerListQueryResult<T>;

export interface DataListProps<T> {
  source: DataListSource<T>;
  columns: ColumnDef<T>[];
  keyExtractor: (row: T, index: number) => string | number;
  searchPlaceholder?: string;
  pageSize?: number;
  onRowClick?: (row: T, index: number) => void;
  onRowDoubleClick?: (row: T, index: number) => void;
  groupBy?: GroupAccessor<T>[];
  selection?: DataListSelection<T>;
  headerMetrics?: ReactNode;
  headerActions?: ReactNode;
  toolbar?: ReactNode;
  actions?: ReactNode;
  rowActions?: (row: T, index: number) => ReactNode;
  onExport?: (rows: T[]) => void;
  emptyState?: (ctx: { total: number; hasActiveFilter: boolean }) => ReactNode;
  footer?: ReactNode;
  className?: string;
  rowClassName?: string | ((row: T, index: number) => string);
  caption?: string;
  height?: number | string;
  /**
   * When true, the scroller fills the parent's available height
   * (`flex: 1 1 0; min-height: 0`) instead of the `height` prop value.
   * Parent must be a flex column with a constrained height.
   */
  fill?: boolean;
  emptyMessage?: string;
  emptyCta?: ReactNode;
  role?: DataListRole;
  testId?: string;
}

interface FlattenedVirtualRow<T> {
  kind: "row" | "group";
  rowIndex?: number;
  level?: 1 | 2;
  groupKey?: string;
  groupAccessorIndex?: number;
  row?: T;
}

function flattenRows<T>(
  rows: T[],
  groupBy: GroupAccessor<T>[] | undefined,
): FlattenedVirtualRow<T>[] {
  if (!groupBy || groupBy.length === 0) {
    return rows.map((row, idx): FlattenedVirtualRow<T> => ({ kind: "row", rowIndex: idx, row }));
  }
  const items: FlattenedVirtualRow<T>[] = [];
  let currentComposite = "__none__";
  for (let i = 0; i < rows.length; i++) {
    const row = rows[i];
    const keys = groupBy.map((g) => g.key(row));
    const composite = keys.join("\u0001");
    if (composite !== currentComposite) {
      currentComposite = composite;
      for (let g = 0; g < groupBy.length; g++) {
        items.push({
          kind: "group",
          level: (groupBy[g].level ?? 1) as 1 | 2,
          groupKey: keys[g],
          groupAccessorIndex: g,
        });
      }
    }
    items.push({ kind: "row", rowIndex: i, row });
  }
  return items;
}

// ponytail: cellStyle = { width, minWidth, flex } computed from ColumnDef.
// Flex columns (1fr equivalent) need `flex: 1 1 0` with minWidth to fill space.
// Fixed columns need `width` + `minWidth` (same value) so they don't shrink.
// Exported with alignClass so a footer row can line up with the columns.
export function cellStyle<T>(col: ColumnDef<T>): React.CSSProperties | undefined {
  if (col.flex) {
    return {
      flex: "1 1 0",
      minWidth: col.minWidth ?? "0",
      width: col.minWidth ?? "0",
      ...(col.maxWidth ? { maxWidth: col.maxWidth } : {}),
    };
  }
  if (col.width) {
    return { width: col.width, minWidth: col.width, flex: "0 0 auto" };
  }
  return { flex: "0 1 auto", minWidth: 0 };
}

const ACTIONS_WIDTH = "3rem";

function rowMinWidth<T>(cols: ColumnDef<T>[], hasActions: boolean): string | undefined {
  const parts = cols.map((c) => (c.flex ? c.minWidth : c.width) ?? "0px");
  if (hasActions) parts.push(ACTIONS_WIDTH);
  return parts.length ? `calc(${parts.join(" + ")})` : undefined;
}

export function alignClass(align?: "left" | "right" | "center"): string {
  if (align === "right") return "justify-end text-right tabular-nums";
  if (align === "center") return "justify-center text-center";
  return "text-left";
}

interface InternalSource<T> {
  rows: T[];
  total: number;
  isLoading: boolean;
  isFetching: boolean;
  error: Error | null;
  refetch?: () => void;
  search: string;
  /** Absent for a client source without `onSearchChange`: the search box is hidden. */
  setSearch?: (v: string) => void;
  page: number;
  setPage: (p: number) => void;
  pageCount: number;
  pageSize: number;
  sortField: string | null;
  sortDir: SortDirection | null;
  setSort: (f: string | null, d: SortDirection | null) => void;
}

export function DataList<T>(props: DataListProps<T>): React.ReactElement {
  const src = props.source;
  if ("data" in src) {
    return <ClientDataList<T> {...props} source={src as DataListClientSource<T>} />;
  }
  if ("rows" in src) return <DataListInner<T> {...props} source={src} />;
  return <ServerDataList<T> {...props} source={src as DataListServerSource<T>} />;
}

function ServerDataList<T>(props: Omit<DataListProps<T>, "source"> & { source: DataListServerSource<T> }): React.ReactElement {
  const { source } = props;
  const result = useServerListQuery<T>({
    endpoint: source.endpoint,
    pageSize: source.pageSize ?? props.pageSize ?? 25,
    initialSort: source.initialSort,
    initialSearch: source.initialSearch,
    debounceMs: source.debounceMs,
    filters: source.filters,
    enabled: source.enabled,
    role: source.role,
    clientFn: source.clientFn,
    clientPaged: source.clientPaged,
  });
  return <DataListInner<T> {...props} source={result} />;
}

function ClientDataList<T>(props: Omit<DataListProps<T>, "source"> & { source: DataListClientSource<T> }): React.ReactElement {
  const { source } = props;
  const result: InternalSource<T> = useMemo(() => ({
    rows: source.data ?? [],
    total: source.totalItems ?? (source.data?.length ?? 0),
    isLoading: source.loading ?? false,
    isFetching: false,
    error: source.error ?? null,
    refetch: source.refetch,
    search: source.search ?? "",
    setSearch: source.onSearchChange,
    page: source.page ?? 1,
    setPage: source.onPageChange ?? (() => undefined),
    pageCount: source.totalPages ?? 1,
    pageSize: source.pageSize ?? props.pageSize ?? 25,
    sortField: source.sortField ?? null,
    sortDir: source.sortDir ?? null,
    setSort: source.onSortChange ?? (() => undefined),
  }), [
    source.data, source.loading, source.error, source.search, source.onSearchChange,
    source.page, source.onPageChange, source.totalPages, source.totalItems, source.pageSize,
    source.sortField, source.sortDir, source.onSortChange, source.refetch, props.pageSize,
  ]);
  return <DataListInner<T> {...props} source={result} />;
}

function DataListInner<T>(props: Omit<DataListProps<T>, "source"> & { source: InternalSource<T> }): React.ReactElement {
  const {
    columns,
    keyExtractor,
    searchPlaceholder,
    onRowClick,
    onRowDoubleClick,
    groupBy,
    selection,
    headerMetrics,
    headerActions,
    toolbar,
    actions,
    rowActions,
    onExport,
    emptyState,
    footer,
    className,
    rowClassName,
    caption,
    height = 480,
    fill = false,
    emptyMessage = "No data",
    emptyCta,
    role,
    testId,
  } = props;

  const {
    rows,
    total,
    isLoading,
    isFetching,
    error,
    refetch,
    search,
    setSearch,
    page,
    pageCount,
    pageSize,
    setPage,
    sortField,
    sortDir,
    setSort,
  } = props.source;

  const visibleColumns = useMemo(
    () => columns.filter((col) => !col.visible || col.visible({ role })),
    [columns, role],
  );

  const scrollerRef = useRef<HTMLDivElement | null>(null);
  const [focusedIndex, setFocusedIndex] = useState<number | null>(null);

  const flatItems = useMemo(() => flattenRows(rows, groupBy), [rows, groupBy]);
  const dataRowIndices = useMemo(
    () => flatItems.filter((i) => i.kind === "row").map((i) => i.rowIndex ?? 0),
    [flatItems],
  );

  // Rows are 36px; below 768px they grow to 44px touch targets (DESIGN.md §10).
  const touchRows = useMediaQuery("(max-width: 767px)");
  const rowVirtualizer = useVirtualizer({
    count: flatItems.length,
    getScrollElement: () => scrollerRef.current,
    estimateSize: (i) => {
      const it = flatItems[i];
      return it?.kind === "group" ? 28 : touchRows ? 44 : 36;
    },
    overscan: 6,
  });
  useEffect(() => rowVirtualizer.measure(), [touchRows, rowVirtualizer]);

  const onKeyDown = useCallback(
    (e: KeyboardEvent<HTMLDivElement>) => {
      if (dataRowIndices.length === 0) return;
      if (e.key === "ArrowDown" || e.key === "ArrowUp") {
        e.preventDefault();
        const pos = focusedIndex === null ? -1 : dataRowIndices.indexOf(focusedIndex);
        const nextPos =
          e.key === "ArrowDown"
            ? Math.min(dataRowIndices.length - 1, pos + 1)
            : Math.max(0, pos - 1);
        const next = pos < 0 ? dataRowIndices[0] : dataRowIndices[nextPos];
        setFocusedIndex(next);
        // Move real DOM focus as well: the ring alone left the screen reader
        // announcing one row while Enter opened another.
        scrollerRef.current
          ?.querySelector<HTMLElement>(`[data-row-index="${next}"]`)
          ?.focus();
      } else if (e.key === "Enter" && focusedIndex !== null && onRowClick) {
        const row = rows[focusedIndex];
        if (row) {
          e.preventDefault();
          onRowClick(row, focusedIndex);
        }
      } else if (e.key === "Escape" && search && setSearch) {
        e.preventDefault();
        setSearch("");
      }
    },
    [dataRowIndices, focusedIndex, onRowClick, rows, search, setSearch],
  );

  useEffect(() => {
    if (focusedIndex !== null) {
      rowVirtualizer.scrollToIndex(focusedIndex, { align: "auto" });
    }
  }, [focusedIndex, rowVirtualizer]);

  const hasActiveFilter = (search?.trim() ?? "") !== "";

  const checkboxColumn: ColumnDef<T> | null = selection
    ? {
        id: "__select",
        header: (
          <input
            type="checkbox"
            aria-label={(() => {
              const allSelected =
                rows.length > 0 && rows.every((r) => selection.selected.has(selection.keyOf(r)));
              return allSelected ? "Deselect all rows" : "Select all rows";
            })()}
            checked={
              rows.length > 0 && rows.every((r) => selection.selected.has(selection.keyOf(r)))
            }
            onChange={(e) => {
              const next = new Set(selection.selected);
              if (e.target.checked) rows.forEach((r) => next.add(selection.keyOf(r)));
              else rows.forEach((r) => next.delete(selection.keyOf(r)));
              selection.onChange(next);
            }}
            className="h-4 w-4 cursor-pointer"
          />
        ),
        cell: (row) => (
          <input
            type="checkbox"
            aria-label="Select row"
            checked={selection.selected.has(selection.keyOf(row))}
            onChange={(e) => {
              const next = new Set(selection.selected);
              if (e.target.checked) next.add(selection.keyOf(row));
              else next.delete(selection.keyOf(row));
              selection.onChange(next);
            }}
            onClick={(e) => e.stopPropagation()}
            className="h-4 w-4 cursor-pointer"
          />
        ),
        width: "32px",
        align: "center",
      }
    : null;

  const finalColumns: ColumnDef<T>[] = checkboxColumn ? [checkboxColumn, ...visibleColumns] : visibleColumns;
  const tableMinWidth = rowMinWidth(finalColumns, Boolean(rowActions));

  return (
    <div className={cn("flex min-h-0 flex-col gap-3", fill && "flex-1", className)} data-testid={testId}>
      {headerMetrics ? <div className="flex flex-wrap gap-3">{headerMetrics}</div> : null}
      {(toolbar || actions) ? (
        <div className="flex flex-wrap items-center justify-between gap-2">
          <div className="flex flex-wrap items-center gap-2">{toolbar}</div>
          <div className="flex flex-wrap items-center gap-2">{actions}</div>
        </div>
      ) : null}
      {setSearch || headerActions || onExport || pageCount > 1 ? (
      <div className="flex flex-wrap items-center justify-between gap-3">
        {setSearch ? (
          <div className="flex min-w-0 basis-full items-center gap-2 sm:min-w-[260px] sm:flex-1 sm:basis-auto">
            <SearchInput
              value={search}
              onChange={(v) => setSearch(v)}
              placeholder={searchPlaceholder ?? "Search…"}
              debounceMs={100}
              data-shortcut="search"
            />
          </div>
        ) : null}
        <div className="flex flex-wrap items-center gap-2">
          {headerActions}
          {onExport ? (
            <Button type="button" size="sm" variant="secondary" onClick={() => onExport(rows)} disabled={rows.length === 0}>
              Export
            </Button>
          ) : null}
          {pageCount > 1 ? (
            <PaginationControls
              page={page}
              totalPages={pageCount}
              totalItems={total}
              pageSize={pageSize}
              onPageChange={(p) => setPage(p)}
            />
          ) : null}
        </div>
      </div>
      ) : null}
      {error ? (
        <LoadError
          error={error}
          title={rows.length > 0 ? "Couldn't refresh" : "Couldn't load data"}
          onRetry={refetch ? () => void refetch() : undefined}
        />
      ) : null}
      <div
        ref={scrollerRef}
        role="grid"
        aria-rowcount={rows.length}
        aria-label={caption ?? "Data list"}
        onKeyDown={onKeyDown}
        className="surface-flat relative w-full overflow-auto rounded-lg border border-border"
        style={
          fill
            ? { flex: "1 1 0", minHeight: 0 }
            : { height: typeof height === "number" ? `${height}px` : height }
        }
      >
        {caption ? <div className="sr-only">{caption}</div> : null}
        <div style={{ minWidth: tableMinWidth }} className="surface-translucent sticky top-0 z-10 flex [box-shadow:inset_0_-1px_0_0_theme(colors.border)] text-left text-xs uppercase text-muted-foreground" role="row">
          {finalColumns.map((col, colIdx) => {
            const colSortField = col.sortable ? col.sortField : undefined;
            const isSorted = colSortField != null && colSortField === sortField;
            // A sortable header is a focusable grid cell: Tab reaches it and
            // Enter/Space fire the same toggle as a click, and aria-sort tells
            // assistive tech the direction the bare chevron only draws.
            const toggleSort = colSortField
              ? () => {
                  if (sortField !== colSortField) {
                    setSort(colSortField, "asc");
                  } else if (sortDir === "asc") {
                    setSort(colSortField, "desc");
                  } else {
                    setSort(null, null);
                  }
                }
              : undefined;
            return (
              <div
                key={col.id ?? (typeof col.header === "string" ? col.header : undefined) ?? `col-${colIdx}`}
                role="columnheader"
                aria-sort={
                  colSortField
                    ? isSorted && sortDir
                      ? sortDir === "asc"
                        ? "ascending"
                        : "descending"
                      : "none"
                    : undefined
                }
                style={cellStyle(col)}
                tabIndex={toggleSort ? 0 : undefined}
                onClick={toggleSort}
                onKeyDown={
                  toggleSort
                    ? (e) => {
                        if (e.key !== "Enter" && e.key !== " ") return;
                        // Stop here: the grid's own Enter handler would open
                        // whichever row was last focused.
                        e.preventDefault();
                        e.stopPropagation();
                        toggleSort();
                      }
                    : undefined
                }
                className={cn(
                  "flex items-center px-3 py-2 font-medium transition-colors duration-fast motion-reduce:transition-none",
                  alignClass(col.align),
                  toggleSort &&
                    "cursor-pointer select-none outline-none hover:text-foreground hover:bg-muted/50 focus-visible:ring-2 focus-visible:ring-inset focus-visible:ring-ring/40",
                  col.className,
                )}
              >
                <span className="inline-flex items-center gap-1">
                  {col.header}
                  {isSorted ? (
                    sortDir === "asc" ? (
                      <ChevronUp className="h-3 w-3" aria-hidden="true" />
                    ) : sortDir === "desc" ? (
                      <ChevronDown className="h-3 w-3" aria-hidden="true" />
                    ) : (
                      <X className="h-3 w-3 opacity-30" aria-hidden="true" />
                    )
                  ) : colSortField ? (
                    <ChevronsUpDown className="h-3 w-3 opacity-30" aria-hidden="true" />
                  ) : null}
                </span>
              </div>
            );
          })}
          {rowActions ? <div role="columnheader" className="ml-auto w-12 shrink-0 px-3 py-2" aria-label="Actions" /> : null}
        </div>
        <div style={{ height: rowVirtualizer.getTotalSize(), position: "relative", minWidth: tableMinWidth }}>
          {isLoading ? (
            <div className="p-3">
              <SkeletonRow count={8} />
            </div>
          ) : error && rows.length === 0 ? null : rows.length === 0 ? (
            <div className="p-3">
              {emptyState ? (
                emptyState({ total, hasActiveFilter })
              ) : (
                <EmptyState
                  title={hasActiveFilter ? "No matches" : emptyMessage}
                  description={hasActiveFilter ? "Try clearing your search or filters." : undefined}
                  primary={emptyCta}
                />
              )}
            </div>
          ) : (
            rowVirtualizer.getVirtualItems().map((vRow) => {
              const flat = flatItems[vRow.index];
              if (!flat) return null;
              if (flat.kind === "group") {
                const grp = groupBy?.[flat.groupAccessorIndex ?? 0];
                const label = grp ? grp.label(flat.groupKey ?? "") : flat.groupKey;
                return (
                  <div
                    key={`grp-${flat.groupAccessorIndex}-${flat.groupKey}-${vRow.index}`}
                    role="row"
                    style={{
                      position: "absolute",
                      top: vRow.start,
                      left: 0,
                      right: 0,
                      height: vRow.size,
                    }}
                    className="flex items-center bg-muted/40 px-3 text-xs font-semibold uppercase tracking-wide text-muted-foreground"
                  >
                    {label as ReactNode}
                  </div>
                );
              }
              const row = flat.row!;
              const realIndex = flat.rowIndex ?? 0;
              const isFocused = focusedIndex === realIndex;
              const rowExtra =
                typeof rowClassName === "function"
                  ? rowClassName(row, realIndex)
                  : rowClassName;
              return (
                <div
                  key={keyExtractor(row, realIndex)}
                  role="row"
                  aria-rowindex={realIndex + 2}
                  tabIndex={onRowClick ? 0 : -1}
                  data-row-index={realIndex}
                  onClick={onRowClick ? () => onRowClick(row, realIndex) : undefined}
                  onDoubleClick={onRowDoubleClick ? () => onRowDoubleClick(row, realIndex) : undefined}
                  onFocus={() => setFocusedIndex(realIndex)}
                  style={{
                    position: "absolute",
                    top: vRow.start,
                    left: 0,
                    right: 0,
                    height: vRow.size,
                  }}
                  className={cn(
                    "flex items-center border-b border-border text-sm transition-colors duration-fast motion-reduce:transition-none",
                    onRowClick && "cursor-pointer hover:bg-muted",
                    isFocused && "bg-muted/60 ring-1 ring-ring",
                    rowExtra,
                  )}
                >
                  {finalColumns.map((col, ci) => (
                    <div
                      key={col.id ?? (typeof col.header === "string" ? col.header : undefined) ?? `cell-${ci}`}
                      role="gridcell"
                      aria-colindex={ci + 1}
                      style={cellStyle(col)}
                      className={cn("flex min-w-0 items-center overflow-hidden whitespace-nowrap px-3", alignClass(col.align), col.className)}
                    >
                      {col.cell(row, realIndex)}
                    </div>
                  ))}
                  {rowActions ? (
                    <div className="ml-auto flex w-12 shrink-0 items-center justify-end pr-2" onClick={(e) => e.stopPropagation()}>
                      {rowActions(row, realIndex)}
                    </div>
                  ) : null}
                </div>
              );
            })
          )}
        </div>
      </div>
      {footer}
      {isFetching && !isLoading ? <p role="status" className="text-xs text-muted-foreground">Refreshing…</p> : null}
    </div>
  );
}
