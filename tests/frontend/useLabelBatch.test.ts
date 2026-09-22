// Behaviour tests for the bulk-label queue and its two print paths.
// Mocked at the IPC boundary — the real TSPL builder runs, so the assertions
// about job counts describe what the printer actually receives.
import { describe, it, expect, vi, beforeEach } from "vitest";
import { renderHook, act, waitFor } from "@testing-library/react";

vi.mock("../../src/domain/items/api", () => ({
  listLabelPrints: vi.fn().mockResolvedValue([]),
  recordLabelPrint: vi.fn().mockResolvedValue(undefined),
  getSetting: vi.fn().mockResolvedValue(null),
  listItems: vi.fn().mockResolvedValue([]),
  listBrands: vi.fn().mockResolvedValue([]),
}));
vi.mock("../../src/shell/lib/ipc", () => ({
  ipc: {
    printRaw: vi.fn().mockResolvedValue(undefined),
    setSetting: vi.fn().mockResolvedValue(undefined),
    getDefaultPrinter: vi.fn().mockResolvedValue(null),
  },
}));
vi.mock("../../src/pos/print", async (importOriginal) => ({
  ...(await importOriginal<typeof import("../../src/pos/print")>()),
  printLabelBatch: vi.fn().mockResolvedValue(undefined),
}));

import { useLabelBatch, type BatchPrintSettings } from "../../src/barcodes/useLabelBatch";
import { useLabelBatchSeed } from "../../src/barcodes/seed";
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
  return renderHook((s: BatchPrintSettings) => useLabelBatch(s), {
    initialProps: settings(over),
  });
}

const item = (id: number, count = 1) => ({
  itemId: id,
  itemName: `Item ${id}`,
  barcode: `890000000000${id}`,
  sku: `SKU${id}`,
  line1: "Shop",
  line2: "Line 2",
  count,
});

beforeEach(() => {
  vi.clearAllMocks();
  vi.mocked(listLabelPrints).mockResolvedValue([]);
  useLabelBatchSeed.getState().clear();
});

describe("useLabelBatch — queueing", () => {
  it("adds the requested number of copies and reports it", () => {
    const { result } = setup();
    act(() => result.current.addItemLabels(item(1, 3)));

    expect(result.current.batch).toHaveLength(3);
    expect(result.current.actionMsg).toBe("Added 3 labels to the batch.");
  });

  it("uses the singular for a single label", () => {
    const { result } = setup();
    act(() => result.current.addItemLabels(item(1, 1)));
    expect(result.current.actionMsg).toBe("Added 1 label to the batch.");
  });

  it("puts the newest labels at the top of the queue", () => {
    const { result } = setup();
    act(() => result.current.addItemLabels(item(1)));
    act(() => result.current.addItemLabels(item(2)));

    expect(result.current.batch.map((r) => r.itemId)).toEqual([2, 1]);
  });

  it("ignores an attempt to queue blank free text", () => {
    const { result } = setup();
    act(() => result.current.addFreeTextLabels("   ", 3));

    expect(result.current.batch).toHaveLength(0);
    expect(result.current.actionMsg).toBeNull();
  });

  it("queues sequence entries one label each", () => {
    const { result } = setup();
    act(() => result.current.addSequenceLabels(["A-1", "A-2", "A-3"]));

    expect(result.current.batch).toHaveLength(3);
    expect(result.current.actionMsg).toBe("Added 3 sequence labels to the batch.");
  });

  it("removes a single row by id, leaving its siblings", () => {
    const { result } = setup();
    act(() => result.current.addItemLabels(item(1, 3)));
    const victim = result.current.batch[1].id;

    act(() => result.current.removeRow(victim));

    expect(result.current.batch).toHaveLength(2);
    expect(result.current.batch.some((r) => r.id === victim)).toBe(false);
  });

  it("clears the whole queue", () => {
    const { result } = setup();
    act(() => result.current.addItemLabels(item(1, 5)));
    act(() => result.current.clearBatch());

    expect(result.current.batch).toHaveLength(0);
    expect(result.current.actionMsg).toBe("Batch cleared.");
  });
});

describe("useLabelBatch — the seed handed over from Inward", () => {
  it("loads a pending seed on mount and consumes it", () => {
    useLabelBatchSeed.getState().setSeed(
      [{ id: 1, label: { barcode: "B1" }, itemId: 4, itemName: "Seeded" }],
      "inward GRN-12",
    );

    const { result } = setup();

    expect(result.current.batch).toHaveLength(1);
    expect(result.current.seedSource).toBe("inward GRN-12");
    expect(result.current.actionMsg).toBe("Loaded 1 labels from inward GRN-12.");
    // Consumed, so a remount does not re-seed.
    expect(useLabelBatchSeed.getState().rows).toHaveLength(0);
  });

  it("starts empty when nothing was seeded", () => {
    const { result } = setup();
    expect(result.current.batch).toHaveLength(0);
    expect(result.current.seedSource).toBeNull();
  });
});

describe("useLabelBatch — printing", () => {
  it("does nothing when the batch is empty", async () => {
    const { result } = setup();
    await act(async () => { await result.current.handlePrint(); });

    expect(ipc.printRaw).not.toHaveBeenCalled();
    expect(printLabelBatch).not.toHaveBeenCalled();
  });

  it("falls back to a PDF when no default label printer is configured", async () => {
    const { result } = setup({ defaultPrinterName: null });
    act(() => result.current.addItemLabels(item(1, 2)));

    await act(async () => { await result.current.handlePrint(); });

    expect(printLabelBatch).toHaveBeenCalledTimes(1);
    expect(ipc.printRaw).not.toHaveBeenCalled();
    expect(result.current.actionMsg).toBe("No default label printer configured — PDF downloaded.");
  });

  it("sends raw TSPL in one job for a single-column batch", async () => {
    const { result } = setup({ defaultPrinterName: "TSC TE244" });
    act(() => result.current.addItemLabels(item(1, 4)));

    await act(async () => { await result.current.handlePrint(); });

    expect(ipc.printRaw).toHaveBeenCalledTimes(1);
    expect(ipc.printRaw).toHaveBeenCalledWith("TSC TE244", expect.any(Array));
    expect(printLabelBatch).not.toHaveBeenCalled();
    expect(result.current.actionMsg).toBe("Sent 4 label(s) to TSC TE244.");
  });

  it("sends a multi-column batch as one job, not one per strip", async () => {
    const { result } = setup({
      defaultPrinterName: "TSC TE244", sizeChoice: "100x50", labelsPerRow: 2, cols: 2,
    });
    act(() => result.current.addItemLabels(item(1, 5)));

    await act(async () => { await result.current.handlePrint(); });

    // 5 labels, 2 across = 3 strips — but a printRaw per strip floods the
    // spooler and the labels come out blank, so all 3 ride in one job.
    expect(ipc.printRaw).toHaveBeenCalledTimes(1);
    expect(result.current.actionMsg).toBe("Sent 5 label(s) to TSC TE244.");
  });

  it("falls back to a PDF when the selected size is not a thermal size", async () => {
    vi.spyOn(console, "warn").mockImplementation(() => {});
    const { result } = setup({
      defaultPrinterName: "TSC TE244", printer: "laser-a4", sizeChoice: "21",
    });
    act(() => result.current.addItemLabels(item(1)));

    await act(async () => { await result.current.handlePrint(); });

    expect(ipc.printRaw).not.toHaveBeenCalled();
    expect(printLabelBatch).toHaveBeenCalledTimes(1);
  });

  it("reports the failure instead of throwing when the PDF build fails", async () => {
    vi.mocked(printLabelBatch).mockRejectedValueOnce(new Error("disk full"));
    const { result } = setup();
    act(() => result.current.addItemLabels(item(1)));

    await act(async () => { await result.current.handleDownload(); });

    expect(result.current.actionMsg).toContain("disk full");
    expect(result.current.busy).toBe(false);
  });
});

describe("useLabelBatch — the print-history ledger", () => {
  it("records one row per item with the copy count", async () => {
    const { result } = setup();
    act(() => result.current.addItemLabels(item(1, 3)));
    act(() => result.current.addItemLabels(item(2, 2)));

    await act(async () => { await result.current.handleDownload(); });

    expect(recordLabelPrint).toHaveBeenCalledTimes(2);
    const calls = vi.mocked(recordLabelPrint).mock.calls.map(([a]) => [a.itemId, a.qty]);
    expect(calls.sort()).toEqual([[1, 3], [2, 2]]);
  });

  it("records the print settings alongside the labels", async () => {
    const { result } = setup({ printer: "thermal", sizeChoice: "40x30", labelsPerRow: 2 });
    act(() => result.current.addItemLabels(item(1)));

    await act(async () => { await result.current.handleDownload(); });

    expect(recordLabelPrint).toHaveBeenCalledWith(expect.objectContaining({
      printer: "thermal", labelSize: "40x30", labelsPerRow: 2, format: "thermal-40x30",
    }));
  });

  it("does not record a reprint of an unchanged batch", async () => {
    const { result } = setup();
    act(() => result.current.addItemLabels(item(1)));

    await act(async () => { await result.current.handleDownload(); });
    expect(result.current.hasPrintedBatch).toBe(true);
    vi.mocked(recordLabelPrint).mockClear();

    await act(async () => { await result.current.handleDownload(); });
    expect(recordLabelPrint).not.toHaveBeenCalled();
  });

  it("records again once the batch has been edited", async () => {
    const { result } = setup();
    act(() => result.current.addItemLabels(item(1)));
    await act(async () => { await result.current.handleDownload(); });
    vi.mocked(recordLabelPrint).mockClear();

    act(() => result.current.addItemLabels(item(2)));
    expect(result.current.hasPrintedBatch).toBe(false);

    await act(async () => { await result.current.handleDownload(); });
    expect(recordLabelPrint).toHaveBeenCalled();
  });

  it("writes no history for a batch of custom labels only", async () => {
    const { result } = setup();
    act(() => result.current.addFreeTextLabels("Handwritten", 2));

    await act(async () => { await result.current.handleDownload(); });

    expect(printLabelBatch).toHaveBeenCalledTimes(1);
    expect(recordLabelPrint).not.toHaveBeenCalled();
  });

  it("surfaces a history load failure rather than silently showing an empty list", async () => {
    vi.mocked(listLabelPrints).mockRejectedValue(new Error("db locked"));
    const { result } = setup();

    await waitFor(() => expect(result.current.actionMsg).toContain("db locked"));
    expect(result.current.historyLoading).toBe(false);
  });
});
