// The three things about printing that are invisible until a customer is
// waiting: the ESC/POS payload has to match the Rust struct field-for-field,
// a label batch has to reach the spooler as one job, and a barcode has to fit
// the label it is printed on.
import { describe, it, expect, vi } from "vitest";

vi.mock("../../src/shell/lib/ipc", () => ({
  ipc: {
    printEscPosReceipt: vi.fn().mockResolvedValue(undefined),
    printReceiptDev: vi.fn().mockResolvedValue(""),
  },
}));
// Keeps jsPDF/JsBarcode out of the run; nothing here builds a PDF.
vi.mock("../../src/pos/print", () => ({
  printReceipt: vi.fn(),
  buildReceiptPdfBlob: vi.fn(),
}));

import {
  buildReceiptData,
  buildReturnReceiptData,
  type ReceiptPrintSettings,
} from "../../src/pos/sales/printReceipt";
import { buildTsplJobs } from "../../src/barcodes/labelJobs";
import { DEFAULT_TSPL_CONFIG } from "../../src/pos/tsplConfig";
import { estimateCode128Dots, fitNarrowModule } from "../../src/pos/tspl";
import type { Sale, SaleReturnLine } from "../../src/pos/types";
import type { SaleReturn } from "../../src/domain/types";
import type { BatchLabel } from "../../src/pos/print";

const settings: ReceiptPrintSettings = {
  receiptPrinter: "XP-80",
  receiptPaperSize: "thermal-80mm",
  receiptHeader: null,
  receiptFooter: null,
  receiptTerms: null,
  shopName: "Test Paints",
};

const sale = {
  id: 1,
  no: "INV-0001",
  customer_id: null,
  customer_name: null,
  date: "2026-09-21",
  status: "final",
  subtotal: 10000,
  bill_discount: 0,
  total: 10000,
  paid_amount: 10000,
  payment_modes: [{ mode: "CASH", amount: 10000 }],
  created_at: 1_758_412_800_000,
  items: [],
} as unknown as Sale;

describe("buildReceiptData — the cmd_print_receipt wire contract", () => {
  // `ReceiptData.created_at` is an i64. Tauri deserializes the whole argument
  // struct before the command body runs, so a date string here kills every
  // thermal print with "invalid type: string, expected i64".
  it("sends created_at as epoch milliseconds, not a date string", () => {
    const data = buildReceiptData(sale, settings);
    expect(typeof data.created_at).toBe("number");
    expect(data.created_at).toBe(sale.created_at);
  });

  it("sends a number even when the sale is missing", () => {
    const data = buildReceiptData(null as unknown as Sale, settings);
    expect(typeof data.created_at).toBe("number");
  });

  it("prints all three quantity decimals on sale and return slips", () => {
    const measuredSale: Sale = {
      ...sale, subtotal: 1234, total: 1234, paid_amount: 1234, effective_paid: 1234,
      payment_modes: [{ mode: "cash", amount: 1234 }],
      items: [{
        id: 11, kind: "item", item_id: 42, formula_id: null, display_name: "Putty", sku_code: null,
        qty: 1.234, unit_type: "kg", price: 1000, line_discount: 0, shade_note: null, line_order: 0, returned_qty: 0,
      }],
    };
    const ret: SaleReturn = {
      id: 5, no: "R-0002", sale_id: 1, date: sale.date, refund_total: 1234, reason: null,
      payment_modes: [{ mode: "cash", amount: 1234 }], created_at: sale.created_at,
      created_by: 1, created_by_name: null, sale_no: sale.no, sale_date: sale.date,
      customer_id: null, customer_name: null, customer_phone: null,
      lines: [{
        sale_item_id: 11, item_id: 42, item_name: "Putty", qty: 1.234, unit_type: "kg",
        refund_paise: 1000, refund_line_paise: 1234, shade_note: null,
      }],
    };
    expect([
      buildReceiptData(measuredSale, settings).items[0],
      buildReturnReceiptData(ret, settings).items[0],
    ]).toMatchObject([
      { qty: "1.234", unit: "kg", line_total: "Rs.12.34" },
      { qty: "1.234", unit: "kg", line_total: "Rs.12.34" },
    ]);
  });

  it("sends created_at as a number for a return slip too", () => {
    const ret = {
      id: 5,
      no: "R-0002",
      sale_id: 1,
      date: "2026-09-21",
      refund_total: 5000,
      payment_modes: [],
      lines: [],
      created_at: 1_758_412_800_000,
    } as unknown as SaleReturn;
    const data = buildReturnReceiptData(ret, settings);
    expect(typeof data.created_at).toBe("number");
    expect(data.created_at).toBe(ret.created_at);
  });

  it("prints exact saved refund amounts, including zero, and marks unknown lines", () => {
    const line: SaleReturnLine = {
      sale_item_id: 11, item_id: 42, item_name: "Paint", qty: 3, unit_type: "pcs",
      refund_paise: 1000, refund_line_paise: 2999, shade_note: null,
    };
    const lines: SaleReturnLine[] = [line, { ...line, refund_line_paise: 0 }, { ...line, refund_line_paise: undefined }];
    const ret: SaleReturn = {
      id: 5, no: "R-0002", sale_id: 1, date: "2026-09-21", refund_total: 2999, reason: null,
      payment_modes: [{ mode: "cash", amount: 2999 }], created_at: 1_758_412_800_000,
      created_by: 1, created_by_name: null, sale_no: "INV-0001", sale_date: "2026-09-21",
      customer_id: null, customer_name: null, customer_phone: null,
      lines,
    };
    const data = buildReturnReceiptData(ret, settings);
    expect(data.items.map((item) => item.line_total)).toEqual(["Rs.29.99", "Rs.0.00", "N/A"]);
    expect(data.total).toBe("Rs.29.99");
  });
});

describe("buildTsplJobs — one spool job per batch", () => {
  const label = (barcode: string): BatchLabel => ({ barcode, line1: barcode });

  // One printRaw call per strip floods the Windows spooler, and a flooded
  // spooler drops labels — they come out blank.
  it("emits a single job for a multi-column batch", () => {
    const labels = Array.from({ length: 9 }, (_, i) => label(`SKU-${i}`));
    expect(buildTsplJobs(labels, 2, 100, 50, DEFAULT_TSPL_CONFIG)).toHaveLength(1);
    expect(buildTsplJobs(labels, 4, 100, 50, DEFAULT_TSPL_CONFIG)).toHaveLength(1);
  });

  it("still prints every strip in that one job", () => {
    const labels = Array.from({ length: 5 }, (_, i) => label(`SKU-${i}`));
    const [job] = buildTsplJobs(labels, 2, 100, 50, DEFAULT_TSPL_CONFIG);
    const tspl = new TextDecoder().decode(new Uint8Array(job));
    // 5 labels across 2 columns = 3 strips, so 3 PRINT commands.
    expect(tspl.match(/^PRINT /gm)).toHaveLength(3);
    for (let i = 0; i < 5; i++) expect(tspl).toContain(`SKU-${i}`);
  });
});

describe("fitNarrowModule — a barcode that fits the label", () => {
  it("keeps the wide module when the cell has room", () => {
    // 100 mm roll, 1 up: 800 dots of cell.
    expect(fitNarrowModule("AP-WHT-001", 800 - 16)).toBe(2);
  });

  it("halves the module rather than running off a 25 mm label", () => {
    // 25 mm at 203 DPI = 200 dots; a 10-char SKU at narrow=2 needs 306.
    const usable = 25 * 8 - 16;
    expect(estimateCode128Dots("AP-WHT-001", 2)).toBeGreaterThan(usable);
    const narrow = fitNarrowModule("AP-WHT-001", usable);
    expect(narrow).toBe(1);
    expect(estimateCode128Dots("AP-WHT-001", narrow)).toBeLessThanOrEqual(usable);
  });
});
