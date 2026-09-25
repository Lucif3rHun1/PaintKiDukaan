import { describe, it, expect, vi, beforeEach } from "vitest";
import { render, screen, waitFor } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { QueryClient, QueryClientProvider } from "@tanstack/react-query";
import { ItemSearchInput } from "../../src/components/ui/ItemSearchInput";
import type { ItemSearchHit } from "../../src/pos/types";

vi.mock("../../src/domain/items/api", () => ({
  listItems: vi.fn(),
  lookupItem: vi.fn(),
  listSaleUnits: vi.fn(),
  listLocations: vi.fn(),
  listFormulas: vi.fn(),
  createItem: vi.fn(),
}));

vi.mock("../../src/lib/hooks/useBarcodeScan", () => ({
  useBarcodeScan: () => ({ scanHint: null }),
}));

import { listItems, lookupItem } from "../../src/domain/items/api";

const mockedListItems = vi.mocked(listItems);

function wrapper() {
  const qc = new QueryClient({ defaultOptions: { queries: { retry: false, gcTime: 0 } } });
  return ({ children }: { children: React.ReactNode }) => (
    <QueryClientProvider client={qc}>{children}</QueryClientProvider>
  );
}

function makeHit(id: number, name: string, qty = 100): ItemSearchHit {
  return {
    id,
    sku_code: `SKU${id}`,
    barcode: null,
    name,
    brand: null,
    retail_price_paise: 5000,
    cost_paise: 4000,
    unit_code: "pcs",
    unit_label: "pcs",
    sell_unit: undefined,
    current_qty: qty,
    min_stock: 0,
  };
}

beforeEach(() => {
  mockedListItems.mockReset();
  mockedListItems.mockResolvedValue([
    makeHit(1, "Paint One"),
    makeHit(2, "Paint Two"),
    makeHit(3, "Paint Three"),
  ]);
});

describe("ItemSearchInput keyboard navigation", () => {
  it("ArrowDown twice then Enter picks the third result", async () => {
    const user = userEvent.setup();
    const onPick = vi.fn();

    render(<ItemSearchInput onPick={onPick} />, { wrapper: wrapper() });

    const input = screen.getByPlaceholderText(/search/i);
    await user.type(input, "Paint");
    await waitFor(() => expect(screen.getByText("Paint Three")).toBeInTheDocument());

    await user.keyboard("{ArrowDown}{ArrowDown}{Enter}");

    expect(onPick).toHaveBeenCalledTimes(1);
    expect(onPick.mock.calls[0][0]).toMatchObject({ id: 3, name: "Paint Three" });
  });

  it("Enter with no arrow keys still picks the first result", async () => {
    const user = userEvent.setup();
    const onPick = vi.fn();

    render(<ItemSearchInput onPick={onPick} />, { wrapper: wrapper() });

    await user.type(screen.getByPlaceholderText(/search/i), "Paint");
    await waitFor(() => expect(screen.getByText("Paint One")).toBeInTheDocument());
    await user.keyboard("{Enter}");

    expect(onPick.mock.calls[0][0]).toMatchObject({ id: 1 });
  });

  it("End jumps to the last result and marks it active via aria-activedescendant", async () => {
    const user = userEvent.setup();
    const onPick = vi.fn();

    render(<ItemSearchInput onPick={onPick} />, { wrapper: wrapper() });

    const input = screen.getByPlaceholderText(/search/i);
    await user.type(input, "Paint");
    await waitFor(() => expect(screen.getByText("Paint Three")).toBeInTheDocument());

    await user.keyboard("{End}");
    const activeId = input.getAttribute("aria-activedescendant");
    expect(activeId).toBeTruthy();
    expect(document.getElementById(activeId as string)).toHaveTextContent("Paint Three");

    await user.keyboard("{Home}{Enter}");
    expect(onPick.mock.calls[0][0]).toMatchObject({ id: 1 });
  });

  it("scan-and-Enter picks the exact barcode match at once, even before the search returns", async () => {
    const user = userEvent.setup();
    const onPick = vi.fn();
    mockedListItems.mockReturnValue(new Promise(() => {}));
    vi.mocked(lookupItem).mockResolvedValueOnce({ scope: "cashier", id: 7, sku_code: "SKU7", name: "Scanned Paint", retail_price_paise: 900, unit: "L", sell_unit: "L", in_stock: 4 } as never);

    render(<ItemSearchInput onPick={onPick} />, { wrapper: wrapper() });
    await user.type(screen.getByPlaceholderText(/search/i), "8901234{Enter}");

    await waitFor(() => expect(onPick).toHaveBeenCalledTimes(1));
    expect(lookupItem).toHaveBeenCalledWith("8901234");
    expect(onPick.mock.calls[0][0]).toMatchObject({ id: 7, name: "Scanned Paint" });
  });

  it("a row the user arrowed to wins over an exact code match", async () => {
    const user = userEvent.setup();
    const onPick = vi.fn();

    render(<ItemSearchInput onPick={onPick} />, { wrapper: wrapper() });
    await user.type(screen.getByPlaceholderText(/search/i), "Paint");
    await waitFor(() => expect(screen.getByText("Paint Two")).toBeInTheDocument());
    vi.mocked(lookupItem).mockClear();
    await user.keyboard("{ArrowDown}{Enter}");

    expect(lookupItem).not.toHaveBeenCalled();
    expect(onPick.mock.calls[0][0]).toMatchObject({ id: 2 });
  });
});
