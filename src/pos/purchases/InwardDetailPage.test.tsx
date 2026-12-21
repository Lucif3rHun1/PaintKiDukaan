import { QueryClient, QueryClientProvider } from "@tanstack/react-query";
import { fireEvent, render, screen, waitFor, within } from "@testing-library/react";
import { beforeEach, describe, expect, it, vi } from "vitest";
import { mockWriteIntents } from "../../../tests/frontend/write-intent-fixture";

import type { InwardReceipt } from "../types";
import { useSecurity } from "../../lib/security/state";

const api = vi.hoisted(() => ({
  getPurchase: vi.fn(), completeInward: vi.fn(), updateInwardHeader: vi.fn(),
  voidInward: vi.fn(), reverseInwardPayment: vi.fn(),
}));
const vendors = vi.hoisted(() => ({ vendorOutstanding: vi.fn() }));
const seed = vi.hoisted(() => ({ seedLabels: vi.fn() }));
const items = vi.hoisted(() => ({ listBrands: vi.fn() }));

vi.mock("../api", () => api);
vi.mock("../../domain/vendors/api", () => vendors);
vi.mock("../../barcodes/seed", () => seed);
vi.mock("../../domain/items/api", () => items);

import { InwardDetailPage } from "./InwardDetailPage";

function purchase(over: Partial<InwardReceipt> = {}): InwardReceipt {
  return {
    id: 9,
    purchase_number: "PINV-0142",
    vendor_id: 2,
    vendor_name: "Asian Paints",
    bill_number: "AP/991",
    date: "2026-09-20",
    total: 54000,
    status: "finalized",
    receipt_kind: "purchase",
    created_by_name: "Ravi",
    created_at: new Date(2026, 8, 20, 10, 5).getTime(),
    location_name: "Main",
    location_id: 1,
    notes: null,
    line_count: 1,
    items: [
      {
        id: 6, item_id: 1, item_name: "Red Paint 4L", brand_id: 5, sku_code: "RED-1",
        unit: "pc", qty: 3, entered_qty: 3, entered_unit_id: 1, entered_unit_code: "pc", entered_unit_label: "Piece",
        basis_qty: 3, basis_unit_id: 1, basis_unit_code: "pc", basis_unit_label: "Piece", piece_qty: 3,
        measure: null, measure_unit_label: null, cost_known: true, cost_basis: "per_piece",
        cost_rate_milli: 18_000_000, unit_price_paise: 18000, line_total_paise: 54000,
      },
    ],
    ...over,
  };
}

function renderPage(role: "owner" | "cashier" | "stocker") {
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
    mockWriteIntents("cmd_complete_inward", "cmd_update_inward_header", "cmd_reverse_vendor_payment", "cmd_void_inward");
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
    expect(screen.getByText("Finalized")).toBeInTheDocument();
    expect(within(row).getByRole("cell", { name: "3 pc" })).toBeInTheDocument();
    expect(within(row).getByText("₹180.00 / piece")).toBeTruthy();
    expect(within(row).getByText("₹540.00")).toBeTruthy();
    expect(screen.getByText("AP/991")).toBeTruthy();

    fireEvent.click(screen.getByRole("button", { name: /Queue labels/ }));
    expect(seed.seedLabels).toHaveBeenCalledWith([{ item_id: 1, qty: 3 }], "PINV-0142");
  });

  it.each(["cashier", "stocker"] as const)("hides economics and mutations from %s even with a finance-bearing cache record", async (role) => {
    api.getPurchase.mockResolvedValue(
      purchase({ items: [{ ...purchase().items[0], entered_unit_code: "kg", entered_qty: 0.1 + 0.2, basis_qty: 0.1 + 0.2 }] }),
    );
    renderPage(role);

    const row = (await screen.findByRole("link", { name: "Red Paint 4L" })).closest("tr") as HTMLElement;
    expect(within(row).getByText("0.3 kg")).toBeTruthy();
    expect(screen.queryByText("Cost rate")).toBeNull();
    expect(screen.queryByText("Amount")).toBeNull();
    expect(within(row).queryByText("₹0.00")).toBeNull();
    expect(screen.queryByText("Economics")).toBeNull();
    expect(screen.queryByText("Balance owed")).toBeNull();
    expect(screen.queryByRole("button", { name: "Void inward" })).toBeNull();
    expect(screen.queryByRole("button", { name: "Edit header" })).toBeNull();
  });

  it("shows the entered unit and the stored stock-basis quantity", async () => {
    api.getPurchase.mockResolvedValue(
      purchase({ items: [{
        ...purchase().items[0], entered_qty: 2, basis_unit_id: 2, basis_unit_code: "sqft", basis_qty: 64, piece_qty: 2,
        measure: 32, measure_unit_label: "Square foot / Piece",
      }] }),
    );
    renderPage("owner");

    const row = (await screen.findByRole("link", { name: "Red Paint 4L" })).closest("tr") as HTMLElement;
    expect(within(row).getByText("2 pc")).toBeTruthy();
    expect(within(row).getByText("64 sqft in stock")).toBeTruthy();
  });

  it.each(["owner", "stocker"] as const)("shows frozen sheet count alongside matching entered and stock sqft for %s", async (role) => {
    api.getPurchase.mockResolvedValue(purchase({ items: [{
      ...purchase().items[0],
      item_name: "Plywood 8 × 4", unit: "sqft", qty: 64, entered_qty: 64, entered_unit_id: 2,
      entered_unit_code: "sqft", entered_unit_label: "Square foot", basis_qty: 64, basis_unit_id: 2,
      basis_unit_code: "sqft", basis_unit_label: "Square foot", piece_qty: 2,
      measure: 32, measure_unit_label: "Square foot / Piece",
    }] }));
    renderPage(role);

    const row = await screen.findByRole("row", { name: /Plywood/ });
    expect(within(row).getByRole("cell", { name: "64 sqft 2 pc" })).toBeInTheDocument();
    if (role === "owner") {
      expect(within(row).getByText("₹180.00 / piece")).toBeInTheDocument();
      expect(screen.getByRole("heading", { name: "Economics" })).toBeInTheDocument();
    } else {
      expect(screen.queryByRole("columnheader", { name: /Cost rate|Amount/ })).not.toBeInTheDocument();
      expect(screen.queryByRole("heading", { name: "Economics" })).not.toBeInTheDocument();
      expect(within(row).queryByText(/₹/)).not.toBeInTheDocument();
      expect(vendors.vendorOutstanding).not.toHaveBeenCalled();
    }
  });

  it.each([
    { basisLabel: "Metre", measureLabel: "Metre / 2 m / bundle", enteredBundle: false, quantity: "4 m 2 2 m / bundle" },
    { basisLabel: "Metre / stock", measureLabel: "Metre / stock / 2 m / bundle", enteredBundle: false, quantity: "4 m 2 2 m / bundle" },
    { basisLabel: "Metre", measureLabel: "Metre / 2 m / bundle", enteredBundle: true, quantity: null },
    { basisLabel: "Metre", measureLabel: "Unknown / 2 m / bundle", enteredBundle: false, quantity: "4 m 2 sell units" },
  ])("uses the complete saved bundle label only when the basis prefix matches ($measureLabel, entered=$enteredBundle)", async ({ basisLabel, measureLabel, enteredBundle, quantity }) => {
    api.getPurchase.mockResolvedValue(purchase({ items: [{
      ...purchase().items[0],
      item_name: "Bundled trim", unit: "m", qty: 4, basis_qty: 4, basis_unit_id: 2,
      basis_unit_code: "m", basis_unit_label: basisLabel, piece_qty: 2,
      measure: 2, measure_unit_label: measureLabel,
      entered_qty: enteredBundle ? 2 : 4, entered_unit_id: enteredBundle ? 3 : 2,
      entered_unit_code: enteredBundle ? "bundle_2m" : "m", entered_unit_label: enteredBundle ? "2 m / bundle" : basisLabel,
    }] }));
    renderPage("stocker");

    const row = await screen.findByRole("row", { name: /Bundled trim/i });
    if (quantity) {
      expect(within(row).getByRole("cell", { name: quantity })).toBeInTheDocument();
    } else {
      expect(within(row).getByText("2 bundle_2m")).toBeInTheDocument();
      expect(within(row).getByText("4 m in stock")).toBeInTheDocument();
      expect(within(row).queryByText("2 2 m / bundle")).not.toBeInTheDocument();
      expect(within(row).queryByText("2 2 m")).not.toBeInTheDocument();
    }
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

  it("costs the posted receipt with precise rates and deliberately finalizes once", async () => {
    api.getPurchase.mockResolvedValueOnce(purchase({ status: "received", total: undefined }))
      .mockResolvedValue(purchase());
    api.completeInward.mockResolvedValue(purchase());
    renderPage("owner");
    fireEvent.click(await screen.findByRole("button", { name: "Complete costing" }));
    const dialog = screen.getByRole("dialog");
    fireEvent.change(within(dialog).getByRole("textbox", { name: "Cost for line 1" }), { target: { value: "60.01235" } });
    fireEvent.change(within(dialog).getByRole("combobox", { name: "Cost basis" }), { target: { value: "per_piece" } });
    expect(within(dialog).getByRole("textbox", { name: "Cost for line 1" })).toHaveValue("60.01235");
    fireEvent.change(within(dialog).getByRole("textbox", { name: "Paid now" }), { target: { value: "50.00" } });
    fireEvent.change(within(dialog).getByRole("combobox", { name: "Payment mode" }), { target: { value: "upi" } });
    fireEvent.click(within(dialog).getByRole("button", { name: "Finalize costing" }));
    await waitFor(() => expect(api.completeInward).toHaveBeenCalledExactlyOnceWith(expect.objectContaining({
      purchase_id: 9, lines: [{ line_id: 6, entered_qty: 3, cost: { rate_milli: 6_001_235, rate_basis: "per_piece" }, line_discount_paise: 0 }],
      paid_now: { amount_paise: 5000, mode: "upi" },
    }), expect.any(String)));
    expect(await screen.findByText("Finalized")).toBeInTheDocument();
  });

  it("finalizes free goods without a manufactured cost or payment", async () => {
    const free = purchase({ status: "received", receipt_kind: "free", vendor_id: null, total: undefined });
    api.getPurchase.mockResolvedValue(free);
    api.completeInward.mockResolvedValue(purchase({ receipt_kind: "free", total: 0 }));
    renderPage("owner");
    fireEvent.click(await screen.findByRole("button", { name: "Complete costing" }));
    fireEvent.click(screen.getByRole("button", { name: "Finalize costing" }));
    await waitFor(() => expect(api.completeInward).toHaveBeenCalledExactlyOnceWith({ purchase_id: 9, lines: [] }, expect.any(String)));
  });

  it("keeps reasons and shows paid void, insufficient stock and reversal errors", async () => {
    api.getPurchase.mockResolvedValue(purchase({
      payments: [{ id: 21, amount_paise: 1000, mode: "cash", reference: null, created_at: 0, reversed_at: null, reversed_by: null, reversal_reason: null }],
    }));
    api.voidInward.mockRejectedValueOnce(new Error("Reverse the payment first")).mockRejectedValueOnce(new Error("Insufficient available stock"));
    api.reverseInwardPayment.mockRejectedValue(new Error("Payment period closed"));
    renderPage("owner");
    fireEvent.click(await screen.findByRole("button", { name: "Void inward" }));
    const dialog = screen.getByRole("dialog");
    const confirm = within(dialog).getByRole("button", { name: "Void inward" });
    expect(confirm).toBeDisabled();
    fireEvent.change(within(dialog).getByRole("textbox", { name: "Reason" }), { target: { value: "Wrong inward" } });
    fireEvent.click(confirm);
    expect(await within(dialog).findByText("Reverse the payment first")).toBeInTheDocument();
    fireEvent.click(confirm);
    expect(await within(dialog).findByText("Insufficient available stock")).toBeInTheDocument();
    expect(api.voidInward).toHaveBeenLastCalledWith(9, "Wrong inward", expect.any(String));
    fireEvent.click(within(dialog).getByRole("button", { name: /close/i }));
    fireEvent.click(screen.getByRole("button", { name: "Reverse payment" }));
    const reversal = screen.getByRole("dialog");
    fireEvent.change(within(reversal).getByRole("textbox", { name: "Reason" }), { target: { value: "Wrong payment" } });
    fireEvent.click(within(reversal).getByRole("button", { name: "Reverse vendor payment" }));
    expect(await within(reversal).findByText("Payment period closed")).toBeInTheDocument();
    expect(api.reverseInwardPayment).toHaveBeenCalledWith(21, "Wrong payment", expect.any(String));
  });

  it("edits only changed header fields without a mandatory reason", async () => {
    api.getPurchase.mockResolvedValue(purchase());
    api.updateInwardHeader.mockResolvedValue(purchase({ bill_number: "NEW" }));
    renderPage("owner");
    fireEvent.click(await screen.findByRole("button", { name: "Edit header" }));
    fireEvent.change(screen.getByRole("textbox", { name: "Vendor bill no" }), { target: { value: "NEW" } });
    fireEvent.click(screen.getByRole("button", { name: "Save header" }));
    await waitFor(() => expect(api.updateInwardHeader).toHaveBeenCalledExactlyOnceWith(9, { bill_number: "NEW" }, expect.any(String)));
  });
});
