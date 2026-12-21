import { describe, it, expect, vi } from "vitest";
import { mockWriteIntents } from "./write-intent-fixture";
import type { ReactNode } from "react";
import { render, screen, fireEvent, waitFor } from "@testing-library/react";
import { QueryClient, QueryClientProvider } from "@tanstack/react-query";

const state = vi.hoisted(() => ({
  row: {
    id: 7, day: "2020-01-15", location_id: 1, user_id: null,
    opening_cash_paise: 200000, cash_sales_paise: 100000, card_sales_paise: 0, upi_sales_paise: 0,
    expenses_paise: 0, cash_in_paise: 0, cash_out_paise: 0, closing_cash_paise: 300000,
    actual_cash_paise: 300000, variance_paise: 0, note: "Counted twice", created_at: 0, updated_at: 0,
  },
}));

vi.mock("../../src/pos/api", () => ({
  backupGateCheck: vi.fn(() => Promise.resolve(null)),
  listDayClose: vi.fn(() => Promise.resolve([])),
  listDayClosePaged: vi.fn(() => Promise.resolve({ rows: [state.row], total: 1 })),
  cashSalesFor: vi.fn(() =>
    Promise.resolve({
      cash_sales_paise: 100000, cash_from_sales_paise: 100000, khata_cash_paise: 0, cash_refunds_paise: 0,
      card_sales_paise: 0, upi_sales_paise: 0, total_sales_paise: 100000,
    }),
  ),
  listSalesPaged: vi.fn(() => Promise.resolve({ rows: [], total: 0 })),
  listReturnsPaged: vi.fn(() => Promise.resolve({ rows: [], total: 0 })),
  reopenDay: vi.fn(() => Promise.resolve(true)),
}));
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

import { DayCloseDetailPage } from "../../src/pos/dayClose/DayCloseDetailPage";
import { DayCloseListPage } from "../../src/pos/dayClose/DayCloseListPage";
import { listReturnsPaged, listSalesPaged, reopenDay } from "../../src/pos/api";
import type { Sale } from "../../src/pos/types";

function renderPage(page: ReactNode) {
  const qc = new QueryClient({ defaultOptions: { queries: { retry: false } } });
  return render(<QueryClientProvider client={qc}>{page}</QueryClientProvider>);
}

describe("Day close pages", () => {
  it("a history row opens that day's detail", async () => {
    window.location.hash = "#/day-close";
    renderPage(<DayCloseListPage />);
    fireEvent.click(await screen.findByText("Counted twice"));
    await waitFor(() => expect(window.location.hash).toBe("#/day-close/2020-01-15"));
  });

  it("shows only finalized bills in the day drilldown", async () => {
    const day = "2020-01-15";
    const kinds: Sale["status"][] = ["final", "fbill", "quotation", "held"];
    const sales = kinds.map((status, id): Sale => ({
      id: id + 1, no: `TEST-${status}`, status, date: day, customer_id: null, customer_name: null,
      subtotal: 10000, bill_discount: 0, total: 10000, paid_amount: 10000, effective_paid: 10000,
      payment_modes: [], validity_days: null, converted_from_id: null, user_id: 1, created_at: 0, items: [],
    }));
    vi.mocked(listSalesPaged).mockImplementationOnce(async ({ filters }) => {
      const rows = sales.filter((sale) => !filters?.status || sale.status === filters.status);
      return { rows, total: rows.length };
    });
    renderPage(<DayCloseDetailPage day={day} />);

    expect(await screen.findByRole("link", { name: "Open invoice TEST-final" })).toBeVisible();
    expect(screen.getByRole("tab", { name: "Bills (1)" })).toBeVisible();
    expect(screen.getAllByRole("link", { name: /^Open invoice TEST-/ })).toHaveLength(1);
    expect(listSalesPaged).toHaveBeenLastCalledWith(expect.objectContaining({
      filters: { from_date: day, to_date: day, status: "final" },
    }));
    expect(listReturnsPaged).toHaveBeenLastCalledWith(expect.objectContaining({
      filters: { from_date: day, to_date: day },
    }));
  });

  it("reopening a day needs a reason, reopens its rows, then goes to Close Day for that date", async () => {
    mockWriteIntents("cmd_admin_reopen_day");
    window.location.hash = "#/day-close/2020-01-15";
    renderPage(<DayCloseDetailPage day="2020-01-15" />);
    fireEvent.click(await screen.findByRole("button", { name: "Reopen day" }));

    const submit = () =>
      screen.getAllByRole("button", { name: "Reopen day" }).find((b) => b.getAttribute("type") === "submit")!;
    expect(submit()).toBeDisabled();
    fireEvent.change(screen.getByPlaceholderText(/why is this day being reopened/i), { target: { value: " Miscounted " } });
    fireEvent.click(submit());

    await waitFor(() => expect(window.location.hash).toBe("#/day-close/new?date=2020-01-15"));
    expect(reopenDay).toHaveBeenCalledWith(7, "Miscounted", expect.any(String));
  });
});
