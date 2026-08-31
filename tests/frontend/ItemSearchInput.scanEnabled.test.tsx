import { describe, it, expect, vi, beforeEach } from "vitest";
import { render, screen, waitFor } from "@testing-library/react";
import { QueryClient, QueryClientProvider } from "@tanstack/react-query";
import { ItemSearchInput } from "../../src/components/ui/ItemSearchInput";

const scan = vi.hoisted(() => ({
  handlers: [] as Array<(e: { payload: { barcode: string; ts: number; terminator: string } }) => void>,
}));

vi.mock("@tauri-apps/api/event", () => ({
  listen: (_event: string, cb: (e: { payload: { barcode: string; ts: number; terminator: string } }) => void) => {
    scan.handlers.push(cb);
    return Promise.resolve(() => {
      const i = scan.handlers.indexOf(cb);
      if (i >= 0) scan.handlers.splice(i, 1);
    });
  },
}));

vi.mock("../../src/pos/api", () => ({ listSales: vi.fn() }));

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

function emitScan(barcode: string) {
  for (const h of [...scan.handlers]) h({ payload: { barcode, ts: 0, terminator: "\n" } });
}

describe("ItemSearchInput barcode listener ownership", () => {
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

    emitScan("8901234567890");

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

    rerender(<ItemSearchInput onPick={pagePick} scanEnabled />);
    await waitFor(() => expect(scan.handlers).toHaveLength(1));

    emitScan("8901234567890");
    await waitFor(() => expect(pagePick).toHaveBeenCalledTimes(1));
  });

  it("registers no listener at all while scanEnabled is false", async () => {
    render(<ItemSearchInput onPick={vi.fn()} scanEnabled={false} />, { wrapper: wrapper() });
    await waitFor(() => expect(screen.getByPlaceholderText(/search/i)).toBeInTheDocument());
    expect(scan.handlers).toHaveLength(0);
  });
});
