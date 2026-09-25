import { describe, it, expect, vi } from "vitest";
import { render, screen, fireEvent, waitFor } from "@testing-library/react";
import { QueryClient, QueryClientProvider } from "@tanstack/react-query";

import type { CustomerOutstanding } from "../../src/domain/types";
import { todayLocalYyyymmdd } from "../../src/lib/date";

const state = vi.hoisted(() => ({
  outstanding: {
    customer_id: 1,
    opening_balance_paise: 0,
    billed_total: 400000,
    received_counter: 100000,
    received_khata: 0,
    outstanding: 300000,
  },
}));

vi.mock("../../src/domain/customers/api", () => ({
  customerOutstanding: vi.fn(() => Promise.resolve(state.outstanding)),
  fetchCustomerLedger: vi.fn(() =>
    Promise.resolve({
      customer_id: 1,
      opening_balance_paise: 0,
      closing_balance_paise: state.outstanding.outstanding,
      rows: [
        { kind: "sale", source_id: 10, date: "2026-09-01", ref_no: "INV-10", particulars: "3 items", mode: "cash", debit_paise: 500000, credit_paise: 100000, balance_paise: 400000 },
        { kind: "return", source_id: 3, date: "2026-09-02", ref_no: "RET-3", particulars: "Against INV-10", mode: null, debit_paise: 0, credit_paise: 100000, balance_paise: 300000 },
      ],
    }),
  ),
  recordCustomerPayment: vi.fn((args: { amount: number }) => {
    state.outstanding = {
      ...state.outstanding,
      received_khata: state.outstanding.received_khata + args.amount,
      outstanding: state.outstanding.outstanding - args.amount,
    };
    return Promise.resolve(state.outstanding);
  }),
  updateCustomer: vi.fn(),
  createCustomer: vi.fn(),
}));
vi.mock("../../src/domain/ipc", async (importOriginal) => ({
  ...(await importOriginal<object>()),
  getCustomer: () =>
    Promise.resolve({
      id: 1, name: "ramesh", phone: "9876543210", customer_type_id: 1, type_name: "Retailer",
      is_flagged: false, opening_balance_paise: 0, notes: null, is_active: true, created_at: 0, updated_at: 0,
    }),
}));
vi.mock("../../src/lib/storage", () => ({ getPref: () => "upi", setPref: vi.fn() }));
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

import { CustomerDetailPage } from "../../src/domain/customers/CustomerDetailPage";
import { fetchCustomerLedger, recordCustomerPayment } from "../../src/domain/customers/api";

describe("CustomerDetailPage", () => {
  it("links ledger rows to their bills and refreshes the ledger after a payment", async () => {
    const qc = new QueryClient({ defaultOptions: { queries: { retry: false } } });
    const { container } = render(
      <QueryClientProvider client={qc}>
        <CustomerDetailPage id={1} role="cashier" />
      </QueryClientProvider>,
    );

    expect((await screen.findByRole("link", { name: "INV-10" })).getAttribute("href")).toBe("#/sales/10");
    expect(screen.getByRole("link", { name: "RET-3" }).getAttribute("href")).toBe("#/sales/return/3");
    expect(fetchCustomerLedger).toHaveBeenCalledTimes(1);

    fireEvent.click(screen.getAllByRole("button", { name: /record payment/i })[0]);
    const amount = await waitFor(() => {
      const el = container.ownerDocument.querySelector<HTMLInputElement>('form input[inputmode="decimal"]');
      expect(el).not.toBeNull();
      return el as HTMLInputElement;
    });
    fireEvent.change(amount, { target: { value: "2000" } });
    fireEvent.blur(amount);
    fireEvent.submit(amount.closest("form") as HTMLFormElement);

    await waitFor(() =>
      expect(recordCustomerPayment).toHaveBeenCalledWith(
        expect.objectContaining({ customer_id: 1, amount: 200000, mode: "upi", date: todayLocalYyyymmdd(), sale_id: null }),
      ),
    );
    await waitFor(() => expect(fetchCustomerLedger).toHaveBeenCalledTimes(2));
    expect(qc.getQueryData<CustomerOutstanding>(["customer-outstanding", 1])?.outstanding).toBe(100000);
  });
});
