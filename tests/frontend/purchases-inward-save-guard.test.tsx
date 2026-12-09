// Save-path regressions on the New inward page. The first two booked a whole
// delivery the operator did not ask for:
//  - a second Save press while the first IPC was in flight created a second
//    purchase (double stock, double vendor payable)
//  - Enter, which the entry pad tells the operator adds a line, finalized the
//    purchase instead because useFormShortcuts defaults submitOnEnter to true
// and Esc, which used to clear every line, now only asks before leaving.
// The draft comes back only through the list's "Draft · Open" (?restore=1).
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import { act, fireEvent, render, screen, waitFor, within } from "@testing-library/react";
import { QueryClient, QueryClientProvider } from "@tanstack/react-query";

const api = vi.hoisted(() => ({
  createInward: vi.fn(),
  deleteDraft: vi.fn(),
  outstandingReport: vi.fn(),
  getDraft: vi.fn(),
  saveDraft: vi.fn(),
  lastCost: vi.fn(),
}));

vi.mock("../../src/pos/api", () => api);
vi.mock("../../src/domain/locations/api", () => ({
  listLocations: vi.fn().mockResolvedValue([
    { id: 1, name: "Shop", rack: null, zone: null, is_active: true, created_at: 0 },
  ]),
  listSubLocations: vi.fn().mockResolvedValue([]),
}));
const vendorsApi = vi.hoisted(() => ({ listVendors: vi.fn() }));
vi.mock("../../src/domain/vendors/api", () => vendorsApi);
vi.mock("../../src/domain/units/api", () => ({
  listPurchaseUnits: vi.fn().mockResolvedValue([]),
  listSaleUnits: vi.fn().mockResolvedValue([]),
  getItemPackaging: vi.fn().mockResolvedValue([]),
  setItemPackaging: vi.fn().mockResolvedValue(undefined),
}));
vi.mock("../../src/lib/feedback/toast", () => ({
  toast: {
    promise: (p: Promise<unknown>) => p,
    success: vi.fn(),
    error: vi.fn(),
    warning: vi.fn(),
    info: vi.fn(),
  },
}));
vi.mock("../../src/barcodes/seed", () => ({ seedLabels: vi.fn() }));
vi.mock("@tauri-apps/api/event", () => ({
  listen: vi.fn().mockResolvedValue(() => {}),
}));

import { todayLocalYyyymmdd } from "../../src/lib/date";
import { useSecurity } from "../../src/lib/security/state";
import InwardPage from "../../src/pos/purchases/InwardPage";

// One committed line, restored through the autosave draft so the page mounts
// with Save already enabled without driving the entry pad.
const DRAFT_LINE = {
  row_id: "r1",
  item_id: 1,
  item_name: "Asian · Royale 4L",
  sku_code: "AR4",
  qty: 20,
  unit_type: "pcs",
  unit_code: "pcs",
  cost_price: 85000,
  retail_price: 100000,
  last_retail: 100000,
  purchase_unit_id: null,
  qty_per_purchase_unit: 1,
};

function renderPage() {
  const qc = new QueryClient({ defaultOptions: { queries: { retry: false, gcTime: 0 } } });
  return render(
    <QueryClientProvider client={qc}>
      <InwardPage />
    </QueryClientProvider>,
  );
}

/** Wait until the restored draft line has rendered and Save is live. */
async function saveButton(): Promise<HTMLElement> {
  const btn = await screen.findByTestId("inward-submit");
  await waitFor(() => expect(btn).not.toBeDisabled());
  return btn;
}

describe("InwardPage save guard", () => {
  beforeEach(() => {
    vi.clearAllMocks();
    globalThis.__tauriInvokeMock.mockImplementation(async (command: string) => {
      if (command === "list_categories" || command === "list_brands") return [];
    });
    useSecurity.getState().setSession({
      user: { id: 1, name: "Cashier", role: "cashier" },
      locked: false,
      pinRole: "real",
    });
    api.outstandingReport.mockResolvedValue({ vendors: [], customers: [] });
    api.saveDraft.mockResolvedValue(undefined);
    api.deleteDraft.mockResolvedValue(undefined);
    api.lastCost.mockResolvedValue(null);
    api.getDraft.mockResolvedValue({
      id: 1,
      form_type: "purchase",
      data_json: JSON.stringify({
        draftLines: [DRAFT_LINE], vendorId: null, billNumber: "AP/7", billDate: "2020-01-10", notes: "",
      }),
      updated_at: 0,
    });
    // Never settles: keeps the first save in flight for the whole test.
    api.createInward.mockReturnValue(new Promise(() => {}));
    vendorsApi.listVendors.mockResolvedValue([]);
    window.location.hash = "#/inward/new?restore=1";
  });

  afterEach(() => {
    vi.useRealTimers();
    useSecurity.getState().reset();
  });

  it("ignores a second Save press while the first is still in flight", async () => {
    renderPage();
    const btn = await saveButton();

    fireEvent.click(btn);
    fireEvent.click(btn);
    fireEvent.click(btn);

    expect(api.createInward).toHaveBeenCalledTimes(1);
    expect(btn).toBeDisabled();
  });

  it("does not finalize the purchase when Enter is pressed", async () => {
    renderPage();
    await saveButton();

    fireEvent.keyDown(window, { key: "Enter" });

    expect(api.createInward).not.toHaveBeenCalled();
  });

  it("keeps every line when Esc is pressed, and asks before leaving", async () => {
    renderPage();
    await saveButton();

    fireEvent.keyDown(window, { key: "Escape" });

    expect(screen.getAllByTestId("inward-line")).toHaveLength(1);
    expect(await screen.findByRole("dialog")).toBeInTheDocument();
    expect(window.location.hash).toBe("#/inward/new");
  });

  it("ignores a cashier's restored bill date and opens the new inward after saving", async () => {
    api.createInward.mockResolvedValue({ id: 42, purchase_number: "PINV-0042" });
    renderPage();
    const btn = await saveButton();
    const date = screen.getByRole("textbox", { name: "Bill date" });
    expect(date).toHaveAttribute("readonly");
    expect(date).toHaveValue(todayLocalYyyymmdd());
    fireEvent.click(btn);

    await waitFor(() => expect(window.location.hash).toBe("#/inward/42"));
    expect(api.createInward).toHaveBeenCalledWith(
      expect.objectContaining({
        vendor_id: null,
        date: null,
        bill_number: "AP/7",
        lines: [expect.objectContaining({ item_id: 1, qty: 20, location_id: 1 })],
      }),
    );
  });

  it("sends the date an owner picks when saving with F9", async () => {
    useSecurity.getState().setSession({
      user: { id: 1, name: "Owner", role: "owner" },
      locked: false,
      pinRole: "real",
    });
    api.createInward.mockResolvedValue({ id: 42, purchase_number: "PINV-0042" });
    renderPage();
    await saveButton();

    const picker = screen.getByRole("button", { name: "Bill date" });
    expect(picker).toHaveTextContent("Jan 10, 2020");
    fireEvent.click(picker);
    const calendar = screen.getByRole("dialog", { name: "Choose date" });
    fireEvent.click(within(calendar).getByRole("button", { name: "9 Jan 2020" }));
    expect(picker).toHaveTextContent("Jan 9, 2020");
    fireEvent.keyDown(window, { key: "F9" });

    await waitFor(() => expect(window.location.hash).toBe("#/inward/42"));
    expect(api.createInward).toHaveBeenCalledWith(expect.objectContaining({ date: "2020-01-09" }));
  });

  it("updates the cashier's read-only bill date at local midnight", async () => {
    vi.useFakeTimers();
    vi.setSystemTime(new Date(2026, 0, 10, 23, 59, 59));
    renderPage();
    const date = screen.getByRole("textbox", { name: "Bill date" });
    expect(date).toHaveValue("2026-01-10");

    await act(() => vi.advanceTimersByTimeAsync(1000));

    expect(date).toHaveValue("2026-01-11");
  });

  it("keeps the cashier's draft and allows retry when saving fails", async () => {
    api.createInward.mockRejectedValue(new Error("Could not record inward"));
    renderPage();
    fireEvent.click(await saveButton());

    expect(await screen.findByText("Could not record inward")).toBeInTheDocument();
    expect(screen.getByRole("row", { name: /Asian · Royale 4L/ })).toBeInTheDocument();
    expect(window.location.hash).toBe("#/inward/new");
    expect(await saveButton()).toBeEnabled();
    expect(api.deleteDraft).not.toHaveBeenCalled();
  });

  it("edits and removes a committed line from the keyboard", async () => {
    renderPage();
    await saveButton();
    const row = screen.getByTestId("inward-line");

    row.focus();
    fireEvent.keyDown(row, { key: "Enter" });
    expect(screen.getByTestId("inward-entry")).toBeInTheDocument();
    expect(document.activeElement).toBe(document.getElementById("inward-qty"));

    fireEvent.keyDown(row, { key: "Delete" });
    expect(screen.queryByTestId("inward-line")).toBeNull();
  });

  it("starts empty on plain New inward, and Enter on a typed vendor picks the match", async () => {
    window.location.hash = "#/inward/new";
    vendorsApi.listVendors.mockResolvedValue([{ id: 7, name: "Asian Paints", phone: null }]);
    renderPage();

    const input = await screen.findByRole("combobox", { name: "Vendor" });
    fireEvent.change(input, { target: { value: "asian" } });
    await screen.findByRole("option", { name: /Asian Paints/ });
    fireEvent.keyDown(input, { key: "Enter" });

    expect(await screen.findByRole("button", { name: "Clear vendor" })).toBeInTheDocument();
    expect(screen.getByText("Asian Paints")).toBeInTheDocument();
    expect(api.getDraft).toHaveBeenCalled();
    expect(screen.queryAllByTestId("inward-line")).toHaveLength(0);
  });
});
