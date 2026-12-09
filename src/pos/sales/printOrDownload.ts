import { getSale } from "../api";
import { loadString } from "../../shell/routes/settings/components/SettingsFields";
import { ipc } from "../../shell/lib/ipc";
import { toast } from "../../lib/feedback/toast";
import { extractError } from "../../lib/extractError";
import {
  printSaleReceipt,
  safePrintReturnReceipt,
  type ReceiptPrintSettings,
} from "./printReceipt";
import { buildReceiptPdfBlob, downloadReceiptPdf } from "../print";
import { getCustomer, getSaleReturn } from "../../domain/ipc";
import type { Sale } from "../types";
import { takeUiLease } from "../../lib/security/state";

async function loadSettings(live: () => boolean): Promise<ReceiptPrintSettings> {
  const getSetting = (key: string) => live() ? ipc.getSetting(key) : Promise.resolve(null);
  const [shopName, shopAddress, shopPhone, shopGstin, printer, header, footer, terms] =
    await Promise.all([
      loadString(getSetting, "shop_name", ""),
      loadString(getSetting, "address", ""),
      loadString(getSetting, "phone", ""),
      loadString(getSetting, "gstin", ""),
      live() ? ipc.getDefaultPrinter("receipt").catch(() => null) : null,
      loadString(getSetting, "receipt_header", ""),
      loadString(getSetting, "receipt_footer", ""),
      loadString(getSetting, "receipt_terms", ""),
    ]);
  return {
    receiptPrinter: printer?.name ?? null,
    receiptPaperSize: printer?.paper_size ?? null,
    receiptHeader: header || null,
    receiptFooter: footer || null,
    receiptTerms: terms || null,
    shopName: shopName || "PaintKiDukaan",
    shopAddress: shopAddress || undefined,
    shopPhone: shopPhone || undefined,
    shopGstin: shopGstin || undefined,
  };
}

export async function printSaleById(saleId: number, live = takeUiLease()): Promise<void> {
  if (!live()) return;
  const sale = await getSale(saleId);
  if (!live()) return;
  if (!sale) {
    toast.warning(`Sale #${saleId} not found.`);
    return;
  }
  await printSale(sale, live);
}

/** Receipt for a sale already in hand: thermal, or a PDF in dev. */
export async function printSale(sale: Sale, live = takeUiLease()): Promise<void> {
  if (!live()) return;
  const settings = await loadSettings(live);
  if (!live()) return;
  const result = await printSaleReceipt(sale, settings, live);
  if (!live()) return;
  if (result.destination === "pdf" && result.devPdfPath) {
    toast.success(`Receipt PDF saved: ${result.devPdfPath}`);
  } else if (result.destination === "thermal") {
    // "Queued", not "sent": the IPC resolves once the Windows spooler accepts
    // the job, which it does happily with the roll empty or the cable out.
    toast.success(`Receipt queued to ${settings.receiptPrinter ?? "thermal printer"}`);
  }
}

export async function downloadSalePdfById(saleId: number, live = takeUiLease()): Promise<void> {
  const result = await buildPdfForSale(saleId, live);
  if (!live() || !result) return;
  downloadReceiptPdf(result.blob, `sale-${result.sale.no}.pdf`, live);
}

export async function safePrintSaleById(saleId: number): Promise<void> {
  const live = takeUiLease();
  try {
    await printSaleById(saleId, live);
  } catch (e: unknown) {
    if (live()) toast.warning(`Print failed: ${extractError(e)}`);
  }
}

export async function safeDownloadSalePdfById(saleId: number): Promise<void> {
  const live = takeUiLease();
  try {
    await downloadSalePdfById(saleId, live);
  } catch (e: unknown) {
    if (live()) toast.warning(`Download failed: ${extractError(e)}`);
  }
}

async function buildPdfForSale(saleId: number, live: () => boolean): Promise<{ blob: Blob; sale: Sale } | null> {
  if (!live()) return null;
  const sale = await getSale(saleId);
  if (!live()) return null;
  if (!sale) {
    toast.warning(`Sale #${saleId} not found.`);
    return null;
  }
  const settings = await loadSettings(live);
  if (!live()) return null;
  const customer = sale.customer_id ? await getCustomer(sale.customer_id).catch(() => null) : null;
  if (!live()) return null;
  const blob = await buildReceiptPdfBlob({
    shop_name: settings.shopName,
    shop_address: settings.shopAddress,
    shop_phone: settings.shopPhone,
    shop_gstin: settings.shopGstin,
    customer_phone: customer?.phone ?? null,
    customer_address: customer?.address ?? null,
    paper_size: settings.receiptPaperSize,
    header: settings.receiptHeader,
    footer: settings.receiptFooter,
    terms: settings.receiptTerms,
    sale,
  });
  return live() ? { blob, sale } : null;
}

export async function shareSalePdfById(saleId: number): Promise<void> {
  const live = takeUiLease();
  try {
    const result = await buildPdfForSale(saleId, live);
    if (!live() || !result) return;
    const { blob, sale } = result;
    const file = new File([blob], `sale-${sale.no}.pdf`, { type: "application/pdf" });

    if (navigator.share && navigator.canShare?.({ files: [file] })) {
      if (!live()) return;
      await navigator.share({
        title: `Sale ${sale.no}`,
        text: `Sale ${sale.no} — Rs. ${(sale.total / 100).toFixed(2)}`,
        files: [file],
      });
    } else {
      // Fallback: download the PDF
      downloadReceiptPdf(blob, `sale-${sale.no}.pdf`, live);
      if (live()) toast.info("PDF downloaded — share from your Downloads folder.");
    }
  } catch (e: unknown) {
    // User cancelled share dialog — not an error
    if (!live() || (e instanceof DOMException && e.name === "AbortError")) return;
    toast.warning(`Share failed: ${extractError(e)}`);
  }
}

export { shareSalePdfById as safeShareSalePdfById };

export async function safePrintReturnById(returnId: number): Promise<void> {
  const live = takeUiLease();
  try {
    const ret = await getSaleReturn(returnId);
    if (!live()) return;
    if (!ret) {
      toast.warning(`Return #${returnId} not found.`);
      return;
    }
    const settings = await loadSettings(live);
    if (!live()) return;
    await safePrintReturnReceipt(ret, settings, live);
  } catch (e: unknown) {
    if (live()) toast.warning(`Print failed: ${extractError(e)}`);
  }
}
