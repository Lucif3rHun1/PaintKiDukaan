// Two save-path regressions on the Inward page, both of which booked a whole
// delivery the operator did not ask for:
//  - a second Save press while the first IPC was in flight created a second
//    purchase (double stock, double vendor payable)
//  - Enter, which the entry pad tells the operator adds a line, finalized the
//    purchase instead because useFormShortcuts defaults submitOnEnter to true
import { beforeEach, describe, expect, it, vi } from "vitest";
import { fireEvent, render, screen, waitFor } from "@testing-library/react";
import { QueryClient, QueryClientProvider } from "@tanstack/react-query";

const api = vi.hoisted(() => ({
  listPurchases: vi.fn(),
  createInward: vi.fn(),
  deleteDraft: vi.fn(),
  outstandingReport: vi.fn(),
  getDraft: vi.fn(),
  saveDraft: vi.fn(),
  lastCost: vi.fn(),
  lastRetail: vi.fn(),
}));

vi.mock("../../src/pos/api", () => api);
vi.mock("../../src/domain/items/api", () => ({
  getSetting: vi.fn().mockResolvedValue(null),
  listBrands: vi.fn().mockResolvedValue([]),
  listItems: vi.fn().mockResolvedValue([]),
  previewNextBarcode: vi.fn().mockResolvedValue(""),
  updateItem: vi.fn().mockResolvedValue(undefined),
}));
vi.mock("../../src/domain/locations/api", () => ({
  listLocations: vi.fn().mockResolvedValue([
    { id: 1, name: "Shop", zone: null, is_default: true, is_active: true },
  ]),
}));
vi.mock("../../src/domain/vendors/api", () => ({
  listVendors: vi.fn().mockResolvedValue([]),
}));
vi.mock("../../src/domain/units/api", () => ({
  listPurchaseUnits: vi.fn().mockResolvedValue([]),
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
vi.mock("../../src/barcodes/seed", () => ({
  useLabelBatchSeed: { getState: () => ({ setSeed: vi.fn() }) },
}));
vi.mock("../../src/shell/routes/settings/components/SettingsFields", () => ({
  loadString: vi.fn().mockResolvedValue(""),
}));
vi.mock("../../src/pos/purchases/InwardDialogs", () => ({
  InwardDialogs: () => null,
  useInwardDialogs: () => ({}),
}));
vi.mock("../../src/components/ui/ItemSearchInput", () => ({
  ItemSearchInput: () => null,
}));

import InwardPage from "../../src/pos/purchases/InwardPage";

// One committed line, restored through the autosave draft so the page mounts
// with Save already enabled without driving the entry pad.
const DRAFT_LINE = {
  row_id: "r1",
  item_id: 1,
  qty: 20,
  unit_type: "pcs",
  unit_code: "pcs",
  cost_price: 85000,
  retail_price: 100000,
  last_retail: 100000,
  retail_overridden: false,
  location_id: 1,
  item_query: "Asian Royale 4L",
  purchase_unit_id: null,
  qty_per_purchase_unit: 1,
};

function renderPage() {
  const qc = new QueryClient({ defaultOptions: { queries: { retry: false, gcTime: 0 } } });
  return render(
    <QueryClientProvider client={qc}>
      <InwardPage user={{ id: 1, name: "Owner", role: "owner" }} />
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
    api.listPurchases.mockResolvedValue([]);
    api.outstandingReport.mockResolvedValue({ vendors: [], customers: [] });
    api.saveDraft.mockResolvedValue(undefined);
    api.deleteDraft.mockResolvedValue(undefined);
    api.lastCost.mockResolvedValue(null);
    api.lastRetail.mockResolvedValue(null);
    api.getDraft.mockResolvedValue({
      id: 1,
      form_type: "purchase",
      data_json: JSON.stringify({ draftLines: [DRAFT_LINE], vendorId: null, notes: "" }),
      updated_at: 0,
    });
    // Never settles: keeps the first save in flight for the whole test.
    api.createInward.mockReturnValue(new Promise(() => {}));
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
});
