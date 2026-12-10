import { QueryClient, QueryClientProvider } from "@tanstack/react-query";
import { act, fireEvent, render, screen, waitFor, within } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import type { ReactNode } from "react";
import { beforeEach, describe, expect, it, vi } from "vitest";
import { GroupDetailPage } from "../../src/domain/items/GroupDetailPage";
import { NewGroupPage } from "../../src/domain/items/GroupEditor";
import { GroupList } from "../../src/domain/items/GroupList";
import { ItemList } from "../../src/domain/items/ItemList";
import { groupDetailKey, parseRateInput, rateInput, type Axis, type GroupDetail, type Variation } from "../../src/domain/items/groupedApi";
import { routes } from "../../src/lib/routes";
import { applyNativeSessionLock } from "../../src/lib/security/appLock";
import { useSecurity, type Role } from "../../src/lib/security/state";
import { parseSpreadsheet } from "../../src/lib/spreadsheet";
import { parseHash } from "../../src/shell/routing";
import { installSpreadsheetWorkerShim } from "./spreadsheetWorkerShim";

const units = [
  { id: 1, code: "pc", label: "Piece", dimension_class: "count", base_code: "pc", factor_to_base: 1 },
  { id: 2, code: "sqft", label: "Square foot", dimension_class: "area", base_code: "sqft", factor_to_base: 1 },
  { id: 3, code: "ft", label: "Foot", dimension_class: "length", base_code: "m", factor_to_base: 0.3048 },
].map((unit) => ({
  ...unit, dimension: unit.dimension_class, quantity_precision: unit.code === "pc" ? 0 : 3,
  is_active: true, is_sellable: true, is_purchase_packaging: false, is_preset: true, created_at: 0, updated_at: 0,
}));
const presets = [
  { id: 40, kind: "sheet_size", label: "8x4 ft", dim_length: 8, dim_width: 4, dim_unit_id: 3 },
];
const templates = [
  { id: 1, code: "simple", name: "Simple item", stock_unit_id: 1, sell_unit_id: 1, price_basis: "per_unit",
    whole_units_only: false, rate_placement: "group", axes: [] },
  { id: 2, code: "paint", name: "Paint", stock_unit_id: 1, sell_unit_id: 1, price_basis: "per_unit",
    whole_units_only: true, rate_placement: "variation",
    axes: [{ position: 1, name: "Shade", preset_kind: null }, { position: 2, name: "Pack", preset_kind: "paint_pack" }] },
  { id: 3, code: "plywood", name: "Plywood", stock_unit_id: 2, sell_unit_id: 1, price_basis: "sqft",
    whole_units_only: true, rate_placement: "axis",
    axes: [{ position: 1, name: "Thickness", preset_kind: "thickness" }, { position: 2, name: "Size", preset_kind: "sheet_size" }] },
];
const values = (id: number, list: string[]) => list.map((value, index) => ({
  id: id + index, value, position: index + 1, retail_rate_milli: null,
}));
const thick: Axis = { id: 11, name: "Thickness", position: 1, values: values(110, ["18 mm", "12 mm"]) };
const size: Axis = { id: 12, name: "Size", position: 2, values: values(120, ["8x4 ft", "8x3 ft"]) };
const sheet = {
  id: 81, group_id: 8, sku_code: "PLY-81", barcode: "PLY-81", name: "Plywood · 18 mm · 8x4 ft",
  variation_label: "18 mm · 8x4 ft", is_default_variation: false, axis_values: [[11, 110], [12, 120]],
  is_active: true, sell_unit: "pc", stock_unit_code: "sqft", current_qty: 64, measure: 32, min_stock: 1,
  retail_price_paise: 0, cost_paise: 0, primary_location_id: 1, sub_location_id: 2, position: "Old bay",
  label_line1: "Old top line", label_line2: null,
  dimensions: { length: 8, width: 4, unit_id: 3 }, is_unpriced: false, has_catalogue_rate: false,
  catalogue_rate_milli: null, rate_source: null,
} satisfies Partial<Variation>;
const fallbackGroup: GroupDetail = {
  id: 8, name: "Plywood", brand_id: null, category_id: null, stock_unit_id: 2, sell_unit_id: 1,
  price_basis: "sqft", whole_units_only: true, retail_rate_milli: null, is_active: true,
  axes: [thick, size], variations: [sheet as Variation],
};
let group: GroupDetail;
let error: { command: string; message: string } | undefined;

function mount(node: ReactNode, hash: string = routes.items) {
  window.history.replaceState(null, "", hash);
  const queryClient = new QueryClient({ defaultOptions: { queries: { retry: false, gcTime: 0 } } });
  return { ...render(<QueryClientProvider client={queryClient}>{node}</QueryClientProvider>), queryClient };
}

function calls(command: string) {
  return __tauriInvokeMock.mock.calls.filter(([name]) => name === command).map(([, args]) => {
    const { _cid: _, ...payload } = args ?? {};
    return payload;
  });
}

async function choose(label: string, value: string) {
  await userEvent.selectOptions(await screen.findByRole("combobox", { name: label }), value);
}

beforeEach(() => {
  useSecurity.getState().reset();
  group = structuredClone(fallbackGroup);
  error = undefined;
  __tauriInvokeMock.mockImplementation(async (command, args) => {
    if (error?.command === command) throw { code: "validation", message: error.message };
    switch (command) {
      case "list_units": return units;
      case "list_unit_presets": return presets;
      case "list_item_group_templates": return templates;
      case "list_brands":
      case "list_categories": return [];
      case "list_locations": return [{ id: 1, name: "Main shop" }, { id: 4, name: "Warehouse" }];
      case "list_sub_locations": return args.location_id === 1
        ? [{ id: 2, location_id: 1, name: "Front" }]
        : args.location_id === 4 ? [{ id: 5, location_id: 4, name: "Mezzanine" }] : [];
      case "cmd_list_items_paged": return { rows: [sheet], total: 1, filtered_total: 1 };
      case "cmd_stock_health_summary": return { total_active_items: 1, zero_count: 0, low_count: 0, negative_count: 0, retail_value_paise: 0 };
      case "cmd_import_items_csv": return {
        total_rows: 2, created: 1, skipped: 1,
        errors: [{ row: 3, message: "This variation combination already exists." }],
      };
      case "list_item_groups": return [group];
      case "cmd_list_needs_price": return [sheet];
      case "get_item_group": return group;
      case "create_item_group": return { ...group, ...args.data };
      case "update_item_group": group = { ...group, ...args.data }; return group;
      case "create_variation": return sheet;
      case "update_variation": {
        const updated = { ...group.variations[0], ...args.data };
        group = { ...group, variations: [updated] };
        return updated;
      }
      case "create_variations_bulk": return [];
      case "archive_item_group": group = { ...group, is_active: false }; return undefined;
      case "set_group_price": group = { ...group, ...args.data }; return group;
      case "set_axis_value_price":
      case "set_variation_price":
      case "log_frontend": return undefined;
      default: throw new Error(`Unexpected IPC: ${command}`);
    }
  });
});

const oldGeneration = "9007199254740993";
const newGeneration = "9007199254740994";

function unlock(role: Role, generation: string, proof?: string) {
  act(() => {
    expect(useSecurity.getState().acceptSession({
      user: { id: 20, name: "Fixture", role }, locked: false, pinRole: "real", generation,
    }, proof)).toBe(true);
  });
}

async function editStockRecord() {
  await userEvent.click(await screen.findByRole("button", { name: "Actions for 18 mm · 8x4 ft" }));
  await userEvent.click(await screen.findByRole("menuitem", { name: "Edit stock record" }));
  return within(screen.getByRole("dialog", { name: "Edit 18 mm · 8x4 ft" }));
}

describe("grouped inventory", () => {
  it("lists groups, links SKU tools, filters and keeps the owner price advisory separate", async () => {
    mount(<GroupList role="owner" />);
    const groupLink = await screen.findByRole("link", { name: "Plywood" });
    expect(groupLink).toHaveAttribute("href", routes.itemGroup(8));
    expect(parseHash(groupLink.getAttribute("href")!)).toEqual({ tab: "items", view: "group-detail", id: 8 });
    expect(parseHash(routes.inward)).toEqual({ tab: "inward", view: "list" });
    expect(parseHash(routes.sales)).toEqual({ tab: "sales", view: "list" });
    expect(calls("list_item_groups")).toEqual([{ include_inactive: false, offset: 0, limit: 100 }]);
    expect(calls("cmd_list_needs_price")).toHaveLength(0);
    await userEvent.click(screen.getByRole("button", { name: "Needs price" }));
    expect(await screen.findByText("Price at sale")).toBeVisible();
    expect(calls("cmd_list_needs_price")).toEqual([{ offset: 0, limit: 100 }]);
    await choose("Group status", "all");
    await waitFor(() => expect(calls("list_item_groups")).toContainEqual({ include_inactive: true, offset: 0, limit: 100 }));
    await userEvent.type(screen.getByRole("searchbox", { name: "Search product groups" }), "unknown");
    expect(screen.getByText("No groups match")).toBeVisible();
    await userEvent.click(screen.getByRole("button", { name: "Variation tools" }));
    expect(parseHash(window.location.hash)).toEqual({ tab: "items", view: "variations" });
  });

  it("sends one no-axis create and lets the backend mint the hidden default atomically", async () => {
    mount(<NewGroupPage />, routes.newItemGroup);
    await screen.findByRole("option", { name: "Simple item" });
    await choose("Template", "1");
    expect(screen.getByText("No axes: one stock record is created automatically.")).toBeVisible();
    await userEvent.type(screen.getByRole("textbox", { name: "Group name" }), "Masking tape");
    await userEvent.click(screen.getByRole("button", { name: "Create group" }));
    await waitFor(() => expect(window.location.hash).toBe(routes.itemGroup(8)));
    expect(calls("create_item_group")).toEqual([{ data: {
      name: "Masking tape", brand_id: null, category_id: null, stock_unit_id: 1, sell_unit_id: 1,
      price_basis: "per_unit", whole_units_only: false,
    }, axes: [] }]);
    expect(calls("create_variation")).toHaveLength(0);
  });

  it("prefills paint from IPC and allows at most three edited axes", async () => {
    mount(<NewGroupPage />, routes.newItemGroup);
    await screen.findByRole("option", { name: "Paint" });
    await choose("Template", "2");
    expect(screen.getByRole("textbox", { name: "Axis 1 name" })).toHaveValue("Shade");
    expect(screen.getByRole("textbox", { name: "Axis 2 name" })).toHaveValue("Pack");
    await userEvent.click(screen.getByRole("button", { name: "Add axis" }));
    expect(screen.getByRole("button", { name: "Add axis" })).toBeDisabled();
    await userEvent.type(screen.getByRole("textbox", { name: "Axis 3 name" }), "Finish");
    await userEvent.type(screen.getByRole("textbox", { name: "Group name" }), "Apex");
    await userEvent.click(screen.getByRole("button", { name: "Create group" }));
    await waitFor(() => expect(calls("create_item_group")).toEqual([{
      data: { name: "Apex", brand_id: null, category_id: null, stock_unit_id: 1, sell_unit_id: 1, price_basis: "per_unit", whole_units_only: true },
      axes: [{ name: "Shade", position: 1 }, { name: "Pack", position: 2 }, { name: "Finish", position: 3 }],
    }]));
  });

  it.each(["cashier", "stocker"] as const)("lets a %s add a plywood variation with dimensions but no rates", async (role) => {
    mount(<GroupDetailPage id={8} role={role} />, routes.itemGroup(8));
    expect(await screen.findByText("Price at sale")).toBeVisible();
    expect(screen.getByText("64 sqft")).toBeVisible();
    expect(screen.queryByRole("button", { name: "Edit group rates" })).not.toBeInTheDocument();
    expect(screen.queryByRole("button", { name: "Archive group" })).not.toBeInTheDocument();
    await userEvent.click(await screen.findByRole("button", { name: "Add variation" }));
    await choose("Thickness", "111");
    await choose("Size", "120");
    expect(screen.getByRole("spinbutton", { name: "Length" })).toHaveValue(8);
    expect(screen.getByRole("spinbutton", { name: "Width" })).toHaveValue(4);
    await userEvent.click(screen.getByRole("button", { name: "Create variation" }));
    await waitFor(() => expect(calls("create_variation")).toEqual([{ group_id: 8, data: {
      variation_label: "12 mm · 8x4 ft", axis_values: [[11, 111], [12, 120]],
      dimensions: { length: 8, width: 4, unit_id: 3 }, min_stock: 0,
    } }]));
    expect(calls("cmd_list_needs_price")).toHaveLength(0);
  });

  it("shows one priced axis and sends exact owner rate changes, including a clear", async () => {
    group.axes[0].values[0].retail_rate_milli = 2_000_001;
    mount(<GroupDetailPage id={8} role="owner" />, routes.itemGroup(8));
    expect(await screen.findByText("₹20.00001")).toBeVisible();
    expect(screen.getByText(/Thickness is the only axis with retail rates/)).toBeVisible();
    await userEvent.click(screen.getByRole("button", { name: "Actions for 8x4 ft (Size)" }));
    expect(screen.queryByRole("menuitem", { name: "Set retail rate" })).not.toBeInTheDocument();
    await userEvent.keyboard("{Escape}");
    await userEvent.click(screen.getByRole("button", { name: "Actions for 18 mm (Thickness)" }));
    await userEvent.click(await screen.findByRole("menuitem", { name: "Set retail rate" }));
    const field = screen.getByRole("textbox", { name: "Retail rate (₹)" });
    expect(field).toHaveValue("20.00001");
    await userEvent.clear(field);
    await userEvent.click(screen.getByRole("button", { name: "Save rates" }));
    await waitFor(() => expect(calls("set_axis_value_price")).toEqual([{ id: 110, retail_rate_milli: null }]));
    expect(parseRateInput("12.00501")).toBe(1_200_501);
    expect(parseRateInput("0")).toBe(0);
    expect(rateInput(1)).toBe("0.00001");
    expect(() => parseRateInput("0.000001")).toThrow();
    expect(() => parseRateInput("90071992547.40993")).toThrow();
  });

  it("saves only changed rates and treats an explicit zero override as a price", async () => {
    group.retail_rate_milli = 3_200_000;
    group.cost_rate_milli = 2_200_000;
    group.variations = [{ ...group.variations[0], has_catalogue_rate: true, catalogue_rate_milli: 0, rate_source: "variation" }];
    mount(<GroupDetailPage id={8} role="owner" />, routes.itemGroup(8));
    expect(await screen.findByText("₹0.00")).toBeVisible();
    expect(screen.queryByText("Price at sale")).not.toBeInTheDocument();
    await userEvent.click(screen.getByRole("button", { name: "Edit group rates" }));
    const dialog = screen.getByRole("dialog", { name: "Edit group rates" });
    const field = within(dialog).getByRole("textbox", { name: "Retail rate (₹)" });
    await userEvent.clear(field);
    await userEvent.type(field, "12.00501");
    await userEvent.click(within(dialog).getByRole("button", { name: "Save rates" }));
    await waitFor(() => expect(calls("set_group_price")).toEqual([{ id: 8, data: { retail_rate_milli: 1_200_501 } }]));
    expect(await screen.findByText("₹12.00501")).toBeVisible();
  });

  it("does not clear an untouched rate on refetch and blocks a refetch conflict on a touched rate", async () => {
    const { queryClient } = mount(<GroupDetailPage id={8} role="owner" />, routes.itemGroup(8));
    await userEvent.click(await screen.findByRole("button", { name: "Edit group rates" }));
    const dialog = within(screen.getByRole("dialog", { name: "Edit group rates" }));
    const retailField = dialog.getByRole("textbox", { name: "Retail rate (₹)" });
    const costField = dialog.getByRole("textbox", { name: "Cost rate (₹)" });
    expect(retailField).toHaveValue("");
    group = { ...group, retail_rate_milli: 2_222_222 };
    await act(() => queryClient.refetchQueries({ queryKey: groupDetailKey(8) }));
    await waitFor(() => expect(retailField).toHaveValue("22.22222"));
    expect(dialog.getByRole("button", { name: "Save rates" })).toBeDisabled();
    await userEvent.type(costField, "12");
    await userEvent.clear(retailField);
    await userEvent.type(retailField, "23");
    group = { ...group, retail_rate_milli: 2_400_000 };
    await act(() => queryClient.refetchQueries({ queryKey: groupDetailKey(8) }));
    expect(await dialog.findByText("The retail rate changed while you were editing")).toBeVisible();
    expect(retailField).toHaveValue("23");
    expect(dialog.getByRole("button", { name: "Save rates" })).toBeDisabled();
    await userEvent.click(dialog.getByRole("button", { name: "Use latest retail rate" }));
    await userEvent.click(dialog.getByRole("button", { name: "Save rates" }));
    await waitFor(() => expect(calls("set_group_price")).toEqual([{ id: 8, data: { cost_rate_milli: 1_200_000 } }]));
  });

  it("retains dirty form fields across Escape and declined discard", async () => {
    mount(<GroupDetailPage id={8} role="stocker" />, routes.itemGroup(8));
    const record = await editStockRecord();
    await userEvent.clear(record.getByRole("textbox", { name: "Label line 1" }));
    await userEvent.type(record.getByRole("textbox", { name: "Label line 1" }), "Retain this");
    await userEvent.keyboard("{Escape}");
    const confirm = within(await screen.findByRole("dialog", { name: "Unsaved changes" }));
    await userEvent.click(confirm.getByRole("button", { name: "Cancel" }));
    const resumed = within(await screen.findByRole("dialog", { name: "Edit 18 mm · 8x4 ft" }));
    expect(resumed.getByRole("textbox", { name: "Label line 1" })).toHaveValue("Retain this");
    expect(calls("update_variation")).toHaveLength(0);
    await userEvent.click(resumed.getByRole("button", { name: "Cancel" }));
    await userEvent.click(within(await screen.findByRole("dialog", { name: "Unsaved changes" })).getByRole("button", { name: "Discard" }));
    expect(await editStockRecord()).toBeTruthy();
    expect(screen.getByRole("textbox", { name: "Label line 1" })).toHaveValue("Old top line");
  });

  it("saves only changed location and barcode label fields and keeps them on backend rejection", async () => {
    mount(<GroupDetailPage id={8} role="cashier" />, routes.itemGroup(8));
    const record = await editStockRecord();
    await record.findByRole("option", { name: "Warehouse" });
    await userEvent.selectOptions(record.getByRole("combobox", { name: "Primary location" }), "4");
    await record.findByRole("option", { name: "Mezzanine" });
    await userEvent.selectOptions(record.getByRole("combobox", { name: "Sub-location" }), "5");
    await userEvent.clear(record.getByRole("textbox", { name: "Position" }));
    await userEvent.clear(record.getByRole("textbox", { name: "Label line 1" }));
    await userEvent.type(record.getByRole("textbox", { name: "Label line 2" }), " New label ");
    error = { command: "update_variation", message: "Choose an active location and a matching sub-location" };
    await userEvent.click(record.getByRole("button", { name: "Save stock record" }));
    expect(await record.findByText(error.message)).toBeVisible();
    expect(record.getByRole("textbox", { name: "Label line 2" })).toHaveValue(" New label ");
    expect(calls("update_variation")).toEqual([{ id: 81, data: {
      primary_location_id: 4, sub_location_id: 5, position: null, label_line1: null, label_line2: "New label",
    } }]);
    error = undefined;
    await userEvent.click(record.getByRole("button", { name: "Save stock record" }));
    await waitFor(() => expect(screen.queryByRole("dialog", { name: "Edit 18 mm · 8x4 ft" })).not.toBeInTheDocument());
    expect(group.variations[0].sub_location_id).toBe(5);
  });

  it("restores only the edited label after idle lock and keeps the server's newer position", async () => {
    unlock("stocker", oldGeneration);
    const first = mount(<GroupDetailPage id={8} role="stocker" />, routes.itemGroup(8));
    const record = await editStockRecord();
    await userEvent.type(record.getByRole("textbox", { name: "Label line 2" }), "My draft");
    act(() => applyNativeSessionLock({ source_generation: oldGeneration }));
    first.unmount();
    group = { ...group, variations: [{ ...group.variations[0], position: "New bay" }] };
    unlock("stocker", newGeneration, oldGeneration);
    mount(<GroupDetailPage id={8} role="stocker" />, routes.itemGroup(8));
    const resumed = within(await screen.findByRole("dialog", { name: "Edit 18 mm · 8x4 ft" }));
    expect(resumed.getByRole("textbox", { name: "Label line 2" })).toHaveValue("My draft");
    expect(resumed.getByRole("textbox", { name: "Position" })).toHaveValue("New bay");
    expect(calls("update_variation")).toHaveLength(0);
    await userEvent.click(resumed.getByRole("button", { name: "Save stock record" }));
    await waitFor(() => expect(calls("update_variation")).toEqual([{ id: 81, data: { label_line2: "My draft" } }]));
    expect(group.variations[0].position).toBe("New bay");
  });

  it("blocks a same-field change after idle lock and keeps other draft edits when loading the latest value", async () => {
    unlock("stocker", oldGeneration);
    const first = mount(<GroupDetailPage id={8} role="stocker" />, routes.itemGroup(8));
    const record = await editStockRecord();
    fireEvent.change(record.getByRole("textbox", { name: "Position" }), { target: { value: "My bay" } });
    fireEvent.change(record.getByRole("textbox", { name: "Label line 2" }), { target: { value: "My draft" } });
    act(() => applyNativeSessionLock({ source_generation: oldGeneration }));
    first.unmount();
    group = { ...group, variations: [{ ...group.variations[0], position: "New bay" }] };
    unlock("stocker", newGeneration, oldGeneration);
    mount(<GroupDetailPage id={8} role="stocker" />, routes.itemGroup(8));
    const resumed = within(await screen.findByRole("dialog", { name: "Edit 18 mm · 8x4 ft" }));
    expect(resumed.getByRole("textbox", { name: "Position" })).toHaveValue("My bay");
    expect(resumed.getByText("Catalogue fields changed while you were editing")).toBeVisible();
    const submit = resumed.getByRole("button", { name: "Save stock record" });
    expect(submit).toBeDisabled();
    expect(calls("update_variation")).toHaveLength(0);
    await userEvent.click(resumed.getByRole("button", { name: "Use latest values" }));
    expect(resumed.getByRole("textbox", { name: "Position" })).toHaveValue("New bay");
    expect(resumed.getByRole("textbox", { name: "Label line 2" })).toHaveValue("My draft");
    await userEvent.click(submit);
    await waitFor(() => expect(calls("update_variation")).toEqual([{ id: 81, data: { label_line2: "My draft" } }]));
  });

  it("does not overwrite an untouched group setting changed by a refetch", async () => {
    const { queryClient } = mount(<GroupDetailPage id={8} role="cashier" />, routes.itemGroup(8));
    await userEvent.click(await screen.findByRole("button", { name: "Edit group", exact: true }));
    const dialog = within(screen.getByRole("dialog", { name: "Edit product group" }));
    fireEvent.change(dialog.getByRole("textbox", { name: "Group name" }), { target: { value: "New group name" } });
    group = { ...group, whole_units_only: false };
    await act(() => queryClient.refetchQueries({ queryKey: groupDetailKey(8) }));
    await waitFor(() => expect(dialog.getByRole("checkbox", { name: "Sell whole units only" })).not.toBeChecked());
    await userEvent.click(dialog.getByRole("button", { name: "Save group" }));
    await waitFor(() => expect(calls("update_item_group")).toEqual([{ id: 8, data: { name: "New group name" } }]));
  });

  it.each(["axis", "value"] as const)("blocks a concurrent rename of an edited %s", async (kind) => {
    const { queryClient } = mount(<GroupDetailPage id={8} role="stocker" />, routes.itemGroup(8));
    if (kind === "axis") {
      await userEvent.click(await screen.findByRole("button", { name: "Edit Thickness axis" }));
    } else {
      await userEvent.click(await screen.findByRole("button", { name: "Actions for 18 mm (Thickness)" }));
      await userEvent.click(await screen.findByRole("menuitem", { name: "Edit value" }));
    }
    const dialog = within(screen.getByRole("dialog"));
    fireEvent.change(dialog.getByRole("textbox", { name: kind === "axis" ? "Axis name" : "Thickness value" }),
      { target: { value: "My rename" } });
    const next = structuredClone(group);
    if (kind === "axis") next.axes[0].name = "New axis";
    else next.axes[0].values[0].value = "New value";
    group = next;
    await act(() => queryClient.refetchQueries({ queryKey: groupDetailKey(8) }));
    expect(await dialog.findByText("Catalogue fields changed while you were editing")).toBeVisible();
    expect(dialog.getByRole("textbox")).toHaveValue("My rename");
    expect(dialog.getByRole("button", { name: `Save ${kind}` })).toBeDisabled();
    expect(calls(kind === "axis" ? "update_item_axis" : "update_item_axis_value")).toHaveLength(0);
  });

  it("restores the selected template and edited axes on the new-group route", async () => {
    unlock("cashier", oldGeneration);
    const first = mount(<NewGroupPage />, routes.newItemGroup);
    await screen.findByRole("option", { name: "Paint" });
    await choose("Template", "2");
    fireEvent.change(screen.getByRole("textbox", { name: "Group name" }), { target: { value: "Saved paint draft" } });
    fireEvent.change(screen.getByRole("textbox", { name: "Axis 2 name" }), { target: { value: "Pack volume" } });
    act(() => applyNativeSessionLock({ source_generation: oldGeneration }));
    first.unmount();
    unlock("cashier", newGeneration, oldGeneration);
    mount(<NewGroupPage />, routes.newItemGroup);
    expect(await screen.findByDisplayValue("Saved paint draft")).toBeVisible();
    expect(screen.getByRole("textbox", { name: "Axis 2 name" })).toHaveValue("Pack volume");
    await screen.findByRole("option", { name: "Paint" });
    expect(screen.getByRole("combobox", { name: "Template" })).toHaveValue("2");
    expect(calls("create_item_group")).toHaveLength(0);
  });

  it("does not replay or close an interrupted owner rate editor after idle lock", async () => {
    unlock("owner", oldGeneration);
    const first = mount(<GroupDetailPage id={8} role="owner" />, routes.itemGroup(8));
    const original = __tauriInvokeMock.getMockImplementation()!;
    let finish!: (value: GroupDetail) => void;
    const pending = new Promise<GroupDetail>((resolve) => { finish = resolve; });
    __tauriInvokeMock.mockImplementation((command, args) => command === "set_group_price" ? pending : original(command, args));
    await userEvent.click(await screen.findByRole("button", { name: "Edit group rates" }));
    const dialog = within(screen.getByRole("dialog", { name: "Edit group rates" }));
    await userEvent.type(dialog.getByRole("textbox", { name: "Retail rate (₹)" }), "13.12345");
    await userEvent.click(dialog.getByRole("button", { name: "Save rates" }));
    await waitFor(() => expect(calls("set_group_price")).toHaveLength(1));
    act(() => applyNativeSessionLock({ source_generation: oldGeneration }));
    first.unmount();
    unlock("owner", newGeneration, oldGeneration);
    mount(<GroupDetailPage id={8} role="owner" />, routes.itemGroup(8));
    const resumed = within(await screen.findByRole("dialog", { name: "Edit group rates" }));
    expect(resumed.getByRole("textbox", { name: "Retail rate (₹)" })).toHaveValue("13.12345");
    expect(resumed.getByText("Check whether the last submission saved")).toBeVisible();
    expect(resumed.getByRole("button", { name: "Save rates" })).toBeDisabled();
    await act(async () => finish(group));
    expect(calls("set_group_price")).toHaveLength(1);
    expect(resumed.getByRole("textbox", { name: "Retail rate (₹)" })).toBeVisible();
  });

  it.each(["CSV", "XLSX"] as const)("exports stock quantity and basis unit independently of the sell unit (%s)", async (format) => {
    useSecurity.getState().acceptSession({ user: { id: 1, name: "Owner", role: "owner" }, locked: false, pinRole: "real", generation: "101" });
    installSpreadsheetWorkerShim();
    const blobs: Blob[] = [];
    const NativeUrl = URL;
    vi.stubGlobal("URL", class extends NativeUrl {
      static createObjectURL(blob: Blob) { blobs.push(blob); return "blob:report"; }
      static revokeObjectURL() {}
    });
    const click = vi.spyOn(HTMLAnchorElement.prototype, "click").mockImplementation(() => {});
    try {
      mount(<ItemList role="owner" />, routes.itemVariations);
      await userEvent.click(screen.getByRole("button", { name: "Export" }));
      await userEvent.click(await screen.findByRole("menuitem", { name: format }));
      await waitFor(() => expect(blobs).toHaveLength(1));
      const { headers, rows } = await parseSpreadsheet(new File([blobs[0]], `inventory.${format.toLowerCase()}`));
      expect(rows[0][headers.indexOf("Sell Unit")]).toBe("pc");
      expect(rows[0][headers.indexOf("Stock Unit")]).toBe("sqft");
      expect(rows[0][headers.indexOf("On hand (stock units)")]).toBe("64");
      expect(rows[0][headers.indexOf("Min Stock (sell units)")]).toBe("1");
    } finally {
      click.mockRestore();
      vi.unstubAllGlobals();
    }
  });

  it("lets an owner import grouped rows and reports a partial failure with the original source line", async () => {
    installSpreadsheetWorkerShim();
    mount(<ItemList role="owner" />, routes.itemVariations);
    await userEvent.click(screen.getByRole("button", { name: "More" }));
    await userEvent.click(await screen.findByRole("menuitem", { name: "Import" }));
    const dialog = screen.getByRole("dialog", { name: "Import Variations from Spreadsheet" });
    expect(within(dialog).getByRole("button", { name: "Download template" })).toBeVisible();
    expect(within(dialog).getByText(/the shop mints SKU and barcode/i)).toBeVisible();
    const header = "group_id,axis_values,variation_label,retail_rate_milli,stock";
    const selected = "8,11:111;12:120,New sheet,120001,0";
    const rejected = "8,11:110;12:120,Existing sheet,0,5";
    const file = new File([`${header}\n${selected}\n\n${rejected}`], "variations.csv", { type: "text/csv" });
    const pagedReads = calls("cmd_list_items_paged").length;
    fireEvent.change(dialog.querySelector("input[type=file]")!, { target: { files: [file] } });
    await userEvent.click(await within(dialog).findByRole("button", { name: "Import 2 variations" }));
    expect(await within(dialog).findByText("1 of 2 variations created")).toBeVisible();
    expect(within(dialog).getByText("1 skipped by import")).toBeVisible();
    const failure = within(dialog).getByRole("row", { name: /This variation combination already exists/ });
    expect(within(failure).getByRole("cell", { name: "4" })).toBeVisible();
    expect(within(dialog).queryByText(/stock (was )?posted/i)).not.toBeInTheDocument();
    expect(calls("cmd_import_items_csv")).toEqual([{ csv_data: `${header}\n${selected}\n${rejected}` }]);
    await waitFor(() => expect(calls("cmd_list_items_paged").length).toBeGreaterThan(pagedReads));
  });

  it.each(["cashier", "stocker"] as const)("hides spreadsheet import from a %s", async (role) => {
    mount(<ItemList role={role} />, routes.itemVariations);
    await userEvent.click(screen.getByRole("button", { name: "More" }));
    expect(await screen.findByRole("menuitem", { name: "Receive stock" })).toBeVisible();
    expect(screen.queryByRole("menuitem", { name: "Import" })).not.toBeInTheDocument();
    expect(screen.queryByRole("dialog", { name: "Import Variations from Spreadsheet" })).not.toBeInTheDocument();
    expect(calls("cmd_import_items_csv")).toHaveLength(0);
  });

  it("previews only missing selected combinations and leaves the draft after a backend conflict", async () => {
    mount(<GroupDetailPage id={8} role="stocker" />, routes.itemGroup(8));
    await userEvent.click(await screen.findByRole("button", { name: "Bulk create" }));
    const dialog = screen.getByRole("dialog", { name: "Create variations in bulk" });
    for (const name of ["18 mm", "12 mm", "8x4 ft"]) {
      await userEvent.click(within(dialog).getByRole("checkbox", { name }));
    }
    await userEvent.click(within(dialog).getByRole("button", { name: "Preview combinations" }));
    expect(within(dialog).getByText("1 to create · 1 existing")).toBeVisible();
    error = { command: "create_variations_bulk", message: "Catalogue entry conflicts with an existing record or reference" };
    await userEvent.click(within(dialog).getByRole("button", { name: "Create 1 variation" }));
    expect(await within(dialog).findByText(error.message)).toBeVisible();
    expect(within(dialog).getByRole("checkbox", { name: "12 mm" })).toBeChecked();
    expect(calls("create_variations_bulk")).toEqual([{ group_id: 8, variations: [{
      variation_label: "12 mm · 8x4 ft", axis_values: [[11, 111], [12, 120]],
      dimensions: { length: 8, width: 4, unit_id: 3 },
    }] }]);
  });

  it("blocks a 210-combination bulk preview before generating any rows", async () => {
    group.axes = [
      { ...thick, values: values(200, Array.from({ length: 15 }, (_, index) => `Level ${index}`)) },
      { ...size, values: values(300, Array.from({ length: 14 }, (_, index) => `Size ${index}`)) },
    ];
    group.variations = [];
    mount(<GroupDetailPage id={8} role="stocker" />, routes.itemGroup(8));
    await userEvent.click(await screen.findByRole("button", { name: "Bulk create" }));
    const dialog = screen.getByRole("dialog");
    for (const option of within(dialog).getAllByRole("checkbox")) fireEvent.click(option);
    expect(within(dialog).getByText(/210 combinations exceed the limit of 200/)).toBeVisible();
    expect(within(dialog).getByRole("button", { name: "Preview combinations" })).toBeDisabled();
    expect(calls("create_variations_bulk")).toHaveLength(0);
  });

  it("archives a group with sell-through copy and removes structure actions", async () => {
    mount(<GroupDetailPage id={8} role="owner" />, routes.itemGroup(8));
    await userEvent.click(await screen.findByRole("button", { name: "Archive group" }));
    const dialog = screen.getByRole("dialog", { name: "Archive Plywood?" });
    expect(within(dialog).getByText("Existing stock can sell through. No new stock can be received.")).toBeVisible();
    await userEvent.click(within(dialog).getByRole("button", { name: "Archive" }));
    expect(await screen.findByText("Archived · sell-through only")).toBeVisible();
    expect(screen.queryByRole("button", { name: "Add variation" })).not.toBeInTheDocument();
    expect(calls("archive_item_group")).toEqual([{ id: 8 }]);
  });
});
