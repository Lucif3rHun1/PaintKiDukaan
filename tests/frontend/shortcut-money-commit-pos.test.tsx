// F9 / Ctrl+S must save the amounts the cashier is still typing.
// MoneyInput keeps the typed text local and writes it through on blur only, so
// a shortcut that submitted without blurring saved the previous amount: the
// bill kept the old tender, the old discount and the old rate.
import { beforeEach, describe, expect, it, vi } from "vitest";
import { freshWriteIntent } from "./write-intent-fixture";
import { act, fireEvent, render, screen, waitFor } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { QueryClient, QueryClientProvider } from "@tanstack/react-query";

vi.mock("../../src/lib/hooks/useBarcodeScan", () => ({
  useBarcodeScan: () => ({ scanHint: null }),
}));

vi.mock("../../src/lib/feedback/toast", () => ({
  toast: {
    success: vi.fn(),
    error: vi.fn(),
    warning: vi.fn(),
    info: vi.fn(),
    promise: (p: Promise<unknown>) => p,
    dismiss: vi.fn(),
  },
  useToasts: () => [],
}));

import SalesPage from "../../src/pos/sales/SalesPage";
import ReturnPage from "../../src/pos/sales/ReturnPage";
import type { Unit } from "../../src/domain/units/api";
import { HELD_BILLS_QUERY_KEY } from "../../src/lib/query/invalidateList";
import { useSecurity } from "../../src/lib/security/state";
import type { SaleWireLine } from "../../src/pos/sales/rates";

const invoke = globalThis.__tauriInvokeMock;
const units: Unit[] = [{
  id: 1, code: "pc", label: "Piece", dimension: "count", dimension_class: "count",
  base_code: "pc", factor_to_base: 1, quantity_precision: 0, is_sellable: true,
  is_purchase_packaging: false, is_active: true, is_preset: true, created_at: 0, updated_at: 0,
}];

/** Routes the Tauri commands by name and records every call. */
function installIpc(handlers: Record<string, unknown>) {
  const calls: { cmd: string; args: Record<string, unknown> }[] = [];
  invoke.mockImplementation(async (cmd: string, args: Record<string, unknown>) => {
    calls.push({ cmd, args });
    const handler = handlers[cmd];
    if (typeof handler === "function") return await (handler as (a: unknown) => unknown)(args);
    if (cmd === "cmd_resolve_sale_line_rate") return {
      has_catalogue_rate: true, rate_milli_paise: 50_000_000, rate_basis: "per_basis",
      basis_unit_id: 1, basis_unit_code: "pcs", measure: null,
    };
    if (cmd === "cmd_preview_cart_total") {
      const lines = (args.lines as SaleWireLine[]).map((l) => {
        const rate = l.rate_milli_paise ?? l.price * 1000;
        const gross = Math.round(l.qty * rate / 1000);
        return { rate_milli_paise: rate, line_value_paise: gross, line_subtotal_paise: Math.max(0, gross - l.line_discount) };
      });
      const subtotal = lines.reduce((sum, line) => sum + line.line_subtotal_paise, 0);
      return { lines, cart_subtotal_paise: subtotal, cart_total_paise: subtotal - Number(args.bill_discount) };
    }
    return handler ?? null;
  });
  return {
    calls,
    of: (cmd: string) => calls.filter((c) => c.cmd === cmd),
    last: (cmd: string) => calls.filter((c) => c.cmd === cmd).at(-1),
  };
}

function wrapper(qc = new QueryClient({ defaultOptions: { queries: { retry: false, gcTime: 0 } } })) {
  return ({ children }: { children: React.ReactNode }) => (
    <QueryClientProvider client={qc}>{children}</QueryClientProvider>
  );
}

const ITEM = {
  id: 11, sku_code: "AP-1", barcode: "", name: "apex white", brand: null,
  retail_price_paise: 50000, cost_paise: 40000, unit_code: "", unit_label: "",
  sell_unit: "pcs", current_qty: 3, min_stock: 5,
};
const CUSTOMER = {
  id: 5, name: "ramesh", phone: "9800000000", type_name: "Painter",
  is_active: true, is_flagged: false,
};
/** A final bill of two tins at ₹500, less ₹5 a tin: ₹995 to refund. */
const BILL = {
  id: 7, no: "INV-0007", customer_id: 5, customer_name: "Sharma Hardware",
  date: "2026-08-01", status: "final", subtotal: 200000, bill_discount: 0,
  total: 198000, paid_amount: 50000, payment_modes: [{ mode: "cash", amount: 50000 }],
  effective_paid: 50000, validity_days: null, converted_from_id: null, user_id: 1,
  created_at: 0,
  items: [
    {
      id: 11, kind: "item", item_id: 101, formula_id: null, display_name: "Tractor Emulsion",
      sku_code: null, qty: 2, price: 50000, unit_type: "pcs", line_discount: 500,
      shade_note: null, line_order: 0, returned_qty: 0,
      refund_net_paise: 99500, refunded_paise: 0,
    },
  ],
};

/** Type an amount the way a cashier does: clear the field, then type it. */
async function typeAmount(
  user: ReturnType<typeof userEvent.setup>,
  field: HTMLElement,
  text: string,
) {
  await user.click(field);
  await user.clear(field);
  await user.type(field, text);
}

function renderSales() {
  window.location.hash = "#/sales/new?customer=5";
  return render(<SalesPage user={{ id: 1, name: "Owner", role: "owner" }} />, { wrapper: wrapper() });
}

function renderReturn() {
  window.location.hash = "#/sales/return/new?preLink=7";
  return render(<ReturnPage />, { wrapper: wrapper() });
}

/** Scans the item into the cart and waits for its row. */
async function addItemToCart() {
  fireEvent.keyDown(document.body, { key: "F2" });
  const scan = document.querySelector<HTMLInputElement>('[data-shortcut="scan"]')!;
  fireEvent.change(scan, { target: { value: "apex" } });
  fireEvent.click(await screen.findByRole("option", { name: /apex white/i }));
  await screen.findByLabelText(/qty of/i);
  await waitFor(() => expect(screen.queryByLabelText("Loading total")).not.toBeInTheDocument());
}

/** The cashier picks the cash tender: that creates the split for the total. */
function pickCashTender() {
  fireEvent.keyDown(document.body, { key: "F7" });
  fireEvent.click(document.activeElement!);
}

function tenderInput(): HTMLInputElement {
  return document.querySelector<HTMLInputElement>("[data-payment-amount] input")!;
}

function cartRateInput(): HTMLInputElement {
  const row = screen.getByRole("row", { name: /apex white/i });
  return row.querySelector<HTMLInputElement>('input[type="text"][inputmode="decimal"]')!;
}

function billDiscountInput(): HTMLInputElement {
  const label = screen.getByText("Bill discount");
  return (label.nextElementSibling as HTMLElement).querySelector("input")!;
}

describe("sale amounts on the save shortcut", () => {
  let ipc: ReturnType<typeof installIpc>;

  beforeEach(() => {
    localStorage.clear();
    useSecurity.getState().setSession({
      user: { id: 1, name: "Owner", role: "owner" },
      locked: false,
      pinRole: "real",
    });
    ipc = installIpc({
      cmd_create_sale: 42,
      cmd_get_sale: { id: 42, no: "INV-0042", total: 45000, customer_name: "ramesh" },
      cmd_get_draft: null,
      cmd_save_draft: { id: 1, user_id: 1, form_type: "sale", data_json: "{}", created_at: 0, updated_at: 0 },
      cmd_delete_draft: null,
      list_items: [ITEM],
      lookup_item: null,
      list_units: units,
      list_locations: [],
      cmd_list_formulas: [],
      list_customers: [CUSTOMER],
      customer_outstanding: { outstanding: 0 },
      get_customer: CUSTOMER,
    });
  });

  it("saves the tender still being typed when F9 is pressed in the tender field", async () => {
    const user = userEvent.setup();
    renderSales();
    await addItemToCart();
    pickCashTender();
    const amount = tenderInput();
    await typeAmount(user, amount, "200");

    fireEvent.keyDown(amount, { key: "F9" });

    await waitFor(() => expect(ipc.of("cmd_create_sale")).toHaveLength(1));
    const sale = ipc.last("cmd_create_sale")?.args.sale as {
      paid_amount: number;
      payment_modes: { mode: string; amount: number }[];
    };
    expect(sale.paid_amount).toBe(20000);
    expect(sale.payment_modes).toEqual([{ mode: "cash", amount: 20000 }]);
  });

  it("saves the bill discount still being typed when F9 is pressed in the discount field", async () => {
    const user = userEvent.setup();
    renderSales();
    await addItemToCart();
    pickCashTender();
    const discount = billDiscountInput();
    await typeAmount(user, discount, "50");

    fireEvent.keyDown(discount, { key: "F9" });

    await waitFor(() => expect(ipc.of("cmd_create_sale")).toHaveLength(1));
    const sale = ipc.last("cmd_create_sale")?.args.sale as {
      bill_discount: number;
      paid_amount: number;
    };
    expect(sale.bill_discount).toBe(5000);
    // The tender that tracks the total follows it down to the discounted total.
    expect(sale.paid_amount).toBe(45000);
  });

  it("saves the cart rate still being typed when F9 is pressed in the rate field", async () => {
    const user = userEvent.setup();
    renderSales();
    await addItemToCart();
    pickCashTender();
    const rate = cartRateInput();
    await typeAmount(user, rate, "450");

    fireEvent.keyDown(rate, { key: "F9" });

    await waitFor(() => expect(ipc.of("cmd_create_sale")).toHaveLength(1));
    const sale = ipc.last("cmd_create_sale")?.args.sale as {
      lines: { price: number }[];
      paid_amount: number;
    };
    expect(sale.lines[0].price).toBe(45000);
    expect(sale.paid_amount).toBe(45000);
  });

  it("saves the tender still being typed when Ctrl+S is pressed in the tender field", async () => {
    const user = userEvent.setup();
    renderSales();
    await addItemToCart();
    pickCashTender();
    const amount = tenderInput();
    await typeAmount(user, amount, "200");

    fireEvent.keyDown(amount, { key: "s", ctrlKey: true });

    await waitFor(() => expect(ipc.of("cmd_create_sale")).toHaveLength(1));
    const sale = ipc.last("cmd_create_sale")?.args.sale as { paid_amount: number };
    expect(sale.paid_amount).toBe(20000);
  });

  it("saves the same tender once Tab has committed the field", async () => {
    const user = userEvent.setup();
    renderSales();
    await addItemToCart();
    pickCashTender();
    const amount = tenderInput();
    await typeAmount(user, amount, "200");
    await user.tab();

    fireEvent.keyDown(document.activeElement ?? window, { key: "F9" });

    await waitFor(() => expect(ipc.of("cmd_create_sale")).toHaveLength(1));
    const sale = ipc.last("cmd_create_sale")?.args.sale as { paid_amount: number };
    expect(sale.paid_amount).toBe(20000);
  });
});

describe("resuming a held bill", () => {
  const held = { id: 7, no: "HB-0007", customer_id: null, bill_discount: 1000, lines: BILL.items };
  let convert: ReturnType<typeof vi.fn>;
  let ipc: ReturnType<typeof installIpc>;
  let client: QueryClient;

  beforeEach(() => {
    localStorage.clear();
    window.location.hash = "#/sales/held/7";
    client = new QueryClient({ defaultOptions: { queries: { retry: false } } });
    client.setQueryData(HELD_BILLS_QUERY_KEY, [held]);
    convert = vi.fn().mockResolvedValue(42);
    ipc = installIpc({
      cmd_get_held_bill: held,
      cmd_write_intent: freshWriteIntent("cmd_convert_held_to_final"),
      cmd_convert_held_to_final: convert,
      cmd_get_sale: { id: 42, no: "INV-0042", total: 144500 },
      list_items: [],
      list_customers: [CUSTOMER],
      customer_outstanding: { outstanding: 0 },
      list_units: units,
      list_locations: [],
      cmd_list_formulas: [],
    });
  });

  function renderHeld(role: "owner" | "cashier" = "cashier") {
    const user = { id: 1, name: "Operator", role };
    useSecurity.getState().setSession({ user, locked: false, pinRole: "real" });
    return render(<SalesPage user={user} heldId={7} />, { wrapper: wrapper(client) });
  }

  function expectNoOtherWrites() {
    for (const cmd of ["cmd_create_sale", "cmd_park_sale", "cmd_delete_held_bill"]) {
      expect(ipc.of(cmd)).toHaveLength(0);
    }
  }

  it("sends the edited quantity, customer, discount and tender in one conversion", async () => {
    const user = userEvent.setup();
    renderHeld("owner");
    const qty = await screen.findByRole("spinbutton", { name: "Qty of Tractor Emulsion" });
    fireEvent.change(qty, { target: { value: "3" } });
    await user.click(screen.getByRole("button", { name: "Change" }));
    const picker = screen.getByRole("combobox", { name: "Search customer" });
    await user.type(picker, "ram");
    await user.click(await screen.findByRole("option", { name: /ramesh/i }));
    pickCashTender();
    const discount = billDiscountInput();
    await typeAmount(user, discount, "50");

    fireEvent.keyDown(discount, { key: "F9" });

    expect(await screen.findByLabelText("Last saved")).toHaveTextContent("INV-0042");
    expect(ipc.of("cmd_convert_held_to_final")).toHaveLength(1);
    expect(ipc.last("cmd_convert_held_to_final")?.args).toMatchObject({
      req: {
        held_id: 7,
        sale: {
          kind: "final", customer_id: 5, bill_discount: 5000, paid_amount: 144500,
          payment_modes: [{ mode: "cash", amount: 144500 }],
          lines: [expect.objectContaining({ item_id: 101, qty: 3, price: 50000, line_discount: 500 })],
        },
      },
    });
    expectNoOtherWrites();
    expect(client.getQueryState(HELD_BILLS_QUERY_KEY)?.isInvalidated).toBe(true);
    expect(window.location.hash).toBe("#/sales/new");
  });

  it("keeps the edited cart dirty and the held source untouched after rejection", async () => {
    convert.mockRejectedValueOnce(new Error("Not enough stock"));
    renderHeld();
    const qty = await screen.findByRole("spinbutton", { name: "Qty of Tractor Emulsion" });
    fireEvent.change(qty, { target: { value: "4" } });
    pickCashTender();
    const save = screen.getByRole("button", { name: /save bill/i });
    await waitFor(() => expect(save).toBeEnabled());
    fireEvent.click(save);

    expect(await screen.findByRole("alert")).toHaveTextContent("Not enough stock");
    expect(qty).toHaveValue(4);
    expect(save).toBeEnabled();
    expect(window.location.hash).toBe("#/sales/held/7");
    expect(client.getQueryData(HELD_BILLS_QUERY_KEY)).toEqual([held]);
    expect(client.getQueryState(HELD_BILLS_QUERY_KEY)?.isInvalidated).toBe(false);
    expectNoOtherWrites();

    fireEvent.keyDown(document.body, { key: "Escape" });
    expect(await screen.findByRole("button", { name: "Discard" })).toBeInTheDocument();
    expect(screen.queryByRole("button", { name: "Save as Draft" })).not.toBeInTheDocument();
  });

  it("blocks alternate kinds, reholding and duplicate saves before the first render", async () => {
    let finish!: (id: number) => void;
    convert.mockReturnValue(new Promise<number>((resolve) => { finish = resolve; }));
    renderHeld();
    await screen.findByRole("spinbutton", { name: "Qty of Tractor Emulsion" });
    expect(screen.getByText(/you can’t hold it again or change the bill type/i)).toBeInTheDocument();
    expect(screen.queryByRole("tablist", { name: "Sale type" })).not.toBeInTheDocument();
    expect(screen.queryByRole("button", { name: "Hold" })).not.toBeInTheDocument();
    pickCashTender();
    const save = screen.getByRole("button", { name: /save bill/i });
    const print = screen.getByRole("button", { name: /save & print/i });
    await waitFor(() => expect(save).toBeEnabled());
    act(() => {
      fireEvent.click(save);
      expect(print).toBeEnabled();
      fireEvent.click(print);
    });
    fireEvent.keyDown(document.body, { key: "F9" });
    fireEvent.keyDown(document.body, { key: "s", ctrlKey: true });
    await waitFor(() => expect(ipc.of("cmd_convert_held_to_final")).toHaveLength(1));
    const target = { command: "cmd_convert_held_to_final", target_id: 7 };
    expect(ipc.of("cmd_write_intent").map(call => call.args)).toEqual([
      { ...target, action: "claim", _cid: expect.any(String) },
    ]);
    expect(ipc.last("cmd_convert_held_to_final")?.args).toMatchObject({
      request_id: expect.any(String),
      req: { held_id: 7, sale: { kind: "final" } },
    });
    const request_id = ipc.last("cmd_convert_held_to_final")!.args.request_id;
    expectNoOtherWrites();
    await act(async () => finish(42));
    expect(await screen.findByLabelText("Last saved")).toHaveTextContent("INV-0042");
    expect(ipc.of("cmd_convert_held_to_final")).toHaveLength(1);
    expect(ipc.of("cmd_write_intent").map(call => call.args)).toEqual([
      { ...target, action: "claim", _cid: expect.any(String) },
      { ...target, action: "ack", request_id, _cid: expect.any(String) },
    ]);
    expectNoOtherWrites();
  });
});

describe("return amounts on the save shortcut", () => {
  let ipc: ReturnType<typeof installIpc>;

  beforeEach(() => {
    localStorage.clear();
    useSecurity.getState().setSession({
      user: { id: 1, name: "Owner", role: "owner" },
      locked: false,
      pinRole: "real",
    });
    ipc = installIpc({
      cmd_get_sale: BILL,
      cmd_list_sales_paged: { rows: [], total: 0 },
      cmd_create_sale_return: 42,
      cmd_get_draft: null,
      cmd_save_draft: { id: 1, user_id: 1, form_type: "return", data_json: "{}", created_at: 0, updated_at: 0 },
      cmd_delete_draft: null,
      list_items: [],
      list_locations: [],
      list_units: units,
      cmd_list_formulas: [],
      list_customers: [],
    });
  });

  async function returnTwoTins() {
    renderReturn();
    const qty = await screen.findByLabelText(/Return qty for Tractor Emulsion/);
    fireEvent.change(qty, { target: { value: "2" } });
  }

  it("saves the refund rate still being typed when F9 is pressed in the rate field", async () => {
    const user = userEvent.setup();
    await returnTwoTins();
    const row = screen.getByRole("row", { name: /Tractor Emulsion/i });
    const rate = row.querySelector<HTMLInputElement>('input[type="text"][inputmode="decimal"]')!;
    await typeAmount(user, rate, "200");

    fireEvent.keyDown(rate, { key: "F9" });

    await waitFor(() => expect(ipc.of("cmd_create_sale_return")).toHaveLength(1));
    const payload = ipc.last("cmd_create_sale_return")?.args.payload as {
      lines: { qty: number; refund_paise: number }[];
    };
    expect(payload.lines).toEqual([{ sale_item_id: 11, qty: 2, refund_paise: 20000, refund_line_paise: 40000 }]);
  });

  it("keeps the typed tender and blocks the save when the tenders no longer cover the refund", async () => {
    const user = userEvent.setup();
    await returnTwoTins();
    fireEvent.keyDown(document.body, { key: "F7" });
    const amount = tenderInput();
    await typeAmount(user, amount, "300");

    fireEvent.keyDown(amount, { key: "F9" });

    // The tender that was typed is committed, and the return is blocked: the
    // tenders no longer add up to the refund. That is the cashier's call.
    await waitFor(() => expect(screen.getByText(/not assigned to a tender/i)).toBeInTheDocument());
    expect(amount).toHaveValue("300.00");
    expect(ipc.of("cmd_create_sale_return")).toHaveLength(0);
  });

  it("follows the tender with the refund when the rate changes after the tender was set", async () => {
    const user = userEvent.setup();
    await returnTwoTins();
    // The cashier drops the Dues tender: the cash one covers the whole refund.
    await user.click(screen.getAllByRole("button", { name: "Remove payment" })[1]);
    const row = screen.getByRole("row", { name: /Tractor Emulsion/i });
    const rate = row.querySelector<HTMLInputElement>('input[type="text"][inputmode="decimal"]')!;
    await typeAmount(user, rate, "200");

    fireEvent.keyDown(rate, { key: "F9" });

    await waitFor(() => expect(ipc.of("cmd_create_sale_return")).toHaveLength(1));
    const payload = ipc.last("cmd_create_sale_return")?.args.payload as {
      lines: { refund_paise: number }[];
      payment_modes: { mode: string; amount: number }[];
    };
    expect(payload.lines[0].refund_paise).toBe(20000);
    // The tender that covered the refund follows it down to the new refund.
    expect(payload.payment_modes).toEqual([{ mode: "cash", amount: 40000 }]);
  });
});
