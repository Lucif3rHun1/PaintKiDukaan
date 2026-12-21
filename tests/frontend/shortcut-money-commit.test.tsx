// F9 / Ctrl+S must save the amount the cashier is still typing.
// MoneyInput keeps the typed text local and writes it through on blur only, so
// a shortcut that submitted without blurring saved the previous amount: the
// payment recorded ₹500 instead of the ₹200 on screen, the item saved ₹0.
import { beforeEach, describe, expect, it, vi } from "vitest";
import { freshWriteIntent } from "./write-intent-fixture";
import { fireEvent, render, screen, waitFor } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { QueryClient, QueryClientProvider } from "@tanstack/react-query";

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

import { PaymentForm } from "../../src/domain/customers/PaymentForm";
import { ItemForm } from "../../src/domain/items/ItemForm";
import type { Unit } from "../../src/domain/units/api";
import { useSecurity } from "../../src/lib/security/state";

const invoke = globalThis.__tauriInvokeMock;

/** Routes the Tauri commands by name and records every call. */
function installIpc(handlers: Record<string, unknown>) {
  const calls: { cmd: string; args: Record<string, unknown> }[] = [];
  invoke.mockImplementation(async (cmd: string, args: Record<string, unknown>) => {
    calls.push({ cmd, args });
    const handler = handlers[cmd];
    if (typeof handler === "function") return await (handler as (a: unknown) => unknown)(args);
    return handler ?? null;
  });
  return {
    calls,
    of: (cmd: string) => calls.filter((c) => c.cmd === cmd),
    last: (cmd: string) => calls.filter((c) => c.cmd === cmd).at(-1),
  };
}

function wrapper() {
  const qc = new QueryClient({ defaultOptions: { queries: { retry: false, gcTime: 0 } } });
  return ({ children }: { children: React.ReactNode }) => (
    <QueryClientProvider client={qc}>{children}</QueryClientProvider>
  );
}

const CUSTOMER = { id: 5, name: "ramesh" };

function renderPayment() {
  return render(<PaymentForm customer={CUSTOMER} onSaved={vi.fn()} onCancel={vi.fn()} />, {
    wrapper: wrapper(),
  });
}

const ITEM = {
  id: 11, sku_code: "AP-1", barcode: "", name: "apex white", brand: null, category: null,
  unit_code: "pcs", unit_label: "Pcs", unit: "pcs", units_per_pack: null,
  sell_unit: "pcs", sell_unit_id: 1, retail_price_paise: 0, cost_paise: 0,
  promo_price_paise: null, label_line1: null, label_line2: null,
  primary_location_id: 1, sub_location_id: null, position: null, min_stock: 1,
  barcode_format: null, is_active: true, current_qty: 0,
};
const piece: Unit = {
  id: 1, code: "pc", label: "Piece", dimension: "count", dimension_class: "count",
  base_code: "pc", factor_to_base: 1, quantity_precision: 0, is_sellable: true,
  is_purchase_packaging: false, is_preset: true, is_active: true, created_at: 0, updated_at: 0,
};
const units: Unit[] = [
  piece,
  { ...piece, id: 2, code: "m", label: "Metre", dimension: "length", dimension_class: "length", base_code: "m", quantity_precision: 3 },
  { ...piece, id: 3, code: "kg", label: "Kilogram", dimension: "mass", dimension_class: "mass", base_code: "kg", quantity_precision: 3 },
];

function renderItemForm() {
  return render(<ItemForm onSaved={vi.fn()} onCancel={vi.fn()} />, { wrapper: wrapper() });
}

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

describe("payment amount on the save shortcut", () => {
  let ipc: ReturnType<typeof installIpc>;

  beforeEach(() => {
    localStorage.clear();
    useSecurity.getState().setSession({
      user: { id: 1, name: "Owner", role: "owner" },
      locked: false,
      pinRole: "real",
    });
    ipc = installIpc({
      cmd_write_intent: freshWriteIntent("record_customer_payment"),
      customer_outstanding: { outstanding: 50000 },
      record_customer_payment: { outstanding: 30000 },
    });
  });

  it("saves the amount still being typed when F9 is pressed in the amount field", async () => {
    const user = userEvent.setup();
    renderPayment();
    const amount = await screen.findByLabelText(/Amount/);
    await typeAmount(user, amount, "200");

    fireEvent.keyDown(amount, { key: "F9" });

    await waitFor(() => expect(ipc.of("record_customer_payment")).toHaveLength(1));
    expect(ipc.last("record_customer_payment")?.args).toMatchObject({ args: { amount: 20000 } });
  });

  it("saves the amount still being typed when Ctrl+S is pressed in the amount field", async () => {
    const user = userEvent.setup();
    renderPayment();
    const amount = await screen.findByLabelText(/Amount/);
    await typeAmount(user, amount, "200");

    fireEvent.keyDown(amount, { key: "s", ctrlKey: true });

    await waitFor(() => expect(ipc.of("record_customer_payment")).toHaveLength(1));
    expect(ipc.last("record_customer_payment")?.args).toMatchObject({ args: { amount: 20000 } });
  });

  it("saves the same amount once Tab has committed the field", async () => {
    const user = userEvent.setup();
    renderPayment();
    const amount = await screen.findByLabelText(/Amount/);
    await typeAmount(user, amount, "200");
    await user.tab();

    fireEvent.keyDown(document.activeElement ?? window, { key: "F9" });

    await waitFor(() => expect(ipc.of("record_customer_payment")).toHaveLength(1));
    expect(ipc.last("record_customer_payment")?.args).toMatchObject({ args: { amount: 20000 } });
  });

  it("does not save while the amount field holds text the money input rejected", async () => {
    const user = userEvent.setup();
    renderPayment();
    const amount = await screen.findByLabelText(/Amount/);
    await typeAmount(user, amount, "12o0");

    fireEvent.keyDown(amount, { key: "F9" });

    expect(await screen.findByText("Enter a valid amount")).toBeInTheDocument();
    expect(ipc.of("record_customer_payment")).toHaveLength(0);
  });
});

describe("item price on the save shortcut", () => {
  let ipc: ReturnType<typeof installIpc>;

  beforeEach(() => {
    localStorage.clear();
    useSecurity.getState().setSession({
      user: { id: 1, name: "Owner", role: "owner" },
      locked: false,
      pinRole: "real",
    });
    ipc = installIpc({
      create_item: ITEM,
      update_item: ITEM,
      list_locations: [{ id: 1, name: "Shop", rack: null, zone: null, is_active: true, created_at: 0 }],
      list_sub_locations: [],
      list_brands: [],
      list_categories: [],
      list_units: units,
      list_items: [],
      preview_next_barcode: "AP-2",
      cmd_write_intent: freshWriteIntent("cmd_adjust_stock"),
      cmd_adjust_stock: null,
    });
  });

  async function fillName(user: ReturnType<typeof userEvent.setup>) {
    await user.type(await screen.findByLabelText(/Name/), "apex white");
    // The location list fills the primary location the form needs.
    await screen.findByDisplayValue("Shop");
  }

  it("saves the retail price still being typed when Ctrl+S is pressed in the price field", async () => {
    const user = userEvent.setup();
    renderItemForm();
    await fillName(user);
    const price = screen.getByLabelText(/Retail price/);
    await typeAmount(user, price, "2500");

    fireEvent.keyDown(price, { key: "s", ctrlKey: true });

    await waitFor(() => expect(ipc.of("create_item")).toHaveLength(1));
    expect(ipc.last("create_item")?.args).toMatchObject({ payload: { retail_price_paise: 250000 } });
  });

  it("saves the retail price still being typed when F9 is pressed in the price field", async () => {
    const user = userEvent.setup();
    renderItemForm();
    await fillName(user);
    const price = screen.getByLabelText(/Retail price/);
    await typeAmount(user, price, "2500");

    fireEvent.keyDown(price, { key: "F9" });

    await waitFor(() => expect(ipc.of("create_item")).toHaveLength(1));
    expect(ipc.last("create_item")?.args).toMatchObject({ payload: { retail_price_paise: 250000 } });
  });

  it("saves the committed price on F9 outside a field", async () => {
    const user = userEvent.setup();
    renderItemForm();
    await fillName(user);
    const price = screen.getByLabelText(/Retail price/);
    await typeAmount(user, price, "2500");
    // Tab leaves the field: the money input writes the price through.
    await user.tab();

    fireEvent.keyDown(document.body, { key: "F9" });

    await waitFor(() => expect(ipc.of("create_item")).toHaveLength(1));
    expect(ipc.last("create_item")?.args).toMatchObject({ payload: { retail_price_paise: 250000 } });
  });
});
