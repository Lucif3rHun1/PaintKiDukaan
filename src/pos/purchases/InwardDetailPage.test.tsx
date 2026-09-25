import { QueryClient, QueryClientProvider } from "@tanstack/react-query";
import { fireEvent, render, screen, within } from "@testing-library/react";
import { beforeEach, describe, expect, it, vi } from "vitest";

import type { Purchase } from "../types";
import { useSecurity } from "../../lib/security/state";

const api = vi.hoisted(() => ({ getPurchase: vi.fn() }));
const vendors = vi.hoisted(() => ({ vendorOutstanding: vi.fn() }));
const seed = vi.hoisted(() => ({ seedLabels: vi.fn() }));
const items = vi.hoisted(() => ({ listBrands: vi.fn() }));

vi.mock("../api", () => api);
vi.mock("../../domain/vendors/api", () => vendors);
vi.mock("../../barcodes/seed", () => seed);
vi.mock("../../domain/items/api", () => items);

import { InwardDetailPage } from "./InwardDetailPage";

function purchase(over: Partial<Purchase> = {}): Purchase {
  return {
    id: 9,
    purchase_number: "PINV-0142",
    vendor_id: 2,
    vendor_name: "Asian Paints",
    bill_number: "AP/991",
    date: "2026-09-20",
    total: 54000,
    created_by_name: "Ravi",
    created_at: new Date(2026, 8, 20, 10, 5).getTime(),
    location_name: "Main",
    notes: null,
    line_count: 1,
    items: [
      { item_id: 1, item_name: "Red Paint 4L", brand_id: 5, sku_code: "RED-1", unit: "pcs", qty: 3, unit_price_paise: 18000, line_total_paise: 54000, purchase_unit_label: null, qty_per_purchase_unit: null },
    ],
    ...over,
  };
}

function renderPage(role: "owner" | "cashier") {
  useSecurity.getState().setSession({ user: { id: 1, name: "Ravi", role }, locked: false, pinRole: "real" });
  const queryClient = new QueryClient({ defaultOptions: { queries: { retry: false, gcTime: 0 } } });
  render(
    <QueryClientProvider client={queryClient}>
      <InwardDetailPage id={9} />
    </QueryClientProvider>,
  );
}

describe("InwardDetailPage", () => {
  beforeEach(() => {
    vi.clearAllMocks();
    window.location.hash = "#/inward/9";
    vendors.vendorOutstanding.mockResolvedValue({ outstanding: 120000 });
    seed.seedLabels.mockResolvedValue(undefined);
    items.listBrands.mockResolvedValue([]);
  });

  it("shows the PINV number, links the vendor and the item, and the owner sees cost", async () => {
    api.getPurchase.mockResolvedValue(purchase());
    items.listBrands.mockResolvedValue([{ id: 5, name: "Nerolac" }]);
    renderPage("owner");

    expect(await screen.findByRole("heading", { name: "PINV-0142" })).toBeTruthy();
    expect(screen.getByText(/by Ravi/)).toBeTruthy();
    expect(screen.getAllByRole("link", { name: "Asian Paints" })[0].getAttribute("href")).toBe("#/vendors/2");
    const itemLink = await screen.findByRole("link", { name: "Nerolac-Red Paint 4L" });
    const row = itemLink.closest("tr") as HTMLElement;
    expect(itemLink.getAttribute("href")).toBe("#/items/1");
    expect(within(row).getByText("RED-1")).toBeTruthy();
    expect(within(row).getByText("3 pcs")).toBeTruthy();
    expect(within(row).getByText("₹180.00")).toBeTruthy();
    expect(within(row).getByText("₹540.00")).toBeTruthy();
    expect(screen.getByText("AP/991")).toBeTruthy();

    fireEvent.click(screen.getByRole("button", { name: /Print labels/ }));
    expect(seed.seedLabels).toHaveBeenCalledWith(purchase().items, "PINV-0142");
  });

  it("hides cost columns from a cashier instead of showing ₹0", async () => {
    api.getPurchase.mockResolvedValue(
      purchase({ items: [{ ...purchase().items[0], unit: "kg", qty: 0.1 + 0.2, unit_price_paise: 0, line_total_paise: 0 }] }),
    );
    renderPage("cashier");

    const row = (await screen.findByRole("link", { name: "Red Paint 4L" })).closest("tr") as HTMLElement;
    expect(within(row).getByText("0.3 kg")).toBeTruthy();
    expect(screen.queryByText("Cost/u")).toBeNull();
    expect(screen.queryByText("Amount")).toBeNull();
    expect(within(row).queryByText("₹0.00")).toBeNull();
  });

  it("shows the package the line was received in", async () => {
    api.getPurchase.mockResolvedValue(
      purchase({ items: [{ ...purchase().items[0], unit: "kg", qty: 50, purchase_unit_label: "Bag", qty_per_purchase_unit: 25 }] }),
    );
    renderPage("owner");

    const row = (await screen.findByRole("link", { name: "Red Paint 4L" })).closest("tr") as HTMLElement;
    expect(within(row).getByText("50 kg")).toBeTruthy();
    expect(within(row).getByText("Bag · 2 × 25")).toBeTruthy();
  });

  it("says a missing inward doesn't exist", async () => {
    api.getPurchase.mockResolvedValue(null);
    renderPage("owner");

    expect(await screen.findByText("Inward #9 doesn't exist")).toBeTruthy();
    expect(screen.queryByRole("button", { name: /Retry/ })).toBeNull();
  });

  it("shows No vendor and no ledger block for an inward without one", async () => {
    api.getPurchase.mockResolvedValue(purchase({ vendor_id: null, vendor_name: null }));
    renderPage("owner");

    expect(await screen.findByText("No vendor")).toBeTruthy();
    expect(screen.queryByText("Ledger →")).toBeNull();
    expect(vendors.vendorOutstanding).not.toHaveBeenCalled();
  });
});
