import { QueryClient, QueryClientProvider } from "@tanstack/react-query";
import { act, fireEvent, render, screen, waitFor } from "@testing-library/react";
import { beforeEach, describe, expect, it, vi } from "vitest";

import { HELD_BILLS_QUERY_KEY } from "../../lib/query/invalidateList";
import type { CartLine, Sale } from "../types";

const api = vi.hoisted(() => ({
  createSale: vi.fn(),
  parkSale: vi.fn(),
  deleteHeldBill: vi.fn(),
  getHeldBill: vi.fn(),
  getSale: vi.fn(),
  saveDraft: vi.fn(),
  getDraft: vi.fn(),
  deleteDraft: vi.fn(),
}));
const ipc = vi.hoisted(() => ({
  getCustomer: vi.fn(),
  editSale: vi.fn(),
  listFormulas: vi.fn(),
}));
const customerApi = vi.hoisted(() => ({
  listCustomers: vi.fn(),
  customerOutstanding: vi.fn(),
}));
const itemsApi = vi.hoisted(() => ({ listItems: vi.fn(), lookupItem: vi.fn(), createItem: vi.fn() }));

vi.mock("../api", () => api);
vi.mock("../../domain/ipc", () => ipc);
vi.mock("../../domain/customers/api", () => customerApi);
vi.mock("../../domain/items/api", () => itemsApi);
vi.mock("../../domain/units/api", () => ({ listSaleUnits: vi.fn().mockResolvedValue([]) }));
vi.mock("../../domain/locations/api", () => ({ listLocations: vi.fn().mockResolvedValue([]) }));
vi.mock("../../lib/hooks/useBarcodeScan", () => ({ useBarcodeScan: () => {} }));

import SalesPage from "./SalesPage";
import { saleBlockReason } from "./useSaleDraft";

const ramesh = {
  id: 5,
  name: "ramesh",
  phone: "9800000000",
  type_name: "Painter",
  is_active: true,
  is_flagged: false,
};

function renderPage(editSaleId?: number) {
  const queryClient = new QueryClient({ defaultOptions: { queries: { retry: false, gcTime: 0 } } });
  render(
    <QueryClientProvider client={queryClient}>
      <SalesPage user={{ id: 1, name: "Cashier", role: "cashier" }} editSaleId={editSaleId} />
    </QueryClientProvider>,
  );
  return queryClient;
}

const press = (key: string, target: Element | Document = document.body) => fireEvent.keyDown(target, { key });

/** F2, type, Enter: adds "Apex White" (₹500) to the cart. */
async function addItemByKeyboard() {
  press("F2");
  const scan = document.querySelector<HTMLInputElement>('[data-shortcut="scan"]')!;
  expect(document.activeElement).toBe(scan);
  fireEvent.change(scan, { target: { value: "apex" } });
  const option = await screen.findByRole("option", { name: /apex white/i });
  await waitFor(() => expect(option).toHaveAttribute("aria-selected", "true"));
  press("Enter", scan);
  // Enter first asks lookup_item for an exact barcode/SKU match (scan-and-Enter), then takes the highlighted row.
  expect(await screen.findByLabelText(/qty of/i)).toBeInTheDocument();
  // The pick lands after that async lookup, outside act: let its effects (the cart's dirty mark) run.
  await act(() => new Promise((r) => setTimeout(r, 0)));
}

/** F7 lands on the Cash tender; activating it fills the remainder and focuses its amount. */
function payCashByKeyboard() {
  press("F7");
  expect(document.activeElement).toHaveTextContent("Cash");
  // Enter on a focused button clicks it natively; jsdom needs the click itself.
  fireEvent.click(document.activeElement!);
  expect(document.activeElement?.closest("[data-payment-amount]")).not.toBeNull();
}

describe("SalesPage", () => {
  beforeEach(() => {
    window.location.hash = "#/sales/new";
    localStorage.clear();
    vi.clearAllMocks();
    api.getDraft.mockResolvedValue(null);
    api.saveDraft.mockResolvedValue(undefined);
    api.deleteDraft.mockResolvedValue(undefined);
    ipc.listFormulas.mockResolvedValue([]);
    ipc.getCustomer.mockResolvedValue(ramesh);
    customerApi.listCustomers.mockResolvedValue([ramesh]);
    customerApi.customerOutstanding.mockResolvedValue({ outstanding: 20000 });
    itemsApi.listItems.mockResolvedValue([
      {
        id: 11,
        sku_code: "AP-1",
        barcode: "",
        name: "apex white",
        brand: null,
        retail_price_paise: 50000,
        cost_paise: 40000,
        unit_code: "",
        unit_label: "",
        sell_unit: "pcs",
        current_qty: 3,
        min_stock: 5,
      },
    ]);
  });

  it("completes a sale with the keyboard only and keeps the counter open", async () => {
    api.createSale.mockResolvedValue(42);
    api.getSale.mockResolvedValue({ id: 42, no: "INV-0042", total: 50000, customer_name: "Ramesh" } as Sale);
    renderPage();

    await addItemByKeyboard();
    expect(screen.getByText("Low 3")).toBeInTheDocument();

    press("F3");
    const picker = await screen.findByRole("combobox", { name: "Search customer" });
    await waitFor(() => expect(document.activeElement).toBe(picker));
    fireEvent.change(picker, { target: { value: "ram" } });
    // Enter before the results arrive picks nothing (not Walk-in, not New customer).
    press("Enter", picker);
    expect(screen.getByRole("combobox", { name: "Search customer" })).toBe(picker);
    await screen.findByRole("option", { name: /ramesh/i });
    press("Enter", picker);
    expect(await screen.findByText("Ledger →")).toBeInTheDocument();
    // F3 on a chosen customer only focuses Change; the customer stays.
    press("F3");
    expect(document.activeElement).toHaveTextContent("Change");
    expect(screen.getByText("Ledger →")).toBeInTheDocument();

    payCashByKeyboard();

    press("F9");
    await waitFor(() => expect(api.createSale).toHaveBeenCalledTimes(1));
    expect(api.createSale.mock.calls[0][0]).toMatchObject({
      customer_id: 5,
      kind: "final",
      paid_amount: 50000,
      payment_modes: [{ mode: "cash", amount: 50000 }],
      lines: [expect.objectContaining({ item_id: 11, qty: 1, price: 50000 })],
    });
    expect(await screen.findByLabelText("Last saved")).toHaveTextContent("INV-0042");
    expect(screen.getByText("Cart is empty")).toBeInTheDocument();
    expect(window.location.hash).toBe("#/sales/new");
  });

  it("keeps the cart and shows the error beside Save when saving fails", async () => {
    api.createSale.mockRejectedValue(new Error("Not enough stock for Apex White"));
    renderPage();
    await addItemByKeyboard();
    payCashByKeyboard();

    press("F9");
    const alert = await screen.findByRole("alert");
    expect(alert).toHaveTextContent("Bill not saved");
    expect(alert).toHaveTextContent("Not enough stock for Apex White");
    expect(screen.getByLabelText(/qty of/i)).toBeInTheDocument();
    expect(screen.getByRole("button", { name: /save bill/i })).toBeEnabled();
  });

  it("holds the cart as a held bill and clears it for the next customer", async () => {
    api.parkSale.mockResolvedValue(9);
    const queryClient = renderPage();
    await addItemByKeyboard();

    queryClient.setQueryDefaults(HELD_BILLS_QUERY_KEY, { gcTime: Infinity });
    queryClient.setQueryData(HELD_BILLS_QUERY_KEY, []);
    fireEvent.click(screen.getByRole("button", { name: /^hold/i }));
    await waitFor(() => expect(api.parkSale).toHaveBeenCalledTimes(1));
    expect(api.parkSale.mock.calls[0][0]).toMatchObject({
      kind: "held",
      paid_amount: 0,
      payment_modes: [],
      lines: [expect.objectContaining({ item_id: 11, qty: 1, price: 50000 })],
    });
    expect(await screen.findByText("Cart is empty")).toBeInTheDocument();
    expect(api.createSale).not.toHaveBeenCalled();
    expect(queryClient.getQueryState(HELD_BILLS_QUERY_KEY)?.isInvalidated).toBe(true);
  });

  it("Esc asks first, and Discard deletes the saved draft", async () => {
    renderPage();
    await addItemByKeyboard();

    press("Escape");
    fireEvent.click(await screen.findByRole("button", { name: "Discard" }));
    await waitFor(() => expect(api.deleteDraft).toHaveBeenCalledWith("sale"));
    expect(window.location.hash).toBe("#/sales");
  });

  describe("editing an FBill", () => {
    beforeEach(() => {
      window.location.hash = "#/sales/edit/7";
      api.getSale.mockResolvedValue({
        id: 7,
        status: "fbill",
        customer_id: 5,
        bill_discount: 0,
        payment_modes: [{ mode: "cash", amount: 20000 }],
        items: [
          { kind: "item", item_id: 11, formula_id: null, display_name: "apex white", qty: 1, price: 50000, unit_type: "pcs", line_discount: 0, shade_note: null },
        ],
      } as unknown as Sale);
      ipc.editSale.mockResolvedValue(undefined);
    });

    it("keeps the part payment and leaves the counter's draft alone on Update", async () => {
      renderPage(7);
      await screen.findByLabelText(/qty of/i);
      expect(await screen.findByText("Ledger →")).toBeInTheDocument();

      press("F9");
      await waitFor(() => expect(ipc.editSale).toHaveBeenCalledTimes(1));
      expect(ipc.editSale.mock.calls[0][0]).toMatchObject({ sale_id: 7, customer_id: 5, paid_amount: 20000 });
      expect(api.saveDraft).not.toHaveBeenCalled();
      expect(api.deleteDraft).not.toHaveBeenCalledWith("sale");
    });

    it("offers no Save as Draft, and Discard leaves the counter's draft alone", async () => {
      renderPage(7);
      await screen.findByLabelText(/qty of/i);

      press("Escape");
      const discard = await screen.findByRole("button", { name: "Discard" });
      expect(screen.queryByRole("button", { name: "Save as Draft" })).not.toBeInTheDocument();
      fireEvent.click(discard);
      await waitFor(() => expect(window.location.hash).toBe("#/sales/7"));
      expect(api.deleteDraft).not.toHaveBeenCalledWith("sale");
    });
  });
});

describe("saleBlockReason", () => {
  const line = (over: Partial<CartLine> = {}): CartLine => ({
    kind: "item",
    item_id: 1,
    formula_id: null,
    qty: 1,
    price: 100,
    unit_type: "pcs",
    line_discount: 0,
    ...over,
  });
  const base = {
    kind: "final" as const,
    lines: [line()],
    total: 100,
    balance: 0,
    hasCustomer: false,
    flaggedUnacknowledged: false,
  };

  it.each([
    [{ lines: [] }, "Add at least one item"],
    [{ lines: [line({ qty: 0 })] }, "Add at least one item with qty above 0"],
    [{ kind: "fbill" as const, lines: [line({ price: 0 })], total: 0 }, "Every FBill line needs a rate above ₹0"],
    [{ total: 0 }, "The total must be above ₹0"],
    [{ flaggedUnacknowledged: true }, "Acknowledge the flagged customer to save"],
    [{ balance: 50 }, "Walk-in customers must pay in full"],
    [{ balance: 50, hasCustomer: true }, null],
    [{ kind: "quotation" as const, balance: 100 }, null],
  ])("%o → %s", (over, reason) => {
    expect(saleBlockReason({ ...base, ...over })).toBe(reason);
  });
});
