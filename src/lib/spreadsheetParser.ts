import * as XLSX from "xlsx";
import { storedXlsx } from "./spreadsheetZip";

export interface ParsedSpreadsheet {
  headers: string[];
  rows: string[][];
  sourceLines: number[];
}

export type SpreadsheetWorkerResult = { parsed: ParsedSpreadsheet } | { error: string };

export const MAX_FILE_SIZE = 10 * 1024 * 1024;
const MAX_ROWS = 10_001;
const MAX_COLS = 64;
const MAX_CELLS = 250_000;
const MAX_TEXT = 8 * 1024 * 1024;
const MAX_CELL = 32_767;
const GRID_ERROR = "Spreadsheet exceeds the limit of 10,000 data rows, 64 columns or 250,000 cells. Split the file.";

function checkGrid(rows: number, cols: number) {
  if (rows > MAX_ROWS || cols > MAX_COLS || rows * cols > MAX_CELLS) throw new Error(GRID_ERROR);
}

function budgetCell(text: string, line: number, budget: { length: number }) {
  if (text.length > MAX_CELL) throw new Error(`Line ${line}: a cell exceeds 32,767 characters.`);
  budget.length += text.length;
  if (budget.length > MAX_TEXT) throw new Error("Spreadsheet text exceeds 8 Mi UTF-16 code units. Split the file.");
  return text;
}

function parseCsv(text: string): ParsedSpreadsheet {
  const data: string[][] = [];
  const lines: number[] = [];
  const budget = { length: 0 };
  let row: string[] = [];
  let line = 1;
  let recordLine = 1;
  let maxCols = 0;
  let cell = "";
  let state: "start" | "plain" | "quoted" | "closed" = "start";
  let content = false;

  const append = (c: string) => {
    if (cell.length >= MAX_CELL) throw new Error(`Line ${recordLine}: a cell exceeds 32,767 characters.`);
    cell += c;
  };
  const pushCell = () => {
    if (row.length >= MAX_COLS) throw new Error(`Line ${recordLine}: at most 64 columns are allowed.`);
    row.push(budgetCell(cell.trim(), recordLine, budget));
    cell = "";
  };
  const pushRow = () => {
    if (content) {
      pushCell();
      maxCols = Math.max(maxCols, row.length);
      checkGrid(data.length + 1, maxCols);
      data.push(row);
      lines.push(recordLine);
    }
    row = [];
    state = "start";
    content = false;
  };
  const badQuote = () => new Error(`Line ${recordLine}: invalid CSV quotes. Quote whole cells and double embedded quotes.`);
  for (let i = text.charCodeAt(0) === 0xfeff ? 1 : 0; i < text.length; i++) {
    const c = text[i];
    if (c === "\r" || c === "\n") {
      if (c === "\r" && text[i + 1] === "\n") i++;
      if (state === "quoted") { append("\n"); line++; }
      else { pushRow(); recordLine = ++line; }
    } else if (state === "quoted") {
      if (c !== '"') append(c);
      else if (text[i + 1] === '"') { append(c); i++; }
      else state = "closed";
    } else if (c === ",") {
      pushCell();
      state = "start";
      content = true;
    } else if (c === '"') {
      if (state !== "start") throw badQuote();
      state = "quoted";
      content = true;
    } else if (state === "start" || state === "closed") {
      if (!c.trim()) continue;
      if (state === "closed") throw badQuote();
      state = "plain";
      content = true;
      append(c);
    } else append(c);
  }
  if (state === "quoted") throw badQuote();
  pushRow();
  if (data.length < 2) throw new Error("CSV must have a header row and at least one data row.");
  return { headers: data[0], rows: data.slice(1), sourceLines: lines.slice(1) };
}

function biff(bytes: Uint8Array) {
  if (bytes[0] === 0xd0 && bytes[1] === 0xcf && bytes[2] === 0x11 && bytes[3] === 0xe0 &&
      bytes[4] === 0xa1 && bytes[5] === 0xb1 && bytes[6] === 0x1a && bytes[7] === 0xe1) {
    if ((bytes[26] !== 3 && bytes[26] !== 4) || bytes[27] !== 0) throw new Error("Invalid XLS compound file version.");
    const archive = XLSX.CFB.read(bytes, { type: "array" });
    const stream = XLSX.CFB.find(archive, "/Workbook") ?? XLSX.CFB.find(archive, "/Book");
    if (stream?.type !== 2 || !ArrayBuffer.isView(stream.content)) {
      throw new Error("XLS compound file is missing its Workbook or Book stream.");
    }
    bytes = new Uint8Array(stream.content.buffer, stream.content.byteOffset, stream.content.byteLength);
  }
  const recordSize = bytes[2] + 256 * bytes[3];
  if (bytes[0] !== 9 || ![0, 2, 4, 8].includes(bytes[1]) || recordSize < 4 || recordSize + 4 > bytes.length) {
    throw new Error("Invalid XLS workbook. Save the file as XLS, XLSX or CSV.");
  }
  return bytes;
}

function validRange(ref: string) {
  const address = "[A-Z]{1,3}[1-9][0-9]{0,6}";
  if (!new RegExp(`^${address}(?::${address})?$`, "i").test(ref)) {
    throw new Error("Spreadsheet contains an invalid worksheet range.");
  }
  const { s, e } = XLSX.utils.decode_range(ref.toUpperCase());
  if (e.r < s.r || e.c < s.c || e.r >= 1_048_576 || e.c >= 16_384) {
    throw new Error("Spreadsheet contains an invalid worksheet range.");
  }
  checkGrid(e.r - s.r + 1, e.c - s.c + 1);
  return { s, e };
}

function workbookRows(workbook: XLSX.WorkBook): ParsedSpreadsheet {
  const sheet = workbook.Sheets[workbook.SheetNames[0]];
  if (!sheet?.["!ref"]) throw new Error("File must have a header row and at least one data row.");
  if (sheet["!fullref"]) validRange(sheet["!fullref"]);
  const range = validRange(sheet["!ref"]);
  for (const address in sheet) {
    if (address.startsWith("!")) continue;
    if (!/^[A-Z]{1,3}[1-9][0-9]{0,6}$/.test(address)) throw new Error("Spreadsheet contains an invalid cell coordinate.");
    const { r, c } = XLSX.utils.decode_cell(address);
    if (r < range.s.r || r > range.e.r || c < range.s.c || c > range.e.c) {
      throw new Error("Spreadsheet contains cells outside its declared worksheet range.");
    }
  }
  const data = XLSX.utils.sheet_to_json<unknown[]>(sheet, { header: 1, range, raw: true, blankrows: true });
  if (data.length < 2) throw new Error("File must have a header row and at least one data row.");
  const budget = { length: 0 };
  const rows = data.map((row, index) => row.map((cell) => {
    const line = range.s.r + index + 1;
    if (typeof cell === "number" && Number.isInteger(cell) && !Number.isSafeInteger(cell)) {
      throw new Error(`Line ${line}: store large whole numbers as text to keep their exact digits.`);
    }
    return budgetCell(String(cell ?? ""), line, budget);
  }));
  const [headers, ...body] = rows;
  return { headers, rows: body, sourceLines: body.map((_, i) => range.s.r + i + 2) };
}

export async function parseSpreadsheetFile(file: File): Promise<ParsedSpreadsheet> {
  if (file.size > MAX_FILE_SIZE) throw new Error("File too large (max 10 MiB).");
  const ext = file.name.split(".").pop()?.toLowerCase();
  if (ext === "csv" || ext === "txt") return parseCsv(await file.text());
  if (ext !== "xls" && ext !== "xlsx") throw new Error("Unsupported file format. Use CSV, XLSX, or XLS.");
  const buffer = await file.arrayBuffer();
  const bytes = ext === "xlsx" ? await storedXlsx(buffer) : biff(new Uint8Array(buffer));
  const workbook = XLSX.read(bytes, {
    type: "array", sheets: 0, cellFormula: false, cellHTML: false, cellText: false, dense: false,
  });
  if (ext === "xlsx" && workbook.bookType !== "xlsx") throw new Error("File is not an XLSX workbook.");
  return workbookRows(workbook);
}
