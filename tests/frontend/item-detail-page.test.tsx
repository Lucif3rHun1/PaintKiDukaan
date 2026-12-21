import { describe, it, expect, vi } from "vitest";
import { mockWriteIntents } from "./write-intent-fixture";
import { render, screen, fireEvent, waitFor, within } from "@testing-library/react";
import { QueryClient, QueryClientProvider } from "@tanstack/react-query";

const ledger = {
  total: 4,
  balances: [{ location_id: 1, location_name: "Shop", qty: 9 }],
  rows: [
    { id: 4, created_at: 4000, location_id: 1, location_name: "Shop", kind: "sale", qty: -2, ref_kind: "sale", ref_id: 11, ref_no: "INV-0011", party_name: "Sharma", note: null, user_name: "Ravi", balance_after: 9 },
    { id: 3, created_at: 3000, location_id: 1, location_name: "Shop", kind: "return", qty: 1, ref_kind: "return", ref_id: 2, ref_no: "SR-0002", party_name: "Sharma", note: null, user_name: "Ravi", balance_after: 11 },
    { id: 2, created_at: 2000, location_id: 1, location_name: "Shop", kind: "purchase", qty: 5, ref_kind: "purchase", ref_id: 3, ref_no: "PINV-0003", party_name: "Berger", note: null, user_name: "Ravi", balance_after: 10 },
    { id: 1, created_at: 1000, location_id: 1, location_name: "Shop", kind: "adjustment", qty: 5, ref_kind: "adjustment", ref_id: null, ref_no: null, party_name: null, note: "Opening stock", user_name: "Ravi", balance_after: 5 },
  ],
};

vi.mock("../../src/domain/items/api", () => ({
  ITEM_LEDGER_PAGE: 50,
  getItem: vi.fn(() =>
    Promise.resolve({
      id: 7, sku_code: "AP-0007", barcode: "8900000007", name: "Tractor Emulsion", brand: null, brand_id: null, category: null,
      unit_code: "L", unit_label: "Litre", unit: "L", units_per_pack: 1, sell_unit: "L", sell_unit_id: null,
      retail_price_paise: 50000, cost_paise: 40000, promo_price_paise: null, label_line1: null, label_line2: null,
      primary_location_id: 1, sub_location_id: null, position: null, min_stock: 2, barcode_format: null,
      is_active: true, current_qty: 9, created_at: 0, updated_at: 0,
    }),
  ),
  itemLedgerQuery: (itemId: number, locationId: number | null, page = 0) => ({
    queryKey: ["item-ledger", itemId, locationId, page],
    queryFn: () => Promise.resolve(ledger),
  }),
  listBrands: vi.fn(() => Promise.resolve([])),
  listLabelPrints: vi.fn(() => Promise.resolve([])),
  updateItem: vi.fn(),
  adjustStock: vi.fn(() => Promise.resolve({ new_qty: 7 })),
}));
vi.mock("../../src/domain/locations/api", () => ({
  listLocations: vi.fn(() => Promise.resolve([{ id: 1, name: "Shop", rack: null, zone: null, is_active: true, created_at: 0 }])),
  listSubLocations: vi.fn(() => Promise.resolve([])),
}));
vi.mock("../../src/barcodes/seed", () => ({ seedLabels: vi.fn() }));
vi.mock("../../src/lib/feedback/toast", () => ({
  toast: { success: vi.fn(), error: vi.fn(), info: vi.fn(), warning: vi.fn() },
}));
vi.mock("@tanstack/react-virtual", () => ({
  useVirtualizer: ({ count, estimateSize }: { count: number; estimateSize: () => number }) => ({
    getTotalSize: () => count * estimateSize(),
    getVirtualItems: () =>
      Array.from({ length: count }, (_, index) => ({ index, key: index, start: index * estimateSize(), size: estimateSize() })),
    scrollToIndex: vi.fn(),
    measure: vi.fn(),
  }),
}));

import { ItemDetailPage } from "../../src/domain/items/ItemDetailPage";
import { adjustDelta } from "../../src/domain/items/StockAdjustDialog";
import { adjustStock } from "../../src/domain/items/api";

function renderPage(role: "owner" | "stocker") {
  const qc = new QueryClient({ defaultOptions: { queries: { retry: false } } });
  return render(
    <QueryClientProvider client={qc}>
      <ItemDetailPage id={7} role={role} />
    </QueryClientProvider>,
  );
}

describe("ItemDetailPage", () => {
  it("links each ledger row to its source and the newest balance is the stock on hand", async () => {
    renderPage("owner");

    expect((await screen.findByRole("link", { name: "INV-0011" })).getAttribute("href")).toBe("#/sales/11");
    expect(screen.getByRole("link", { name: "SR-0002" }).getAttribute("href")).toBe("#/sales/return/2");
    expect(screen.getByRole("link", { name: "PINV-0003" }).getAttribute("href")).toBe("#/inward/3");
    expect(screen.getByText("Opening stock")).toBeTruthy();

    const newest = screen.getByRole("link", { name: "INV-0011" }).closest('[role="row"]') as HTMLElement;
    expect(within(newest).getAllByText("9 L").length).toBeGreaterThan(0);
    expect(screen.getByText("Shop 9 L")).toBeTruthy();
  });

  it("gives a stocker plain references and no adjust action", async () => {
    renderPage("stocker");

    expect(await screen.findByText("INV-0011")).toBeTruthy();
    expect(screen.queryByRole("link", { name: "INV-0011" })).toBeNull();
    expect(screen.queryByRole("button", { name: /adjust stock/i })).toBeNull();
  });

  it("posts the difference when setting a counted qty", async () => {
    mockWriteIntents("cmd_adjust_stock");
    const { container } = renderPage("owner");
    await screen.findByRole("link", { name: "INV-0011" });

    fireEvent.click(screen.getAllByRole("button", { name: /adjust stock/i })[0]);
    fireEvent.click(await screen.findByRole("radio", { name: "Set counted qty" }));
    const doc = container.ownerDocument;
    await waitFor(() => expect(doc.body.textContent).toContain("Here 9 L · Total 9 L"));
    const form = doc.querySelector('input[type="number"]')?.closest("form") as HTMLFormElement;
    fireEvent.change(form.querySelector('input[type="number"]') as HTMLInputElement, { target: { value: "7" } });
    fireEvent.change(form.querySelectorAll("select")[1], { target: { value: "Physical count" } });
    expect(form.textContent).toContain("new 7 L at Shop");
    fireEvent.submit(form);

    await waitFor(() =>
      expect(adjustStock).toHaveBeenCalledWith({ itemId: 7, qty: -2, locationId: 1, notes: "Physical count" }, expect.any(String)),
    );
  });
});

describe("adjustDelta", () => {
  it("adds, removes, and turns a counted qty into the change from what is here", () => {
    expect(adjustDelta("add", 3, 9)).toBe(3);
    expect(adjustDelta("remove", 3, 9)).toBe(-3);
    expect(adjustDelta("set", 7, 9)).toBe(-2);
  });

  it("lands a counted qty exactly on the count, with no float residue", () => {
    for (const here of [0.1 + 0.2, 0.7 - 0.4, 2.675]) {
      expect(here + adjustDelta("set", 0, here)).toBe(0);
      expect(here + adjustDelta("set", 1.5, here)).toBe(1.5);
    }
  });
});
