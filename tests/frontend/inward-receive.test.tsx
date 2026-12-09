import { QueryClient, QueryClientProvider } from "@tanstack/react-query";
import { act, fireEvent, render, screen, waitFor, within } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { beforeEach, expect, it, vi } from "vitest";
import type { Unit } from "../../src/domain/units/api";
import InwardPage from "../../src/pos/purchases/InwardPage";
import { InwardListPage } from "../../src/pos/purchases/InwardListPage";
import { useSecurity } from "../../src/lib/security/state";
import { seedLabels } from "../../src/barcodes/seed";

vi.mock("../../src/barcodes/seed", () => ({ seedLabels: vi.fn().mockResolvedValue(undefined) }));
vi.mock("@tauri-apps/api/event", () => ({ listen: vi.fn().mockResolvedValue(() => {}) }));

const pc: Unit = {
  id: 1, code: "pc", label: "Piece", dimension: "count", dimension_class: "count",
  base_code: "pc", factor_to_base: 1, quantity_precision: 0, is_sellable: true,
  is_purchase_packaging: false, is_active: true, is_preset: true, created_at: 0, updated_at: 0,
};
const sqft: Unit = { ...pc, id: 2, code: "sqft", label: "Square foot", dimension: "area", dimension_class: "area", base_code: "sqft", quantity_precision: 3 };
const ft: Unit = { ...pc, id: 3, code: "ft", label: "Foot", dimension: "length", dimension_class: "length", base_code: "m", factor_to_base: 0.3048, quantity_precision: 3 };
const inch: Unit = { ...ft, id: 4, code: "in", label: "Inch", factor_to_base: 0.0254 };
const mm: Unit = { ...ft, id: 5, code: "mm", label: "Millimetre", factor_to_base: 0.001 };
const variant = {
  id: 12, name: "Plywood", variation_label: "8 × 4", is_active: true, current_qty: 0, stock_unit_code: "sqft",
  rate_source: "group", catalogue_rate_milli: 6_000_000, measure: 32, dimensions: { length: 8, width: 4, unit_id: 3 },
};
const group = {
  id: 3, name: "Plywood", is_active: true, price_basis: "sqft", whole_units_only: true,
  stock_unit_id: 2, sell_unit_id: 1, retail_rate_milli: 6_000_000, axes: [],
  variations: [variant, { ...variant, id: 13, variation_label: "6 × 4", measure: 24, rate_source: "variation", catalogue_rate_milli: 7_000_000 }],
};
const invoke = globalThis.__tauriInvokeMock;
const calls = (command: string) => invoke.mock.calls.filter(([cmd]) => cmd === command);
const newVariation = { ...variant, id: 19, variation_label: "5 × 5", measure: 25, dimensions: { length: 5, width: 5, unit_id: 3 } };

function open(overrides: Record<string, unknown> = {}) {
  invoke.mockImplementation(async (command: string, args) => {
    if (command in overrides) {
      const result = overrides[command];
      return typeof result === "function" ? result() : result;
    }
    switch (command) {
      case "list_units": return [pc, sqft, ft, inch, mm];
      case "list_item_groups": return [group];
      case "get_item_group": return group;
      case "list_locations": return [{ id: 4, name: "Main", is_active: true }];
      case "cmd_list_inward_vendors": return [{ id: 2, name: "Boards Ltd" }];
      case "cmd_get_vendor_inward_pref": return { entry_mode: "pieces", dim_unit_id: null };
      case "cmd_save_draft": return { id: 7, form_type: "purchase", data_json: args?.payload?.data_json };
      case "cmd_create_inward": return { id: 42, purchase_number: "PINV-0042" };
      case "create_variation": return newVariation;
      default: return null;
    }
  });
  const client = new QueryClient({ defaultOptions: { queries: { retry: false, gcTime: 0 } } });
  render(<QueryClientProvider client={client}><InwardPage /></QueryClientProvider>);
}

beforeEach(() => {
  localStorage.clear();
  window.location.hash = "#/inward/new";
  useSecurity.getState().setSession({ user: { id: 1, name: "Stocker", role: "stocker" }, locked: false, pinRole: "real" });
});

async function chooseVendor() {
  fireEvent.focus(screen.getByRole("combobox", { name: "Search vendors" }));
  fireEvent.click(await screen.findByRole("option", { name: "Boards Ltd" }));
}

async function showVariants() {
  fireEvent.focus(screen.getByRole("combobox", { name: "Search product group" }));
  fireEvent.click(await screen.findByRole("option", { name: "Plywood" }));
  return within(await screen.findByRole("dialog", { name: "Plywood" }));
}

it("lets a stocker choose a zero-stock variation and posts one physical receipt without economics", async () => {
  const receive = vi.fn().mockResolvedValue({ id: 42, purchase_number: "PINV-0042" });
  open({ cmd_create_inward: receive });
  await chooseVendor();
  const cards = await showVariants();
  expect(cards.getByText("Shared price: ₹60.00 / sqft")).toBeInTheDocument();
  expect(cards.getByText("₹70.00 / sqft")).toBeInTheDocument();
  const emptyStock = cards.getByRole("button", { name: "8 × 4" });
  expect(emptyStock).toBeEnabled();
  expect(emptyStock).toHaveAccessibleDescription(/Stock: 0 sqft/);
  fireEvent.click(emptyStock);
  const qty = await screen.findByRole("spinbutton", { name: "Quantity" });
  fireEvent.change(qty, { target: { value: "2.375" } });
  expect(qty).toHaveValue(2.375);
  expect(screen.getByRole("button", { name: "Add to inward" })).toBeDisabled();
  fireEvent.change(qty, { target: { value: "2" } });
  fireEvent.click(screen.getByRole("button", { name: "Add to inward" }));
  expect(screen.queryByText(/Cost|Paid now|Totals/)).toBeNull();
  expect(seedLabels).not.toHaveBeenCalled();
  await act(async () => { fireEvent.click(screen.getByRole("button", { name: "Receive & queue labels" })); });
  expect(calls("cmd_create_inward")).toHaveLength(1);
  expect(calls("cmd_create_inward")[0][1].draft_id).toBe(7);
  expect(calls("cmd_create_inward")[0][1].req).toEqual({
    vendor_id: 2, location_id: 4, receipt_kind: "purchase", notes: null, bill_number: null,
    vendor_preference: { entry_mode: "pieces", dim_unit_id: null },
    lines: [{ item_id: 12, qty: 2, entered_unit_id: 1 }],
  });
  expect(calls("cmd_complete_inward")).toHaveLength(0);
  expect(seedLabels).toHaveBeenCalledWith([{ item_id: 12, qty: 2 }], "PINV-0042", expect.any(Function));
});

it("retains a square-foot mismatch in the draft and sends only the corrected vendor quantity", async () => {
  const save = vi.fn().mockRejectedValueOnce(new Error("Draft write failed")).mockResolvedValue({ id: 7 });
  open({ cmd_get_vendor_inward_pref: { entry_mode: "sqft", dim_unit_id: null }, cmd_save_draft: save });
  await chooseVendor();
  await waitFor(() => expect(screen.getByRole("combobox", { name: "Preferred entry mode" })).toHaveValue("sqft"));
  fireEvent.click((await showVariants()).getByRole("button", { name: "8 × 4" }));
  fireEvent.change(screen.getByRole("spinbutton", { name: "Quantity" }), { target: { value: "65" } });
  expect(screen.getByText(/does not match whole sheets/)).toBeInTheDocument();
  fireEvent.keyDown(window, { key: "F9" });
  expect(calls("cmd_create_inward")).toHaveLength(0);
  fireEvent.click(screen.getByRole("button", { name: "Hold draft" }));
  expect(await screen.findByText("Could not save draft: Draft write failed")).toBeInTheDocument();
  expect(screen.getByRole("spinbutton", { name: "Quantity" })).toHaveValue(65);
  expect(calls("cmd_delete_draft")).toHaveLength(0);
  fireEvent.change(screen.getByRole("spinbutton", { name: "Quantity" }), { target: { value: "64" } });
  fireEvent.click(screen.getByRole("button", { name: "Add to inward" }));
  fireEvent.keyDown(window, { key: "F9" });
  await waitFor(() => expect(calls("cmd_create_inward")).toHaveLength(1));
  expect(calls("cmd_create_inward")[0][1].req.lines).toEqual([{ item_id: 12, qty: 64, entered_unit_id: 2 }]);
});

it("uses dimensions in the vendor's unit without recomputing the selected stock measure", async () => {
  open({ cmd_get_vendor_inward_pref: { entry_mode: "dimensions", dim_unit_id: 5 } });
  await chooseVendor();
  await waitFor(() => expect(screen.getByRole("combobox", { name: "Preferred dimension unit" })).toHaveValue("5"));
  fireEvent.click((await showVariants()).getByRole("button", { name: "8 × 4" }));
  expect(screen.getByRole("combobox", { name: "Dimension unit" })).toHaveValue("5");
  fireEvent.change(screen.getByRole("spinbutton", { name: "Length" }), { target: { value: "1219" } });
  fireEvent.change(screen.getByRole("spinbutton", { name: "Width" }), { target: { value: "2436" } });
  expect(screen.getByText(/Dimensions do not match/)).toBeInTheDocument();
  expect(screen.getByRole("button", { name: "Add to inward" })).toBeDisabled();
  fireEvent.change(screen.getByRole("spinbutton", { name: "Width" }), { target: { value: "2438" } });
  expect(screen.getByText("Stock to receive: 32 sqft")).toBeInTheDocument();
  fireEvent.click(screen.getByRole("button", { name: "Add to inward" }));
  await act(async () => { fireEvent.click(screen.getByRole("button", { name: /^Receive stock/ })); });
  expect(calls("cmd_create_inward")[0][1].req).toMatchObject({
    vendor_preference: { entry_mode: "dimensions", dim_unit_id: 5 },
    lines: [{ item_id: 12, qty: 1, entered_unit_id: 1, dimensions: { length: 1219, width: 2438, unit_id: 5 } }],
  });
});

it("quick-creates an odd size under the selected group without setting a price", async () => {
  const user = userEvent.setup();
  let created = false;
  open({
    create_variation: () => { created = true; return newVariation; },
    get_item_group: () => ({ ...group, variations: created ? [...group.variations, newVariation] : group.variations }),
  });
  await showVariants();
  await user.keyboard("{Escape}");
  fireEvent.click(screen.getByRole("button", { name: "Create missing variation" }));
  const dialog = within(screen.getByRole("dialog", { name: /New variation/ }));
  fireEvent.change(dialog.getByRole("textbox", { name: "Variation name" }), { target: { value: "5 × 5" } });
  fireEvent.change(dialog.getByRole("spinbutton", { name: "Length" }), { target: { value: "5" } });
  fireEvent.change(dialog.getByRole("spinbutton", { name: "Width" }), { target: { value: "5" } });
  fireEvent.change(dialog.getByRole("combobox", { name: "Dimension unit" }), { target: { value: "3" } });
  fireEvent.click(dialog.getByRole("button", { name: "Create variation" }));
  expect(await screen.findByText("Stock to receive: 25 sqft")).toBeInTheDocument();
  expect(calls("create_variation")[0][1]).toMatchObject({
    group_id: 3, data: { quick_create: true, variation_label: "5 × 5", axis_values: [], dimensions: { length: 5, width: 5, unit_id: 3 } },
  });
  expect(calls("create_variation")[0][1].data).not.toHaveProperty("retail_rate_milli");
});

it.each([
  [JSON.stringify({ draftLines: [], entry: { rowId: "r7", itemId: 12, groupId: 3, name: "8 × 4", qty: 65, mode: "sqft" } }), "Open inward draft (1 item)"],
  ["{unreadable", "Open inward draft"],
])("keeps a staged-only or unreadable draft reachable from the inward list", async (data_json, name) => {
  window.location.hash = "#/inward";
  invoke.mockImplementation(async (cmd) => {
    if (cmd === "cmd_get_draft") return { data_json };
    if (cmd === "cmd_list_purchases_paged") return { rows: [], total: 0, filtered_total: 0 };
    return null;
  });
  const client = new QueryClient({ defaultOptions: { queries: { retry: false, gcTime: 0 } } });
  render(<QueryClientProvider client={client}><InwardListPage onCreate={() => {}} /></QueryClientProvider>);
  fireEvent.click(await screen.findByRole("button", { name }));
  expect(window.location.hash).toContain("/inward/new?restore=1");
  expect(calls("cmd_delete_draft")).toHaveLength(0);
});
