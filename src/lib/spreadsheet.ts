import * as XLSX from "xlsx";
import { MAX_FILE_SIZE, type ParsedSpreadsheet, type SpreadsheetWorkerResult } from "./spreadsheetParser";
import spreadsheetWorkerUrl from "./spreadsheet.worker.ts?worker&url";
import { downloadBlob as downloadExportBlob } from "./download";
import { takeUiLease, useSecurity } from "./security/state";

export type { ParsedSpreadsheet } from "./spreadsheetParser";

const READ_TIMEOUT_MS = 15_000;

/** Parse a CSV/XLSX/XLS file into headers and rows. */
export async function parseSpreadsheet(file: File, signal?: AbortSignal): Promise<ParsedSpreadsheet> {
  const abortReason = () => signal?.reason ?? new DOMException("Spreadsheet read cancelled.", "AbortError");
  if (signal?.aborted) throw abortReason();
  if (file.size > MAX_FILE_SIZE) throw new Error("File too large (max 10 MiB).");
  if (typeof Worker !== "function") throw new Error("Safe spreadsheet parsing is unavailable. Update the WebView.");
  return new Promise((resolve, reject) => {
    let worker: Worker;
    try {
      worker = new Worker(spreadsheetWorkerUrl, { type: "module" });
    } catch {
      reject(new Error("Could not start safe spreadsheet parsing. Update the WebView and try again."));
      return;
    }
    let finished = false;
    const finish = () => {
      if (finished) return false;
      finished = true;
      clearTimeout(timeout);
      signal?.removeEventListener("abort", abort);
      worker.onmessage = worker.onerror = worker.onmessageerror = null;
      worker.terminate();
      return true;
    };
    const fail = (message: string) => {
      if (finish()) reject(new Error(message));
    };
    const abort = () => {
      if (finish()) reject(abortReason());
    };
    const timeout = setTimeout(() => fail("Spreadsheet read timed out after 15 seconds. Split the file and try again."), READ_TIMEOUT_MS);
    worker.onmessage = ({ data }: MessageEvent<SpreadsheetWorkerResult>) => {
      if ("error" in data) fail(data.error);
      else if (finish()) resolve(data.parsed);
    };
    worker.onerror = worker.onmessageerror = () => fail("Spreadsheet reader stopped. Try a smaller, valid file.");
    signal?.addEventListener("abort", abort, { once: true });
    if (signal?.aborted) {
      abort();
      return;
    }
    try {
      worker.postMessage(file);
    } catch {
      fail("Spreadsheet could not be sent to the reader.");
    }
  });
}

/**
 * Convert parsed spreadsheet rows back to CSV text for the backend API.
 *
 * The Rust importer takes one record per physical line. An in-cell line break
 * would tear one record into two and import a phantom row.
 * Flatten it to a space instead of emitting a quoted multi-line field.
 */
export function toCsvText(headers: string[], rows: string[][]): string {
  const escape = (s: string) => {
    const flat = s.replace(/[\r\n]+/g, " ");
    if (flat.includes(",") || flat.includes('"')) {
      return `"${flat.replace(/"/g, '""')}"`;
    }
    return flat;
  };
  const lines = [headers, ...rows].map((row) => row.map(escape).join(","));
  return lines.join("\n");
}

/** Build column definitions for template download. */
export interface TemplateColumn {
  name: string;
  required?: boolean;
}

export type ColumnType = "string" | "number" | "date";

/**
 * Canonical token for a column header, matching the backend's `header_map`
 * (src-tauri/src/commands/import.rs): drop the "(or Alias, …)" annotation and
 * the required marker, then snake-case. Column defs carry the annotated
 * display name and uploaded files carry the bare one, so both sides of any
 * header lookup must go through this or the lookup silently always misses.
 */
export function canonicalHeader(header: string): string {
  return header.split("(")[0].replace(/\*/g, "").trim().toLowerCase().replace(/\s+/g, "_");
}

/**
 * Validate a single cell value against a column definition.
 * Returns an error message, or null if the value is acceptable.
 */
export function validateCell(
  value: string,
  col: { type?: ColumnType; required?: boolean } | undefined,
): string | null {
  const trimmed = value.trim();
  if (trimmed.length === 0) {
    return col?.required ? "Required" : null;
  }
  if (col?.type === "number") {
    // Mirror the importer's rupee cleanup (parse_paise): it accepts
    // "₹1,250" and "Rs. 500/-", so flagging those would block a file the
    // backend imports fine.
    const cleaned = trimmed.replace(/₹|Rs\.?|INR|\/-|,/gi, "").trim();
    if (cleaned.length === 0 || !Number.isFinite(Number(cleaned))) {
      return "Must be a number";
    }
    return null;
  }
  if (col?.type === "date") {
    // The importer accepts YYYY-MM-DD, DD-MM-YYYY and DD/MM/YYYY. `new Date()`
    // rejects the last two and accepts things the importer does not.
    if (!/^\d{1,4}[-/]\d{1,2}[-/]\d{1,4}$/.test(trimmed)) {
      return "Use YYYY-MM-DD or DD-MM-YYYY";
    }
    return null;
  }
  return null;
}

/** Download a blank template file (CSV or XLSX). */
export function downloadTemplate(
  columns: TemplateColumn[],
  filename: string,
  format: "csv" | "xlsx",
): void {
  // Header row only: the importer has no comment convention, so an example
  // row and a "# * = required" note both arrive as real data and create
  // phantom items (the note becoming an item literally named after itself).
  const header = columns.map((c) => `${c.name}${c.required ? "*" : ""}`);
  if (format === "csv") {
    downloadBlob(
      new Blob([header.join(",") + "\n"], { type: "text/csv" }),
      `${filename}.csv`,
    );
  } else {
    const ws = XLSX.utils.aoa_to_sheet([header]);
    const wb = XLSX.utils.book_new();
    XLSX.utils.book_append_sheet(wb, ws, "Template");
    const buf = XLSX.write(wb, { bookType: "xlsx", type: "array" });
    downloadBlob(
      new Blob([buf], {
        type: "application/vnd.openxmlformats-officedocument.spreadsheetml.sheet",
      }),
      `${filename}.xlsx`,
    );
  }
}

/** Use compatibility normalization for detection only, not the exported text. */
export function sanitizeCsvCell(s: string, numeric = false): string {
  const flat = s.replace(/[\r\n]+/g, " ");
  if (numeric && /^[+-]?(?:(?:\d+|\d{1,3}(?:,\d{3})+)(?:\.\d+)?|\.\d+)$/.test(flat)) return flat;
  const formula = /^[\s\p{White_Space}]*[=+\-@]/u.test(flat.normalize("NFKC"));
  return formula || /^[\t\r]/.test(s) ? `'${flat}` : flat;
}

/** Export data as a downloadable file (CSV or XLSX). */
export function downloadSpreadsheet(
  headers: string[],
  rows: string[][],
  filename: string,
  format: "csv" | "xlsx",
  live = takeUiLease(),
  numericCsvColumns: readonly string[] = [],
): void {
  if (!useSecurity.getState().isUnlocked() || !live()) return;
  if (format === "csv") {
    const numeric = headers.map((header) => numericCsvColumns.includes(header));
    const csvRows = rows.map((row) => row.map((cell, index) => sanitizeCsvCell(cell, numeric[index])));
    downloadExportBlob(
      new Blob([toCsvText(headers, csvRows)], {
        type: "text/csv",
      }),
      `${filename}.csv`,
      live,
    );
  } else {
    const ws = XLSX.utils.aoa_to_sheet([headers, ...rows]);
    const wb = XLSX.utils.book_new();
    XLSX.utils.book_append_sheet(wb, ws, "Data");
    const buf = XLSX.write(wb, { bookType: "xlsx", type: "array" });
    downloadExportBlob(
      new Blob([buf], {
        type: "application/vnd.openxmlformats-officedocument.spreadsheetml.sheet",
      }),
      `${filename}.xlsx`,
      live,
    );
  }
}

// ── internal helpers ──────────────────────────────────────────────

function downloadBlob(blob: Blob, filename: string): void {
  const url = URL.createObjectURL(blob);
  const a = document.createElement("a");
  a.href = url;
  a.download = filename;
  document.body.appendChild(a);
  a.click();
  document.body.removeChild(a);
  URL.revokeObjectURL(url);
}
