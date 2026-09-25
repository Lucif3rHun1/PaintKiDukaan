// The batch of labels queued for printing, and what happens when you print it:
// the TSPL raw path, the PDF fallback, and the print-history ledger.
//
// Extracted from BulkLabelsPage so the queue rules and the printer dispatch can
// be asserted against a mocked IPC boundary without mounting the page.
import { useCallback, useEffect, useRef, useState } from "react";
import { listLabelPrints, recordLabelPrint } from "../domain/items/api";
import type { LabelPrintRecord } from "../domain/types";
import { ipc } from "../shell/lib/ipc";
import { printLabelBatch, THERMAL_SIZES, type ThermalSize } from "../pos/print";
import { extractError } from "../lib/extractError";
import { useLabelBatchSeed } from "./seed";
import {
  buildFreeTextRows,
  buildItemRows,
  buildSequenceRows,
  buildTsplJobs,
  groupForRecord,
  type GeneratedRow,
} from "./labelJobs";
import {
  configFromSelect,
  formatFromSelect,
  type PrinterType,
} from "./usePrintConfig";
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

const plural = (n: number) => (n === 1 ? "" : "s");

export function useLabelBatch(settings: BatchPrintSettings) {
  const [batch, setBatch] = useState<GeneratedRow[]>([]);
  const [hasPrintedBatch, setHasPrintedBatch] = useState(false);
  const [seedSource, setSeedSource] = useState<string | null>(null);
  const [actionMsg, setActionMsg] = useState<string | null>(null);
  const [busy, setBusy] = useState(false);
  const busyRef = useRef(false); // ponytail: prevents double-click on Print/Download
  const [history, setHistory] = useState<LabelPrintRecord[]>([]);
  const [historyLoading, setHistoryLoading] = useState(false);

  // Newest rows go on top, and any queue edit means the batch is no longer the
  // one that was printed — so Print becomes Print again rather than Reprint.
  const queue = useCallback((rows: GeneratedRow[]) => {
    setBatch((prev) => [...rows, ...prev]);
    setHasPrintedBatch(false);
  }, []);

  const addItemLabels = useCallback((spec: Parameters<typeof buildItemRows>[0]) => {
    const rows = buildItemRows(spec);
    queue(rows);
    setActionMsg(`Added ${rows.length} label${plural(rows.length)} to the batch.`);
  }, [queue]);

  const addFreeTextLabels = useCallback((text: string, count: number) => {
    const rows = buildFreeTextRows(text, count);
    if (rows.length === 0) return;
    queue(rows);
    setActionMsg(`Added ${rows.length} custom label${plural(rows.length)} to the batch.`);
  }, [queue]);

  const addSequenceLabels = useCallback((texts: string[]) => {
    const rows = buildSequenceRows(texts);
    queue(rows);
    setActionMsg(`Added ${rows.length} sequence label${plural(rows.length)} to the batch.`);
  }, [queue]);

  const removeRow = useCallback((id: number) => {
    setBatch((prev) => prev.filter((r) => r.id !== id));
    setHasPrintedBatch(false);
  }, []);

  const clearBatch = useCallback(() => {
    setBatch([]);
    setHasPrintedBatch(false);
    setActionMsg("Batch cleared.");
  }, []);

  // ── Cross-page seed (seedLabels hands over a pre-built batch) ───────────────
  useEffect(() => {
    const seed = useLabelBatchSeed.getState();
    if (seed.rows.length === 0) return;
    setBatch(seed.rows);
    setSeedSource(seed.source);
    setHasPrintedBatch(false);
    setActionMsg(`Loaded ${seed.rows.length} labels from ${seed.source ?? "inward"}.`);
    seed.consume();
  }, []);

  // ── History ────────────────────────────────────────────────────────────────
  const loadHistory = useCallback(async () => {
    setHistoryLoading(true);
    try {
      setHistory(await listLabelPrints({ limit: 50 }));
    } catch (e) {
      setActionMsg(`Failed to load print history: ${extractError(e)}`);
    } finally {
      setHistoryLoading(false);
    }
  }, []);

  useEffect(() => { void loadHistory(); }, [loadHistory]);

  const settingsRef = useRef(settings);
  settingsRef.current = settings;

  /** One history row per item in the batch, carrying its copy count. */
  const recordCurrentBatch = useCallback(async (format: string) => {
    const { tsplConfig, printer, sizeChoice, labelsPerRow } = settingsRef.current;
    const grouped = groupForRecord(batch);
    if (grouped.length === 0) return;
    const tsplJson = JSON.stringify(tsplConfig);
    await Promise.all(
      grouped.map((row) =>
        recordLabelPrint({
          itemId: row.itemId!,
          barcode: row.label.barcode ?? "",
          qty: row.qty,
          format,
          line1: row.label.line1 ?? null,
          line2: row.label.line2 ?? null,
          tsplConfig: tsplJson,
          printer,
          labelSize: sizeChoice,
          labelsPerRow,
        }),
      ),
    );
    await loadHistory();
  }, [batch, loadHistory]);

  /** Guarded entry to both print paths: no empty batches, no double-click. */
  const runJob = useCallback(async (job: () => Promise<void>) => {
    if (batch.length === 0 || busyRef.current) return;
    busyRef.current = true;
    setBusy(true);
    setActionMsg(null);
    try {
      await job();
    } catch (e) {
      setActionMsg(`Failed: ${extractError(e)}`);
    } finally {
      setBusy(false);
      busyRef.current = false;
    }
  }, [batch.length]);

  /** Record the batch the first time it is sent; a reprint is not a new print. */
  const markPrinted = useCallback(async () => {
    const { printer, sizeChoice } = settingsRef.current;
    if (!hasPrintedBatch) await recordCurrentBatch(formatFromSelect(printer, sizeChoice));
    setHasPrintedBatch(true);
  }, [hasPrintedBatch, recordCurrentBatch]);

  const downloadPdf = useCallback(async () => {
    const { printer, sizeChoice, labelsPerRow } = settingsRef.current;
    await printLabelBatch(batch.map((r) => r.label), configFromSelect(printer, sizeChoice, labelsPerRow));
    await markPrinted();
    setActionMsg(`Downloaded PDF with ${batch.length} label(s).`);
  }, [batch, markPrinted]);

  const handleDownload = useCallback(() => runJob(downloadPdf), [runJob, downloadPdf]);

  const handlePrint = useCallback(() => runJob(async () => {
    const { printer, sizeChoice, cols, tsplConfig, defaultPrinterName } = settingsRef.current;
    const isTauriApp = typeof window !== "undefined" && "__TAURI_INTERNALS__" in window;

    // TSPL raw path — send TSPL bytes via Win32 WritePrinter. Dimensions come
    // from this page's size dropdown, not from the printer record, because the
    // user picks the label size here.
    if (isTauriApp && defaultPrinterName) {
      let jobs: number[][] | null = null;
      try {
        const selectedSize = THERMAL_SIZES[sizeChoice as ThermalSize];
        if (!selectedSize) throw new Error(`Unknown label size: ${sizeChoice}`);
        jobs = buildTsplJobs(
          batch.map((r) => r.label),
          cols, selectedSize.w, selectedSize.h, tsplConfig,
        );
      } catch (buildErr) {
        // Nothing reached the printer yet, so the PDF below is still safe.
        console.warn("TSPL build failed, falling back to PDF:", buildErr);
      }
      if (jobs) {
        try {
          for (const bytes of jobs) await ipc.printRaw(defaultPrinterName, bytes);
        } catch (rawErr) {
          // Name the real cause (an Unauthorized role, a dead printer) and
          // stop: labels may already be on the roll, so quietly reprinting the
          // whole batch as a PDF would double-label the items already done.
          setActionMsg(`Print failed on ${defaultPrinterName}: ${extractError(rawErr)}`);
          return;
        }
        await markPrinted();
        setActionMsg(`Sent ${batch.length} label(s) to ${defaultPrinterName}.`);
        return;
      }
    }

    // PDF — no default label printer, or not running in the desktop app.
    await downloadPdf();
    setActionMsg(
      defaultPrinterName
        ? "Direct thermal print unavailable on this platform — PDF downloaded instead."
        : "No default label printer configured — PDF downloaded.",
    );
  }), [runJob, batch, markPrinted, downloadPdf]);

  return {
    batch, seedSource, hasPrintedBatch,
    addItemLabels, addFreeTextLabels, addSequenceLabels, removeRow, clearBatch,
    actionMsg, setActionMsg, busy,
    history, historyLoading, loadHistory,
    handlePrint, handleDownload,
  };
}
