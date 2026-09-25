import { QueryClient, QueryClientProvider } from "@tanstack/react-query";
import { fireEvent, render, screen, waitFor } from "@testing-library/react";
import { beforeEach, describe, expect, it, vi } from "vitest";

import { useSecurity } from "../../lib/security/state";
import type { Sale } from "../types";

const api = vi.hoisted(() => ({
  getSale: vi.fn(),
  listSalesPaged: vi.fn(),
  getDraft: vi.fn(),
  saveDraft: vi.fn(),
  deleteDraft: vi.fn(),
}));
const ipc = vi.hoisted(() => ({ createSalesReturn: vi.fn() }));

vi.mock("../api", () => api);
vi.mock("../../domain/ipc", () => ipc);
const scanBox = vi.hoisted(() => ({ scope: null as { itemsByItemId: ReadonlyMap<number, unknown> } | null }));
// Stands in for a barcode scan of item 101.
vi.mock("@/components/ui/ItemSearchInput", () => ({
  ItemSearchInput: (props: { onPick: (hit: { id: number; name: string }) => void; scope: typeof scanBox.scope }) => {
    scanBox.scope = props.scope;
    return (
      <button type="button" onClick={() => props.onPick({ id: 101, name: "Tractor Emulsion" })}>
        Scan
      </button>
    );
  },
}));

import ReturnPage from "./ReturnPage";

function monthsAgo(n: number): string {
  const d = new Date();
  d.setMonth(d.getMonth() - n);
  return `${d.getFullYear()}-${String(d.getMonth() + 1).padStart(2, "0")}-${String(d.getDate()).padStart(2, "0")}`;
}

function bill(): Sale {
  return {
    id: 7,
    no: "INV-0007",
    customer_id: 5,
    customer_name: "Sharma Hardware",
    date: monthsAgo(3),
    status: "final",
    subtotal: 210000,
    bill_discount: 0,
    total: 208000,
    paid_amount: 50000,
    payment_modes: [{ mode: "cash", amount: 50000 }],
    effective_paid: 50000,
    validity_days: null,
    converted_from_id: null,
    user_id: 1,
    created_at: Date.now(),
    items: [
      // 4 at ₹500 less ₹20 on the line: ₹495 a unit; 1 already back.
      { id: 11, kind: "item", item_id: 101, formula_id: null, display_name: "Tractor Emulsion", sku_code: null, qty: 4, price: 50000, unit_type: "pcs", line_discount: 2000, shade_note: null, line_order: 0, returned_qty: 1 },
      { id: 12, kind: "formula", item_id: null, formula_id: 3, display_name: "Shade 1234", sku_code: null, qty: 1, price: 10000, unit_type: "pcs", line_discount: 0, shade_note: null, line_order: 1, returned_qty: 0 },
    ],
  };
}

function renderPage(hash: string) {
  window.location.hash = hash;
  const queryClient = new QueryClient({ defaultOptions: { queries: { retry: false, gcTime: 0 } } });
  render(
    <QueryClientProvider client={queryClient}>
      <ReturnPage />
    </QueryClientProvider>,
  );
}

describe("ReturnPage", () => {
  beforeEach(() => {
    vi.clearAllMocks();
    localStorage.clear();
    useSecurity.getState().setSession({ user: { id: 1, name: "Owner", role: "owner" }, locked: false, pinRole: "real" });
    api.getDraft.mockResolvedValue(null);
    api.getSale.mockResolvedValue(bill());
    api.listSalesPaged.mockResolvedValue({ rows: [bill()], total: 1 });
    ipc.createSalesReturn.mockResolvedValue(42);
  });

  it("returns against a 3-month-old bill; scans and Enter never save, F9 does", async () => {
    renderPage("#/sales/return/new?preLink=7");

    expect(await screen.findByRole("link", { name: "INV-0007" })).toBeTruthy();
    expect(api.getSale).toHaveBeenCalledWith(7);
    expect(window.location.hash).toBe("#/sales/return/new");
    expect(screen.getByText("not returnable (formula)")).toBeTruthy();

    fireEvent.click(screen.getByRole("button", { name: "Scan" }));
    fireEvent.click(screen.getByRole("button", { name: "Scan" }));
    const qty = screen.getByLabelText("Return qty for Tractor Emulsion") as HTMLInputElement;
    expect(qty.value).toBe("2");
    fireEvent.keyDown(qty, { key: "Enter" });
    expect(ipc.createSalesReturn).not.toHaveBeenCalled();

    // 2 × ₹495 = ₹990: ₹500 paid back (all that is paid), ₹490 against Dues.
    fireEvent.keyDown(window, { key: "F9" });
    await waitFor(() => expect(ipc.createSalesReturn).toHaveBeenCalledTimes(1));
    expect(ipc.createSalesReturn).toHaveBeenCalledWith({
      sale_id: 7,
      lines: [{ sale_item_id: 11, qty: 2, refund_paise: 49500 }],
      payment_modes: [
        { mode: "cash", amount: 50000 },
        { mode: "balance", amount: 49000 },
      ],
      reason: undefined,
      owner_pin: "",
    });
    await waitFor(() => expect(window.location.hash).toBe("#/sales/return/42"));
  });

  it("caps a scan at what is left to return", async () => {
    renderPage("#/sales/return/new?preLink=7");
    await screen.findByRole("link", { name: "INV-0007" });
    for (let i = 0; i < 4; i++) fireEvent.click(screen.getByRole("button", { name: "Scan" }));
    expect((screen.getByLabelText("Return qty for Tractor Emulsion") as HTMLInputElement).value).toBe("3");
  });

  it("shows the scan box one item's lines summed, so a fully returned later line doesn't hide it", async () => {
    const b = bill();
    b.items.push({ ...b.items[0], id: 13, qty: 2, returned_qty: 2, line_order: 2 });
    api.getSale.mockResolvedValue(b);
    renderPage("#/sales/return/new?preLink=7");
    await screen.findByRole("link", { name: "INV-0007" });
    expect(scanBox.scope?.itemsByItemId.get(101)).toMatchObject({ bought: 6, refundable: 3 });
  });

  it("F7 jumps to the refund tenders and F3 to the bill", async () => {
    renderPage("#/sales/return/new?preLink=7");
    await screen.findByRole("link", { name: "INV-0007" });
    fireEvent.click(screen.getByRole("button", { name: "Scan" }));
    fireEvent.keyDown(window, { key: "F7" });
    expect(document.activeElement?.closest("[data-payment-amount]")).toBeTruthy();
    fireEvent.keyDown(window, { key: "F3" });
    expect(document.activeElement?.id).toBe("return-bill-change");
  });

  it("finds a bill through the server search and loads it", async () => {
    renderPage("#/sales/return/new");

    fireEvent.click(await screen.findByRole("option", { name: /INV-0007/ }));
    expect(api.listSalesPaged).toHaveBeenCalledWith(
      expect.objectContaining({ limit: 8, filters: { status: "final" } }),
    );
    expect(await screen.findByRole("link", { name: "INV-0007" })).toBeTruthy();
    expect(api.getSale).toHaveBeenCalledWith(7);
  });
});
