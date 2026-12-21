import { QueryClient, QueryClientProvider } from "@tanstack/react-query";
import { act, fireEvent, render, screen, waitFor, within } from "@testing-library/react";
import { beforeEach, expect, it, vi } from "vitest";
import { type ReactNode } from "react";
import { useSecurity } from "../../src/lib/security/state";
import SalesPage from "../../src/pos/sales/SalesPage";
import ReturnPage from "../../src/pos/sales/ReturnPage";
import { StockReport } from "../../src/pos/salesReport/StockReport";
import { cartLineGross } from "../../src/pos/sales/cartMath";
import { refundQuote } from "../../src/pos/sales/refundable";
import { buildReceiptData, buildReturnReceiptData } from "../../src/pos/sales/printReceipt";
import type { SaleReturn } from "../../src/domain/types";
import type { SaleCartLine, SaleTotals, SaleWireLine, SnapshotSaleItem } from "../../src/pos/sales/rates";

vi.mock("@tauri-apps/api/event", () => ({ listen: vi.fn().mockResolvedValue(() => {}) }));

const pc = { id: 1, code: "pc", label: "Piece", dimension_class: "count", dimension: "count", base_code: "pc",
  factor_to_base: 1, quantity_precision: 0, is_active: true, is_sellable: true, is_purchase_packaging: false, is_preset: true, created_at: 0, updated_at: 0 };
const sqft = { ...pc, id: 2, code: "sqft", label: "Square foot", dimension_class: "area", dimension: "area", base_code: "sqft", quantity_precision: 3 };
const item = {
  id: 8, sku_code: "PLY-8", barcode: "0012345", name: "Plywood · 18 mm", brand: "Frontier",
  retail_price_paise: 10_001, cost_paise: 0, unit_code: "pc", unit_label: "Piece",
  sell_unit: "pc", sell_unit_id: 1, stock_unit_id: 2, stock_unit_code: "sqft", current_qty: 320,
  group_id: 3, variation_label: "18 mm", is_active: true, is_default_variation: false,
  measure: 31.125, whole_units_only: true, has_catalogue_rate: true,
  catalogue_rate_milli: 321_317, rate_source: "group",
};
const customer = { id: 22, name: "Lee", is_active: true, is_flagged: false };
const owner = { id: 1, name: "Owner", role: "owner" } as const;
const cashier = { id: 2, name: "Cashier", role: "cashier" } as const;
const invoke = globalThis.__tauriInvokeMock;
let missingPrice = false;
let serverTotal: number | undefined;
let returnSource: SaleTotals | null;
let pendingPreview: Promise<unknown> | null;

function view(node: ReactNode) {
  return render(<QueryClientProvider client={new QueryClient({ defaultOptions: { queries: { retry: false } } })}>{node}</QueryClientProvider>);
}

function counter(user = cashier as typeof owner | typeof cashier) {
  useSecurity.getState().setSession({ user, locked: false, pinRole: "real" });
  return view(<SalesPage user={user} />);
}

beforeEach(() => {
  window.location.hash = "#/sales/new";
  localStorage.clear();
  missingPrice = false;
  serverTotal = undefined;
  returnSource = null;
  pendingPreview = null;
  invoke.mockImplementation(async (command, args) => {
    const variant = missingPrice ? { ...item, has_catalogue_rate: false, catalogue_rate_milli: null, rate_source: null } : item;
    switch (command) {
      case "list_units": return [pc, sqft];
      case "list_items": {
        const filter = args?.filter as { query?: string; brand?: string };
        return filter.query?.toLowerCase().includes("frontier") ? [] : [variant];
      }
      case "get_item_group": return { id: 3, name: "Plywood", retail_rate_milli: item.catalogue_rate_milli, variations: [
        variant,
        { ...item, id: 9, variation_label: "12 mm", current_qty: 30 },
        { ...item, id: 10, variation_label: "9 mm", current_qty: 31.125, has_catalogue_rate: false, catalogue_rate_milli: null, rate_source: null },
      ] };
      case "lookup_item": return args?.barcode === item.barcode || args?.input === item.barcode || Object.values(args ?? {}).includes(item.barcode)
        ? { scope: "cashier", id: item.id, in_stock: 320 } : null;
      case "get_item": return variant;
      case "cmd_resolve_sale_line_rate": return {
        has_catalogue_rate: !missingPrice, catalogue_rate_milli: missingPrice ? null : 321_317,
        rate_milli_paise: args?.customer_id === customer.id ? 987_000 : missingPrice ? null : 321_317,
        rate_basis: "per_basis", rate_source: args?.customer_id === customer.id ? "counter_edit" : "group",
        reference_sale_item_id: args?.customer_id === customer.id ? 77 : null,
        basis_unit_id: 2, basis_unit_label: "Square foot", basis_unit_code: "sqft", measure: 31.125,
      };
      case "cmd_preview_cart_total": {
        if (pendingPreview) {
          const reply = pendingPreview;
          pendingPreview = null;
          return reply;
        }
        const l = (args!.lines as SaleWireLine[])[0];
        const pieces = l.unit_type === "sqft" ? l.qty / item.measure : l.qty;
        const milli = l.rate_milli_paise ?? (args?.customer_id === customer.id ? 987_000 : 321_317);
        const total = serverTotal ?? (milli === 0 ? 0 : l.explicit_rate ? 300 : 10_001);
        return {
          lines: [{ piece_qty: pieces, basis_qty: pieces * item.measure, rate_milli_paise: milli, rate_basis: l.rate_basis ?? "per_basis",
            line_value_paise: total, line_subtotal_paise: total, gross_paise: total, net_paise: total, unknown_cost: true }],
          cart_subtotal_paise: total, cart_total_paise: total, bill_discount_paise: 0,
        };
      }
      case "list_customers": return [customer];
      case "customer_outstanding": return { outstanding: 0 };
      case "cmd_create_sale": return 90;
      case "cmd_get_sale": return returnSource;
      case "cmd_create_sale_return": return 91;
      case "cmd_stock_report": return { by_location: [], by_group: [{
        group_id: 3, group: "Plywood", unit: "sqft", total_qty: 320, total_retail_value: 0, unknown_retail_items: 1,
        variations: [{ item_id: 8, name: "18 mm", sku_code: "PLY-8", unit: "sqft", total_qty: 320, total_retail_value: null }],
      }] };
      default: return command.startsWith("list_") || command === "cmd_list_formulas" ? [] : null;
    }
  });
});

async function pickGroup(term = "plywood") {
  const search = screen.getByRole("combobox", { name: "Scan or search products" });
  fireEvent.change(search, { target: { value: term } });
  const option = await screen.findByRole("option", { name: /choose variation/i });
  await waitFor(() => expect(option).toHaveAttribute("aria-selected", "true"));
  fireEvent.keyDown(search, { key: "Enter" });
  return screen.findByRole("dialog", { name: "Plywood" });
}

async function selectCustomer() {
  fireEvent.click(screen.getByRole("button", { name: "Change" }));
  fireEvent.change(screen.getByRole("combobox", { name: "Search customer" }), { target: { value: "lee" } });
  fireEvent.click(await screen.findByRole("option", { name: /lee/i }));
}

function editRate(value: string, name = /rate per sqft/i) {
  const input = screen.getByRole("textbox", { name });
  fireEvent.focus(input);
  fireEvent.change(input, { target: { value } });
  fireEvent.blur(input);
  return input;
}

const previewRequests = () => invoke.mock.calls.filter(([cmd]) => cmd === "cmd_preview_cart_total");

it("groups variations with one shared rate and refuses positive stock below one sheet", async () => {
  counter();
  const dialog = await pickGroup("frontier");
  expect(within(dialog).getAllByText(/shared price/i)).toHaveLength(1);
  expect(within(dialog).getByRole("button", { name: "12 mm" })).toBeDisabled();
  expect(within(dialog).getByRole("button", { name: "9 mm" })).toHaveAccessibleDescription(/Enter price/);
  const target = within(dialog).getByRole("button", { name: "18 mm" });
  await waitFor(() => expect(target).toHaveFocus());
  fireEvent.keyDown(target, { key: "ArrowDown" });
  expect(within(dialog).getByRole("button", { name: "9 mm" })).toHaveFocus();
});

it("shows the measured stock basis and available pieces in the selected cart line", async () => {
  const fallback = invoke.getMockImplementation()!;
  invoke.mockImplementation(async (command, args) => {
    if (command === "get_item_group") return {
      id: item.group_id, name: "Plywood", retail_rate_milli: item.catalogue_rate_milli,
      variations: [{ ...item, current_qty: 64, measure: 32 }],
    };
    const reply = await fallback(command, args);
    return command === "cmd_resolve_sale_line_rate" ? { ...reply as object, measure: 32 } : reply;
  });
  counter();
  const dialog = await pickGroup();
  const variant = within(dialog).getByRole("button", { name: "18 mm" });
  expect(variant).toHaveAccessibleDescription(/2 pc \(64 sqft\)/);
  fireEvent.click(variant);
  const row = await screen.findByRole("row", { name: /frontier · plywood/i });
  const stock = within(row).getByRole("cell", { name: /64 sqft.*2 pc/ });
  expect(stock).toHaveTextContent("64 sqft");
  expect(stock).toHaveTextContent("2 pc");
  expect(stock).not.toHaveTextContent("64 pc");
  fireEvent.change(within(row).getByLabelText("Quantity unit for line 1"), { target: { value: "sqft" } });
  expect(stock).toHaveTextContent(/64 sqft.*2 pc/);
});

it.each([
  { source: "picker", measure: 1.49, stock: 0.013, basis: 0.013, allowed: true },
  { source: "draft", measure: 1.49, stock: 0.013, basis: 0.013, allowed: true },
  { source: "draft", measure: 1.49, stock: 0.012, basis: 0.013, allowed: false },
  { source: "draft", measure: 1.5, stock: 0.014, basis: 0.014, allowed: true },
])("$source checks rounded stock for 0.009 of a $measure m cut with $stock m available", async ({ source, measure, stock, basis, allowed }) => {
  if (source === "draft") window.location.hash = "#/sales/new?restore=1";
  const metre = { ...sqft, code: "m", label: "Metre", base_code: "m", dimension: "length", dimension_class: "length" };
  const cut = { ...metre, id: 1, code: "cut", label: "Cut", factor_to_base: measure, is_preset: false };
  const line = { kind: "item", item_id: item.id, item_name: "Trim", qty: 0.008, price: 0,
    unit_type: cut.code, entered_unit_id: cut.id, line_discount: 0 };
  const trim = {
    ...item, name: "Trim", variation_label: "Narrow", unit_code: cut.code, unit_label: cut.label,
    sell_unit: cut.code, stock_unit_code: metre.code, current_qty: stock, measure, whole_units_only: false,
    catalogue_rate_milli: 1_000_000,
  };
  const fallback = invoke.getMockImplementation()!;
  invoke.mockImplementation(async (command, args) => {
    if (command === "list_units") return [cut, metre];
    if (command === "cmd_get_draft" && source === "draft") return { data_json: JSON.stringify({ kind: "final", lines: [line] }) };
    if (command === "get_item") return trim;
    if (command === "list_items") return [{ ...trim, name: "Trim · Narrow" }];
    if (command === "get_item_group") return { id: item.group_id, name: "Trim", variations: [trim] };
    if (command === "cmd_resolve_sale_line_rate") return {
      has_catalogue_rate: true, catalogue_rate_milli: 1_000_000, rate_milli_paise: 1_000_000,
      rate_basis: "per_basis", rate_source: "group", basis_unit_id: metre.id, basis_unit_code: metre.code,
      basis_unit_label: metre.label, measure,
    };
    if (command === "cmd_preview_cart_total") {
      const [{ qty }] = args!.lines as SaleWireLine[];
      const basisQty = qty === 0.008 ? 0.012 : basis;
      const total = basisQty * 1000;
      return {
        lines: [{ piece_qty: qty, basis_qty: basisQty, rate_milli_paise: 1_000_000, rate_basis: "per_basis",
          line_value_paise: total, line_subtotal_paise: total, gross_paise: total, net_paise: total, unknown_cost: true }],
        cart_subtotal_paise: total, cart_total_paise: total, bill_discount_paise: 0,
      };
    }
    return fallback(command, args);
  });
  counter();
  if (source === "picker") {
    const search = screen.getByRole("combobox", { name: "Scan or search products" });
    fireEvent.change(search, { target: { value: "trim" } });
    fireEvent.click(await screen.findByRole("option", { name: /choose variation/i }));
    const picker = await screen.findByRole("dialog", { name: "Trim" });
    const choice = within(picker).getByRole("button", { name: "Narrow" });
    expect(choice).toBeEnabled();
    expect(choice).toHaveAccessibleDescription(/0\.013 m/);
    fireEvent.click(choice);
  }
  const qty = await screen.findByRole("spinbutton", { name: /Qty of .*Trim/i });
  if (source === "picker") fireEvent.change(qty, { target: { value: "0.008" } });
  await waitFor(() => expect(previewRequests().at(-1)?.[1]?.lines).toMatchObject([{ qty: 0.008 }]));
  fireEvent.change(qty, { target: { value: "0.009" } });
  expect(qty).toHaveValue(0.009);
  const shortage = "Insufficient stock for this quantity.";
  if (allowed) {
    await waitFor(() => expect(previewRequests().at(-1)?.[1]?.lines).toMatchObject([
      { item_id: item.id, qty: 0.009, unit_type: cut.code, entered_unit_id: cut.id },
    ]));
    expect(screen.queryAllByText(shortage)).toHaveLength(0);
  } else {
    expect((await screen.findAllByText(shortage)).length).toBeGreaterThan(0);
    expect(screen.getByRole("button", { name: /^Save bill$/i })).toBeDisabled();
    expect(previewRequests().map(([, args]) => (args!.lines as SaleWireLine[])[0].qty)).not.toContain(0.009);
  }
});

it("returns focus to the product search on Escape without adding a variation", async () => {
  counter();
  const dialog = await pickGroup();
  const active = within(dialog).getByRole("button", { name: "18 mm" });
  expect(active).toHaveFocus();
  fireEvent.keyDown(active, { key: "Escape" });
  expect(dialog).not.toBeInTheDocument();
  expect(screen.getByRole("combobox", { name: "Scan or search products" })).toHaveFocus();
  expect(screen.getByText("Cart is empty")).toBeInTheDocument();
});

it("scan-and-Enter reads the exact full variation and the next scan adds one sheet in basis entry", async () => {
  counter();
  const search = screen.getByRole("combobox", { name: "Scan or search products" });
  const scan = () => {
    fireEvent.change(search, { target: { value: item.barcode } });
    fireEvent.keyDown(search, { key: "Enter" });
  };
  scan();
  const qty = await screen.findByRole("spinbutton", { name: /qty of frontier · plywood/i });
  expect(qty).toHaveValue(1);
  expect(invoke).toHaveBeenCalledWith("get_item", expect.objectContaining({ id: item.id }), undefined);
  fireEvent.change(screen.getByLabelText("Quantity unit for line 1"), { target: { value: "sqft" } });
  expect(qty).toHaveValue(31.125);
  scan();
  await waitFor(() => expect(qty).toHaveValue(62.25));
  fireEvent.change(qty, { target: { value: "63" } });
  expect(screen.getAllByText(/enter a whole number of pieces/i).length).toBeGreaterThan(0);
  expect(screen.getByRole("button", { name: /^Save bill$/i })).toBeDisabled();
});

it("shows authoritative preview and clears the customer's manual piece rate when switching to walk-in", async () => {
  counter();
  fireEvent.click(within(await pickGroup()).getByRole("button", { name: "18 mm" }));
  await waitFor(() => expect(screen.getByRole("textbox", { name: /rate per sqft/i })).toHaveValue("3.21317"));
  await selectCustomer();
  await waitFor(() => expect(screen.getByRole("textbox", { name: /rate per sqft/i })).toHaveValue("9.87"));
  expect(invoke).toHaveBeenCalledWith("cmd_resolve_sale_line_rate", expect.objectContaining({ item_id: 8, customer_id: 22 }), undefined);
  await waitFor(() => expect(previewRequests().at(-1)?.[1]).toMatchObject({ customer_id: 22, lines: [{ item_id: 8 }] }));
  expect(previewRequests().at(-1)?.[1]?.lines).not.toEqual([expect.objectContaining({ explicit_rate: true })]);
  fireEvent.change(screen.getByLabelText("Rate basis for line 1"), { target: { value: "per_piece" } });
  serverTotal = 401;
  const rate = editRate("1.00001", /rate per pc/i);
  await waitFor(() => expect(screen.getAllByText(/₹4\.01/)).not.toHaveLength(0));
  expect(screen.getByText(/≈ ₹0\.03213 \/ sqft/i)).toBeInTheDocument();
  expect(previewRequests().at(-1)?.[1]?.lines).toMatchObject([{ explicit_rate: true, rate_basis: "per_piece", rate_milli_paise: 100001 }]);
  expect(rate).toHaveValue("1.00001");
  editRate("1.000012", /rate per pc/i);
  expect(rate).toHaveValue("1.000012");
  expect(rate).toBeInvalid();
  serverTotal = undefined;
  const beforeChange = previewRequests().length;
  fireEvent.click(screen.getByRole("button", { name: "Change" }));
  await waitFor(() => expect(previewRequests().at(-1)?.[1]).toMatchObject({ customer_id: null }));
  await waitFor(() => expect(screen.getByRole("textbox", { name: /rate per sqft/i })).toHaveValue("3.21317"));
  expect(screen.getByLabelText("Rate basis for line 1")).toHaveValue("per_basis");
  expect(screen.queryByDisplayValue("1.000012")).not.toBeInTheDocument();
  for (const [, args] of previewRequests().slice(beforeChange)) {
    expect(args).toMatchObject({ customer_id: null, lines: [{ item_id: 8 }] });
    const [line] = args!.lines as SaleWireLine[];
    expect(line.explicit_rate).not.toBe(true);
    expect(line.rate_milli_paise).toBeUndefined();
    expect(line.rate_basis).toBeUndefined();
  }
  expect(screen.queryByRole("alert")).not.toBeInTheDocument();
});

it("does not apply a queued save to a different cart while preview is pending", async () => {
  counter();
  fireEvent.click(within(await pickGroup()).getByRole("button", { name: "18 mm" }));
  await waitFor(() => expect(screen.getAllByText(/₹100\.01/).length).toBeGreaterThan(0));
  fireEvent.click(screen.getByRole("button", { name: /^Cash$/i }));
  const qty = screen.getByRole("spinbutton", { name: /qty of frontier · plywood/i });
  let finish!: (response: object) => void;
  pendingPreview = new Promise((resolve) => { finish = resolve; });
  fireEvent.change(qty, { target: { value: "2" } });
  await waitFor(() => expect(previewRequests().at(-1)?.[1]?.lines).toMatchObject([{ qty: 2 }]));
  fireEvent.keyDown(document.body, { key: "F9" });
  fireEvent.change(qty, { target: { value: "3" } });
  const save = screen.getByRole("button", { name: /^Save bill$/i });
  await waitFor(() => expect(save).toBeEnabled());
  await act(async () => finish({ lines: [], cart_subtotal_paise: 9, cart_total_paise: 9, bill_discount_paise: 0 }));
  expect(invoke.mock.calls.some(([cmd]) => cmd === "cmd_create_sale")).toBe(false);
});

it.each([cashier, owner])("requires explicit price with missing catalogue and makes zero owner-only ($role)", async (user) => {
  missingPrice = true;
  counter(user);
  fireEvent.click(within(await pickGroup()).getByRole("button", { name: "18 mm" }));
  await selectCustomer();
  await screen.findByText(/Customer reference: ₹9\.87/i);
  const save = screen.getByRole("button", { name: /^Save bill$/i });
  expect(save).toBeDisabled();
  expect(previewRequests()).toHaveLength(0);
  editRate("0");
  if (user.role === "cashier") {
    expect(save).toBeDisabled();
    expect(screen.getAllByText("Enter a rate above ₹0.").length).toBeGreaterThan(0);
    editRate("0.00001");
  }
  await waitFor(() => expect(save).toBeEnabled());
  fireEvent.click(save);
  await waitFor(() => expect(invoke).toHaveBeenCalledWith("cmd_create_sale", expect.objectContaining({
    sale: expect.objectContaining({ lines: [expect.objectContaining({ explicit_rate: true, rate_milli_paise: user.role === "owner" ? 0 : 1 })] }),
  }), undefined));
});

it("prices once in the chosen mode and caps cumulative measured returns from stored net", () => {
  const line = { qty: 3, unit_type: "pc", sell_unit_code: "pc", basis_unit_code: "sqft", measure: 31.125, line_discount: 0,
    rate_milli_paise: 100_499, rate_basis: "per_piece" } as SaleCartLine;
  expect(cartLineGross(line)).toBe(301);
  expect(cartLineGross({ ...line, rate_basis: "per_basis" })).toBe(9384);
  const sold = { qty: 3, basis_qty: 93.375, returned_basis_qty: 31.125, refund_net_paise: 301, refunded_paise: 100 } as SnapshotSaleItem;
  expect(refundQuote(sold, 1, 25, undefined, 31.125)?.amount).toBe(100);
  expect(refundQuote(sold, 62.25, 25, undefined, 62.25)?.amount).toBe(201);
  expect(refundQuote(sold, 3, 25, undefined, 93.375)).toBeNull();
});

it("submits a return in the chosen basis unit with the cumulative stored refund cap", async () => {
  window.location.hash = "#/sales/return/new?preLink=7";
  useSecurity.getState().setSession({ user: owner, locked: false, pinRole: "real" });
  returnSource = {
    id: 7, no: "INV-7", status: "final", date: "2026-12-07", customer_id: 22, customer_name: "Lee",
    items: [{
      id: 17, kind: "item", item_id: item.id, display_name: "Plywood", qty: 3, returned_qty: 1,
      unit_type: "pc", entered_unit_id: 1, basis_unit_id: 2, basis_unit_code: "sqft", basis_unit_label: "Square foot",
      measure: 31.125, measure_unit_label: "Square foot / Piece", piece_qty: 3,
      basis_qty: 93.375, returned_basis_qty: 31.125, price: 9999,
      refund_net_paise: 301, refunded_paise: 100,
    } as SnapshotSaleItem],
    total: 301, bill_discount: 27, refund_total_paise: 100, net_total_paise: 201,
    paid_amount: 200,
  } as SaleTotals;
  view(<ReturnPage />);
  const unit = await screen.findByRole("combobox", { name: "Return unit for Plywood" });
  fireEvent.change(unit, { target: { value: "sqft" } });
  const qty = screen.getByRole("spinbutton", { name: "Return qty for Plywood" });
  fireEvent.change(qty, { target: { value: "62.25" } });
  const save = screen.getByRole("button", { name: /save return/i });
  await waitFor(() => expect(save).toBeEnabled());
  fireEvent.click(save);
  await waitFor(() => expect(invoke).toHaveBeenCalledWith("cmd_create_sale_return", expect.objectContaining({
    payload: expect.objectContaining({ lines: [expect.objectContaining({ sale_item_id: 17, entered_unit_id: 2, qty: 62.25, refund_line_paise: 201 })] }),
  }), undefined));
});

it("keeps the stored measured receipt amounts and separates refunds, net, and due", () => {
  const sold = {
    display_name: "Plywood", qty: 96, unit_type: "sqft", price: 9999, line_discount: 10,
    piece_qty: 3, basis_qty: 96, basis_unit_code: "sqft", basis_unit_label: "Square foot",
    measure: 32, measure_unit_label: "Square foot / Piece",
    rate_milli_paise: 100_499, rate_basis: "per_piece", gross_paise: 301, net_paise: 271,
  } as SnapshotSaleItem;
  const sale = { items: [sold], subtotal: 291, bill_discount: 20, total: 271, refund_total_paise: 90, net_total_paise: 181, effective_paid: 90 } as SaleTotals;
  const settings = { shopName: "Shop", receiptPrinter: null, receiptPaperSize: null, receiptHeader: null, receiptFooter: null, receiptTerms: null };
  const receipt = buildReceiptData(sale, settings);
  expect(receipt).toMatchObject({ total: "Rs.2.71", refund_total: "Rs.0.90", net_total: "Rs.1.81", due: "Rs.0.91",
    items: [{ qty: "3", unit: "pc (96 sqft)", unit_price: "Rs.1.00499/Piece", line_total: "Rs.2.71" }] });
  expect(buildReceiptData({ ...sale, items: [{ ...sold, price: 999_999 }] }, settings)).toEqual(receipt);
});

it("preserves the entire measured sell label on sale and return receipts", () => {
  const quantity = {
    qty: 6, unit_type: "m", piece_qty: 3, basis_qty: 6, basis_unit_code: "m",
    basis_unit_label: "Metre / stock", measure: 2, measure_unit_label: "Metre / stock / 2 m / bundle",
  };
  const sale = { items: [{
    ...quantity, display_name: "Tape", rate_milli_paise: 100_000, rate_basis: "per_piece", net_paise: 300,
  }], total: 300 } as SaleTotals;
  const ret = { lines: [{ ...quantity, item_name: "Tape", refund_paise: 50, refund_line_paise: 300 }],
    refund_total: 300, payment_modes: [] } as SaleReturn;
  const settings = { shopName: "Shop", receiptPrinter: null, receiptPaperSize: null, receiptHeader: null, receiptFooter: null, receiptTerms: null };
  expect(buildReceiptData(sale, settings).items[0]).toMatchObject({
    qty: "3", unit: "2 m / bundle (6 m)", unit_price: "Rs.1.00/2 m / bundle", line_total: "Rs.3.00",
  });
  expect(buildReturnReceiptData(ret, settings).items[0]).toMatchObject({
    qty: "3", unit: "2 m / bundle (6 m)", line_total: "Rs.3.00",
  });
});

it("drills into the stock group and shows unknown retail value, not zero", async () => {
  view(<StockReport />);
  fireEvent.click(await screen.findByRole("button", { name: "View variations for Plywood (sqft)" }));
  const dialog = screen.getByRole("dialog", { name: "Plywood" });
  expect(within(dialog).getByRole("link", { name: /18 mm.*unknown price/i })).toHaveTextContent("320 sqft");
});
