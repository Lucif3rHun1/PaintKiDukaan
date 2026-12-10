import { act, fireEvent, render, screen, waitFor } from "@testing-library/react";
import { afterEach, beforeEach, expect, it, vi } from "vitest";
import { DownloadMenu, type DownloadMenuProps } from "../../src/components/ui/DownloadMenu";
import { downloadBlob } from "../../src/lib/download";
import { setUsbAccessSuspended, useSecurity } from "../../src/lib/security/state";

const pdf = vi.hoisted(() => ({
  ready: Promise.resolve() as Promise<void>,
  requested: vi.fn(),
  output: vi.fn(),
  save: vi.fn(),
}));

vi.mock("../../src/lib/pdf", async (importOriginal) => {
  pdf.requested();
  await pdf.ready;
  return importOriginal();
});

vi.mock("jspdf", () => ({
  jsPDF: class {
    internal = { pageSize: { getWidth: () => 200, getHeight: () => 280 } };
    setFontSize() {}
    setFont() {}
    text() {}
    line() {}
    addPage() {}
    output = pdf.output;
    save = pdf.save;
  },
}));

function defer<T>() {
  let resolve!: (value: T) => void;
  let reject!: (error: Error) => void;
  const promise = new Promise<T>((ok, fail) => { resolve = ok; reject = fail; });
  return { promise, resolve, reject };
}

const start = (format: "CSV" | "XLSX" | "PDF") => {
  fireEvent.click(screen.getByRole("button", { name: "Download" }));
  const item = screen.getByRole("menuitem", { name: format });
  fireEvent.click(item);
  return item;
};

function show(props: Partial<DownloadMenuProps> = {}) {
  const onError = vi.fn();
  render(<DownloadMenu headers={["Name"]} rows={[["Private row"]]} filename="private-report" onError={onError} {...props} />);
  return onError;
}

function unlock(id: number, generation: string) {
  useSecurity.getState().acceptSession({ user: { id, name: `Operator ${id}`, role: "owner" }, locked: false, pinRole: "real", generation });
}

let clicked: string[];
let createUrl: ReturnType<typeof vi.fn>;
const revokeUrl = vi.fn();

beforeEach(() => {
  vi.clearAllMocks();
  useSecurity.getState().reset();
  setUsbAccessSuspended(false);
  unlock(1, "101");
  clicked = [];
  createUrl = vi.fn(() => "blob:private-export");
  vi.stubGlobal("URL", Object.assign(class extends URL {}, { createObjectURL: createUrl, revokeObjectURL: revokeUrl }));
  vi.spyOn(HTMLAnchorElement.prototype, "click").mockImplementation(function (this: HTMLAnchorElement) {
    clicked.push(this.download);
  });
  pdf.output.mockReturnValue(new Blob(["%PDF-fixture"], { type: "application/pdf" }));
  pdf.save.mockImplementation((filename: string) => {
    setTimeout(() => {
      const anchor = document.createElement("a");
      anchor.download = filename;
      anchor.click();
    }, 0);
  });
});

afterEach(() => {
  vi.restoreAllMocks();
  vi.unstubAllGlobals();
  setUsbAccessSuspended(false);
  useSecurity.getState().reset();
});

it("drops the old actor's export even when the PDF module resolves under a new session", async () => {
  const module = defer<void>();
  pdf.ready = module.promise;
  const error = show();
  start("PDF");
  await waitFor(() => expect(pdf.requested).toHaveBeenCalledOnce());
  act(() => unlock(2, "102"));
  await act(async () => {
    module.resolve();
    await import("../../src/lib/pdf");
  });
  expect(screen.getByRole("button", { name: "Download" })).toBeEnabled();
  expect(pdf.output).not.toHaveBeenCalled();
  expect(pdf.save).not.toHaveBeenCalled();
  expect(clicked).toEqual([]);
  expect(error).not.toHaveBeenCalled();
});

it("drops pending rows across lock and a new generation, without duplicating work on a second click", async () => {
  const rows = defer<(string | number)[][]>();
  const loadRows = vi.fn(() => rows.promise);
  const error = show({ loadRows });
  const item = start("CSV");
  fireEvent.click(item);
  expect(loadRows).toHaveBeenCalledOnce();
  act(() => {
    useSecurity.getState().setLocked();
    unlock(1, "102");
  });
  await act(async () => rows.resolve([["Old generation"]]));
  await waitFor(() => expect(screen.getByRole("button", { name: "Download" })).toBeEnabled());
  expect(createUrl).not.toHaveBeenCalled();
  expect(clicked).toEqual([]);
  expect(error).not.toHaveBeenCalled();
});

it("suppresses stale failures but reports failures from the current operation", async () => {
  const rows = defer<(string | number)[][]>();
  const currentError = Error("Could not load current rows");
  const loadRows = vi.fn()
    .mockReturnValueOnce(rows.promise)
    .mockRejectedValueOnce(currentError);
  const error = show({ loadRows });
  const item = start("XLSX");
  act(() => {
    useSecurity.getState().setLocked();
    unlock(1, "102");
  });
  await act(async () => rows.reject(Error("Stale rows")));
  expect(error).not.toHaveBeenCalled();
  fireEvent.click(item);
  await waitFor(() => expect(error).toHaveBeenCalledExactlyOnceWith(currentError));
});

it("does not run a deferred PDF save or click after a lock at the Blob boundary", async () => {
  const error = show();
  createUrl.mockImplementationOnce(() => {
    useSecurity.getState().setLocked();
    return "blob:stale-pdf";
  });
  start("PDF");
  await waitFor(() => expect(screen.getByRole("button", { name: "Download" })).toBeEnabled());
  expect(pdf.output).toHaveBeenCalledExactlyOnceWith("blob");
  expect(pdf.save).not.toHaveBeenCalled();
  expect(clicked).toEqual([]);
  expect(revokeUrl).toHaveBeenCalledExactlyOnceWith("blob:stale-pdf");
  expect(document.querySelector('a[download="private-report.pdf"]')).toBeNull();
  expect(error).not.toHaveBeenCalled();
});

it.each(["CSV", "XLSX", "PDF"] as const)("still starts the authorized %s download", async (format) => {
  show();
  start(format);
  await waitFor(() => expect(clicked).toEqual([`private-report.${format.toLowerCase()}`]));
  expect(createUrl).toHaveBeenCalledExactlyOnceWith(expect.any(Blob));
});

it("writes literal CSV text without changing declared numeric precision", async () => {
  show({
    headers: ["SKU", "Note", "Net"],
    numericCsvColumns: ["Net"],
    rows: [["+0001", "\n\u2003＝1+1", "-0.12345"], ["PAINT-1", 'Blue, "satin"', "-1+2"]],
  });
  start("CSV");
  await waitFor(() => expect(clicked).toEqual(["private-report.csv"]));
  const csv = await new Promise<string>((resolve, reject) => {
    const reader = new FileReader();
    reader.onload = () => resolve(String(reader.result));
    reader.onerror = () => reject(reader.error);
    reader.readAsText(createUrl.mock.calls[0][0]);
  });
  expect(csv).toBe('SKU,Note,Net\n\'+0001,\' \u2003＝1+1,-0.12345\nPAINT-1,"Blue, ""satin""",\'-1+2');
});

it("removes the temporary anchor and revokes the URL when an active click fails", async () => {
  const error = show();
  const failure = Error("Could not start download");
  vi.mocked(HTMLAnchorElement.prototype.click).mockImplementationOnce(() => { throw failure; });
  start("CSV");
  await waitFor(() => expect(error).toHaveBeenCalledExactlyOnceWith(failure));
  expect(revokeUrl).toHaveBeenCalledExactlyOnceWith("blob:private-export");
  expect(document.querySelector('a[download="private-report.csv"]')).toBeNull();
});

it("releases an authorized download's URL after starting the click synchronously", () => {
  vi.useFakeTimers();
  try {
    downloadBlob(new Blob(["Data"]), "allowed.csv", () => true);
    expect(clicked).toEqual(["allowed.csv"]);
    expect(document.querySelector('a[download="allowed.csv"]')).toBeNull();
    expect(revokeUrl).not.toHaveBeenCalled();
    vi.runOnlyPendingTimers();
    expect(revokeUrl).toHaveBeenCalledExactlyOnceWith("blob:private-export");
  } finally {
    vi.useRealTimers();
  }
});
