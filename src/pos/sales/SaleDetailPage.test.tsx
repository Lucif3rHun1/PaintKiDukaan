import { QueryClient, QueryClientProvider } from "@tanstack/react-query";
import { act, fireEvent, render, screen, waitFor, within } from "@testing-library/react";
import { beforeEach, describe, expect, it, vi } from "vitest";
import { mockWriteIntents } from "../../../tests/frontend/write-intent-fixture";

import { invalidateList, invalidateSaleDetails } from "../../lib/query";
import type { Sale } from "../types";

const api = vi.hoisted(() => ({
  getSale: vi.fn(),
  listReturnsPaged: vi.fn(),
  convertQuotation: vi.fn(),
  convertToFbill: vi.fn(),
  listSalePayments: vi.fn(),
}));
const customerApi = vi.hoisted(() => ({
  customerOutstanding: vi.fn(),
  recordCustomerPayment: vi.fn(),
}));

vi.mock("../api", () => api);
vi.mock("../../domain/customers/api", () => customerApi);

import { SaleDetailPage } from "./SaleDetailPage";

function sale(over: Partial<Sale> = {}): Sale {
  return {
    id: 7,
    no: "QTN-0007",
    customer_id: null,
    customer_name: null,
    date: "2026-09-24",
    status: "quotation",
    subtotal: 50000,
    bill_discount: 0,
    total: 50000,
    paid_amount: 0,
    effective_paid: 0,
    payment_modes: [],
    validity_days: 15,
    converted_from_id: null,
    user_id: 1,
    created_at: new Date(2026, 8, 24, 18, 31).getTime(),
    items: [],
    created_by_name: "Ramesh",
    ...over,
  };
}

function renderPage(id = 7) {
  const queryClient = new QueryClient({ defaultOptions: { queries: { retry: false, gcTime: 0 } } });
  render(
    <QueryClientProvider client={queryClient}>
      <SaleDetailPage id={id} />
    </QueryClientProvider>,
  );
  return queryClient;
}

describe("SaleDetailPage", () => {
  beforeEach(() => {
    vi.clearAllMocks();
    mockWriteIntents("cmd_convert_quotation", "record_customer_payment");
    window.location.hash = "#/sales/7";
    api.listReturnsPaged.mockResolvedValue({ rows: [], total: 0 });
    api.listSalePayments.mockResolvedValue([]);
  });

  it("says a missing bill doesn't exist, without offering Retry", async () => {
    api.getSale.mockResolvedValue(null);
    renderPage();
    expect(await screen.findByText("Bill #7 doesn't exist")).toBeTruthy();
    expect(screen.queryByRole("button", { name: /retry/i })).toBeNull();
  });

  it("shows a failed load as an error with Retry, not as not-found", async () => {
    api.getSale.mockRejectedValueOnce(new Error("database is locked")).mockResolvedValueOnce(sale());
    renderPage();
    expect(await screen.findByText(/database is locked/)).toBeTruthy();
    expect(screen.queryByText(/doesn't exist/)).toBeNull();
    fireEvent.click(screen.getByRole("button", { name: /retry/i }));
    expect(await screen.findByRole("heading", { name: "QTN-0007" })).toBeTruthy();
    expect(screen.getByText("Quotation · 24 Sep 2026, 18:31 · by Ramesh · valid 15 days")).toBeTruthy();
  });

  it("keeps a loaded bill and its returns on screen when a refresh fails", async () => {
    const bill = sale({ no: "INV-0007", status: "final", paid_amount: 50000, effective_paid: 50000 });
    api.getSale.mockResolvedValueOnce(bill).mockRejectedValueOnce(new Error("database is locked"));
    api.listReturnsPaged
      .mockResolvedValueOnce({
        rows: [{ id: 3, no: "RET-0003", sale_id: 7, date: "2026-09-25", reason: null, refund_total: 30000, payment_modes: [], lines: [], created_at: 0, created_by: 1 }],
        total: 1,
      })
      .mockRejectedValueOnce(new Error("database is locked"));
    const queryClient = renderPage();
    expect(await screen.findByText("RET-0003")).toBeTruthy();

    await act(() => Promise.all([invalidateSaleDetails(queryClient), invalidateList(queryClient, "cmd_list_sale_returns_paged")]));

    expect(await screen.findAllByText("Couldn't refresh")).toHaveLength(2);
    expect(screen.getByRole("heading", { name: "INV-0007" })).toBeTruthy();
    expect(screen.getByText("RET-0003")).toBeTruthy();
  });

  it("converts a quotation through the tender dialog and lands on the new bill", async () => {
    api.getSale.mockResolvedValue(sale());
    api.convertQuotation.mockResolvedValue(42);
    renderPage();
    fireEvent.click(await screen.findByRole("button", { name: "Convert to bill" }));
    fireEvent.click(await screen.findByRole("button", { name: "Convert" }));
    await waitFor(() => expect(window.location.hash).toBe("#/sales/42"));
    expect(api.convertQuotation).toHaveBeenCalledWith({
      quotation_id: 7,
      paid_amount: 50000,
      payment_modes: [{ mode: "cash", amount: 50000 }],
      acknowledge_flag: false,
    }, expect.any(String));
    expect(api.convertToFbill).not.toHaveBeenCalled();
  });

  it("links a converted quotation to its bill instead of offering Convert again", async () => {
    api.getSale.mockResolvedValue(sale({ converted_to_id: 42, converted_to_no: "INV-0042" }));
    renderPage();
    fireEvent.click(await screen.findByRole("button", { name: /Converted to INV-0042/ }));
    expect(window.location.hash).toBe("#/sales/42");
    expect(screen.queryByRole("button", { name: "Convert to bill" })).toBeNull();
  });

  it("goes back on Esc, except when Esc is closing the more-actions menu", async () => {
    api.getSale.mockResolvedValue(sale());
    renderPage();
    fireEvent.click(await screen.findByRole("button", { name: "More actions for QTN-0007" }));
    fireEvent.keyDown(window, { key: "Escape" });
    expect(window.location.hash).toBe("#/sales/7");
    await waitFor(() => expect(screen.queryByRole("menu")).toBeNull());
    fireEvent.keyDown(window, { key: "Escape" });
    expect(window.location.hash).toBe("#/sales");
  });

  it("lists this bill's returns, each linking to the return", async () => {
    api.getSale.mockResolvedValue(sale({ no: "INV-0007", status: "final", paid_amount: 50000, effective_paid: 50000 }));
    api.listReturnsPaged.mockResolvedValue({
      rows: [{ id: 3, no: "RET-0003", sale_id: 7, date: "2026-09-25", reason: null, refund_total: 30000, payment_modes: [], lines: [], created_at: 0, created_by: 1 }],
      total: 1,
    });
    renderPage();
    const link = await screen.findByRole("link", { name: /RET-0003/ });
    expect(link.getAttribute("href")).toBe("#/sales/return/3");
    expect(api.listReturnsPaged).toHaveBeenCalledWith(expect.objectContaining({ filters: { sale_id: 7 } }));
  });

  it("shows what later payments and account credit settled, and F7 records a payment against the bill (F9 saves)", async () => {
    // 100 at the counter + a 50 UPI payment + 100 of account credit = 250 of 500 paid.
    const bill = sale({
      no: "INV-0007",
      status: "final",
      customer_id: 3,
      customer_name: "sharma hardware",
      paid_amount: 10000,
      effective_paid: 25000,
    });
    api.getSale.mockResolvedValueOnce(bill).mockResolvedValue({ ...bill, effective_paid: 50000 });
    api.listSalePayments.mockResolvedValue([
      { id: 1, mode: "upi", amount_paise: 5000, reference: "UTR9", note: null, created_at: new Date(2026, 8, 25, 10, 5).getTime(), created_by_name: "Owner" },
    ]);
    customerApi.customerOutstanding.mockResolvedValue({ outstanding: 40000 });
    customerApi.recordCustomerPayment.mockResolvedValue({ outstanding: 15000 });
    renderPage();

    expect(await screen.findByText("Paid from account")).toBeTruthy();
    expect(screen.getByText(/UPI · UTR9 · by Owner/)).toBeTruthy();
    expect(screen.getByText("Partial")).toBeTruthy();

    fireEvent.keyDown(window, { key: "F7" });
    const dialog = await screen.findByRole("dialog", { name: "Record payment · INV-0007" });
    expect(dialog.textContent).toContain("Sharma Hardware · bill total");
    expect(dialog.textContent).toContain("Outstanding (all bills)");
    fireEvent.keyDown(window, { key: "F9" });

    await waitFor(() =>
      expect(customerApi.recordCustomerPayment).toHaveBeenCalledWith(
        expect.objectContaining({ customer_id: 3, sale_id: 7, amount: 25000 }),
        expect.any(String),
      ),
    );
    expect(await screen.findByText("Paid")).toBeTruthy();
    expect(screen.queryByRole("button", { name: /Record payment/ })).toBeNull();
  });
});
