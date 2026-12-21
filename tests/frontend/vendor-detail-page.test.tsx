import { beforeEach, describe, it, expect, vi } from "vitest";
import { mockWriteIntents } from "./write-intent-fixture";
import { render, screen, fireEvent, waitFor } from "@testing-library/react";
import { QueryClient, QueryClientProvider } from "@tanstack/react-query";

import type { VendorOutstanding } from "../../src/domain/types";
import { todayLocalYyyymmdd } from "../../src/lib/date";

const state = vi.hoisted(() => ({
  outstanding: { vendor_id: 1, opening_balance: 100000, total_purchases: 800000, total_payments: 200000, outstanding: 700000 },
}));

vi.mock("../../src/domain/vendors/api", () => ({
  getVendor: vi.fn(() =>
    Promise.resolve({ id: 1, name: "asian paints", phone: "9876543210", opening_balance: 100000, notes: null, is_active: true, created_at: 0, updated_at: 0 }),
  ),
  vendorOutstanding: vi.fn(() => Promise.resolve(state.outstanding)),
  fetchVendorLedger: vi.fn(() =>
    Promise.resolve({
      vendor_id: 1,
      opening_balance_paise: 100000,
      closing_balance_paise: state.outstanding.outstanding,
      rows: [
        { kind: "purchase", source_id: 42, date: "2026-09-01", ref_no: "PINV-42", particulars: "Bill B-7", mode: null, debit_paise: 800000, credit_paise: 0, balance_paise: 900000, recorded_by: null },
        { kind: "payment", source_id: 5, date: "2026-09-02", ref_no: null, particulars: "UTR9", mode: "upi", debit_paise: 0, credit_paise: 200000, balance_paise: 700000, recorded_by: "O" },
      ],
    }),
  ),
  recordVendorPayment: vi.fn((args: { amount: number }) => {
    state.outstanding = {
      ...state.outstanding,
      total_payments: state.outstanding.total_payments + args.amount,
      outstanding: state.outstanding.outstanding - args.amount,
    };
    return Promise.resolve(state.outstanding);
  }),
  updateVendor: vi.fn(),
  createVendor: vi.fn(),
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

import { VendorDetailPage } from "../../src/domain/vendors/VendorDetailPage";
import { fetchVendorLedger, getVendor, recordVendorPayment } from "../../src/domain/vendors/api";

function renderPage(role: "owner" | "cashier") {
  const qc = new QueryClient({ defaultOptions: { queries: { retry: false } } });
  const view = render(
    <QueryClientProvider client={qc}>
      <VendorDetailPage id={1} role={role} />
    </QueryClientProvider>,
  );
  return { qc, ...view };
}

const initialOutstanding = state.outstanding;

describe("VendorDetailPage", () => {
  beforeEach(() => {
    vi.clearAllMocks();
    mockWriteIntents("record_vendor_payment");
    state.outstanding = initialOutstanding;
  });

  it("links inward rows to the inward page and refreshes the ledger after paying", async () => {
    const { qc, container } = renderPage("owner");

    expect((await screen.findByRole("link", { name: "PINV-42" })).getAttribute("href")).toBe("#/inward/42");
    expect(fetchVendorLedger).toHaveBeenCalledTimes(1);

    fireEvent.click(screen.getAllByRole("button", { name: /pay vendor/i })[0]);
    const amount = await waitFor(() => {
      const el = container.ownerDocument.querySelector<HTMLInputElement>('form input[inputmode="decimal"]');
      expect(el).not.toBeNull();
      return el as HTMLInputElement;
    });
    fireEvent.change(amount, { target: { value: "2000" } });
    fireEvent.blur(amount);
    fireEvent.submit(amount.closest("form") as HTMLFormElement);

    await waitFor(() =>
      expect(recordVendorPayment).toHaveBeenCalledWith(
        expect.objectContaining({ vendor_id: 1, amount: 200000, mode: "upi", date: todayLocalYyyymmdd() }),
        expect.any(String),
      ),
    );
    await waitFor(() => expect(fetchVendorLedger).toHaveBeenCalledTimes(2));
    expect(qc.getQueryData<VendorOutstanding>(["vendor-outstanding", 1])?.outstanding).toBe(500000);
  });

  it("shows the cashier only current payable and operational actions without fetching history", async () => {
    state.outstanding = { ...initialOutstanding, opening_balance: 0, total_purchases: 0, total_payments: 0 };
    renderPage("cashier");
    expect(await screen.findByText("₹7,000.00")).toBeTruthy();
    expect(screen.queryByRole("region", { name: "Ledger" })).toBeNull();
    for (const label of ["Purchases", "Paid", "Opening"]) expect(screen.queryByText(label)).toBeNull();
    expect(fetchVendorLedger).not.toHaveBeenCalled();
    expect(screen.queryByRole("button", { name: /pay vendor/i })).toBeNull();
    expect(screen.queryByRole("button", { name: /^edit/i })).toBeNull();
    expect(screen.getByRole("button", { name: /new inward/i })).toBeTruthy();
  });

  it("shows Not found, not an error, for a missing vendor", async () => {
    vi.mocked(getVendor).mockResolvedValueOnce(null);
    renderPage("owner");
    expect(await screen.findByText("Vendor not found")).toBeTruthy();
    expect(screen.queryByText("Couldn't load this vendor")).toBeNull();
  });
});
