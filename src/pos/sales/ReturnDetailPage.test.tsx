import { QueryClient, QueryClientProvider } from "@tanstack/react-query";
import { fireEvent, render, screen, waitFor, within } from "@testing-library/react";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";

import type { SaleReturn as WireSaleReturn } from "../../domain/types";
import { shiftDaysLocal, todayLocalYyyymmdd } from "../../lib/date";
import { useSecurity, type Role } from "../../lib/security/state";
import type { SaleReturnLine } from "../types";

type SaleReturn = WireSaleReturn & { lines: SaleReturnLine[] };

const ipc = vi.hoisted(() => ({
  getSaleReturn: vi.fn(),
  getCustomer: vi.fn(),
}));
const customerApi = vi.hoisted(() => ({ customerOutstanding: vi.fn() }));

vi.mock("../../domain/ipc", () => ipc);
vi.mock("../../domain/customers/api", () => customerApi);
vi.mock("./printOrDownload", () => ({ safePrintReturnById: vi.fn(async () => {}) }));

import { safePrintReturnById } from "./printOrDownload";
import { ReturnDetailPage } from "./ReturnDetailPage";

function ret(over: Partial<SaleReturn> = {}): SaleReturn {
  return {
    id: 3,
    no: "RET-0003",
    sale_id: 7,
    date: "2026-09-24",
    reason: "wrong shade",
    refund_total: 9999,
    payment_modes: [
      { mode: "cash", amount: 6000 },
      { mode: "balance", amount: 3999 },
    ],
    lines: [
      { sale_item_id: 11, item_id: 42, item_name: "Asian · Tractor Emulsion", qty: 2.5, unit_type: "kg", refund_paise: 4000, refund_line_paise: 9999, shade_note: "Ivory" },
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

function renderPage(id = 3, role: Role = "owner") {
  useSecurity.getState().setSession({ user: { id: 1, name: "Ramesh", role }, locked: false, pinRole: "real" });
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
  afterEach(() => useSecurity.getState().reset());

  it("shows the saved line amount, not qty × rate, and links the bill and customer", async () => {
    ipc.getSaleReturn.mockResolvedValue(ret());
    renderPage();

    const row = (await screen.findByText("Asian · Tractor Emulsion")).closest("tr") as HTMLElement;
    expect(within(row).getByText("2.5 kg")).toBeTruthy();
    expect(within(row).getByText("₹40.00")).toBeTruthy(); // rate, per kg
    expect(within(row).getByText("₹99.99")).toBeTruthy();
    expect(within(row).getByText("shade Ivory")).toBeTruthy();

    expect(screen.getByRole("link", { name: "INV-0007" }).getAttribute("href")).toBe("#/sales/7");
    expect(screen.getByRole("button", { name: "Open bill" })).toBeTruthy();
    expect(screen.getByRole("link", { name: "Sharma Hardware" }).getAttribute("href")).toBe("#/customers/5");
    expect(screen.getByRole("link", { name: "Asian · Tractor Emulsion" }).getAttribute("href")).toBe("#/items/42");
    expect(screen.getByText("Dues")).toBeTruthy();
    expect(screen.getByText(/by Ramesh · Reason: wrong shade/)).toBeTruthy();
  });

  it("does not reconstruct an unverifiable historical line amount", async () => {
    const r = ret();
    delete r.lines[0].refund_line_paise;
    ipc.getSaleReturn.mockResolvedValue(r);
    renderPage();

    const row = (await screen.findByText("Asian · Tractor Emulsion")).closest("tr")!;
    expect(within(row).getByText("Unavailable")).toBeInTheDocument();
    expect(within(row).queryByText("₹100.00")).not.toBeInTheDocument();
    expect(screen.getByText("₹99.99")).toBeInTheDocument();
  });

  it.each([
    ["historical", shiftDaysLocal(1)],
    ["unknown", ""],
  ])("shows and prints today's return without linking a %s bill for a cashier", async (_kind, saleDate) => {
    ipc.getSaleReturn.mockResolvedValue(ret({ date: todayLocalYyyymmdd(), sale_date: saleDate }));
    renderPage(3, "cashier");

    expect(await screen.findByText("INV-0007")).toBeTruthy();
    expect(screen.queryByRole("link", { name: "INV-0007" })).toBeNull();
    expect(screen.queryByRole("button", { name: "Open bill" })).toBeNull();
    fireEvent.click(screen.getByRole("button", { name: /print/i }));
    await waitFor(() => expect(safePrintReturnById).toHaveBeenCalledWith(3));
  });

  it("links the original bill when it is from shop-local today for a cashier", async () => {
    const today = todayLocalYyyymmdd();
    ipc.getSaleReturn.mockResolvedValue(ret({ date: today, sale_date: today }));
    renderPage(3, "cashier");

    expect(await screen.findByRole("link", { name: "INV-0007" })).toHaveAttribute("href", "#/sales/7");
    expect(screen.getByRole("button", { name: "Open bill" })).toBeTruthy();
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
