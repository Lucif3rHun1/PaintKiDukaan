import { act, fireEvent, render, screen } from "@testing-library/react";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import { ITEM_IMPORT_COLUMNS, SpreadsheetImportDialog } from "../../src/components/SpreadsheetImportDialog";
import { parseSpreadsheet } from "../../src/lib/spreadsheet";
import type { SpreadsheetWorkerResult } from "../../src/lib/spreadsheetParser";

const workers: DeferredWorker[] = [];
let peakWorkers: number;

class DeferredWorker {
  onmessage: ((event: { data: SpreadsheetWorkerResult }) => void) | null = null;
  onerror = null;
  onmessageerror = null;
  terminate = vi.fn();
  postMessage = vi.fn();

  constructor() {
    workers.push(this);
    peakWorkers = Math.max(peakWorkers, workers.filter((worker) => !worker.terminate.mock.calls.length).length);
  }
}

const props = {
  title: "Import variations",
  description: "Select a spreadsheet",
  columns: ITEM_IMPORT_COLUMNS,
  templateFilename: "variations",
  importApi: vi.fn(),
  onClose: vi.fn(),
  onImported: vi.fn(),
};

function select(container: HTMLElement, name: string) {
  const file = new File(["name\nPly"], name);
  fireEvent.change(container.querySelector("input[type=file]")!, { target: { files: [file] } });
  const worker = workers.at(-1)!;
  expect(worker.postMessage).toHaveBeenCalledWith(file);
  return worker;
}

const parsed = (...names: string[]): SpreadsheetWorkerResult => ({
  parsed: { headers: ["name"], rows: names.map((name) => [name]), sourceLines: names.map((_, index) => index + 2) },
});

function trackDeadline() {
  const time = vi.spyOn(globalThis, "setTimeout");
  const clear = vi.spyOn(globalThis, "clearTimeout");
  return () => {
    const watchdog = time.mock.calls.findLastIndex((args) => args[1] === 15_000);
    expect(watchdog).toBeGreaterThanOrEqual(0);
    const handle = time.mock.results[watchdog].value;
    return () => expect(clear).toHaveBeenCalledWith(handle);
  };
}

describe("spreadsheet dialog Worker lifecycle", () => {
  beforeEach(() => {
    vi.clearAllMocks();
    vi.useFakeTimers();
    workers.length = 0;
    peakWorkers = 0;
    vi.stubGlobal("Worker", DeferredWorker);
  });

  afterEach(() => {
    vi.restoreAllMocks();
    vi.useRealTimers();
    vi.unstubAllGlobals();
  });

  it("does not restore a preview when an externally closed dialog reopens", async () => {
    const captureDeadline = trackDeadline();
    const { container, rerender } = render(<SpreadsheetImportDialog {...props} open />);
    const read = select(container, "old.csv");
    const wasCleared = captureDeadline();
    const oldMessage = read.onmessage!;
    rerender(<SpreadsheetImportDialog {...props} open={false} />);
    rerender(<SpreadsheetImportDialog {...props} open />);
    await act(async () => oldMessage({ data: parsed("Old") }));
    expect(screen.queryByRole("button", { name: "Import 1 variation" })).not.toBeInTheDocument();
    expect(screen.getByRole("button", { name: /select a file/ })).toBeVisible();
    expect(read.terminate).toHaveBeenCalledOnce();
    wasCleared();
  });

  it("discards completion already queued when the dialog closes", async () => {
    const { container, rerender } = render(<SpreadsheetImportDialog {...props} open />);
    const read = select(container, "old.csv");
    read.onmessage?.({ data: parsed("Old") });
    rerender(<SpreadsheetImportDialog {...props} open={false} />);
    rerender(<SpreadsheetImportDialog {...props} open />);
    await act(async () => {});
    expect(screen.queryByRole("button", { name: "Import 1 variation" })).not.toBeInTheDocument();
    expect(screen.getByRole("button", { name: /select a file/ })).toHaveFocus();
  });

  it("dismisses a pending read, clears its watchdog, and suppresses a late error", async () => {
    const captureDeadline = trackDeadline();
    const { container, rerender } = render(<SpreadsheetImportDialog {...props} open />);
    await act(async () => vi.advanceTimersByTimeAsync(20));
    const read = select(container, "old.csv");
    const wasCleared = captureDeadline();
    const oldMessage = read.onmessage!;
    fireEvent.click(screen.getByRole("button", { name: "Close" }));
    expect(props.onClose).toHaveBeenCalledOnce();
    expect(read.terminate).toHaveBeenCalledOnce();
    wasCleared();
    rerender(<SpreadsheetImportDialog {...props} open={false} />);
    rerender(<SpreadsheetImportDialog {...props} open />);
    await act(async () => oldMessage({ data: { error: "Stale read error" } }));
    expect(screen.queryByText("Stale read error")).not.toBeInTheDocument();
  });

  it("cancels the old reader before reselection and lets only the new file produce a preview", async () => {
    const captureDeadline = trackDeadline();
    const { container } = render(<SpreadsheetImportDialog {...props} open />);
    const old = select(container, "old.csv");
    const wasCleared = captureDeadline();
    const oldMessage = old.onmessage!;
    fireEvent.click(screen.getByRole("button", { name: "Choose different file" }));
    expect(old.terminate).toHaveBeenCalledOnce();
    wasCleared();
    const current = select(container, "new.csv");
    expect(peakWorkers).toBe(1);
    await act(async () => current.onmessage?.({ data: parsed("New", "Ply") }));
    await act(async () => oldMessage({ data: parsed("Old") }));
    expect(screen.getByRole("button", { name: "Import 2 variations" })).toBeVisible();
    expect(screen.queryByRole("button", { name: "Import 1 variation" })).not.toBeInTheDocument();
    expect(old.terminate).toHaveBeenCalledOnce();
    expect(props.importApi).not.toHaveBeenCalled();
  });

  it("terminates and clears the watchdog on unmount", async () => {
    const captureDeadline = trackDeadline();
    const { container, unmount } = render(<SpreadsheetImportDialog {...props} open />);
    const read = select(container, "old.csv");
    const wasCleared = captureDeadline();
    unmount();
    expect(read.terminate).toHaveBeenCalledOnce();
    wasCleared();
    expect(read.onmessage).toBeNull();
    await vi.advanceTimersByTimeAsync(15_000);
    expect(read.terminate).toHaveBeenCalledOnce();
  });

  it("shows a parse error for the current file", async () => {
    const { container } = render(<SpreadsheetImportDialog {...props} open />);
    const read = select(container, "bad.csv");
    await act(async () => read.onmessage?.({ data: { error: "Line 2: invalid CSV quotes" } }));
    expect(screen.getByRole("alert")).toHaveTextContent("Line 2: invalid CSV quotes");
    expect(screen.getByRole("button", { name: /select a file/ })).toBeVisible();
  });

  it("never starts a Worker or its watchdog for a pre-aborted signal", async () => {
    const controller = new AbortController();
    const timers = vi.spyOn(globalThis, "setTimeout");
    controller.abort();
    await expect(parseSpreadsheet(new File(["name\nPly"], "test.csv"), controller.signal))
      .rejects.toHaveProperty("name", "AbortError");
    expect(workers).toHaveLength(0);
    expect(timers).not.toHaveBeenCalled();
  });

  it.each(["success", "rejection", "timeout", "abort"] as const)("removes Worker handlers and the abort listener on %s", async (end) => {
    const captureDeadline = trackDeadline();
    const controller = new AbortController();
    const removeListener = vi.spyOn(controller.signal, "removeEventListener");
    const result = parseSpreadsheet(new File(["name\nPly"], "test.csv"), controller.signal);
    const check = end === "success"
      ? expect(result).resolves.toMatchObject({ rows: [["Ply"]] })
      : end === "abort"
        ? expect(result).rejects.toHaveProperty("name", "AbortError")
        : expect(result).rejects.toThrow(end === "rejection" ? "Worker read failed" : "timed out after 15 seconds");
    const worker = workers[0];
    const wasCleared = captureDeadline();
    if (end === "success") worker.onmessage?.({ data: parsed("Ply") });
    else if (end === "rejection") worker.onmessage?.({ data: { error: "Worker read failed" } });
    else if (end === "abort") controller.abort();
    else await vi.advanceTimersByTimeAsync(15_000);
    await check;
    expect(worker.terminate).toHaveBeenCalledOnce();
    expect(worker.onmessage).toBeNull();
    expect(worker.onerror).toBeNull();
    expect(worker.onmessageerror).toBeNull();
    expect(removeListener).toHaveBeenCalledWith("abort", expect.any(Function));
    wasCleared();
  });
});
