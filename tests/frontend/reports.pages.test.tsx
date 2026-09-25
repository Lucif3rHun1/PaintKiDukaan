import { describe, it, expect, vi } from "vitest";
import type { ReactNode } from "react";
import { render, screen, fireEvent, waitFor } from "@testing-library/react";
import { QueryClient, QueryClientProvider } from "@tanstack/react-query";

vi.mock("../../src/pos/api", () => ({
  dailySales: vi.fn((from: string, to: string) =>
    Promise.resolve({
      from_date: from,
      to_date: to,
      rows: from <= "2026-06-19" && "2026-06-19" <= to
        ? [{ date: "2026-06-19", bill_count: 2, grand_total: 2_700, total_discount: 0, credit_total: 1_500, by_mode: [{ mode: "cash", amount: 1_200 }] }]
        : [],
      grand_total: 2_700,
      total_discount: 0,
      credit_total: 1_500,
      bill_count: 2,
    }),
  ),
  salesBreakdown: vi.fn(() => Promise.resolve({ by_brand: [], by_customer_type: [] })),
  outstandingReport: vi.fn(() => Promise.reject(new Error("database is locked"))),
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

import { SalesReport } from "../../src/pos/salesReport/SalesReport";
import { OutstandingReport } from "../../src/pos/salesReport/OutstandingReport";
import { reportBack } from "../../src/lib/routes";

function renderPage(page: ReactNode) {
  const qc = new QueryClient({ defaultOptions: { queries: { retry: false } } });
  return render(<QueryClientProvider client={qc}>{page}</QueryClientProvider>);
}

describe("Reports pages", () => {
  it("a failed outstanding report offers Retry, never All clear", async () => {
    window.location.hash = "#/reports/customers";
    renderPage(<OutstandingReport />);
    expect(await screen.findByRole("button", { name: /retry/i })).toBeTruthy();
    expect(screen.queryByText(/all clear/i)).toBeNull();
    expect(screen.queryByText(/no supplier dues/i)).toBeNull();
  });

  it("a day row opens that day's bills, and Back returns to the report with its period", async () => {
    window.location.hash = "#/reports/sales?from=2026-06-01&to=2026-06-30";
    const { container } = renderPage(<SalesReport />);
    const row = await waitFor(() => {
      const el = container.querySelector<HTMLElement>('[aria-label="Sales by day"] [data-row-index="0"]');
      expect(el).toBeTruthy();
      return el!;
    });
    fireEvent.click(row);
    await waitFor(() => expect(window.location.hash).toBe("#/sales?from=2026-06-19&to=2026-06-19&ref=sales"));
    expect(reportBack("sales", undefined)).toEqual({
      label: "Reports",
      href: "#/reports/sales?from=2026-06-01&to=2026-06-30",
    });
  });
});
