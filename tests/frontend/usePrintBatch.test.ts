// Behaviour tests for printing the label batch and its print-history ledger.
// Mocked at the IPC boundary — the real TSPL builder runs, so the assertions
// about job counts describe what the printer actually receives.
import { describe, it, expect, vi, beforeEach } from "vitest";
import { renderHook, act, waitFor } from "@testing-library/react";
import { QueryClient, QueryClientProvider } from "@tanstack/react-query";
import { createElement, type ReactNode } from "react";

vi.mock("../../src/domain/items/api", () => ({
  listLabelPrints: vi.fn().mockResolvedValue([]),
  recordLabelPrint: vi.fn().mockResolvedValue(undefined),
}));
vi.mock("../../src/shell/lib/ipc", () => ({ ipc: { printRaw: vi.fn().mockResolvedValue(undefined) } }));
vi.mock("../../src/pos/print", async (importOriginal) => ({
  ...(await importOriginal<typeof import("../../src/pos/print")>()),
  printLabelBatch: vi.fn().mockResolvedValue(undefined),
}));
const toast = vi.hoisted(() => ({ success: vi.fn(), info: vi.fn(), warning: vi.fn(), error: vi.fn() }));
vi.mock("../../src/lib/feedback/toast", () => ({ toast }));

import { usePrintBatch, type BatchPrintSettings } from "../../src/barcodes/usePrintBatch";
import { useLabelBatch } from "../../src/barcodes/seed";
import { freeTextGroup, itemGroup } from "../../src/barcodes/labelJobs";
import { listLabelPrints, recordLabelPrint } from "../../src/domain/items/api";
import { ipc } from "../../src/shell/lib/ipc";
import { printLabelBatch } from "../../src/pos/print";
import { DEFAULT_TSPL_CONFIG } from "../../src/pos/tsplConfig";

const settings = (over: Partial<BatchPrintSettings> = {}): BatchPrintSettings => ({
  printer: "thermal",
  sizeChoice: "50x25",
  labelsPerRow: 1,
  cols: 1,
  tsplConfig: DEFAULT_TSPL_CONFIG,
  defaultPrinterName: null,
  ...over,
});

function setup(over: Partial<BatchPrintSettings> = {}) {
  const qc = new QueryClient({ defaultOptions: { queries: { retry: false } } });
  const wrapper = ({ children }: { children: ReactNode }) => createElement(QueryClientProvider, { client: qc }, children);
  return renderHook(() => usePrintBatch(settings(over)), { wrapper });
}

const queueItem = (id: number, count = 1) =>
  useLabelBatch.getState().add([
    itemGroup({ itemId: id, itemName: `Item ${id}`, barcode: `890000000000${id}`, sku: `SKU${id}`, line1: "Shop", line2: "Line 2", count }),
  ]);
const batch = () => useLabelBatch.getState();

beforeEach(() => {
  vi.clearAllMocks();
  vi.mocked(listLabelPrints).mockResolvedValue([]);
  vi.mocked(recordLabelPrint).mockResolvedValue(1);
  batch().clear();
  batch().setUnsaved([]);
});

describe("usePrintBatch — printing", () => {
  it("does nothing when the batch is empty", async () => {
    const { result } = setup();
    await act(async () => { await result.current.handlePrint(); });

    expect(ipc.printRaw).not.toHaveBeenCalled();
    expect(printLabelBatch).not.toHaveBeenCalled();
  });

  it("falls back to a PDF when no default label printer is configured", async () => {
    queueItem(1, 2);
    const { result } = setup({ defaultPrinterName: null });

    await act(async () => { await result.current.handlePrint(); });

    expect(printLabelBatch).toHaveBeenCalledTimes(1);
    expect(vi.mocked(printLabelBatch).mock.calls[0][0]).toHaveLength(2);
    expect(ipc.printRaw).not.toHaveBeenCalled();
    expect(toast.info).toHaveBeenCalledWith("No default label printer configured — PDF downloaded.");
  });

  it("sends raw TSPL in one job for a single-column batch", async () => {
    queueItem(1, 4);
    const { result } = setup({ defaultPrinterName: "TSC TE244" });

    await act(async () => { await result.current.handlePrint(); });

    expect(ipc.printRaw).toHaveBeenCalledTimes(1);
    expect(ipc.printRaw).toHaveBeenCalledWith("TSC TE244", expect.any(Array));
    expect(printLabelBatch).not.toHaveBeenCalled();
    expect(toast.success).toHaveBeenCalledWith("Sent 4 labels to TSC TE244.");
  });

  it("sends a multi-column batch as one job, not one per strip", async () => {
    queueItem(1, 5);
    const { result } = setup({ defaultPrinterName: "TSC TE244", sizeChoice: "100x50", labelsPerRow: 2, cols: 2 });

    await act(async () => { await result.current.handlePrint(); });

    // 5 labels, 2 across = 3 strips — a printRaw per strip floods the spooler, so all 3 ride in one job.
    expect(ipc.printRaw).toHaveBeenCalledTimes(1);
  });

  it("falls back to a PDF when the selected size is not a thermal size", async () => {
    vi.spyOn(console, "warn").mockImplementation(() => {});
    queueItem(1);
    const { result } = setup({ defaultPrinterName: "TSC TE244", printer: "laser-a4", sizeChoice: "21" });

    await act(async () => { await result.current.handlePrint(); });

    expect(ipc.printRaw).not.toHaveBeenCalled();
    expect(printLabelBatch).toHaveBeenCalledTimes(1);
  });

  it("names the printer when it refuses the job, and neither falls back nor records", async () => {
    vi.mocked(ipc.printRaw).mockRejectedValueOnce(new Error("offline"));
    queueItem(1);
    const { result } = setup({ defaultPrinterName: "TSC TE244" });

    await act(async () => { await result.current.handlePrint(); });

    expect(result.current.printError).toBe("Print failed on TSC TE244: offline");
    expect(printLabelBatch).not.toHaveBeenCalled();
    expect(recordLabelPrint).not.toHaveBeenCalled();
    expect(batch().printed).toBe(false);
  });

  it("reports the failure instead of throwing when the PDF build fails", async () => {
    vi.mocked(printLabelBatch).mockRejectedValueOnce(new Error("disk full"));
    queueItem(1);
    const { result } = setup();

    await act(async () => { await result.current.handleDownload(); });

    expect(result.current.printError).toContain("disk full");
    expect(result.current.busy).toBe(false);
  });
});

describe("usePrintBatch — the print-history ledger", () => {
  it("records one row per item with its label count and the print settings", async () => {
    queueItem(1, 3);
    queueItem(2, 2);
    const { result } = setup({ printer: "thermal", sizeChoice: "40x30", labelsPerRow: 2 });

    await act(async () => { await result.current.handleDownload(); });

    expect(vi.mocked(recordLabelPrint).mock.calls.map(([a]) => [a.itemId, a.qty]).sort()).toEqual([[1, 3], [2, 2]]);
    expect(recordLabelPrint).toHaveBeenCalledWith(expect.objectContaining({
      printer: "thermal", labelSize: "40x30", labelsPerRow: 2, format: "thermal-40x30",
    }));
  });

  it("does not record a reprint; adding after a print starts a new batch, so printed labels never go out twice", async () => {
    queueItem(1);
    const { result } = setup();
    await act(async () => { await result.current.handleDownload(); });
    expect(batch().printed).toBe(true);
    vi.mocked(recordLabelPrint).mockClear();

    await act(async () => { await result.current.handleDownload(); });
    expect(recordLabelPrint).not.toHaveBeenCalled();

    act(() => queueItem(2));
    expect(batch().printed).toBe(false);
    expect(batch().groups.map((g) => g.itemId)).toEqual([2]);
    vi.mocked(printLabelBatch).mockClear();
    await act(async () => { await result.current.handleDownload(); });
    expect(vi.mocked(printLabelBatch).mock.calls[0][0]).toHaveLength(1);
    expect(vi.mocked(recordLabelPrint).mock.calls.map(([a]) => a.itemId)).toEqual([2]);
  });

  it("does not flag history as unsaved while the write is still in flight", async () => {
    let resolve!: (id: number) => void;
    vi.mocked(recordLabelPrint).mockReturnValueOnce(new Promise((r) => { resolve = r; }));
    queueItem(1);
    const { result } = setup();

    let done!: Promise<void>;
    act(() => { done = result.current.handleDownload(); });
    await waitFor(() => expect(recordLabelPrint).toHaveBeenCalled());
    expect(batch().printed).toBe(true);
    expect(batch().unsaved).toEqual([]);

    resolve(1);
    await act(async () => { await done; });
    expect(batch().unsaved).toEqual([]);
  });

  it("writes no history for a batch of custom labels only", async () => {
    batch().add([freeTextGroup("Handwritten", 2)!]);
    const { result } = setup();

    await act(async () => { await result.current.handleDownload(); });

    expect(printLabelBatch).toHaveBeenCalledTimes(1);
    expect(recordLabelPrint).not.toHaveBeenCalled();
  });

  it("keeps a printed batch printed when history fails, and Retry save sends only the unsaved rows", async () => {
    vi.spyOn(console, "warn").mockImplementation(() => {});
    queueItem(1);
    queueItem(2);
    vi.mocked(recordLabelPrint).mockResolvedValueOnce(1).mockRejectedValueOnce(new Error("db locked"));
    const { result } = setup({ defaultPrinterName: "TSC TE244" });

    await act(async () => { await result.current.handlePrint(); });

    expect(batch().printed).toBe(true);
    expect(batch().unsaved).toHaveLength(1);
    expect(ipc.printRaw).toHaveBeenCalledTimes(1);
    const pending = batch().unsaved[0];
    vi.mocked(recordLabelPrint).mockClear();

    await act(async () => { await result.current.retrySave(); });

    expect(recordLabelPrint).toHaveBeenCalledTimes(1);
    expect(recordLabelPrint).toHaveBeenCalledWith(pending);
    expect(batch().unsaved).toEqual([]);
    expect(ipc.printRaw).toHaveBeenCalledTimes(1);
    expect(toast.success).toHaveBeenLastCalledWith("Print history saved.");
  });

  it("surfaces a history load failure rather than an empty list", async () => {
    vi.mocked(listLabelPrints).mockRejectedValue(new Error("db locked"));
    const { result } = setup();

    await waitFor(() => expect(result.current.history.error).toBeTruthy());
    expect(result.current.history.data).toBeUndefined();
  });
});
