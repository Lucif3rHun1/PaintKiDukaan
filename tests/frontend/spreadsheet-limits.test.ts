import { afterEach, describe, expect, it, vi } from "vitest";
import * as XLSX from "xlsx";
import { parseSpreadsheet, toCsvText } from "../../src/lib/spreadsheet";
import { MAX_FILE_SIZE, parseSpreadsheetFile } from "../../src/lib/spreadsheetParser";
import { installSpreadsheetWorkerShim } from "./spreadsheetWorkerShim";

function workbookFile(bookType: "xls" | "biff2" | "xlsx", sheet: XLSX.WorkSheet) {
  const book = XLSX.utils.book_new();
  XLSX.utils.book_append_sheet(book, sheet, "Inventory");
  return XLSX.write(book, { type: "array", bookType, compression: true }) as ArrayBuffer;
}

const parse = (body: BlobPart, name = "test.csv") => parseSpreadsheetFile(new File([body], name));
const sample = () => XLSX.utils.aoa_to_sheet([["name", "retail_rate_milli"], ["Ply", "9007199254740993"]]);

describe("spreadsheet import limits", () => {
  it("preserves UTF-8, BOM, quoted newlines and record-start source lines", async () => {
    const result = await parse('\uFEFFname,retail_rate_milli\r\n\r\n"पीला, ""12""\r\n4 L",9007199254740993\r\nBoard,0\r\n');
    expect(result).toEqual({
      headers: ["name", "retail_rate_milli"],
      rows: [['पीला, "12"\n4 L', "9007199254740993"], ["Board", "0"]],
      sourceLines: [3, 5],
    });
    expect(toCsvText(result.headers, result.rows)).toBe('name,retail_rate_milli\n"पीला, ""12"" 4 L",9007199254740993\nBoard,0');
  });

  it.each(['"unclosed', 'bad"quote', '"quoted" extra'])("rejects bad quotes at the original line", async (bad) => {
    await expect(parse(`name\r\n\r\n${bad}`)).rejects.toThrow(/Line 3: invalid CSV quotes/);
  });

  it("accepts the maximum data-row count and rejects one extra", async () => {
    const max = "name\n" + "x\n".repeat(10_000);
    expect((await parse(max)).rows).toHaveLength(10_000);
    await expect(parse(max + "x")).rejects.toThrow(/10,000 data rows/);
  });

  it("rejects wide rows, large rectangles and oversized import text independently", async () => {
    await expect(parse(`name\n${",".repeat(64)}`)).rejects.toThrow(/64 columns/);
    await expect(parse(`${"name,".repeat(63)}name\n` + `${"x,".repeat(63)}x\n`.repeat(4000))).rejects.toThrow(/250,000 cells/);
    await expect(parse(`name\n${"x".repeat(32_768)}`)).rejects.toThrow(/Line 2: a cell exceeds 32,767 characters/);
    await expect(parse("name\n" + `${"x".repeat(32_767)}\n`.repeat(257))).rejects.toThrow(/8 Mi UTF-16/);
  });

  it.each(["xls", "biff2", "xlsx"] as const)("keeps exact text integer values in a SheetJS-generated %s workbook", async (format) => {
    const result = await parse(workbookFile(format, sample()), format === "xlsx" ? "test.xlsx" : "test.xls");
    expect(result).toEqual({
      headers: ["name", "retail_rate_milli"], rows: [["Ply", "9007199254740993"]], sourceLines: [2],
    });
  });

  it("preserves absolute Excel row offsets and rejects unsafe numeric integer cells", async () => {
    const sheet = { "!ref": "A3:B5", A3: { t: "s", v: "name" }, B3: { t: "s", v: "retail_rate_milli" },
      A5: { t: "s", v: "Ply" }, B5: { t: "n", v: 120001 } };
    const result = await parse(workbookFile("xlsx", sheet), "test.xlsx");
    expect(result.rows).toEqual([[], ["Ply", "120001"]]);
    expect(result.sourceLines).toEqual([4, 5]);
    sheet.B5.v = 9007199254740992;
    await expect(parse(workbookFile("xlsx", sheet), "test.xlsx")).rejects.toThrow(/Line 5: store large whole numbers as text/);
  });

  it.each(["A1:BM2", "A1:A10002", "A1:BL4000"])("rejects sparse worksheet ranges outside the grid budget (%s)", async (ref) => {
    const sheet = sample();
    sheet["!ref"] = ref;
    await expect(parse(workbookFile("xlsx", sheet), "test.xlsx")).rejects.toThrow(/250,000 cells/);
  });

  it("rejects real cells outside a short declared range", async () => {
    const original = workbookFile("xlsx", sample());
    const archive = XLSX.CFB.read(new Uint8Array(original), { type: "array" });
    const entry = XLSX.CFB.find(archive, "/xl/worksheets/sheet1.xml");
    const xml = new TextDecoder().decode(entry.content).replace('dimension ref="A1:B2"', 'dimension ref="A1:A2"');
    XLSX.CFB.utils.cfb_add(archive, "/xl/worksheets/sheet1.xml", new TextEncoder().encode(xml));
    for (const member of archive.FileIndex) delete member.mt;
    const file = XLSX.CFB.write(archive, { type: "array", fileType: "zip" }) as Uint8Array<ArrayBuffer>;
    await expect(parse(file, "test.xlsx")).rejects.toThrow(/cells outside its declared worksheet range/);
  });

  it("preserves cell values in a worksheet with ordinary hyperlink metadata", async () => {
    const sheet = sample();
    sheet.A2.l = { Target: "https://example.com/" };
    expect((await parse(workbookFile("xlsx", sheet), "test.xlsx")).rows).toEqual([["Ply", "9007199254740993"]]);
  });

  it("rejects data disguised as XLS or XLSX", async () => {
    const xlsx = workbookFile("xlsx", sample());
    await expect(parse(xlsx, "test.xls")).rejects.toThrow(/Invalid XLS workbook/);
    await expect(parse("name\nPly", "test.xlsx")).rejects.toThrow(/Invalid or unsupported XLSX ZIP/);
    const archive = XLSX.CFB.utils.cfb_new();
    XLSX.CFB.utils.cfb_add(archive, "Document", new Uint8Array([1, 2]));
    const unrelated = XLSX.CFB.write(archive, { type: "array" }) as Uint8Array<ArrayBuffer>;
    await expect(parse(unrelated, "test.xls")).rejects.toThrow(/missing its Workbook or Book stream/);
  });

  it("rejects a bad ZIP checksum, divergent local sizes and an over-budget declaration", async () => {
    const bytes = workbookFile("xlsx", sample());
    const footer = bytes.byteLength - 22;
    const central = new DataView(bytes).getUint32(footer + 16, true);
    const check = async (change: (v: DataView) => void, message: RegExp) => {
      const copy = bytes.slice(0);
      change(new DataView(copy));
      await expect(parse(copy, "test.xlsx")).rejects.toThrow(message);
    };
    await check((v) => {
      const crc = v.getUint32(central + 16, true) ^ 1;
      v.setUint32(14, crc, true);
      v.setUint32(central + 16, crc, true);
    }, /Invalid or unsupported XLSX ZIP/);
    await check((v) => v.setUint32(22, 1, true), /Invalid or unsupported XLSX ZIP/);
    await check((v) => v.setUint16(central + 8, 1, true), /Invalid or unsupported XLSX ZIP/);
    await check((v) => v.setUint16(footer + 4, 1, true), /Invalid or unsupported XLSX ZIP/);
    await check((v) => { v.setUint16(footer + 8, 257, true); v.setUint16(footer + 10, 257, true); }, /at most 256 ZIP members/);
    await check((v) => v.setUint32(central + 24, 32 * 1024 * 1024 + 1, true), /32 MiB expanded ZIP limit/);
    await check((v) => {
      const size = v.getUint32(central + 24, true) - 1;
      v.setUint32(22, size, true);
      v.setUint32(central + 24, size, true);
    }, /exceeded its declared expanded size/);
  });
});

describe("spreadsheet Worker", () => {
  afterEach(() => {
    vi.useRealTimers();
    vi.unstubAllGlobals();
  });

  it("returns results from the Worker and rejects files above the input limit", async () => {
    installSpreadsheetWorkerShim();
    const accepted = await parseSpreadsheet(new File(["name\nPly"], "test.csv"));
    expect(accepted.rows).toEqual([["Ply"]]);
    const large = new File([], "large.csv");
    Object.defineProperty(large, "size", { value: MAX_FILE_SIZE + 1 });
    await expect(parseSpreadsheet(large)).rejects.toThrow(/max 10 MiB/);
  });

  it("fails closed without Worker support", async () => {
    vi.stubGlobal("Worker", undefined);
    const file = new File(["name\nPly"], "test.csv");
    const read = vi.spyOn(file, "text");
    await expect(parseSpreadsheet(file)).rejects.toThrow(/Safe spreadsheet parsing is unavailable/);
    expect(read).not.toHaveBeenCalled();
  });

  it("terminates a stalled Worker at the outer 15-second deadline", async () => {
    vi.useFakeTimers();
    const terminate = vi.fn();
    vi.stubGlobal("Worker", class {
      postMessage() {}
      terminate = terminate;
    });
    const result = expect(parseSpreadsheet(new File(["name\nPly"], "test.csv"))).rejects.toThrow(/timed out after 15 seconds/);
    await vi.advanceTimersByTimeAsync(14_999);
    expect(terminate).not.toHaveBeenCalled();
    await vi.advanceTimersByTimeAsync(1);
    await result;
    expect(terminate).toHaveBeenCalledOnce();
  });
});
