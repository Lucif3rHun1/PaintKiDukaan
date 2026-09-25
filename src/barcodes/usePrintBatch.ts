// Printing the label batch: the TSPL raw path, the PDF fallback, and the
// print-history ledger. The batch itself lives in the `useLabelBatch` store
// (seed.ts) so it survives leaving the page.
import { useRef, useState } from "react";
import { useQuery } from "@tanstack/react-query";
import { listLabelPrints, recordLabelPrint } from "../domain/items/api";
import { ipc } from "../shell/lib/ipc";
import { printLabelBatch, THERMAL_SIZES, type BatchLabel, type ThermalSize } from "../pos/print";
import { extractError } from "../lib/extractError";
import { toast } from "../lib/feedback/toast";
import { INLINE_ERROR_META } from "../lib/query";
import { useLabelBatch, type HistoryRow } from "./seed";
import { buildTsplJobs, expandBatch, groupForRecord, plural } from "./labelJobs";
import { configFromSelect, formatFromSelect, type PrinterType } from "./usePrintConfig";
import type { TsplConfig } from "../pos/tsplConfig";

/** The print settings the batch needs; supplied by `usePrintConfig`. */
export interface BatchPrintSettings {
  printer: PrinterType;
  sizeChoice: string;
  labelsPerRow: number;
  cols: number;
  tsplConfig: TsplConfig;
  defaultPrinterName: string | null;
}

export function usePrintBatch(settings: BatchPrintSettings) {
  const [busy, setBusy] = useState(false);
  const busyRef = useRef(false);
  const [printError, setPrintError] = useState<string | null>(null);
  const history = useQuery({
    queryKey: ["label-prints", "recent"],
    queryFn: () => listLabelPrints({ limit: 50 }),
    meta: INLINE_ERROR_META,
  });

  /** Send the rows one at a time; the ones not sent become `unsaved`, so a retry never duplicates one. */
  async function saveHistory(rows: readonly HistoryRow[]): Promise<boolean> {
    let sent = 0;
    try {
      for (const row of rows) {
        await recordLabelPrint(row);
        sent++;
      }
      return true;
    } catch (e) {
      console.warn("[labels] print history not saved:", e);
      return false;
    } finally {
      useLabelBatch.getState().setUnsaved(rows.slice(sent));
      void history.refetch();
    }
  }

  /** The printer (or the PDF) took the job. Mark the batch printed before anything can fail, then
   *  record it once: a reprint is not a new print, and a failed history write never re-arms a full print. */
  async function accepted(message: string, variant: "success" | "info" = "success") {
    toast[variant](message);
    const s = useLabelBatch.getState();
    if (s.printed) return;
    const { printer, sizeChoice, labelsPerRow, tsplConfig } = settings;
    const format = formatFromSelect(printer, sizeChoice);
    s.markPrinted();
    await saveHistory([...s.unsaved, ...groupForRecord(s.groups).map(({ itemId, label, qty }) => ({
      itemId,
      barcode: label.barcode ?? "",
      qty,
      format,
      line1: label.line1 ?? null,
      line2: label.line2 ?? null,
      tsplConfig: JSON.stringify(tsplConfig),
      printer,
      labelSize: sizeChoice,
      labelsPerRow,
    }))]);
  }

  async function run(job: (labels: BatchLabel[]) => Promise<void>) {
    const { groups } = useLabelBatch.getState();
    if (groups.length === 0 || busyRef.current) return;
    busyRef.current = true;
    setBusy(true);
    setPrintError(null);
    try {
      await job(expandBatch(groups));
    } catch (e) {
      setPrintError(`Failed: ${extractError(e)}`);
    } finally {
      busyRef.current = false;
      setBusy(false);
    }
  }

  const downloadPdf = (labels: BatchLabel[]) =>
    printLabelBatch(labels, configFromSelect(settings.printer, settings.sizeChoice, settings.labelsPerRow));

  const handleDownload = () => run(async (labels) => {
    await downloadPdf(labels);
    await accepted(`Downloaded PDF with ${labels.length} label${plural(labels.length)}.`);
  });

  const handlePrint = () => run(async (labels) => {
    const { sizeChoice, cols, tsplConfig, defaultPrinterName } = settings;
    const isTauriApp = typeof window !== "undefined" && "__TAURI_INTERNALS__" in window;

    // TSPL raw path — send TSPL bytes via Win32 WritePrinter. Dimensions come
    // from this page's size dropdown, not from the printer record.
    if (isTauriApp && defaultPrinterName) {
      let jobs: number[][] | null = null;
      try {
        const size = THERMAL_SIZES[sizeChoice as ThermalSize];
        if (!size) throw new Error(`Unknown label size: ${sizeChoice}`);
        jobs = buildTsplJobs(labels, cols, size.w, size.h, tsplConfig);
      } catch (buildErr) {
        // Nothing reached the printer yet, so the PDF below is still safe.
        console.warn("TSPL build failed, falling back to PDF:", buildErr);
      }
      if (jobs) {
        try {
          for (const bytes of jobs) await ipc.printRaw(defaultPrinterName, bytes);
        } catch (rawErr) {
          // Name the real cause and stop: labels may already be on the roll, so
          // quietly reprinting the batch as a PDF would double-label items.
          setPrintError(`Print failed on ${defaultPrinterName}: ${extractError(rawErr)}`);
          return;
        }
        await accepted(`Sent ${labels.length} label${plural(labels.length)} to ${defaultPrinterName}.`);
        return;
      }
    }

    // PDF — no default label printer, or not running in the desktop app.
    await downloadPdf(labels);
    await accepted(
      defaultPrinterName
        ? "Direct thermal print unavailable on this platform — PDF downloaded instead."
        : "No default label printer configured — PDF downloaded.",
      "info",
    );
  });

  async function retrySave() {
    if (busyRef.current) return;
    busyRef.current = true;
    setBusy(true);
    if (await saveHistory(useLabelBatch.getState().unsaved)) toast.success("Print history saved.");
    else toast.error("Print history still not saved.");
    busyRef.current = false;
    setBusy(false);
  }

  return { busy, printError, clearPrintError: () => setPrintError(null), history, handlePrint, handleDownload, retrySave };
}
