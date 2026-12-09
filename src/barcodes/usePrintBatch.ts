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
import type { LabelOperation } from "../lib/security/idleCheckpoint";
import { useIdleWrite } from "../lib/security/useIdleCheckpoint";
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
  const write = useIdleWrite();
  const operation = useRef<LabelOperation | null>(null);
  const [printError, setPrintError] = useState<string | null>(null);
  const history = useQuery({
    queryKey: ["label-prints", "recent"],
    queryFn: () => listLabelPrints({ limit: 50 }),
  });

  /** Send the rows one at a time; the ones not sent become `unsaved`, so a retry never duplicates one. */
  async function saveHistory(rows: readonly HistoryRow[], live: () => boolean): Promise<boolean> {
    let sent = 0;
    try {
      for (const row of rows) {
        if (!live()) return false;
        await recordLabelPrint(row);
        sent++;
      }
      return true;
    } catch (e) {
      if (live()) console.warn("[labels] print history not saved:", e);
      return false;
    } finally {
      if (live()) {
        useLabelBatch.getState().setUnsaved(rows.slice(sent));
        void history.refetch();
      }
    }
  }

  /** The printer (or the PDF) took the job. Mark the batch printed before anything can fail, then
   *  record it once: a reprint is not a new print, and a failed history write never re-arms a full print. */
  async function accepted(live: () => boolean, message: string, variant: "success" | "info" = "success") {
    if (!live()) return;
    toast[variant](message);
    const s = useLabelBatch.getState();
    if (s.printed) return;
    const { printer, sizeChoice, labelsPerRow, tsplConfig } = settings;
    const format = formatFromSelect(printer, sizeChoice);
    s.markPrinted();
    operation.current = "history";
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
    }))], live);
  }

  async function run(kind: LabelOperation, job: (labels: BatchLabel[], live: () => boolean) => Promise<void>) {
    const { groups, blockedOperation, unsaved } = useLabelBatch.getState();
    if (blockedOperation || (kind === "history" ? unsaved.length === 0 : groups.length === 0)) return;
    const attempt = write.begin();
    if (!attempt) return;
    operation.current = kind;
    setBusy(true);
    setPrintError(null);
    try {
      await job(kind === "history" ? [] : expandBatch(groups), attempt.live);
    } catch (e) {
      if (attempt.live()) setPrintError(`Failed: ${extractError(e)}`);
    } finally {
      operation.current = null;
      attempt.finish();
      if (attempt.live()) setBusy(false);
    }
  }

  const downloadPdf = (labels: BatchLabel[], live: () => boolean) =>
    printLabelBatch(labels, configFromSelect(settings.printer, settings.sizeChoice, settings.labelsPerRow), live);

  const handleDownload = () => run("download", async (labels, live) => {
    await downloadPdf(labels, live);
    await accepted(live, `Downloaded PDF with ${labels.length} label${plural(labels.length)}.`);
  });

  const handlePrint = () => run("print", async (labels, live) => {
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
          for (const bytes of jobs) {
            if (!live()) return;
            await ipc.printRaw(defaultPrinterName, bytes);
          }
        } catch (rawErr) {
          // Name the real cause and stop: labels may already be on the roll, so
          // quietly reprinting the batch as a PDF would double-label items.
          if (live()) setPrintError(`Print failed on ${defaultPrinterName}: ${extractError(rawErr)}`);
          return;
        }
        await accepted(live, `Sent ${labels.length} label${plural(labels.length)} to ${defaultPrinterName}.`);
        return;
      }
    }

    // PDF — no default label printer, or not running in the desktop app.
    operation.current = "download";
    await downloadPdf(labels, live);
    await accepted(
      live,
      defaultPrinterName
        ? "Direct thermal print unavailable on this platform — PDF downloaded instead."
        : "No default label printer configured — PDF downloaded.",
      "info",
    );
  });

  const retrySave = () => run("history", async (_, live) => {
    const saved = await saveHistory(useLabelBatch.getState().unsaved, live);
    if (!live()) return;
    if (saved) toast.success("Print history saved.");
    else toast.error("Print history still not saved.");
  });

  return { busy, operation, printError, clearPrintError: () => setPrintError(null), history, handlePrint, handleDownload, retrySave };
}
