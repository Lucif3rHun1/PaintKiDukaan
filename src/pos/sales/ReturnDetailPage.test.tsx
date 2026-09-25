import { QueryClient, QueryClientProvider } from "@tanstack/react-query";
import { fireEvent, render, screen, within } from "@testing-library/react";
import { beforeEach, describe, expect, it, vi } from "vitest";

import type { SaleReturn } from "../../domain/types";

const ipc = vi.hoisted(() => ({
  getSaleReturn: vi.fn(),
  getCustomer: vi.fn(),
}));
const customerApi = vi.hoisted(() => ({ customerOutstanding: vi.fn() }));

vi.mock("../../domain/ipc", () => ipc);
vi.mock("../../domain/customers/api", () => customerApi);
vi.mock("./printOrDownload", () => ({ safePrintReturnById: vi.fn() }));

import { ReturnDetailPage } from "./ReturnDetailPage";

function ret(over: Partial<SaleReturn> = {}): SaleReturn {
  return {
    id: 3,
    no: "RET-0003",
    sale_id: 7,
    date: "2026-09-24",
    reason: "wrong shade",
    refund_total: 10000,
    payment_modes: [
      { mode: "cash", amount: 6000 },
      { mode: "balance", amount: 4000 },
    ],
    lines: [
      { sale_item_id: 11, item_id: 42, item_name: "Asian · Tractor Emulsion", qty: 2.5, unit_type: "kg", refund_paise: 4000, shade_note: "Ivory" },
    ],
    created_at: new Date(2026, 8, 24, 18, 31).getTime(),
    created_by: 1,
    created_by_name: "Ramesh",
    sale_no: "INV-0007",
    sale_date: "2026-09-20",
    customer_id: 5,
    customer_name: "Sharma Hardware",
    customer_phone: "9876500001",
    ...over,
  };
}

function renderPage(id = 3) {
  const queryClient = new QueryClient({ defaultOptions: { queries: { retry: false, gcTime: 0 } } });
  render(
    <QueryClientProvider client={queryClient}>
      <ReturnDetailPage id={id} />
    </QueryClientProvider>,
  );
}

describe("ReturnDetailPage", () => {
  beforeEach(() => {
    vi.clearAllMocks();
    window.location.hash = "#/sales/return/3";
    ipc.getCustomer.mockResolvedValue(null);
    customerApi.customerOutstanding.mockResolvedValue({ outstanding: 0 });
  });

  it("shows each line's refund as qty × rate, and links the bill and the customer", async () => {
    ipc.getSaleReturn.mockResolvedValue(ret());
    renderPage();

    const row = (await screen.findByText("Asian · Tractor Emulsion")).closest("tr") as HTMLElement;
    expect(within(row).getByText("2.5 kg")).toBeTruthy();
    expect(within(row).getByText("₹40.00")).toBeTruthy(); // rate, per kg
    expect(within(row).getByText("₹100.00")).toBeTruthy(); // 2.5 × ₹40
    expect(within(row).getByText("shade Ivory")).toBeTruthy();

    expect(screen.getByRole("link", { name: "INV-0007" }).getAttribute("href")).toBe("#/sales/7");
    expect(screen.getByRole("link", { name: "Sharma Hardware" }).getAttribute("href")).toBe("#/customers/5");
    expect(screen.getByRole("link", { name: "Asian · Tractor Emulsion" }).getAttribute("href")).toBe("#/items/42");
    expect(screen.getByText("Dues")).toBeTruthy();
    expect(screen.getByText(/by Ramesh · Reason: wrong shade/)).toBeTruthy();
  });

  it("says a missing return doesn't exist, without offering Retry", async () => {
    ipc.getSaleReturn.mockResolvedValue(null);
    renderPage(9);
    expect(await screen.findByText("Return #9 doesn't exist")).toBeTruthy();
    expect(screen.queryByRole("button", { name: /retry/i })).toBeNull();
  });

  it("shows a failed load as an error with Retry, not as not-found", async () => {
    ipc.getSaleReturn.mockRejectedValueOnce(new Error("database is locked")).mockResolvedValueOnce(ret());
    renderPage();
    expect(await screen.findByText("Couldn't load this return")).toBeTruthy();
    expect(screen.queryByText(/doesn't exist/)).toBeNull();
    fireEvent.click(screen.getByRole("button", { name: /retry/i }));
    expect(await screen.findByRole("heading", { name: "RET-0003" })).toBeTruthy();
  });
});
