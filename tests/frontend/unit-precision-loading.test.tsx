import { QueryClient, QueryClientProvider } from "@tanstack/react-query";
import { act, fireEvent, render, screen, waitFor } from "@testing-library/react";
import type { ReactNode } from "react";
import { beforeEach, expect, it, vi } from "vitest";

import type { Unit } from "../../src/domain/units/api";
import { useSecurity } from "../../src/lib/security/state";
import InwardPage from "../../src/pos/purchases/InwardPage";
import ReturnPage from "../../src/pos/sales/ReturnPage";
import SalesPage from "../../src/pos/sales/SalesPage";

vi.mock("@tauri-apps/api/event", () => ({ listen: vi.fn().mockResolvedValue(() => {}) }));

const COUNT: Unit = {
  id: 1, code: "pc", label: "Piece", dimension: "count", dimension_class: "count",
  base_code: "pc", factor_to_base: 1, quantity_precision: 0, is_active: true,
  is_sellable: true, is_purchase_packaging: false, is_preset: true, created_at: 0, updated_at: 0,
};
const METRE: Unit = {
  ...COUNT, id: 2, code: "m", label: "Metre", dimension: "length", dimension_class: "length",
  base_code: "m", quantity_precision: 3,
};
const registry = [COUNT, METRE];
const item = {
  id: 11, sku_code: "T-11", barcode: null, name: "Tape", brand: null,
  retail_price_paise: 1000, cost_paise: 800, unit_code: "m", unit_label: "Metre",
  sell_unit: "m", current_qty: 10,
};
const line = {
  kind: "item", item_id: item.id, formula_id: null, item_name: item.name, display_name: item.name,
  unit_type: "m", qty: 2.375, price: 1000, line_discount: 0,
};
const owner = { id: 1, name: "Owner", role: "owner" } as const;
const loading = "Loading unit precision…";
const invoke = globalThis.__tauriInvokeMock;

function wrapper() {
  const client = new QueryClient({ defaultOptions: { queries: { retry: false, gcTime: 0 } } });
  return ({ children }: { children: ReactNode }) => (
    <QueryClientProvider client={client}>{children}</QueryClientProvider>
  );
}

function installIpc(overrides: Record<string, unknown> = {}) {
  let resolveUnits: (units: Unit[]) => void = () => {};
  const pending = new Promise<Unit[]>((resolve) => { resolveUnits = resolve; });
  invoke.mockImplementation(async (cmd: string, args: Record<string, unknown>) => {
    if (cmd in overrides) {
      const result = overrides[cmd];
      return typeof result === "function" ? result() : result;
    }
    if (cmd === "list_units") return args.include_inactive ? pending : registry;
    if (cmd === "list_locations") return [{ id: 1, name: "Shop", is_active: true }];
    if (cmd === "cmd_list_inward_vendors") return [];
    if (cmd.startsWith("list_") || cmd === "get_item_packaging") return [];
    return null;
  });
  return (units = registry) => act(() => { resolveUnits(units); });
}

beforeEach(() => {
  localStorage.clear();
  window.location.hash = "";
  useSecurity.getState().setSession({ user: owner, locked: false, pinRole: "real" });
});

const receiptLine = { itemId: item.id, groupId: 7, rowId: "r11", name: "Tape", qty: 2.375, mode: "pieces" };
const receiptGroup = {
  id: 7, name: "Tape", is_active: true, price_basis: "metre", whole_units_only: false, axes: [],
  sell_unit_id: 2, stock_unit_id: 2, variations: [{ ...item, is_active: true, measure: 1 }],
};
const receiptDraft = (data: object) => ({ data_json: JSON.stringify({ kind: "opening", draftLines: [], ...data }) });

it("preserves a restored sale quantity and blocks Save and Hold until its unit is known", async () => {
  window.location.hash = "#/sales/new?restore=1";
  const loadUnits = installIpc({
    cmd_get_draft: { data_json: JSON.stringify({ lines: [line], splits: [{ mode: "cash", amount: 2375 }] }) },
    get_item: { ...item, is_active: true, group_id: 7, sell_unit_id: 2, stock_unit_id: 2,
      stock_unit_code: "m", variation_label: "", is_default_variation: true, measure: null,
      whole_units_only: false, has_catalogue_rate: true, catalogue_rate_milli: 1_000_000, rate_source: "variation" },
    cmd_resolve_sale_line_rate: { has_catalogue_rate: true, rate_milli_paise: 1_000_000, rate_basis: "per_basis", basis_unit_id: 2, basis_unit_code: "m", measure: null },
    cmd_preview_cart_total: {
      lines: [{ line_value_paise: 2375, line_subtotal_paise: 2375, rate_milli_paise: 1_000_000 }],
      cart_subtotal_paise: 2375, cart_total_paise: 2375,
    },
  });
  render(<SalesPage user={owner} />, { wrapper: wrapper() });

  const qty = await screen.findByRole("spinbutton", { name: "Qty of Tape" });
  const save = screen.getByRole("button", { name: /^Save bill$/i });
  const hold = screen.getByRole("button", { name: /^Hold$/i });
  expect(qty).toHaveValue(2.375);
  expect(qty).toBeDisabled();
  expect(save).toBeDisabled();
  expect(hold).toBeDisabled();
  expect(screen.getByRole("status")).toHaveTextContent(loading);
  fireEvent.keyDown(document.body, { key: "F9" });
  fireEvent.click(hold);
  expect(invoke.mock.calls.map(([cmd]) => cmd)).not.toContain("cmd_create_sale");
  expect(invoke.mock.calls.map(([cmd]) => cmd)).not.toContain("cmd_park_sale");

  loadUnits();
  await waitFor(() => expect(save).toBeEnabled());
  expect(hold).toBeEnabled();
  expect(qty).toBeEnabled();
  expect(qty).toHaveValue(2.375);
  expect(qty).toHaveAttribute("step", "0.001");
});

it("blocks inward commit during loading without losing the fractional entry", async () => {
  window.location.hash = "#/inward/new?restore=1";
  const loadUnits = installIpc({ cmd_get_draft: receiptDraft({ entry: receiptLine }), get_item_group: receiptGroup });
  render(<InwardPage />, { wrapper: wrapper() });
  const qty = await screen.findByRole("spinbutton", { name: "Quantity" });
  const add = screen.getByRole("button", { name: "Add to inward" });
  expect(screen.getByText(loading)).toBeInTheDocument();
  expect(qty).toHaveValue(2.375);
  expect(qty).toBeDisabled();
  expect(add).toBeDisabled();

  loadUnits();
  await waitFor(() => expect(add).toBeEnabled());
  expect(qty).toHaveValue(2.375);
  fireEvent.click(add);
  expect(screen.getByRole("row", { name: /Tape.*2\.375/ })).toBeInTheDocument();
});

it.each([[1, "Quantity must be a whole number."], [99, "Unit precision unavailable for this variation."]])(
  "keeps fractional input and rejects it for unit id %s after loading",
  async (id, message) => {
    window.location.hash = "#/inward/new?restore=1";
    const loadUnits = installIpc({
      cmd_get_draft: receiptDraft({ entry: receiptLine }),
      get_item_group: { ...receiptGroup, stock_unit_id: id, sell_unit_id: id },
    });
    render(<InwardPage />, { wrapper: wrapper() });
    const qty = await screen.findByRole("spinbutton", { name: "Quantity" });
    expect(qty).toHaveValue(2.375);

    loadUnits();
    expect(await screen.findByText(String(message))).toBeInTheDocument();
    expect(qty).toHaveValue(2.375);
    expect(screen.getByRole("button", { name: "Add to inward" })).toBeDisabled();
    if (id === 1) {
      fireEvent.change(qty, { target: { value: "3" } });
      expect(screen.getByRole("button", { name: "Add to inward" })).toBeEnabled();
    }
  },
);

it("blocks inward Save on a restored line until the registry loads", async () => {
  window.location.hash = "#/inward/new?restore=1";
  const loadUnits = installIpc({
    cmd_get_draft: receiptDraft({ vendorId: null, draftLines: [receiptLine] }),
    cmd_save_draft: { id: 7 },
    get_item_group: receiptGroup,
    cmd_create_inward: { id: 3, purchase_number: "PIN-003" },
  });
  render(<InwardPage />, { wrapper: wrapper() });
  expect(await screen.findByText("2.375 sell units")).toBeInTheDocument();
  const save = screen.getByRole("button", { name: /^Receive stock/ });
  expect(save).toBeDisabled();
  expect(screen.getByRole("status")).toHaveTextContent(loading);
  fireEvent.keyDown(document.body, { key: "F9" });
  expect(invoke.mock.calls.map(([cmd]) => cmd)).not.toContain("cmd_create_inward");

  loadUnits();
  await waitFor(() => expect(save).toBeEnabled());
  await act(async () => { fireEvent.click(save); });
  expect(invoke).toHaveBeenCalledWith("cmd_create_inward", expect.objectContaining({
    draft_id: 7,
    req: expect.objectContaining({ lines: [{ item_id: 11, qty: 2.375, entered_unit_id: 2 }] }),
  }), undefined);
});

it("keeps a fractional return queued and uses historical unit precision once available", async () => {
  window.location.hash = "#/sales/return/new?restore=1";
  const loadUnits = installIpc({
    cmd_get_draft: { data_json: JSON.stringify({ sale_id: 7, lines: [{ sale_item_id: 4, qty: 2.375 }] }) },
    cmd_get_sale: {
      id: 7, no: "INV-7", date: "2026-08-01", status: "final", customer_id: null,
      total: 2375, paid_amount: 2375, bill_discount: 0, payment_modes: [{ mode: "cash", amount: 2375 }],
      items: [{
        ...line, id: 4, qty: 3.125, returned_qty: 0.75,
        refund_net_paise: 3125, refunded_paise: 750,
      }],
    },
    cmd_create_sale_return: 5,
  });
  render(<ReturnPage />, { wrapper: wrapper() });
  const qty = await screen.findByRole("spinbutton", { name: "Return qty for Tape" });
  const save = screen.getByRole("button", { name: /^Save return$/i });
  expect(qty).toHaveValue(2.375);
  expect(qty).toBeDisabled();
  expect(save).toBeDisabled();
  expect(screen.getByRole("status")).toHaveTextContent(loading);

  loadUnits([COUNT, { ...METRE, is_active: false, is_sellable: false }]);
  await waitFor(() => expect(save).toBeEnabled());
  expect(qty).toHaveValue(2.375);
  expect(qty).toHaveAttribute("max", "2.375");
  await act(async () => { fireEvent.click(save); });
  expect(invoke).toHaveBeenCalledWith("cmd_create_sale_return", expect.objectContaining({
    payload: expect.objectContaining({ lines: [expect.objectContaining({ sale_item_id: 4, qty: 2.375 })] }),
  }), undefined);
});

it("shows an unavailable validation message when the registry fails", async () => {
  window.location.hash = "#/inward/new?restore=1";
  installIpc({
    cmd_get_draft: receiptDraft({ entry: receiptLine }), get_item_group: receiptGroup,
    list_units: async () => { throw new Error("Registry offline"); },
  });
  render(<InwardPage />, { wrapper: wrapper() });
  expect(await screen.findByText("Unit precision unavailable. Retry loading units.")).toBeInTheDocument();
  expect(screen.getByRole("button", { name: "Add to inward" })).toBeDisabled();
});
