import { QueryClient, QueryClientProvider } from "@tanstack/react-query";
import { fireEvent, render, screen, waitFor } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { beforeEach, describe, expect, it, vi } from "vitest";

import type { Unit } from "../../domain/units/api";
import { useSecurity } from "../../lib/security/state";
import type { Sale, SaleItem } from "../types";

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

const piece: Unit = {
  id: 1, code: "pc", label: "Piece", dimension: "count", dimension_class: "count",
  base_code: "pc", factor_to_base: 1, quantity_precision: 0, is_sellable: true,
  is_purchase_packaging: false, is_active: true, is_preset: true, created_at: 0, updated_at: 0,
};
const units: Unit[] = [
  piece,
  { ...piece, id: 2, code: "m", label: "Metre", dimension: "length", dimension_class: "length", base_code: "m", quantity_precision: 3 },
  { ...piece, id: 3, code: "kg", label: "Kilogram", dimension: "mass", dimension_class: "mass", base_code: "kg", quantity_precision: 3 },
];

function monthsAgo(n: number): string {
  const d = new Date();
  d.setMonth(d.getMonth() - n);
  return `${d.getFullYear()}-${String(d.getMonth() + 1).padStart(2, "0")}-${String(d.getDate()).padStart(2, "0")}`;
}

function bill(): Sale {
  const items: SaleItem[] = [
    // 4 at ₹500 less ₹20 on the line: ₹495 a unit; 1 already back.
    { id: 11, kind: "item", item_id: 101, formula_id: null, display_name: "Tractor Emulsion", sku_code: null, qty: 4, price: 50000, unit_type: "pcs", line_discount: 2000, shade_note: null, line_order: 0, returned_qty: 1, refund_net_paise: 198000, refunded_paise: 49500 },
    { id: 12, kind: "formula", item_id: null, formula_id: 3, display_name: "Shade 1234", sku_code: null, qty: 1, price: 10000, unit_type: "pcs", line_discount: 0, shade_note: null, line_order: 1, returned_qty: 0 },
  ];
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
    items,
  };
}

function quoteBill(item: Partial<SaleItem>, billDiscount: number, remaining: number) {
  const b = bill();
  const line: SaleItem = { ...b.items[0], qty: 3, returned_qty: 0, refunded_paise: 0, ...item };
  api.getSale.mockResolvedValue({ ...b, bill_discount: billDiscount, total: remaining, paid_amount: remaining, items: [line] });
}

async function selectQty(qty: number) {
  renderPage("#/sales/return/new?preLink=7");
  const input = await screen.findByLabelText("Return qty for Tractor Emulsion");
  fireEvent.change(input, { target: { value: String(qty) } });
  return input;
}

async function expectSavedAmount(amount: number, qty: number) {
  fireEvent.click(screen.getByRole("button", { name: /save return/i }));
  await waitFor(() => expect(ipc.createSalesReturn).toHaveBeenCalledWith(expect.objectContaining({
    lines: [expect.objectContaining({ qty, refund_line_paise: amount })],
    payment_modes: amount > 0 ? [{ mode: "cash", amount }] : [],
  }), expect.any(String)));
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
    globalThis.__tauriInvokeMock.mockImplementation(async (cmd: string) => cmd === "list_units" ? units : undefined);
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
      lines: [{ sale_item_id: 11, qty: 2, refund_paise: 49500, refund_line_paise: 99000 }],
      payment_modes: [
        { mode: "cash", amount: 50000 },
        { mode: "balance", amount: 49000 },
      ],
      reason: undefined,
      owner_pin: "",
    }, expect.any(String));
    await waitFor(() => expect(window.location.hash).toBe("#/sales/return/42"));
  });

  it("refunds 1200 paise for all three 500-paise units after a 300-paise bill discount", async () => {
    quoteBill({ price: 500, line_discount: 0, refund_net_paise: 1200 }, 300, 1200);
    await selectQty(3);
    await expectSavedAmount(1200, 3);
  });

  it("does not lose the last paise to the unit-rate display", async () => {
    quoteBill({ price: 1000, line_discount: 1, refund_net_paise: 2999 }, 0, 2999);
    await selectQty(3);
    await expectSavedAmount(2999, 3);
  });

  it.each([
    [0, 0, 999],
    [1, 999, 1000],
    [2, 1999, 1000],
  ])("covers the exact remainder across three partials (%s previously returned)", async (returned_qty, refunded_paise, amount) => {
    quoteBill({ price: 1000, line_discount: 0, refund_net_paise: 2999, returned_qty, refunded_paise }, 1, 2999 - refunded_paise);
    await selectQty(1);
    await expectSavedAmount(amount, 1);
  });

  it("caps owner rate edits even when the bill's remaining total is larger than this line's cap", async () => {
    const user = userEvent.setup();
    quoteBill({ price: 500, line_discount: 0, refund_net_paise: 1200 }, 300, 5000);
    await selectQty(3);
    const rate = screen.getByLabelText(/Refund rate for Tractor Emulsion/);
    await user.clear(rate);
    await user.type(rate, "10");
    fireEvent.keyDown(rate, { key: "F9" });
    await waitFor(() => expect(ipc.createSalesReturn).toHaveBeenCalledWith(expect.objectContaining({
      lines: [{ sale_item_id: 11, qty: 3, refund_paise: 400, refund_line_paise: 1200 }],
      payment_modes: [{ mode: "cash", amount: 1200 }],
    }), expect.any(String)));
  });

  it("keeps exact quantity and amount available for retry after rejection", async () => {
    quoteBill({ price: 1000, line_discount: 1, refund_net_paise: 2999 }, 0, 2999);
    ipc.createSalesReturn.mockRejectedValueOnce(new Error("Return amount changed"));
    const qty = await selectQty(3);
    fireEvent.click(screen.getByRole("button", { name: /save return/i }));
    expect(await screen.findByText("Return amount changed")).toBeInTheDocument();
    expect(qty).toHaveValue(3);
    await expectSavedAmount(2999, 3);
    expect(ipc.createSalesReturn).toHaveBeenCalledTimes(2);
    expect(ipc.createSalesReturn.mock.calls[1][1]).toBe(ipc.createSalesReturn.mock.calls[0][1]);
  });

  it("uses thousandths for a partial quantity without losing a paise in the product", async () => {
    const net = Number.MAX_SAFE_INTEGER;
    quoteBill({ qty: 0.003, unit_type: "kg", refund_net_paise: net }, 0, net);
    await selectQty(0.002);
    await expectSavedAmount(6_004_799_503_160_660, 0.002);
  });

  it("restocks a zero-value line without tenders", async () => {
    quoteBill({ price: 500, line_discount: 1500, refund_net_paise: 0 }, 0, 0);
    await selectQty(1);
    expect(screen.getByText("Restock only. No refund payment needed.")).toBeInTheDocument();
    await expectSavedAmount(0, 1);
  });

  it("warns when prior refund is unverifiable but the backend certifies zero-value restock", async () => {
    quoteBill({ refund_cap_unknown: true, refund_net_paise: 1200, refunded_paise: undefined, returned_qty: 1 }, 300, 1000);
    await selectQty(1);
    expect(screen.getByText(/Prior refund amount unavailable.*Owner review needed/)).toBeInTheDocument();
    await expectSavedAmount(0, 1);
  });

  it("does not round up an unrepresentable legacy quantity during zero-value restock", async () => {
    quoteBill({ refund_cap_unknown: true, refunded_paise: undefined, qty: 1.2345, unit_type: "kg" }, 0, 1000);
    const qty = await selectQty(1.235);
    expect(qty).toHaveValue(1.234);
    await expectSavedAmount(0, 1.234);
  });

  it.each([[300, 0], [0, 1]])("does not guess a cap without wire fields (discount %s, prior qty %s)", async (discount, returned_qty) => {
    quoteBill({ refund_net_paise: undefined, refunded_paise: undefined, returned_qty }, discount, 5000);
    await selectQty(1);
    expect(screen.getByText(/Refund amount unavailable.*owner to review/)).toBeInTheDocument();
    expect(screen.getByRole("button", { name: /save return/i })).toBeDisabled();
    fireEvent.keyDown(window, { key: "F9" });
    expect(ipc.createSalesReturn).not.toHaveBeenCalled();
  });

  it("labels the safe old-backend rate fallback and sends no unsupported exact amount", async () => {
    quoteBill({ price: 1000, line_discount: 1, refund_net_paise: undefined, refunded_paise: undefined }, 0, 2999);
    await selectQty(3);
    expect(screen.getByText("Legacy rate")).toBeInTheDocument();
    fireEvent.click(screen.getByRole("button", { name: /save return/i }));
    await waitFor(() => expect(ipc.createSalesReturn).toHaveBeenCalledWith(expect.objectContaining({
      lines: [{ sale_item_id: 11, qty: 3, refund_paise: 999 }],
      payment_modes: [{ mode: "cash", amount: 2997 }],
    }), expect.any(String)));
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
