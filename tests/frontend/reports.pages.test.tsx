import { describe, it, expect, vi } from "vitest";
import type { ReactNode } from "react";
import { render, screen, fireEvent, waitFor, within } from "@testing-library/react";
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
import { salesBreakdown } from "../../src/pos/api";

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

  it("opens the variation breakdown for each basis of the same sales group", async () => {
    const breakdown = {
      by_brand: [],
      by_customer_type: [],
      by_group: [
        { group_id: 8, group: "Plywood", unit: "sqft", total_qty: 64, total_value: 192000,
          variations: [{ item_id: 10, name: "Area sale", total_qty: 64, total_value: 192000 }] },
        { group_id: 8, group: "Plywood", unit: "pc", total_qty: 2, total_value: 6000,
          variations: [{ item_id: 11, name: "Piece sale", total_qty: 2, total_value: 6000 }] },
      ],
    };
    vi.mocked(salesBreakdown).mockResolvedValue(breakdown);
    window.location.hash = "#/reports/sales?from=2026-06-01&to=2026-06-30";
    renderPage(<SalesReport />);

    const [areaButton, countButton] = await screen.findAllByRole("button", { name: /view variations for plywood/i });
    expect(areaButton).toHaveAccessibleName("View variations for Plywood (sqft)");
    expect(countButton).toHaveAccessibleName("View variations for Plywood (pc)");
    const areaRow = areaButton.closest("li");
    const countRow = countButton.closest("li");
    expect(areaRow).toHaveTextContent("64 sqft");
    expect(countRow).toHaveTextContent("2 pc");
    fireEvent.click(countButton);
    let dialog = screen.getByRole("dialog", { name: "Plywood" });
    expect(within(dialog).getByRole("link", { name: /piece sale.*2 pc/i })).toBeVisible();
    expect(within(dialog).queryByRole("link", { name: /area sale/i })).not.toBeInTheDocument();

    fireEvent.click(within(dialog).getByRole("button", { name: "Close" }));
    fireEvent.click(areaButton);
    dialog = screen.getByRole("dialog", { name: "Plywood" });
    expect(within(dialog).getByRole("link", { name: /area sale.*64 sqft/i })).toBeVisible();
    expect(within(dialog).queryByRole("link", { name: /piece sale/i })).not.toBeInTheDocument();
  });
});
