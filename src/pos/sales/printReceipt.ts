import { ipc } from "../../shell/lib/ipc";
import type { Sale } from "../types";
import type { SaleReturn } from "../../domain/types";
import { buildReceiptPdfBlob, downloadReceiptPdf, printReceipt as printReceiptPdf } from "../print";
import type { DiscoveredPrinter } from "../../shell/routes/settings/printing-types";
import { toast } from "../../lib/feedback/toast";
import { extractError } from "../../lib/extractError";
import { storedLineSubtotal } from "./cartMath";
import { toTitleCase } from "../../lib/format/titleCase";
import { savedRefundAmount } from "./refundable";
import { takeUiLease } from "../../lib/security/state";
import { saleNetTotal, snapshotQuantity, snapshotRate, type SaleTotals, type SnapshotSaleItem } from "./rates";

export interface ReceiptPrintSettings {
  /** Saved printer object selected for receipts. Null/empty falls back to PDF. */
  receiptPrinter: string | null;
  /** Configured paper stock: "thermal-58mm" | "thermal-80mm" | "a4" | "a5". */
  receiptPaperSize: string | null;
  /** Optional shop header text. */
  receiptHeader: string | null;
  receiptFooter: string | null;
  receiptTerms: string | null;
  shopName: string;
  shopAddress?: string;
  shopPhone?: string;
  shopGstin?: string;
}

export interface PrintReceiptResult {
  destination: "thermal" | "pdf";
  /** Absolute path to a PDF file on disk (Windows temp dir) when destination is "pdf" via dev fallback. */
  devPdfPath?: string;
}

/** Build the ReceiptData payload the Rust ESC/POS backend expects. */
export function buildReceiptData(sale: SaleTotals, settings: ReceiptPrintSettings) {
  if (!sale) {
    return {
      shop_name: settings.shopName,
      sale_number: "—",
      created_at: 0,
      customer_name: null,
      items: [],
      subtotal: "0",
      discount: "0",
      total: "0",
      paid: "0",
      due: "0",
      payments: [],
    };
  }
  const subtotal = sale.subtotal ?? sale.total + (sale.bill_discount ?? 0);
  const discount = sale.bill_discount ?? 0;
  // Everything paid toward the bill so far, so a reprint of a settled bill shows no due.
  const paid = sale.effective_paid ?? 0;
  const net = saleNetTotal(sale);
  const due = net - paid;
  return {
    shop_name: settings.shopName,
    shop_address: settings.shopAddress,
    shop_phone: settings.shopPhone,
    shop_gstin: settings.shopGstin,
    header: settings.receiptHeader,
    footer: settings.receiptFooter,
    terms: settings.receiptTerms,
    paper_size: settings.receiptPaperSize?.startsWith("thermal-")
      ? settings.receiptPaperSize
      : undefined,
    sale_number: sale.no ?? "—",
    // Epoch ms — the Rust `ReceiptData.created_at` is an i64 and serde rejects
    // the whole command payload if this is a date string.
    created_at: sale.created_at ?? 0,
    customer_name: sale.customer_name ? toTitleCase(sale.customer_name) : null,
    items: (sale.items ?? []).map((it: SnapshotSaleItem) => {
      const { qty, unit, basis } = snapshotQuantity(it);
      const rate = snapshotRate(it);
      return {
        name: toTitleCase(it.display_name ?? "Item"),
        sku: it.sku_code ?? null,
        qty,
        unit: basis ? `${unit} (${basis})` : unit,
        unit_price: rate ? `Rs.${rate.rupees}/${rate.unit}` : formatRupeesForThermal(it.price ?? 0),
        line_total: formatRupeesForThermal(it.net_paise ?? storedLineSubtotal(it)),
        line_discount: it.line_discount ? formatRupeesForThermal(it.line_discount) : undefined,
      };
    }),
    subtotal: formatRupeesForThermal(subtotal),
    discount: formatRupeesForThermal(discount),
    total: formatRupeesForThermal(sale.total ?? 0),
    ...(sale.refund_total_paise ? {
      refund_total: formatRupeesForThermal(sale.refund_total_paise),
      net_total: formatRupeesForThermal(net),
    } : {}),
    paid: formatRupeesForThermal(paid),
    due: formatRupeesForThermal(due),
    payments: (sale.payment_modes ?? []).map((p) => ({
      mode: p.mode,
      amount: formatRupeesForThermal(p.amount ?? 0),
    })),
  };
}

/** Format paise as Rs.XX.XX (safe for ESC/POS which uses CP437 — no ₹ glyph). */
function formatRupeesForThermal(paise: number): string {
  const rupees = (paise || 0) / 100;
  return `Rs.${rupees.toLocaleString("en-IN", { minimumFractionDigits: 2, maximumFractionDigits: 2 })}`;
}

function isWindows(): boolean {
  if (typeof navigator === "undefined") return false;
  const platform = navigator.platform ?? "";
  return platform.toLowerCase().includes("win");
}

function isThermalPaper(size: string | null | undefined): boolean {
  return size === "thermal-58mm" || size === "thermal-80mm";
}

/**
 * Print a saved sale.
 *
 * Routing:
 *   1. Windows + thermal paper + printer configured → ESC/POS via Win32.
 *   2. Otherwise (macOS/Linux dev, A4/A5 stock, or no printer) → PDF download
 *      through jsPDF (same file the old print.ts already exposes).
 *
 * On macOS we also try the Rust dev fallback (`cmd_print_receipt_dev`) which
 * writes the PDF to the OS temp dir and returns the absolute path so the
 * cashier can open it from the status banner.
 */
export async function printSaleReceipt(
  sale: Sale,
  settings: ReceiptPrintSettings,
  live = takeUiLease(),
): Promise<PrintReceiptResult> {
  if (!live()) return { destination: "pdf" };
  if (
    isWindows() &&
    isThermalPaper(settings.receiptPaperSize) &&
    settings.receiptPrinter &&
    settings.receiptPrinter.trim().length > 0
  ) {
    await ipc.printEscPosReceipt(settings.receiptPrinter, buildReceiptData(sale, settings));
    return { destination: "thermal" };
  }

  const spec = {
    shop_name: settings.shopName,
    shop_address: settings.shopAddress,
    shop_phone: settings.shopPhone,
    shop_gstin: settings.shopGstin,
    paper_size: settings.receiptPaperSize,
    header: settings.receiptHeader,
    footer: settings.receiptFooter,
    terms: settings.receiptTerms,
    sale,
  };
  let devPdfPath: string | undefined;
  let printErr: unknown;
  try {
    await printReceiptPdf(spec, live);
  } catch (e) {
    // ponytail: browser print failed (e.g. popup blocked) — fall back to dev PDF on non-Windows
    printErr = e;
    if (live() && !isWindows()) {
      try {
        const blob = await buildReceiptPdfBlob(spec);
        if (!live()) return { destination: "pdf" };
        const base64 = await blobToBase64(blob);
        if (!live()) return { destination: "pdf" };
        devPdfPath = await ipc.printReceiptDev(sale.id, base64);
        printErr = undefined;
      } catch (fallbackErr) {
        printErr = fallbackErr;
      }
    }
  }

  if (!live()) return { destination: "pdf" };
  // Nothing printed and nothing written to disk — reject so the caller's
  // "Receipt not printed" toast fires instead of a silent success.
  if (printErr) throw printErr;

  return { destination: "pdf", devPdfPath };
}

async function blobToBase64(blob: Blob): Promise<string> {
  const buffer = await blob.arrayBuffer();
  let binary = "";
  const bytes = new Uint8Array(buffer);
  const chunk = 0x8000;
  for (let i = 0; i < bytes.length; i += chunk) {
    binary += String.fromCharCode.apply(null, Array.from(bytes.subarray(i, i + chunk)));
  }
  return btoa(binary);
}

export function printerMatchesUseCase(
  printer: DiscoveredPrinter,
  use: "receipt" | "label",
): boolean {
  const driver = (printer.driver_name ?? "").toLowerCase();
  const name = printer.name.toLowerCase();
  if (use === "receipt") {
    if (driver.includes("label") || driver.includes("zebra") || driver.includes("datamax")) return false;
    if (name.includes("label") || name.includes("zebra") || name.includes("datamax")) return false;
    return true;
  }
  return driver.includes("label") ||
    driver.includes("zebra") ||
    driver.includes("datamax") ||
    name.includes("label") ||
    name.includes("zebra") ||
    name.includes("datamax");
}

export function buildReturnReceiptData(ret: SaleReturn, settings: ReceiptPrintSettings) {
  const refundTotal = ret.refund_total ?? 0;
  const paidAmount = refundTotal;
  return {
    shop_name: settings.shopName,
    shop_address: settings.shopAddress,
    shop_phone: settings.shopPhone,
    shop_gstin: settings.shopGstin,
    header: settings.receiptHeader,
    footer: settings.receiptFooter,
    terms: settings.receiptTerms,
    paper_size: settings.receiptPaperSize?.startsWith("thermal-")
      ? settings.receiptPaperSize
      : undefined,
    sale_number: `RET ${ret.no}`,
    created_at: ret.created_at ?? 0,
    customer_name: ret.customer_name ? toTitleCase(ret.customer_name) : null,
    items: ret.lines.map((it) => {
      const amount = savedRefundAmount(it);
      const { qty, unit, basis } = snapshotQuantity(it);
      return {
        name: toTitleCase(it.item_name),
        sku: null,
        qty,
        unit: basis ? `${unit} (${basis})` : unit,
        unit_price: formatRupeesForThermal(it.refund_paise),
        line_total: amount === undefined ? "N/A" : formatRupeesForThermal(amount),
      };
    }),
    subtotal: formatRupeesForThermal(refundTotal),
    discount: formatRupeesForThermal(0),
    total: formatRupeesForThermal(refundTotal),
    paid: formatRupeesForThermal(paidAmount),
    due: formatRupeesForThermal(0),
    payments: ret.payment_modes.map((p) => ({
      mode: p.mode,
      amount: formatRupeesForThermal(p.amount),
    })),
  };
}

export async function printReturnReceipt(
  ret: SaleReturn,
  settings: ReceiptPrintSettings,
  live = takeUiLease(),
): Promise<PrintReceiptResult> {
  if (!live()) return { destination: "pdf" };
  if (
    isWindows() &&
    isThermalPaper(settings.receiptPaperSize) &&
    settings.receiptPrinter &&
    settings.receiptPrinter.trim().length > 0
  ) {
    await ipc.printEscPosReceipt(settings.receiptPrinter, buildReturnReceiptData(ret, settings));
    return { destination: "thermal" };
  }

  const { buildReturnReceiptPdfBlob } = await import("../print");
  if (!live()) return { destination: "pdf" };
  const blob = await buildReturnReceiptPdfBlob({
    shop_name: settings.shopName,
    shop_address: settings.shopAddress,
    shop_phone: settings.shopPhone,
    shop_gstin: settings.shopGstin,
    paper_size: settings.receiptPaperSize,
    header: settings.receiptHeader,
    footer: settings.receiptFooter,
    terms: settings.receiptTerms,
    returnData: ret,
  });

  downloadReceiptPdf(blob, `return-${ret.no}.pdf`, live);

  return { destination: "pdf" };
}

export async function safePrintReturnReceipt(
  ret: SaleReturn,
  settings: ReceiptPrintSettings,
  live = takeUiLease(),
): Promise<void> {
  try {
    const result = await printReturnReceipt(ret, settings, live);
    if (!live()) return;
    if (result.destination === "thermal") {
      toast.success(`Return receipt sent to ${settings.receiptPrinter ?? "thermal printer"}`);
    } else {
      toast.success("Return receipt PDF downloaded");
    }
  } catch (e: unknown) {
    if (live()) toast.warning(`Print failed: ${extractError(e)}`);
  }
}
