import * as XLSX from "xlsx";

export interface ParsedSpreadsheet {
  headers: string[];
  rows: string[][];
}

// ponytail: 10 MB cap to prevent OOM from malicious files
const MAX_FILE_SIZE = 10 * 1024 * 1024;

/** Parse a CSV/XLSX/XLS file into headers and rows. */
export async function parseSpreadsheet(file: File): Promise<ParsedSpreadsheet> {
  if (file.size > MAX_FILE_SIZE) throw new Error("File too large (max 10 MB)");
  const ext = file.name.split(".").pop()?.toLowerCase();

  if (ext === "csv" || ext === "txt") {
    const text = await file.text();
    return parseCsvText(text);
  }

  if (ext === "xlsx" || ext === "xls") {
    const buffer = await file.arrayBuffer();
    const workbook = XLSX.read(buffer, { type: "array" });
    const sheetName = workbook.SheetNames[0];
    if (!sheetName) throw new Error("Workbook has no sheets");
    const sheet = workbook.Sheets[sheetName];
    const data = XLSX.utils.sheet_to_json<string[]>(sheet, { header: 1 });
    if (data.length < 2) {
      throw new Error("File must have a header row and at least one data row");
    }
    return {
      headers: data[0].map(String),
      rows: data.slice(1).map((r) => r.map((c) => String(c ?? ""))),
    };
  }

  throw new Error("Unsupported file format. Use CSV, XLSX, or XLS.");
}

/**
 * Convert parsed spreadsheet rows back to CSV text for the backend API.
 *
 * Both of this app's CSV parsers (the Rust importer and `parseCsvText` below)
 * are line-oriented, so an in-cell line break — routine in an .xlsx notes or
 * address column — would tear one record into two and import a phantom row.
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
    // Mirror the importer's rupee cleanup (parse_paise / parse_qty): it accepts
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

/**
 * Excel and LibreOffice execute a cell whose text starts with `=`, `+`, `-`,
 * `@`, TAB or CR. Item names, categories and location names are free text, so
 * prefix a quote to force the cell to land as literal text — unless the whole
 * cell is a plain number, which must stay numeric (an amount may start `-`).
 */
export function sanitizeCsvCell(s: string): string {
  if (!/^[=+\-@\t\r]/.test(s)) return s;
  if (/^[-+]?[\d,]*\.?\d+$/.test(s)) return s;
  return `'${s}`;
}

/** Export data as a downloadable file (CSV or XLSX). */
export function downloadSpreadsheet(
  headers: string[],
  rows: string[][],
  filename: string,
  format: "csv" | "xlsx",
): void {
  if (format === "csv") {
    downloadBlob(
      new Blob([toCsvText(headers, rows.map((r) => r.map(sanitizeCsvCell)))], {
        type: "text/csv",
      }),
      `${filename}.csv`,
    );
  } else {
    const ws = XLSX.utils.aoa_to_sheet([headers, ...rows]);
    const wb = XLSX.utils.book_new();
    XLSX.utils.book_append_sheet(wb, ws, "Data");
    const buf = XLSX.write(wb, { bookType: "xlsx", type: "array" });
    downloadBlob(
      new Blob([buf], {
        type: "application/vnd.openxmlformats-officedocument.spreadsheetml.sheet",
      }),
      `${filename}.xlsx`,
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

function parseCsvText(text: string): ParsedSpreadsheet {
  const lines = text.split("\n").filter((l) => l.trim().length > 0);
  if (lines.length < 2) {
    throw new Error("CSV must have a header row and at least one data row");
  }
  return {
    headers: parseCsvLine(lines[0]),
    rows: lines.slice(1).map(parseCsvLine),
  };
}

function parseCsvLine(line: string): string[] {
  const fields: string[] = [];
  let current = "";
  let inQuotes = false;
  for (let i = 0; i < line.length; i++) {
    const c = line[i];
    if (inQuotes) {
      if (c === '"') {
        if (i + 1 < line.length && line[i + 1] === '"') {
          current += '"';
          i++;
        } else {
          inQuotes = false;
        }
      } else {
        current += c;
      }
    } else if (c === '"') {
      inQuotes = true;
    } else if (c === ",") {
      fields.push(current.trim());
      current = "";
    } else {
      current += c;
    }
  }
  fields.push(current.trim());
  return fields;
}
