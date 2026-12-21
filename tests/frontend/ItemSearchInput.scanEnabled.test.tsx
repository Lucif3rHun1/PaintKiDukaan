import { describe, it, expect, vi, beforeEach, afterEach } from "vitest";
import { act, cleanup, fireEvent, render, screen, waitFor } from "@testing-library/react";
import { QueryClient, QueryClientProvider } from "@tanstack/react-query";
import { ItemSearchInput } from "../../src/components/ui/ItemSearchInput";
import { setUsbAccessSuspended, useSecurity } from "../../src/lib/security/state";

type ScanHandler = (e: { payload: { barcode: string; ts: number } }) => void;
const scan = vi.hoisted(() => ({
  handlers: [] as ScanHandler[],
}));

vi.mock("@tauri-apps/api/event", () => ({
  listen: (event: string, cb: ScanHandler) => {
    if (event !== "barcode:scan") return Promise.resolve(() => {});
    scan.handlers.push(cb);
    return Promise.resolve(() => {
      const i = scan.handlers.indexOf(cb);
      if (i >= 0) scan.handlers.splice(i, 1);
    });
  },
}));

vi.mock("../../src/domain/items/api", () => ({
  listItems: vi.fn(),
  lookupItem: vi.fn(),
  listSaleUnits: vi.fn(),
  listLocations: vi.fn(),
  listFormulas: vi.fn(),
  createItem: vi.fn(),
}));

import { listItems, lookupItem } from "../../src/domain/items/api";

const mockedListItems = vi.mocked(listItems);
const mockedLookupItem = vi.mocked(lookupItem);

function wrapper() {
  const qc = new QueryClient({ defaultOptions: { queries: { retry: false, gcTime: 0 } } });
  return ({ children }: { children: React.ReactNode }) => (
    <QueryClientProvider client={qc}>{children}</QueryClientProvider>
  );
}

beforeEach(() => {
  vi.spyOn(document, "hasFocus").mockReturnValue(true);
  setUsbAccessSuspended(false);
  useSecurity.getState().acceptSession({
    user: { id: 7, name: "Cashier", role: "cashier" }, locked: false, pinRole: "real", generation: "1",
  });
  __tauriInvokeMock.mockImplementation(async (cmd) => cmd === "set_scan_target" ? undefined : []);
  scan.handlers.length = 0;
  mockedListItems.mockReset();
  mockedListItems.mockResolvedValue([]);
  mockedLookupItem.mockReset();
  mockedLookupItem.mockResolvedValue({
    scope: "cashier",
    id: 42,
    sku_code: "SKU42",
    name: "Scanned Paint",
    retail_price_paise: 5000,
    sell_unit: "pcs",
    unit: "pcs",
    units_per_pack: null,
    in_stock: 10,
  });
});

afterEach(() => {
  cleanup();
  vi.restoreAllMocks();
  useSecurity.getState().reset();
});

function emitScan(barcode: string) {
  for (const h of [...scan.handlers]) h({ payload: { barcode, ts: Date.now() } });
}

function targets() {
  return __tauriInvokeMock.mock.calls.filter(([cmd]) => cmd === "set_scan_target").map(([, args]) => args.target);
}

async function expectTarget(active: boolean) {
  await waitFor(() => expect(targets().at(-1)).toEqual(active ? expect.stringMatching(/\S/) : ""));
}

describe("ItemSearchInput barcode listener ownership", () => {
  it("arms the native scanner only while enabled and disarms it on unmount", async () => {
    const onPick = vi.fn();
    const search = (enabled: boolean) => <ItemSearchInput onPick={onPick} scanEnabled={enabled} />;
    const { rerender, unmount } = render(search(true), { wrapper: wrapper() });
    await expectTarget(true);
    const queued = scan.handlers[0];
    rerender(search(false));
    await expectTarget(false);
    await waitFor(() => expect(scan.handlers).toHaveLength(0));
    await act(async () => queued({ payload: { barcode: "8901234567890", ts: Date.now() } }));
    expect(mockedLookupItem).not.toHaveBeenCalled();
    rerender(search(true));
    await expectTarget(true);
    unmount();
    await expectTarget(false);
    expect(scan.handlers).toHaveLength(0);
  });

  it("does not leave a pending activation armed after the search unmounts", async () => {
    let finish!: () => void;
    const activation = new Promise<void>((resolve) => { finish = resolve; });
    let target = "";
    __tauriInvokeMock.mockImplementation(async (cmd, args) => {
      if (cmd !== "set_scan_target") return [];
      if (args.target) await activation;
      target = args.target;
    });
    const { unmount } = render(<ItemSearchInput onPick={vi.fn()} />, { wrapper: wrapper() });
    await expectTarget(true);
    unmount();
    await act(async () => finish());
    await expectTarget(false);
    expect(target).toBe("");
    expect(scan.handlers).toHaveLength(0);
  });

  it("parks the target outside the search, in the background, and after lock", async () => {
    render(<><ItemSearchInput onPick={vi.fn()} /><input aria-label="Notes" /></>, { wrapper: wrapper() });
    await expectTarget(true);
    act(() => screen.getByLabelText("Notes").focus());
    await expectTarget(false);
    await act(async () => emitScan("8901234567890"));
    expect(mockedLookupItem).not.toHaveBeenCalled();
    act(() => screen.getByRole("combobox").focus());
    await expectTarget(true);
    vi.mocked(document.hasFocus).mockReturnValue(false);
    fireEvent.blur(window);
    await expectTarget(false);
    vi.mocked(document.hasFocus).mockReturnValue(true);
    fireEvent.focus(window);
    await expectTarget(true);
    const visibility = vi.spyOn(document, "visibilityState", "get").mockReturnValue("hidden");
    const hidden = vi.spyOn(document, "hidden", "get").mockReturnValue(true);
    fireEvent(document, new Event("visibilitychange"));
    await expectTarget(false);
    visibility.mockRestore();
    hidden.mockRestore();
    fireEvent(document, new Event("visibilitychange"));
    await expectTarget(true);
    act(() => useSecurity.getState().setLocked());
    await expectTarget(false);
  });

  it.each(["Enter first", "native first"])("picks once per wedge scan (%s), including repeated scans", async (order) => {
    const onPick = vi.fn();
    render(<ItemSearchInput onPick={onPick} />, { wrapper: wrapper() });
    const input = screen.getByRole("combobox");
    await act(async () => input.focus());
    expect(scan.handlers).toHaveLength(1);
    const barcode = "8901234567890";
    const now = vi.spyOn(Date, "now").mockReturnValue(Date.now());
    for (const count of [1, 2]) {
      fireEvent.change(input, { target: { value: barcode } });
      await act(async () => {
        if (order === "native first") emitScan(barcode);
        fireEvent.keyDown(input, { key: "Enter" });
        if (order === "Enter first") emitScan(barcode);
      });
      expect(onPick).toHaveBeenCalledTimes(count);
      expect(onPick).toHaveBeenLastCalledWith(expect.objectContaining({ id: 42 }));
      expect(input).toHaveValue("");
      now.mockReturnValue(Date.now() + 1_000);
    }
  });

  it("ignores a native echo after Enter has already finished, not the next intentional native scan", async () => {
    const onPick = vi.fn();
    render(<ItemSearchInput onPick={onPick} />, { wrapper: wrapper() });
    const input = screen.getByRole("combobox");
    await act(async () => input.focus());
    expect(scan.handlers).toHaveLength(1);
    const barcode = "8901234567890";
    const now = vi.spyOn(Date, "now").mockReturnValue(Date.now());
    fireEvent.change(input, { target: { value: barcode } });
    await act(async () => { fireEvent.keyDown(input, { key: "Enter" }); });
    expect(onPick).toHaveBeenCalledTimes(1);
    await act(async () => emitScan(barcode));
    expect(onPick).toHaveBeenCalledTimes(1);
    now.mockReturnValue(Date.now() + 1_000);
    await act(async () => emitScan(barcode));
    expect(onPick).toHaveBeenCalledTimes(2);
    // Two native events, not a keyboard/native pair: even a quick repeat counts.
    now.mockReturnValue(Date.now() + 100);
    await act(async () => emitScan(barcode));
    expect(onPick).toHaveBeenCalledTimes(3);
  });

  it("a scan with a dialog-owned search open adds the item exactly once", async () => {
    // Mirrors SalesPage: the page-level search is suppressed while the
    // "New formula" dialog (which mounts its own search) is open.
    const pagePick = vi.fn();
    const dialogPick = vi.fn();

    render(
      <>
        <ItemSearchInput onPick={pagePick} scanEnabled={false} />
        <ItemSearchInput onPick={dialogPick} />
      </>,
      { wrapper: wrapper() },
    );

    await waitFor(() => expect(scan.handlers).toHaveLength(1));
    await expectTarget(true);

    await act(async () => emitScan("8901234567890"));

    await waitFor(() => expect(dialogPick).toHaveBeenCalledTimes(1));
    expect(pagePick).not.toHaveBeenCalled();
    expect(mockedLookupItem).toHaveBeenCalledTimes(1);
  });

  it("the page-level search owns the scan again once the dialog unmounts", async () => {
    const pagePick = vi.fn();

    const { rerender } = render(
      <>
        <ItemSearchInput onPick={pagePick} scanEnabled={false} />
        <ItemSearchInput onPick={vi.fn()} />
      </>,
      { wrapper: wrapper() },
    );
    await waitFor(() => expect(scan.handlers).toHaveLength(1));
    await expectTarget(true);

    rerender(<ItemSearchInput onPick={pagePick} scanEnabled />);
    await waitFor(() => expect(scan.handlers).toHaveLength(1));
    await expectTarget(true);

    await act(async () => emitScan("8901234567890"));
    await waitFor(() => expect(pagePick).toHaveBeenCalledTimes(1));
  });

  it("registers no listener at all while scanEnabled is false", async () => {
    render(<ItemSearchInput onPick={vi.fn()} scanEnabled={false} />, { wrapper: wrapper() });
    await waitFor(() => expect(screen.getByPlaceholderText(/search/i)).toBeInTheDocument());
    expect(scan.handlers).toHaveLength(0);
    expect(targets().filter(Boolean)).toEqual([]);
  });
});
