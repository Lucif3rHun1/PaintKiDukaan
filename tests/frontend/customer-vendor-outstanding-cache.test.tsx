import { describe, it, expect, vi } from "vitest";
import { render, screen, fireEvent, waitFor } from "@testing-library/react";
import { QueryClient, QueryClientProvider } from "@tanstack/react-query";

import type { Customer, CustomerOutstanding } from "../../src/domain/types";

// Factories are hoisted above the imports, so the fixtures live inside them.
vi.mock("../../src/domain/customers/api", () => {
  const before = {
    customer_id: 1,
    opening_balance_paise: 0,
    total_sales: 500000,
    total_paid: 0,
    total_payments: 0,
    outstanding: 500000,
  };
  return {
    customerOutstanding: () => Promise.resolve(before),
    recordCustomerPayment: () =>
      Promise.resolve({ ...before, total_payments: 200000, outstanding: 300000 }),
  };
});
vi.mock("../../src/lib/storage", () => ({
  getPref: () => "upi",
  setPref: vi.fn(),
}));
vi.mock("../../src/lib/feedback/toast", () => ({
  toast: {
    promise: <T,>(p: Promise<T>) => p,
    success: vi.fn(),
    error: vi.fn(),
    info: vi.fn(),
    warning: vi.fn(),
  },
}));

import { CustomerPaymentForm } from "../../src/domain/customers/CustomerPaymentForm";

const customer = { id: 1, name: "Ramesh" } as unknown as Customer;

function outstandingIn(qc: QueryClient): number | undefined {
  return qc.getQueryData<CustomerOutstanding>(["customer-outstanding", 1])?.outstanding;
}

describe("CustomerPaymentForm", () => {
  it("writes the recomputed outstanding back into the shared query cache", async () => {
    const qc = new QueryClient({ defaultOptions: { queries: { retry: false } } });
    const { container } = render(
      <QueryClientProvider client={qc}>
        <CustomerPaymentForm customer={customer} />
      </QueryClientProvider>,
    );

    await waitFor(() => expect(outstandingIn(qc)).toBe(500000));

    const amount = container.querySelector('input[inputmode="decimal"]') as HTMLInputElement;
    fireEvent.change(amount, { target: { value: "2000" } });
    fireEvent.blur(amount);
    fireEvent.click(screen.getByRole("button", { name: /record payment/i }));

    // CustomerDetail reads this same key; it must not keep serving the ₹5,000.
    await waitFor(() => expect(outstandingIn(qc)).toBe(300000));
  });
});
