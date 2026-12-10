import { useCallback, useEffect, useLayoutEffect, useMemo, useRef, useState } from "react";
import { useVirtualizer } from "@tanstack/react-virtual";
import {
  FileUp,
  CheckCircle,
  AlertTriangle,
  AlertCircle,
  Download,
  Pencil,
  Lock,
} from "lucide-react";

import { Button, Alert, InlineDialog, Skeleton } from "./ui";
import { cn } from "./ui/cn";
import type { ImportResult } from "../domain/types";
import {
  parseSpreadsheet,
  toCsvText,
  downloadTemplate,
  validateCell,
  canonicalHeader,
  type ColumnType,
  type TemplateColumn,
} from "../lib/spreadsheet";
import { extractError } from "../lib/extractError";

/* ── public types ────────────────────────────────────────────── */

export interface ImportColumn {
  /** Canonical column name (lowercase, underscore). */
  name: string;
  /** If true, empty cells in this column are flagged. */
  required: boolean;
  /** Type used for per-cell validation; defaults to "string". */
  type?: ColumnType;
  /** Example value for this column (documentation for callers only). */
  example?: string;
  /** If true, cell is displayed as read-only (auto-generated/prefixed values). */
  readonly?: boolean;
  aliases?: string[];
  legacy?: boolean;
  hint?: string;
}

export const ITEM_IMPORT_DESCRIPTION =
  "Add one variation per row. Give a new group’s name, or use group_id for an existing or ambiguous group. " +
  "For an existing group with axes, supply axis_values (axis_id:value_id pairs separated by semicolons) and variation_label. " +
  "The shop mints SKU and barcode. Existing variations are not updated.";

export const ITEM_IMPORT_COLUMNS: ImportColumn[] = [
  { name: "name", aliases: ["group_name", "item_name", "item"], required: false },
  { name: "group_id", required: false },
  { name: "brand", required: false },
  { name: "category", aliases: ["group"], required: false },
  { name: "axis_values", required: false, hint: "axis_id:value_id;…" },
  { name: "variation_label", required: false },
  { name: "stock_unit", required: false },
  { name: "sell_unit", aliases: ["sell"], required: false },
  { name: "price_basis", required: false, hint: "per_unit, sqft, metre or kg" },
  { name: "whole_units_only", required: false, hint: "true / false" },
  { name: "dim_length", required: false, type: "number" },
  { name: "dim_width", required: false, type: "number" },
  { name: "dim_unit", required: false },
  { name: "retail_rate_milli", required: false, hint: "milli-paise per stock unit" },
  { name: "cost_rate_milli", required: false, hint: "milli-paise per stock unit" },
  { name: "promo_price", aliases: ["promo", "offer_price"], required: false, type: "number", hint: "rupees" },
  { name: "min_stock", aliases: ["min_qty", "reorder_level", "minimum"], required: false, type: "number", hint: "sell units" },
  { name: "label_line1", aliases: ["label1"], required: false },
  { name: "label_line2", aliases: ["label2"], required: false },
  { name: "primary_location", aliases: ["location", "location_name"], required: false },
  { name: "sub_location", aliases: ["sub", "rack"], required: false },
  { name: "position", aliases: ["pos", "shelf"], required: false },
  { name: "stock", aliases: ["qty", "quantity", "stock_qty", "current_stock", "inventory"], required: false, type: "number" },
  { name: "stock_qty_unit", required: false, hint: "defaults to sell unit" },
  { name: "opening_cost_rate_milli", required: false, hint: "milli-paise per sell unit" },
  { name: "retail_price", aliases: ["retail", "mrp", "selling_price", "price"], required: false, legacy: true, type: "number", hint: "rupees; per_unit only" },
  { name: "cost_price", aliases: ["cost", "purchase_price", "buying_price"], required: false, legacy: true, type: "number", hint: "rupees; per_unit only" },
  { name: "unit", aliases: ["unit_code"], required: false, legacy: true },
  { name: "units_per_pack", aliases: ["pack_size"], required: false, legacy: true, type: "number" },
];

export function mapItemImportHeaders(headers: string[], columns = ITEM_IMPORT_COLUMNS) {
  const lookup = new Map(columns.flatMap((col) => [col.name, ...(col.aliases ?? [])]
    .map((name) => [canonicalHeader(name), col] as const)));
  const seen = new Set<string>();
  const errors: string[] = [];
  const mapped = headers.map((header, index) => {
    const token = canonicalHeader(header);
    if (["sku", "sku_code", "barcode", "manufacturer_barcode", "ean", "upc", "gtin"].includes(token)) {
      errors.push(`Column ${index + 1}: remove ${header}; the shop mints SKU and barcode.`);
      return undefined;
    }
    const col = lookup.get(token);
    if (!col) {
      errors.push(`Column ${index + 1}: unknown header ${header || "(blank)"}. Use the template headers.`);
      return undefined;
    }
    const name = canonicalHeader(col.name);
    if (seen.has(name)) errors.push(`Column ${index + 1}: duplicate ${name} header.`);
    seen.add(name);
    return { ...col, name };
  });
  if (!seen.has("name") && !seen.has("group_id")) errors.push("Include a name or group_id column.");
  return { mapped, errors };
}

const maxI64 = 9_223_372_036_854_775_807n;
const unsignedInteger = (value: string) => /^\+?\d+$/.test(value) && BigInt(value) <= maxI64;
const positiveId = (value: string) => unsignedInteger(value) && BigInt(value) > 0n;

export function validateItemImportRow(row: string[], columns: (ImportColumn | undefined)[]) {
  const values = new Map(columns.flatMap((col, i) => col ? [[col.name, row[i]?.trim() ?? ""] as const] : []));
  const value = (name: string) => values.get(name) || "";
  const filled = (name: string) => value(name) !== "";
  const issues: string[] = [];
  if (!filled("name") && !filled("group_id")) issues.push("Enter a group name or group_id.");
  if (filled("axis_values") !== filled("variation_label")) issues.push("Supply axis_values and variation_label together.");
  const dimensions = ["dim_length", "dim_width", "dim_unit"].filter(filled).length;
  const sheet = value("price_basis") === "sqft" && /^(pc|pcs|unit)$/i.test(value("sell_unit") || value("unit"));
  if ((dimensions > 0 && dimensions !== 3) || (sheet && dimensions !== 3)) {
    issues.push("Supply dim_length, dim_width and dim_unit together for a sheet.");
  }
  for (const [legacy, milli] of [["retail_price", "retail_rate_milli"], ["cost_price", "cost_rate_milli"]]) {
    if (filled(legacy) && (filled(milli) || (filled("price_basis") && value("price_basis") !== "per_unit"))) {
      issues.push(`Use ${milli} instead of ${legacy} for measured pricing, and never supply both.`);
    }
  }
  if ((filled("opening_cost_rate_milli") || filled("stock_qty_unit")) &&
      !(Number(value("stock").replaceAll(",", "")) > 0)) {
    issues.push("Opening valuation and quantity unit require positive stock.");
  }
  if (row.length > columns.length) issues.push("Row has more cells than the header.");
  const cells = columns.map((col, i) => {
    const text = row[i]?.trim() ?? "";
    if (!col || !text) return validateCell(text, col);
    switch (col.name) {
      case "group_id":
        return positiveId(text) ? null : "Use a positive integer group ID";
      case "retail_rate_milli":
      case "cost_rate_milli":
      case "opening_cost_rate_milli":
        return unsignedInteger(text) ? null : "Use a non-negative integer in milli-paise";
      case "axis_values":
        return text.split(";").every((pair) => {
          const ids = pair.split(":");
          return ids.length === 2 && ids.every((id) => positiveId(id.trim()));
        }) ? null : "Use axis_id:value_id pairs separated by semicolons";
      case "price_basis":
        return ["per_unit", "sqft", "metre", "kg"].includes(text) ? null : "Use per_unit, sqft, metre or kg";
      case "whole_units_only":
        return /^(true|false|1|0)$/i.test(text) ? null : "Use true, false, 1 or 0";
      case "stock":
      case "min_stock":
      case "dim_length":
      case "dim_width":
      case "units_per_pack": {
        const dimension = col.name === "dim_length" || col.name === "dim_width";
        // Allow plain, Indian-grouped and Western-grouped quantities.
        const numeric = /^[+-]?(?:\d+|\d{1,3}(?:,\d{3})+|\d{1,2}(?:,\d{2})*,\d{3})(?:\.\d*)?(?:e[+-]?\d+)?$/i.test(text) ||
          /^\+?\.\d+(?:e[+-]?\d+)?$/i.test(text);
        const qty = Number(text.replaceAll(",", ""));
        if (col.name === "units_per_pack") return numeric && qty === 1 ? null : "Pack size must be 1";
        return numeric && Number.isFinite(qty) && qty <= 1_000_000_000 &&
          (dimension ? qty > 0 : qty >= 0)
          ? null : dimension ? "Use a positive dimension" : "Use a non-negative quantity";
      }
      default:
        return validateCell(text, col);
    }
  });
  return { cells, issues };
}

export interface SpreadsheetImportDialogProps {
  open: boolean;
  onClose: () => void;
  onImported: () => void;

  /** Dialog heading, e.g. "Import Items from Spreadsheet". */
  title: string;
  /** Subtitle shown under the heading. */
  description: string;

  /** Column definitions for this import type. */
  columns: ImportColumn[];

  /** Basename for template downloads (no extension). */
  templateFilename: string;

  /** The Tauri import API that accepts raw CSV text. */
  importApi: (csvText: string) => Promise<ImportResult>;
}

/* ── component ───────────────────────────────────────────────── */

type Phase = "select" | "reading" | "preview" | "importing" | "done";

export function SpreadsheetImportDialog({
  open,
  onClose,
  onImported,
  title,
  description,
  columns,
  templateFilename,
  importApi,
}: SpreadsheetImportDialogProps) {
  const fileRef = useRef<HTMLInputElement>(null);
  const pickerRef = useRef<HTMLButtonElement>(null);
  const activeRead = useRef<AbortController | null>(null);

  const [phase, setPhase] = useState<Phase>("select");
  const [headers, setHeaders] = useState<string[]>([]);
  const [rows, setRows] = useState<string[][]>([]);
  const [sourceLines, setSourceLines] = useState<number[]>([]);
  const [skipped, setSkipped] = useState<Set<number>>(new Set());
  const [editing, setEditing] = useState<{ row: number; col: number } | null>(
    null,
  );
  const [result, setResult] = useState<ImportResult | null>(null);
  const [error, setError] = useState<string | null>(null);
  const [templateOpen, setTemplateOpen] = useState(false);
  const contentRef = useRef<HTMLDivElement>(null);

  useEffect(() => {
    if (open) (phase === "select" ? pickerRef.current : contentRef.current)?.focus();
  }, [open, phase]);

  const cancelRead = useCallback(() => {
    const read = activeRead.current;
    activeRead.current = null;
    read?.abort();
  }, []);

  useLayoutEffect(() => {
    if (!open) setPhase((current) => current === "reading" ? "select" : current);
    return cancelRead;
  }, [open, cancelRead]);

  const reset = useCallback(() => {
    cancelRead();
    setPhase("select");
    setHeaders([]);
    setRows([]);
    setSourceLines([]);
    setSkipped(new Set());
    setEditing(null);
    setResult(null);
    setError(null);
    setTemplateOpen(false);
    if (fileRef.current) fileRef.current.value = "";
  }, [cancelRead]);

  const handleClose = useCallback(() => {
    reset();
    onClose();
  }, [reset, onClose]);

  /* ── file handling ─────────────────────────────────────────── */

  const handleFile = useCallback(
    async (file?: File) => {
      if (!file || !open) return;
      cancelRead();
      const read = new AbortController();
      activeRead.current = read;
      setPhase("reading");
      setError(null);
      try {
        const parsed = await parseSpreadsheet(file, read.signal);
        if (activeRead.current !== read) return;
        const populated = parsed.rows.flatMap((row, index) =>
          row.some((cell) => cell.trim()) ? [{ row, line: parsed.sourceLines[index] }] : []);
        setHeaders(parsed.headers);
        setRows(populated.map(({ row }) => row));
        setSourceLines(populated.map(({ line }) => line));
        setSkipped(new Set());
        setEditing(null);
        setPhase("preview");
        setError(null);
      } catch (err) {
        if (activeRead.current !== read) return;
        setError(extractError(err));
        setPhase("select");
      } finally {
        if (activeRead.current === read) activeRead.current = null;
      }
    },
    [cancelRead, open],
  );

  /* ── row / cell editing helpers ────────────────────────────── */

  const toggleRow = useCallback(
    (idx: number) => {
      setSkipped((prev) => {
        const next = new Set(prev);
        if (next.has(idx)) next.delete(idx);
        else next.add(idx);
        return next;
      });
    },
    [],
  );

  const toggleAll = useCallback(() => {
    setSkipped((prev) => {
      if (prev.size === 0) return new Set(rows.map((_, i) => i));
      return new Set();
    });
  }, [rows]);

  const setCell = useCallback(
    (rowIdx: number, colIdx: number, value: string) => {
      setRows((prev) => {
        const next = [...prev];
        next[rowIdx] = [...prev[rowIdx]];
        next[rowIdx][colIdx] = value;
        return next;
      });
    },
    [],
  );

  /* ── template download ─────────────────────────────────────── */

  const handleTemplate = useCallback(
    (fmt: "csv" | "xlsx") => {
      const tplCols: TemplateColumn[] = columns.filter((c) => !c.legacy).map((c) => ({
        name: canonicalHeader(c.name),
      }));
      downloadTemplate(tplCols, templateFilename, fmt);
      setTemplateOpen(false);
    },
    [columns, templateFilename],
  );

  /* ── cell error check ──────────────────────────────────────── */

  const activeCount = rows.length - skipped.size;

  const { mapped: colDefByIndex, errors: headerErrors } = useMemo(
    () => mapItemImportHeaders(headers, columns), [headers, columns]);

  const isRequiredMissing = useCallback(
    (colIdx: number, value: string) =>
      colDefByIndex[colIdx]?.required === true && value.trim().length === 0,
    [colDefByIndex],
  );

  const rowChecks = useMemo(
    () => rows.map((row) => validateItemImportRow(row, colDefByIndex)),
    [rows, colDefByIndex],
  );

  const issueRows = useMemo(
    () => rowChecks.flatMap(({ cells, issues }, ri) => !skipped.has(ri) && (issues.length || cells.some(Boolean)) ? [ri] : []),
    [rowChecks, skipped],
  );
  const issueCount = issueRows.length;

  async function handleImport() {
    if (phase !== "preview" || !activeCount || issueCount || headerErrors.length) return;
    const selected = rows.flatMap((row, i) => skipped.has(i) ? [] : [{ row, line: sourceLines[i] }]);
    setPhase("importing");
    setError(null);
    const fieldNames = colDefByIndex.map((col) => col!.name);
    let response: ImportResult;
    try {
      response = await importApi(toCsvText(fieldNames, selected.map(({ row }) =>
        fieldNames.map((_, i) => row[i] ?? ""))));
    } catch (e) {
      setError(extractError(e));
      setPhase("preview");
      return;
    }
    setResult({
      ...response,
      errors: response.errors.map((entry) => ({ ...entry, row: selected[entry.row - 2]?.line ?? entry.row })),
    });
    setPhase("done");
    if (response.created > 0) onImported();
  }

  // A messy sheet is routinely thousands of rows; rendering every one blows up
  // the preview the dialog exists to provide.
  const scrollerRef = useRef<HTMLDivElement>(null);
  const rowVirtualizer = useVirtualizer({
    count: rows.length,
    getScrollElement: () => scrollerRef.current,
    estimateSize: () => 29,
    overscan: 12,
  });
  const virtualRows = rowVirtualizer.getVirtualItems();
  const padTop = virtualRows[0]?.start ?? 0;
  const padBottom =
    rowVirtualizer.getTotalSize() - (virtualRows[virtualRows.length - 1]?.end ?? 0);

  return (
    <InlineDialog
      open={open}
      onClose={handleClose}
      dismissible={phase !== "importing"}
      title={title}
      description={description}
      className="w-[calc(100%_-_2rem)] max-w-4xl"
    >
        <div ref={contentRef} tabIndex={-1} className="pt-8 focus:outline-none">
          {error && (
            <Alert title="Import error" variant="destructive" className="mb-4">
              {error}
            </Alert>
          )}

          {/* ── SELECT phase ───────────────────────────────── */}
          {phase === "select" && (
            <div className="space-y-4">
              <button
                type="button"
                ref={pickerRef}
                data-autofocus
                onClick={() => fileRef.current?.click()}
                onDragOver={(e) => e.preventDefault()}
                onDrop={(e) => {
                  e.preventDefault();
                  void handleFile(e.dataTransfer.files[0]);
                }}
                className="flex w-full cursor-pointer flex-col items-center gap-3 rounded-lg border-2 border-dashed border-border p-8 hover:border-primary hover:bg-muted focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-ring"
              >
                <FileUp aria-hidden="true" className="h-8 w-8 text-muted-foreground" />
                <span className="text-sm text-foreground">
                  Click to select a file, or drag and drop
                </span>
                <span className="text-xs text-muted-foreground">
                  Accepts <code>.csv</code>, <code>.xlsx</code>,{" "}
                  <code>.xls</code>
                </span>
              </button>
              <p className="text-xs text-muted-foreground">
                Retail and cost rates use integer milli-paise per stock unit (₹1 = 100,000 milli-paise).
                Opening cost uses milli-paise per sell unit. Stock quantity defaults to the sell unit.
              </p>

              {/* Template download */}
              <div className="flex items-center gap-2">
                <span className="text-xs text-muted-foreground">
                  Need a template?
                </span>
                <div className="relative">
                  <Button
                    variant="ghost"
                    size="sm"
                    icon={Download}
                    aria-expanded={templateOpen}
                    onClick={() => setTemplateOpen((v) => !v)}
                  >
                    Download template
                  </Button>
                  {templateOpen && (
                    <div className="absolute left-0 top-full z-10 mt-1 flex gap-1 rounded-lg border border-border bg-card p-1 shadow-lg">
                      <Button
                        variant="ghost"
                        size="sm"
                        onClick={() => handleTemplate("csv")}
                      >
                        CSV
                      </Button>
                      <Button
                        variant="ghost"
                        size="sm"
                        onClick={() => handleTemplate("xlsx")}
                      >
                        XLSX
                      </Button>
                    </div>
                  )}
                </div>
              </div>

              <input
                ref={fileRef}
                type="file"
                aria-label="Spreadsheet file"
                accept=".csv,.xlsx,.xls,text/csv,application/vnd.openxmlformats-officedocument.spreadsheetml.sheet,application/vnd.ms-excel"
                onChange={(e) => void handleFile(e.currentTarget.files?.[0])}
                className="hidden"
              />
            </div>
          )}

          {/* ── PREVIEW phase ──────────────────────────────── */}
          {phase === "preview" && (
            <div className="space-y-3">
              {headerErrors.length > 0 && (
                <Alert title="Fix the spreadsheet header" variant="destructive">
                  <ul className="list-disc space-y-1 pl-4">
                    {headerErrors.map((message) => <li key={message}>{message}</li>)}
                  </ul>
                </Alert>
              )}
              {rows.length === 0 && <Alert title="No data rows">Choose a file with at least one variation row.</Alert>}
              {/* Summary bar */}
              <div className="flex flex-wrap items-center justify-between gap-2">
                <div className="flex flex-wrap items-center gap-2 text-sm" role="status">
                  <span className="inline-flex items-center gap-1.5 rounded-full bg-muted px-2.5 py-0.5 text-xs font-medium text-foreground">
                    <span className="inline-block h-1.5 w-1.5 rounded-full bg-foreground/40" />
                    {rows.length} row{rows.length !== 1 ? "s" : ""}
                  </span>
                  <span className="inline-flex items-center gap-1.5 rounded-full bg-success/10 dark:bg-success/20 px-2.5 py-0.5 text-xs font-medium text-success">
                    <span className="inline-block h-1.5 w-1.5 rounded-full bg-success" />
                    {activeCount} selected
                  </span>
                  {issueCount > 0 && (
                    <span className="inline-flex items-center gap-1.5 rounded-full bg-destructive/10 dark:bg-destructive/20 px-2.5 py-0.5 text-xs font-medium text-destructive">
                      <span className="inline-block h-1.5 w-1.5 rounded-full bg-destructive" />
                      {issueCount} with issues
                    </span>
                  )}
                  {skipped.size > 0 && (
                    <span className="inline-flex items-center gap-1.5 rounded-full bg-muted px-2.5 py-0.5 text-xs font-medium text-muted-foreground">
                      <span className="inline-block h-1.5 w-1.5 rounded-full bg-muted-foreground/40" />
                      {skipped.size} skipped
                    </span>
                  )}
                </div>
                <div className="flex items-center gap-2">
                  {columns.some((c) => c.required) && (
                    <span className="inline-flex items-center gap-1 text-xs text-warning">
                      <span className="inline-block h-2 w-2 rounded-full bg-warning" />
                      = required
                    </span>
                  )}
                  <span className="inline-flex items-center gap-1 text-xs text-destructive">
                    <span className="inline-block h-2 w-2 rounded-full bg-destructive/40" />
                    = has issue
                  </span>
                </div>
              </div>

              {issueCount > 0 && (
                <Alert title="Fix or exclude rows with issues" variant="warning">
                  <ul className="space-y-1">
                    {issueRows.slice(0, 5).map((ri) => {
                      const { cells, issues } = rowChecks[ri];
                      const messages = [...issues, ...cells.flatMap((message, ci) => message
                        ? [`${colDefByIndex[ci]?.name}: ${message}`] : [])];
                      return <li key={ri}>Line {sourceLines[ri]}: {messages.join("; ")}</li>;
                    })}
                    {issueCount > 5 && <li>{issueCount - 5} more rows with issues in the preview.</li>}
                  </ul>
                </Alert>
              )}

              {/* Scrollable table */}
              <div
                ref={scrollerRef}
                className="max-h-96 overflow-auto rounded-lg border border-border"
              >
                <table className="w-full text-xs">
                  <thead className="sticky top-0 z-10">
                    <tr className="border-b border-border bg-muted">
                      <th className="w-10 px-2 py-2 text-center">
                        <input
                          type="checkbox"
                          checked={skipped.size === 0 && rows.length > 0}
                          onChange={toggleAll}
                          className="accent-accent"
                          aria-label="Toggle all rows"
                        />
                      </th>
                      <th className="w-10 px-2 py-2 text-center font-medium text-muted-foreground">
                        Line
                      </th>
                      {headers.map((h, i) => {
                        const colDef = colDefByIndex[i];
                        const isReq = colDef?.required === true;
                        const displayName = colDef?.name ?? h;
                        const colType = colDef?.type;
                        return (
                          <th
                            key={i}
                            className={cn(
                              "whitespace-nowrap px-3 py-2 text-left font-medium",
                              isReq
                                ? "text-warning"
                                : "text-muted-foreground",
                            )}
                          >
                            <span className="inline-flex items-center gap-1">
                              {displayName}
                              {isReq && (
                                <span className="inline-block h-1.5 w-1.5 rounded-full bg-warning" />
                              )}
                            </span>
                            {(colDef?.hint || (colType && colType !== "string")) && (
                              <span className="mt-0.5 block text-xs font-normal text-muted-foreground">
                                {colDef?.hint ?? colType}
                              </span>
                            )}
                          </th>
                        );
                      })}
                    </tr>
                  </thead>
                  <tbody>
                    {padTop > 0 && (
                      <tr>
                        <td colSpan={headers.length + 2} style={{ height: padTop }} />
                      </tr>
                    )}
                    {virtualRows.map((vr) => {
                      const ri = vr.index;
                      const row = rows[ri];
                      const isSkipped = skipped.has(ri);
                      const check = rowChecks[ri];
                      const actualRowErrors = check.issues.length + check.cells.filter(Boolean).length;
                      return (
                        <tr
                          key={ri}
                          className={cn(
                            "border-b border-border transition-colors",
                            isSkipped && "bg-muted/50 opacity-50",
                            !isSkipped && ri % 2 === 1 && "bg-muted/30",
                          )}
                        >
                          {/* Checkbox */}
                          <td className="px-2 py-1.5 text-center">
                            <input
                              type="checkbox"
                              checked={!isSkipped}
                              onChange={() => toggleRow(ri)}
                              className="accent-accent"
                              aria-label={`Include line ${sourceLines[ri]}`}
                            />
                          </td>
                          {/* Row number */}
                          <th scope="row" className="px-2 py-1.5 text-center font-normal text-muted-foreground" title={check.issues.join("; ") || undefined}>
                            {actualRowErrors > 0 && !isSkipped ? (
                              <span className="inline-flex items-center gap-0.5">
                                {sourceLines[ri]}
                                <span aria-label={`${actualRowErrors} issues`} className="inline-flex h-4 min-w-4 items-center justify-center rounded-full bg-destructive/10 dark:bg-destructive/20 px-1 text-xs font-bold text-destructive">
                                  {actualRowErrors}
                                </span>
                              </span>
                            ) : (
                              sourceLines[ri]
                            )}
                          </th>
                          {/* Data cells */}
                          {headers.map((_, ci) => {
                            const val = row[ci] ?? "";
                            const isReadonly = colDefByIndex[ci]?.readonly === true;
                            const missing = isRequiredMissing(ci, val);
                            const errMsg = check.cells[ci];
                            const cellName = `${colDefByIndex[ci]?.name ?? headers[ci]}, line ${sourceLines[ri]}`;
                            const isEdit =
                              !isReadonly &&
                              editing?.row === ri &&
                              editing?.col === ci;

                            return (
                              <td
                                key={ci}
                                className={cn(
                                  "px-3 py-1.5",
                                  missing
                                    ? "bg-warning/10 dark:bg-warning/20"
                                    : errMsg
                                      ? "bg-destructive/10 dark:bg-destructive/20 border border-destructive/20 dark:border-destructive/40"
                                      : "",
                                  "text-muted-foreground",
                                )}
                              >
                                {isEdit ? (
                                  <input
                                    autoFocus
                                    aria-label={cellName}
                                    aria-invalid={!!errMsg}
                                    className="w-full min-w-24 bg-transparent text-xs text-foreground outline-none ring-2 ring-ring"
                                    value={val}
                                    onChange={(e) =>
                                      setCell(
                                        ri,
                                        ci,
                                        e.target.value,
                                      )
                                    }
                                    onBlur={() =>
                                      setEditing(null)
                                    }
                                    onKeyDown={(e) => {
                                      if (e.key === "Enter" || e.key === "Escape") {
                                        e.preventDefault();
                                        e.stopPropagation();
                                        setEditing(null);
                                      }
                                    }}
                                  />
                                ) : (
                                  <button
                                    type="button"
                                    disabled={isReadonly}
                                    className="flex w-full cursor-text items-center gap-1 text-left focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-ring disabled:cursor-default"
                                    aria-label={`${cellName}: ${val || "empty"}${errMsg ? ` — ${errMsg}` : ""}`}
                                    title={errMsg || val}
                                    onClick={() => setEditing({ row: ri, col: ci })}
                                  >
                                    <span className="flex-1 truncate">
                                      {val ? val : missing ? (
                                        <span className="inline-flex items-center gap-1 text-warning italic">
                                          <AlertCircle className="h-3 w-3" />
                                          required
                                        </span>
                                      ) : (
                                        <span className="text-muted-foreground/50 italic">
                                          empty
                                        </span>
                                      )}
                                    </span>
                                    {isReadonly ? (
                                      <Lock aria-hidden="true" className="h-3 w-3 flex-shrink-0 text-muted-foreground" />
                                    ) : errMsg ? (
                                      <span title={errMsg} className="inline-flex">
                                        <AlertCircle
                                          className="h-3 w-3 flex-shrink-0 text-destructive"
                                        />
                                      </span>
                                    ) : (
                                      <Pencil className="h-3 w-3 flex-shrink-0 text-muted-foreground/30" />
                                    )}
                                  </button>
                                )}
                              </td>
                            );
                          })}
                        </tr>
                      );
                    })}
                    {padBottom > 0 && (
                      <tr>
                        <td colSpan={headers.length + 2} style={{ height: padBottom }} />
                      </tr>
                    )}
                  </tbody>
                </table>
              </div>

              {/* Actions */}
              <div className="flex justify-end gap-2">
                <Button variant="secondary" size="sm" onClick={reset}>
                  Choose different file
                </Button>
                <Button
                  size="sm"
                  onClick={() => void handleImport()}
                  disabled={activeCount === 0 || issueCount > 0 || headerErrors.length > 0}
                >
                  Import {activeCount} variation
                  {activeCount !== 1 ? "s" : ""}
                </Button>
              </div>
            </div>
          )}

          {/* ── IMPORTING phase ────────────────────────────── */}
          {(phase === "importing" || phase === "reading") && (
            <div className="space-y-3 py-8">
              <p role="status" className="text-sm text-muted-foreground">{phase === "reading" ? "Reading spreadsheet…" : "Importing variations…"}</p>
              <Skeleton className="h-8 w-full" />
              {phase === "reading" && (
                <Button variant="secondary" size="sm" onClick={reset}>Choose different file</Button>
              )}
            </div>
          )}

          {/* ── DONE phase ─────────────────────────────────── */}
          {phase === "done" && result && (
            <div className="space-y-4">
              <div role="status" className="flex flex-wrap items-center gap-4">
                <div className="flex items-center gap-2">
                  {result.created > 0 && <CheckCircle aria-hidden="true" className="h-5 w-5 text-success" />}
                  <span className="text-sm font-medium text-foreground">
                    {result.created} of {result.total_rows} variations created
                  </span>
                </div>
                {result.skipped > 0 && (
                  <div className="flex items-center gap-2">
                    <AlertTriangle className="h-5 w-5 text-warning" />
                    <span className="text-sm text-muted-foreground">
                      {result.skipped} skipped by import
                    </span>
                  </div>
                )}
              </div>

              {result.errors.length > 0 && (
                <div className="max-h-48 overflow-y-auto rounded-lg border border-border">
                  <table className="w-full text-xs">
                    <thead>
                      <tr className="border-b border-border bg-muted">
                        <th className="px-3 py-2 text-left font-medium text-muted-foreground">
                          Source line
                        </th>
                        <th className="px-3 py-2 text-left font-medium text-muted-foreground">
                          Error
                        </th>
                      </tr>
                    </thead>
                    <tbody>
                      {result.errors.map((err, i) => (
                        <tr
                          key={i}
                          className="border-b border-border"
                        >
                          <td className="px-3 py-1.5 text-muted-foreground">
                            {err.row}
                          </td>
                          <td className="px-3 py-1.5 text-destructive">
                            {err.message}
                          </td>
                        </tr>
                      ))}
                    </tbody>
                  </table>
                </div>
              )}
              {result.created > 0 && result.errors.length > 0 && (
                <p className="text-sm text-muted-foreground">To retry, correct and upload only the lines that failed.</p>
              )}

              <div className="flex justify-end gap-2">
                <Button
                  variant="secondary"
                  size="sm"
                  onClick={reset}
                >
                  Import more
                </Button>
                <Button size="sm" onClick={handleClose}>
                  Done
                </Button>
              </div>
            </div>
          )}
        </div>
    </InlineDialog>
  );
}
