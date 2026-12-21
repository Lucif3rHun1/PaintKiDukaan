import { StrictMode } from "react";
import { QueryClientProvider } from "@tanstack/react-query";
import { act, fireEvent, render, screen, waitFor, within } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import { freshWriteIntent } from "./write-intent-fixture";
import App from "../../src/App";
import type { Unit } from "../../src/domain/units/api";
import { queryClient } from "../../src/lib/query/queryClient";
import { routes } from "../../src/lib/routes";
import { requestAppLock } from "../../src/lib/security/appLock";
import { useSecurity, type Role } from "../../src/lib/security/state";
import { ThemeProvider } from "../../src/lib/theme";
import { itemGroup } from "../../src/barcodes/labelJobs";
import { useLabelBatch } from "../../src/barcodes/seed";

vi.mock("@tauri-apps/api/event", () => ({
  emit: vi.fn(),
  listen: vi.fn().mockResolvedValue(() => {}),
}));

const generation = "9007199254740993";
const unlockedGeneration = "9007199254740994";
const draft = "Private unsaved entry";
const raw = "12.3";
const item = {
  id: 11, name: "Stored item", sku_code: "AP-1", barcode: null, brand_id: null, category: null,
  sell_unit: "pcs", sell_unit_id: 1, retail_price_paise: 30000, cost_paise: 15000,
  primary_location_id: 1, is_active: true,
};
const formula = {
  id: 22, id_code: "8827", name: "Stored formula", is_active: true,
  with_base: true, base_item_id: 99, base_item_name: "Stored base", retail_price_paise: 31000,
};
const customer = {
  id: 33, name: "Stored customer", phone: "9876543210", is_active: true,
  notes: null, customer_type_id: 1, opening_balance_paise: 32000,
};
const vendor = { id: 44, name: "Stored vendor", phone: null, notes: null, opening_balance: 29000, is_active: true };
const sale = {
  id: 55, no: "INV-55", customer_id: customer.id, customer_name: customer.name, status: "final",
  subtotal: 50000, total: 50000, bill_discount: 0, paid_amount: 0, effective_paid: 0,
  created_at: 1760000000000, items: [], payment_modes: [],
};
const printer = { name: "Test TSPL", use_case: "label", label_width_mm: 50, label_height_mm: 25 };
const emptyPage = { rows: [], total: 0, filtered_total: 0 };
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
const calls = (cmd: string) => __tauriInvokeMock.mock.calls.filter(([name]) => name === cmd);

function wire(role: Role = "owner", overrides: Record<string, unknown> = {}, proof: string | null = generation) {
  const user = { id: role === "owner" ? 1 : 2, name: "Current user", role };
  const responses: Record<string, unknown> = {
    get_lockout_status: () => ({ locked_until: null, server_now: Date.now() }),
    cmd_usb_gate_status: { state: "unsupported", revision: "unsupported", fault: null, incident_review_required: false, pending: [] },
    app_bootstrap: { kind: "unlocked", user_id: user.id, user: user.name, role, generation, pin_role: "real" },
    lock: { source_generation: generation },
    unlock: {
      user, locked: false, pin_role: "real", generation: unlockedGeneration,
      ...(proof !== null ? { resume_from_generation: proof } : {}),
    },
    get_item: ({ id }: { id: number }) => id === item.id ? item : null,
    cmd_get_formula: formula,
    get_customer: customer,
    get_vendor: vendor,
    customer_outstanding: { outstanding: 0 },
    customer_ledger: { rows: [], opening_balance_paise: 0, closing_balance_paise: 0 },
    cmd_list_customers_paged: emptyPage,
    cmd_list_vendors_paged: emptyPage,
    cmd_vendor_ledger: { rows: [], opening_balance_paise: 0, closing_balance_paise: 0 },
    vendor_outstanding: { outstanding: 29000 },
    cmd_get_sale: sale,
    cmd_list_sale_returns_paged: emptyPage,
    cmd_list_sale_payments: [],
    list_label_prints: [],
    cmd_list_formula_sales_paged: emptyPage,
    list_customer_types: [{ id: 1, name: "Retailer", is_active: true }],
    list_vendors: [],
    list_items: [],
    list_brands: [],
    list_categories: [],
    list_locations: [{ id: 1, name: "Shop" }],
    list_sub_locations: [],
    list_units: units,
    get_setting: ({ key }: { key: string }) => key === "shop_name" ? "Stored shop" : null,
    preview_next_barcode: "",
    "plugin:app|version": "0.5.2",
    cmd_update_check: { kind: "upToDate" },
    ...overrides,
  };
  __tauriInvokeMock.mockImplementation(async (command, args) => {
    const response = responses[command];
    return typeof response === "function" ? response(args ?? {}) : response ?? null;
  });
}

function open(hash: string) {
  window.history.replaceState(null, "", hash);
  render(
    <StrictMode>
      <QueryClientProvider client={queryClient}><ThemeProvider><App /></ThemeProvider></QueryClientProvider>
    </StrictMode>,
  );
}

async function lock() {
  const writes = calls("cmd_save_draft").length;
  await act(async () => requestAppLock());
  expect(screen.queryByDisplayValue(draft)).not.toBeInTheDocument();
  expect(screen.queryByDisplayValue(raw)).not.toBeInTheDocument();
  expect(calls("cmd_save_draft")).toHaveLength(writes);
}

async function unlock(user: ReturnType<typeof userEvent.setup>, role: Role = "owner") {
  if (role === "owner") {
    await user.type(screen.getByLabelText("Six digit PIN"), "123456{Enter}");
    return;
  }
  await user.type(screen.getByLabelText("Shop PIN"), "123456");
  await user.type(screen.getByLabelText("Staff PIN"), "654321{Enter}");
  expect(calls("unlock")[0][1]).toMatchObject({ pin: "123456", staff_pin: "654321" });
}

async function typeRaw(user: ReturnType<typeof userEvent.setup>, input: HTMLElement) {
  await user.click(input);
  await user.clear(input);
  await user.type(input, raw);
}

function deferred<T>() {
  let resolve!: (value: T) => void;
  let reject!: (error: Error) => void;
  const promise = new Promise<T>((ok, fail) => { resolve = ok; reject = fail; });
  return { promise, resolve, reject };
}

beforeEach(() => {
  queryClient.clear();
  localStorage.clear();
  useSecurity.getState().reset();
});

describe("idle checkpoint for vendors and payments", () => {
  it("restores a vendor's create dialog with owner-only raw opening balance", async () => {
    await import("../../src/domain/vendors/VendorList");
    wire();
    const user = userEvent.setup();
    open(routes.vendors);
    fireEvent.keyDown(await screen.findByRole("heading", { name: "Vendors" }), { key: "F6" });
    fireEvent.change(await screen.findByLabelText(/^Name/), { target: { value: draft } });
    await typeRaw(user, screen.getByLabelText(/Opening balance/));
    await lock();
    await unlock(user);
    expect(await screen.findByDisplayValue(draft)).toBeInTheDocument();
    expect(screen.getByDisplayValue(raw)).toHaveAttribute("data-money-pending");
    expect(calls("create_vendor")).toHaveLength(0);
  });

  it.each([generation, null])("binds an edit to the vendor record and proof %s", async (proof) => {
    await import("../../src/domain/vendors/VendorDetailPage");
    wire("owner", {}, proof);
    const user = userEvent.setup();
    open(routes.vendor(vendor.id));
    await user.click(await screen.findByRole("button", { name: "Edit" }));
    fireEvent.change(await screen.findByDisplayValue(vendor.name), { target: { value: draft } });
    await lock();
    await unlock(user);
    await screen.findByRole("heading", { name: "Stored Vendor" });
    if (proof) expect(await screen.findByDisplayValue(draft)).toBeInTheDocument();
    else expect(screen.queryByRole("dialog", { name: "Edit vendor" })).not.toBeInTheDocument();
    expect(calls("update_vendor")).toHaveLength(0);
  });

  it("restores a cashier's inward vendor and bill together without retaining owner fields", async () => {
    await import("../../src/pos/purchases/InwardPage");
    wire("cashier", { list_item_groups: [], cmd_list_inward_vendors: [] });
    const user = userEvent.setup();
    open(routes.newInward);
    fireEvent.change(await screen.findByLabelText("Vendor bill no"), { target: { value: "Retained vendor bill" } });
    await user.click(screen.getByRole("button", { name: "New vendor" }));
    const dialog = within(await screen.findByRole("dialog", { name: "New vendor" }));
    fireEvent.change(dialog.getByLabelText(/^Name/), { target: { value: draft } });
    await lock();
    await unlock(user, "cashier");
    expect(await screen.findByDisplayValue(draft)).toBeInTheDocument();
    expect(screen.getByDisplayValue("Retained vendor bill")).toBeInTheDocument();
    expect(screen.queryByLabelText(/Opening balance/)).not.toBeInTheDocument();
  });

  it("re-fetches a vendor selected on the list and restores the raw payment amount", async () => {
    const height = vi.spyOn(Element.prototype, "clientHeight", "get").mockReturnValue(420);
    wire("owner", { cmd_list_vendors_paged: { ...emptyPage, rows: [{ ...vendor, outstanding_paise: 29000 }], total: 1 } });
    const user = userEvent.setup();
    try {
      open(routes.vendors);
      await user.click(await screen.findByRole("button", { name: "Pay" }));
      const dialog = within(await screen.findByRole("dialog", { name: /Pay vendor/ }));
      await typeRaw(user, dialog.getByLabelText(/Amount/));
      await lock();
      await unlock(user);
      expect(await screen.findByDisplayValue(raw)).toHaveAttribute("data-money-pending");
      expect(calls("get_vendor").some(([, args]) => args?.id === vendor.id)).toBe(true);
      expect(calls("record_vendor_payment")).toHaveLength(0);
    } finally {
      height.mockRestore();
    }
  });

  it("does not restore a cashier's customer payment on a different customer route", async () => {
    wire("cashier", { get_customer: ({ id }: { id: number }) => ({ ...customer, id }) });
    const user = userEvent.setup();
    open(routes.customer(customer.id));
    await user.click(await screen.findByRole("button", { name: "Record payment" }));
    await typeRaw(user, await screen.findByLabelText(/Amount/));
    await lock();
    act(() => {
      window.history.replaceState(null, "", routes.customer(92));
      window.dispatchEvent(new HashChangeEvent("hashchange"));
    });
    await unlock(user, "cashier");
    await screen.findByRole("heading", { name: "Stored Customer" });
    expect(screen.queryByRole("dialog", { name: /Record payment/ })).not.toBeInTheDocument();
    expect(screen.queryByDisplayValue(raw)).not.toBeInTheDocument();
  });

  it("leaves an interrupted bill payment blocked even when fresh data shows the bill paid", async () => {
    await import("../../src/pos/sales/SaleDetailPage");
    const pending = deferred<{ outstanding: number }>();
    let stored = sale;
    wire("cashier", {
      cmd_get_sale: () => stored,
      cmd_write_intent: freshWriteIntent("record_customer_payment"),
      record_customer_payment: () => pending.promise,
      customer_outstanding: () => ({ outstanding: stored.total - stored.effective_paid }),
    });
    const user = userEvent.setup();
    open(routes.sale(sale.id));
    await user.click(await screen.findByRole("button", { name: "Record payment" }));
    const dialog = within(await screen.findByRole("dialog", { name: /Record payment/ }));
    fireEvent.change(dialog.getByLabelText("Notes"), { target: { value: draft } });
    await user.click(dialog.getByRole("button", { name: "Record payment" }));
    expect(calls("record_customer_payment")[0][1]).toMatchObject({ args: { sale_id: sale.id, customer_id: customer.id } });

    await lock();
    stored = { ...sale, paid_amount: 50000, effective_paid: 50000 };
    await unlock(user, "cashier");
    expect(await screen.findByText("Check whether this payment was recorded")).toBeInTheDocument();
    await act(async () => pending.resolve({ outstanding: 999999 }));
    const resumed = within(screen.getByRole("dialog", { name: /Record payment/ }));
    const button = resumed.getByRole("button", { name: "Record payment" });
    expect(button).toBeDisabled();
    fireEvent.keyDown(resumed.getByLabelText("Notes"), { key: "F9" });
    fireEvent.keyDown(resumed.getByLabelText("Notes"), { key: "s", ctrlKey: true });
    expect(calls("record_customer_payment")).toHaveLength(1);
    expect(calls("cmd_list_sale_payments").length).toBeGreaterThan(1);
    expect(screen.queryByText(/received from/)).not.toBeInTheDocument();
    expect(screen.queryByText(/9,999\.99/)).not.toBeInTheDocument();
  });
});

describe("idle checkpoint for label composition and irreversible jobs", () => {
  async function queueCustom(user: ReturnType<typeof userEvent.setup>) {
    await user.click(await screen.findByRole("tab", { name: "Custom" }, { timeout: 3500 }));
    fireEvent.change(screen.getByLabelText(/^Text/), { target: { value: draft } });
    await user.click(screen.getByRole("button", { name: /Add 1 custom label/ }));
  }

  it.each([generation, "9007199254740992"])("restores only the proven label batch and edited layout (%s)", async (proof) => {
    wire("owner", {}, proof);
    const user = userEvent.setup();
    open(routes.labels);
    await queueCustom(user);
    fireEvent.change(screen.getByLabelText("Spacing"), { target: { value: "4.5" } });
    await lock();
    expect(useLabelBatch.getState().groups).toHaveLength(0);
    expect(calls("set_setting")).toHaveLength(0);
    await unlock(user);
    await screen.findByRole("heading", { name: "Barcode labels" });
    if (proof === generation) {
      expect(await screen.findByDisplayValue(draft)).toBeInTheDocument();
      expect(screen.getByLabelText("Spacing")).toHaveValue(4.5);
      expect(screen.getByRole("button", { name: "Print 1 label" })).toBeEnabled();
    } else {
      expect(screen.queryByDisplayValue(draft)).not.toBeInTheDocument();
      expect(screen.getByRole("button", { name: "Print 0 labels" })).toBeDisabled();
    }
    expect(calls("set_setting")).toHaveLength(0);
    expect(calls("cmd_print_raw")).toHaveLength(0);
  });

  it.each(["print", "history"] as const)("never restarts an interrupted %s or writes more history", async (operation) => {
    const pending = deferred<number>();
    wire("owner", {
      cmd_get_default_printer: printer,
      ...(operation === "print" ? { cmd_print_raw: () => pending.promise } : { record_label_print: () => pending.promise }),
    });
    const user = userEvent.setup();
    open(routes.labels);
    await screen.findByRole("heading", { name: "Barcode labels" });
    await waitFor(() => expect(calls("cmd_get_default_printer").length).toBeGreaterThan(0));
    act(() => useLabelBatch.getState().add([11, 12].map((id) => itemGroup({
      itemId: id, itemName: `Label item ${id}`, barcode: `AP${id}`, sku: `SKU${id}`, line1: "", line2: "", count: 1,
    }))));
    await user.click(screen.getByRole("button", { name: "Print 2 labels" }));
    await waitFor(() => expect(calls(operation === "print" ? "cmd_print_raw" : "record_label_print")).toHaveLength(1));

    await lock();
    expect(useLabelBatch.getState().groups).toHaveLength(0);
    expect(screen.queryByText("Label item 11")).not.toBeInTheDocument();
    await unlock(user);
    expect(await screen.findByText("Check the interrupted label batch")).toBeInTheDocument();
    await act(async () => pending.resolve(1));
    expect(screen.getByRole("button", { name: /^(Reprint|Print) 2 labels$/ })).toBeDisabled();
    expect(screen.getByRole("button", { name: "Download PDF" })).toBeDisabled();
    fireEvent.keyDown(document.body, { key: "F9" });
    expect(calls("cmd_print_raw")).toHaveLength(1);
    expect(calls("record_label_print")).toHaveLength(operation === "history" ? 1 : 0);
    expect(useLabelBatch.getState().unsaved).toHaveLength(0);
    expect(screen.queryByText(/Sent 2 labels/)).not.toBeInTheDocument();
    if (operation === "print") {
      act(() => {
        window.history.replaceState(null, "", routes.vendors);
        window.dispatchEvent(new HashChangeEvent("hashchange"));
      });
      await screen.findByRole("heading", { name: "Vendors" });
      act(() => {
        window.history.replaceState(null, "", routes.labels);
        window.dispatchEvent(new HashChangeEvent("hashchange"));
      });
      expect(await screen.findByRole("button", { name: "Print 2 labels" })).toBeDisabled();
    }
  });

  it("does not start a PDF download after locking during its build", async () => {
    const urlFactory = Object.getOwnPropertyDescriptor(URL, "createObjectURL");
    const createUrl = vi.fn(() => "blob:label");
    Object.defineProperty(URL, "createObjectURL", { configurable: true, value: createUrl });
    try {
      wire();
      const user = userEvent.setup();
      open(routes.labels);
      await queueCustom(user);
      await act(async () => {
        fireEvent.click(screen.getByRole("button", { name: "Download PDF" }));
        await requestAppLock();
      });
      await unlock(user);
      expect(await screen.findByText(/A PDF may already have downloaded/)).toBeInTheDocument();
      expect(screen.getByRole("button", { name: "Download PDF" })).toBeDisabled();
      expect(createUrl).not.toHaveBeenCalled();
      expect(calls("record_label_print")).toHaveLength(0);
    } finally {
      if (urlFactory) Object.defineProperty(URL, "createObjectURL", urlFactory);
      else Reflect.deleteProperty(URL, "createObjectURL");
    }
  });
});
afterEach(() => queryClient.clear());

describe("idle checkpoint for item, formula, customer and shop editors", () => {
  it("restores the owner's new item and raw retail price without creating stock or an item", async () => {
    wire();
    const user = userEvent.setup();
    open(routes.newItem);
    fireEvent.change(await screen.findByLabelText(/^Name/), { target: { value: draft } });
    await typeRaw(user, screen.getByLabelText(/Retail price/));

    await lock();
    expect(screen.queryByLabelText(/Retail price/)).not.toBeInTheDocument();
    await unlock(user);
    expect(await screen.findByDisplayValue(draft)).toBeInTheDocument();
    expect(screen.getByDisplayValue(raw)).toHaveAttribute("data-money-pending");
    expect(calls("create_item")).toHaveLength(0);
    expect(calls("cmd_adjust_stock")).toHaveLength(0);
  });

  it("restores a stocker's exact item edit over a fresh record load without showing owner fields", async () => {
    wire("stocker");
    const user = userEvent.setup();
    open(routes.editItem(item.id));
    fireEvent.change(await screen.findByDisplayValue(item.name), { target: { value: draft } });

    await lock();
    await unlock(user, "stocker");
    expect(await screen.findByDisplayValue(draft)).toBeInTheDocument();
    expect(calls("get_item").filter(([, args]) => args?.id === item.id).length).toBeGreaterThan(1);
    expect(screen.queryByLabelText(/Cost price/)).not.toBeInTheDocument();
    expect(screen.queryByLabelText(/Retail price/)).not.toBeInTheDocument();
  });

  it.each([
    { proof: generation, restored: draft },
    { proof: null, restored: "" },
    { proof: "9007199254740992", restored: "" },
  ])("restores formula create only with matching proof ($proof)", async ({ proof, restored }) => {
    wire("owner", {}, proof);
    const user = userEvent.setup();
    open(routes.newFormula);
    fireEvent.change(await screen.findByLabelText(/Shade ID/), { target: { value: draft } });

    await lock();
    await unlock(user);
    expect(await screen.findByLabelText(/Shade ID/)).toHaveValue(restored);
  });

  it("reopens an exact formula edit, keeps the selected missing base and does not restore its close confirmation", async () => {
    wire();
    const user = userEvent.setup();
    open(routes.formula(formula.id));
    await screen.findByRole("heading", { name: /Stored formula/ });
    fireEvent.keyDown(document.body, { key: "F4" });
    fireEvent.change(await screen.findByDisplayValue(formula.name), { target: { value: draft } });
    await typeRaw(user, screen.getByLabelText(/Retail price/));
    await user.click(screen.getByRole("button", { name: "Cancel" }));
    expect(await screen.findByRole("dialog", { name: "Unsaved changes" })).toBeInTheDocument();

    await lock();
    await unlock(user);
    expect(await screen.findByDisplayValue(draft)).toBeInTheDocument();
    expect(screen.queryByRole("dialog", { name: "Unsaved changes" })).not.toBeInTheDocument();
    expect(await screen.findByText(/Base item unavailable/)).toBeInTheDocument();
    expect(screen.getByText("Item #99")).toBeInTheDocument();
    expect(screen.getByRole("button", { name: "Save" })).toBeDisabled();
    expect(calls("cmd_update_formula")).toHaveLength(0);
  });

  it("reopens customer create and preserves the owner's uncommitted opening balance", async () => {
    await import("../../src/domain/customers/CustomerList");
    wire();
    const user = userEvent.setup();
    open(routes.customers);
    fireEvent.keyDown(await screen.findByRole("heading", { name: "Customers" }), { key: "F6" });
    fireEvent.change(await screen.findByLabelText(/^Name/), { target: { value: draft } });
    await typeRaw(user, screen.getByLabelText(/Opening balance/));

    await lock();
    await unlock(user);
    expect(await screen.findByDisplayValue(draft)).toBeInTheDocument();
    expect(screen.getByDisplayValue(raw)).toHaveAttribute("data-money-pending");
    expect(calls("create_customer")).toHaveLength(0);
  });

  it("reopens a cashier's customer edit over a refetch and never renders owner fields", async () => {
    wire("cashier");
    const user = userEvent.setup();
    open(routes.customer(customer.id));
    await screen.findByRole("heading", { name: "Stored Customer" });
    fireEvent.keyDown(document.body, { key: "F4" });
    fireEvent.change(await screen.findByDisplayValue(customer.name), { target: { value: draft } });

    await lock();
    await unlock(user, "cashier");
    expect(await screen.findByDisplayValue(draft)).toBeInTheDocument();
    expect(screen.getByDisplayValue(customer.phone)).toBeInTheDocument();
    expect(screen.queryByLabelText(/Opening balance/)).not.toBeInTheDocument();
    expect(screen.queryByRole("button", { name: "Add customer" })).not.toBeInTheDocument();
    expect(calls("update_customer")).toHaveLength(0);
  });

  it("does not turn a missing edited item into a create", async () => {
    let current = item as typeof item | null;
    wire("owner", { get_item: () => current });
    const user = userEvent.setup();
    open(routes.editItem(item.id));
    fireEvent.change(await screen.findByDisplayValue(item.name), { target: { value: draft } });

    await lock();
    current = null;
    await unlock(user);
    expect(await screen.findByText("Item not found")).toBeInTheDocument();
    expect(screen.queryByRole("button", { name: "Save" })).not.toBeInTheDocument();
  });

  it("does not apply the released item checkpoint to a different item route", async () => {
    wire("owner", { get_item: ({ id }: { id: number }) => id === item.id ? item : { ...item, id, name: "Other record" } });
    const user = userEvent.setup();
    open(routes.editItem(item.id));
    fireEvent.change(await screen.findByDisplayValue(item.name), { target: { value: draft } });

    await lock();
    act(() => {
      window.history.replaceState(null, "", routes.editItem(19));
      window.dispatchEvent(new HashChangeEvent("hashchange"));
    });
    await unlock(user);
    expect(await screen.findByDisplayValue("Other record")).toBeInTheDocument();
    expect(screen.queryByDisplayValue(draft)).not.toBeInTheDocument();
  });

  it("restores shop info over fresh settings without writing them during lock or hydration", async () => {
    await import("../../src/shell/routes/Settings");
    wire();
    const user = userEvent.setup();
    open(routes.settings("shop/shop-info"));
    fireEvent.change(await screen.findByLabelText("Shop name"), { target: { value: draft } });

    await lock();
    await unlock(user);
    expect(await screen.findByDisplayValue(draft)).toBeInTheDocument();
    expect(calls("set_setting")).toHaveLength(0);
  });

  it("stops a shop save after the in-flight setting and blocks replay", async () => {
    await import("../../src/shell/routes/Settings");
    const pending = deferred<null>();
    wire("owner", { set_setting: () => pending.promise });
    const user = userEvent.setup();
    open(routes.settings("shop/shop-info"));
    fireEvent.change(await screen.findByLabelText("Shop name"), { target: { value: draft } });
    await user.click(screen.getByRole("button", { name: "Save" }));
    expect(calls("set_setting")).toHaveLength(1);

    await lock();
    await unlock(user);
    expect(await screen.findByText("Check whether the last submission saved")).toBeInTheDocument();
    await act(async () => pending.resolve(null));
    fireEvent.keyDown(document.body, { key: "s", ctrlKey: true });
    expect(calls("set_setting")).toHaveLength(1);
    expect(screen.getByRole("button", { name: "Save" })).toBeDisabled();
    expect(screen.queryByText("Shop info saved")).not.toBeInTheDocument();
  });

  it.each(["success", "failure"] as const)("suppresses stale item save %s and never replays an interrupted create", async (outcome) => {
    const pending = deferred<typeof item>();
    wire("owner", { create_item: () => pending.promise });
    const user = userEvent.setup();
    open(routes.newItem);
    fireEvent.change(await screen.findByLabelText(/^Name/), { target: { value: draft } });
    const location = screen.getByLabelText(/Primary location/);
    await waitFor(() => expect(location).toHaveValue("1"));
    fireEvent.change(screen.getByLabelText(/^Quantity/), { target: { value: "7" } });
    await user.click(screen.getByRole("button", { name: "Save" }));
    expect(calls("create_item")).toHaveLength(1);

    await lock();
    await unlock(user);
    expect(await screen.findByText("Check whether the last submission saved")).toBeInTheDocument();
    await act(async () => outcome === "success" ? pending.resolve(item) : pending.reject(new Error("Old write failed")));
    fireEvent.keyDown(document.body, { key: "F9" });
    expect(calls("create_item")).toHaveLength(1);
    expect(calls("cmd_adjust_stock")).toHaveLength(0);
    expect(window.location.hash).toBe(routes.newItem);
    expect(screen.queryByText(`Added ${item.name}`)).not.toBeInTheDocument();
    expect(screen.queryByText("Old write failed")).not.toBeInTheDocument();
  });

  it("suppresses stale formula success feedback and navigation after resuming", async () => {
    const pending = deferred<typeof formula>();
    wire("owner", { cmd_create_formula: () => pending.promise });
    const user = userEvent.setup();
    open(routes.newFormula);
    fireEvent.change(await screen.findByLabelText(/Shade ID/), { target: { value: formula.id_code } });
    await user.click(screen.getByRole("button", { name: "Save" }));
    expect(calls("cmd_create_formula")).toHaveLength(1);

    await lock();
    await unlock(user);
    expect(await screen.findByText("Check whether the last submission saved")).toBeInTheDocument();
    await act(async () => pending.resolve(formula));
    expect(screen.getByRole("button", { name: "Save" })).toBeDisabled();
    expect(screen.queryByText(`Added ${formula.id_code}`)).not.toBeInTheDocument();
    expect(window.location.hash).toBe(routes.newFormula);
    expect(calls("cmd_create_formula")).toHaveLength(1);
  });
});

describe("idle checkpoint composes nested editor and host form", () => {
  it.each([
    { button: "Item", dialog: "New item", field: /^Name/, price: /Retail price/ },
    { button: "Shade", dialog: "New formula", field: /Shade ID/, price: /Retail price/ },
  ])("restores the sale cart and nested $dialog together", async ({ button, dialog, field, price }) => {
    wire();
    const user = userEvent.setup();
    open(routes.newSale);
    await user.click(await screen.findByRole("tab", { name: "FBill" }));
    await user.click(screen.getByRole("button", { name: "Custom line" }));
    fireEvent.change(screen.getByRole("textbox", { name: "Line 1 name" }), { target: { value: "Retained bill line" } });
    await user.click(screen.getByRole("button", { name: button }));
    const nested = within(await screen.findByRole("dialog", { name: dialog }));
    fireEvent.change(nested.getByLabelText(field), { target: { value: draft } });
    await typeRaw(user, nested.getByLabelText(price));

    await lock();
    expect(screen.queryByDisplayValue("Retained bill line")).not.toBeInTheDocument();
    await unlock(user);
    const resumed = within(await screen.findByRole("dialog", { name: dialog }));
    expect(resumed.getByLabelText(field)).toHaveValue(draft);
    expect(resumed.getByDisplayValue(raw)).toHaveAttribute("data-money-pending");
    expect(screen.getByDisplayValue("Retained bill line")).toBeInTheDocument();
  });

  it("restores an inward bill number and nested quick variation together for a cashier", async () => {
    const group = { id: 71, name: "Grouped paint", is_active: true, price_basis: "per_unit", stock_unit_id: 1, sell_unit_id: 1, axes: [], variations: [] };
    wire("cashier", { list_item_groups: [group], get_item_group: group, cmd_list_inward_vendors: [] });
    const user = userEvent.setup();
    open(routes.newInward);
    fireEvent.change(await screen.findByLabelText("Vendor bill no"), { target: { value: "Retained inward" } });
    await user.click(screen.getByRole("combobox", { name: "Search product group" }));
    await user.click(await screen.findByRole("option", { name: group.name }));
    await user.keyboard("{Escape}");
    await user.click(screen.getByRole("button", { name: "Create missing variation" }));
    fireEvent.change(within(await screen.findByRole("dialog", { name: /New variation/ })).getByLabelText("Variation name"), {
      target: { value: draft },
    });

    await lock();
    expect(screen.queryByDisplayValue("Retained inward")).not.toBeInTheDocument();
    await unlock(user, "cashier");
    expect(await screen.findByDisplayValue(draft)).toBeInTheDocument();
    expect(screen.getByDisplayValue("Retained inward")).toBeInTheDocument();
    expect(screen.queryByLabelText(/Cost price/)).not.toBeInTheDocument();
    expect(calls("create_variation")).toHaveLength(0);
  });

  it("restores a cashier's nested customer without replaying an interrupted create or selecting its late result", async () => {
    const pending = deferred<typeof customer>();
    wire("cashier", { create_customer: () => pending.promise });
    const user = userEvent.setup();
    open(routes.newSale);
    await user.click(await screen.findByRole("tab", { name: "FBill" }));
    await user.click(screen.getByRole("button", { name: "Custom line" }));
    fireEvent.change(screen.getByRole("textbox", { name: "Line 1 name" }), { target: { value: "Retained bill line" } });
    await user.click(screen.getByRole("button", { name: "Change" }));
    await user.click(screen.getByRole("combobox", { name: "Search customer" }));
    await user.click(await screen.findByRole("option", { name: "New customer" }));
    const nested = within(await screen.findByRole("dialog", { name: "New customer" }));
    fireEvent.change(nested.getByLabelText(/^Name/), { target: { value: draft } });
    fireEvent.change(nested.getByLabelText(/^Phone/), { target: { value: customer.phone } });
    await user.click(nested.getByRole("button", { name: "Add customer" }));
    expect(calls("create_customer")).toHaveLength(1);

    await lock();
    await unlock(user, "cashier");
    expect(await screen.findByText("Check whether the last submission saved")).toBeInTheDocument();
    await act(async () => pending.resolve(customer));
    expect(screen.getByRole("button", { name: "Add customer" })).toBeDisabled();
    expect(screen.getByDisplayValue(draft)).toBeInTheDocument();
    expect(screen.getByDisplayValue("Retained bill line")).toBeInTheDocument();
    expect(screen.queryByText(`Customer "${customer.name}" created`)).not.toBeInTheDocument();
    expect(screen.queryByText("Stored Customer")).not.toBeInTheDocument();
    expect(calls("create_customer")).toHaveLength(1);
  });
});
