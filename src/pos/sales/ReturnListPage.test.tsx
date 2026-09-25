import { QueryClient, QueryClientProvider } from "@tanstack/react-query";
import { render, screen, waitFor } from "@testing-library/react";
import { beforeAll, beforeEach, describe, expect, it, vi } from "vitest";

import type { SaleReturn } from "../../domain/types";
import { shiftDaysLocal, todayLocalYyyymmdd } from "../../lib/date";

const api = vi.hoisted(() => ({
  getDraft: vi.fn(),
  listReturnsPaged: vi.fn(),
  returnsPeriodSummary: vi.fn(),
}));

vi.mock("../api", () => api);
// jsdom has no layout, so render every row.
vi.mock("@tanstack/react-virtual", () => ({
  useVirtualizer: ({ count }: { count: number }) => ({
    getTotalSize: () => count * 36,
    getVirtualItems: () => Array.from({ length: count }, (_, index) => ({ index, key: index, start: index * 36, size: 36 })),
    scrollToIndex: vi.fn(),
    measure: vi.fn(),
  }),
}));

import { ReturnListPage } from "./ReturnListPage";

function ret(over: Partial<SaleReturn>): SaleReturn {
  return {
    id: 3,
    no: "RET-0003",
    sale_id: 7,
    date: "2026-09-24",
    reason: null,
    refund_total: 10000,
    payment_modes: [],
    lines: [],
    created_at: new Date(2026, 8, 24, 18, 31).getTime(),
    created_by: 1,
    created_by_name: null,
    sale_no: "INV-0007",
    sale_date: "2026-09-20",
    customer_id: null,
    customer_name: null,
    customer_phone: null,
    ...over,
  };
}

function renderPage() {
  const queryClient = new QueryClient({ defaultOptions: { queries: { retry: false, gcTime: 0 } } });
  render(
    <QueryClientProvider client={queryClient}>
      <ReturnListPage onCreate={vi.fn()} />
    </QueryClientProvider>,
  );
}

describe("ReturnListPage", () => {
  beforeAll(() => {
    Object.defineProperty(window, "matchMedia", {
      writable: true,
      value: () => ({ matches: false, addEventListener: vi.fn(), removeEventListener: vi.fn() }),
    });
    vi.stubGlobal(
      "ResizeObserver",
      class {
        observe() {}
        unobserve() {}
        disconnect() {}
      },
    );
  });

  beforeEach(() => {
    vi.clearAllMocks();
    window.history.replaceState(null, "", "#/sales/return");
    api.getDraft.mockRejectedValue(new Error("db locked")); // the page must still render
    api.returnsPeriodSummary.mockResolvedValue({ count: 2, total_refund_paise: 30000 });
    api.listReturnsPaged.mockResolvedValue({
      total: 2,
      rows: [
        ret({
          customer_id: 5,
          customer_name: "Sharma Hardware",
          customer_phone: "9876500001",
          payment_modes: [
            { mode: "cash", amount: 6000 },
            { mode: "balance", amount: 4000 },
          ],
        }),
        ret({ id: 4, no: "RET-0004", sale_id: 8, sale_no: "INV-0008", payment_modes: [{ mode: "upi", amount: 20000 }] }),
      ],
    });
  });

  it("shows each return's bill, customer and refund modes, with links", async () => {
    renderPage();

    const bill = (await screen.findAllByRole("link", { name: "Open bill INV-0007" }))[0];
    expect(bill.getAttribute("href")).toBe("#/sales/7");
    expect(screen.getAllByRole("link", { name: "Sharma Hardware" })[0].getAttribute("href")).toBe("#/customers/5");
    expect(screen.getAllByText("9876500001").length).toBeGreaterThan(0);
    expect(screen.getAllByText("Cash, Dues").length).toBeGreaterThan(0);
    expect(screen.getAllByText("Walk-in").length).toBeGreaterThan(0);
    expect(screen.getAllByText("UPI").length).toBeGreaterThan(0);
    expect(screen.getAllByRole("link", { name: "Open return RET-0004" })[0].getAttribute("href")).toBe("#/sales/return/4");
  });

  it("summarises the period on one line and filters by it", async () => {
    renderPage();

    const line = await screen.findByText((_, el) => el?.tagName === "P" && (el.textContent ?? "").startsWith("Returns,"));
    expect(line.textContent).toMatch(/Returns, last 7 days: 2.*refunded ₹300\.00/);
    await waitFor(() =>
      expect(api.listReturnsPaged).toHaveBeenCalledWith(
        expect.objectContaining({ filters: expect.objectContaining({ from_date: shiftDaysLocal(6), to_date: todayLocalYyyymmdd() }) }),
      ),
    );
  });
});
