// @ts-nocheck
import { describe, it, expect, vi, beforeEach } from "vitest";
import { render, screen, waitFor, within } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { QueryClient, QueryClientProvider } from "@tanstack/react-query";
import type { Brand, Location } from "../../src/domain/types";
import type { Unit } from "../../src/domain/units/api";
import { useSecurity } from "../../src/lib/security/state";

/* ── mocks ─────────────────────────────────────────────────────────── */

const ipcMocks = vi.hoisted(() => ({
  addLocation: vi.fn(),
  removeLocation: vi.fn(),
  createSubLocation: vi.fn(),
  deactivateSubLocation: vi.fn(),
  addCustomerType: vi.fn(),
  removeCustomerType: vi.fn(),
}));

const tauriInvokeMock = vi.fn();
vi.mock("../../src/lib/security/tauri", () => ({
  tauriInvoke: (...args: unknown[]) => tauriInvokeMock(...args),
}));

const unitsApiMocks = vi.hoisted(() => ({
  listUnits: vi.fn(),
  createUnit: vi.fn(),
  updateUnit: vi.fn(),
  deactivateUnit: vi.fn(),
}));

const locationsApiMocks = vi.hoisted(() => ({
  listLocations: vi.fn(),
  listSubLocations: vi.fn(),
  renameLocation: vi.fn(),
}));

const customerTypesApiMocks = vi.hoisted(() => ({ listCustomerTypes: vi.fn() }));

const apiMocks = vi.hoisted(() => ({
  listBrands: vi.fn(),
  listBrandsPaged: vi.fn(),
  createBrand: vi.fn(),
  deactivateBrand: vi.fn(),
  updateBrandCodePrefix: vi.fn(),
}));

const toastMocks = vi.hoisted(() => ({
  toast: {
    success: vi.fn(),
    error: vi.fn(),
    info: vi.fn(),
    warning: vi.fn(),
  },
}));

vi.mock("../../src/shell/lib/ipc", () => ({ ipc: ipcMocks }));
vi.mock("../../src/domain/locations/api", () => locationsApiMocks);
vi.mock("../../src/domain/customerTypes/api", () => customerTypesApiMocks);
vi.mock("../../src/domain/units/api", () => ({
  ...unitsApiMocks,
  unitRegistryQuery: {
    queryKey: ["sale-units", "registry"],
    queryFn: () => unitsApiMocks.listUnits(true),
  },
}));
vi.mock("../../src/domain/items/api", () => apiMocks);
vi.mock("../../src/lib/feedback/toast", () => toastMocks);

import {
  LocationsSettings,
  CustomerTypesSettings,
  CatalogUnitsSettings,
} from "../../src/shell/routes/settings/CatalogSettings";
import { BrandAdmin } from "../../src/domain/items/BrandAdmin";

/* ── helpers ───────────────────────────────────────────────────────── */

function createWrapper() {
  const queryClient = new QueryClient({
    defaultOptions: { queries: { retry: false, gcTime: 0 } },
  });
  return function Wrapper({ children }: { children: React.ReactNode }) {
    return (
      <QueryClientProvider client={queryClient}>{children}</QueryClientProvider>
    );
  };
}

const SAMPLE_BRANDS: Brand[] = [
  { id: 1, name: "Asian Paints", prefix: "AP", next_seq: 5 },
  { id: 2, name: "Berger", prefix: "BG", next_seq: 12 },
];

const SAMPLE_UNITS: Unit[] = [
  { id: 1, code: "kg", label: "Kilogram", dimension: "mass", dimension_class: "mass", base_code: "kg", factor_to_base: 1,
    quantity_precision: 3, is_sellable: true, is_purchase_packaging: false, is_preset: true, is_active: true, created_at: 0, updated_at: 0 },
  { id: 2, code: "L", label: "Litre", dimension: "volume", dimension_class: "volume", base_code: "L", factor_to_base: 1,
    quantity_precision: 3, is_sellable: true, is_purchase_packaging: false, is_preset: true, is_active: true, created_at: 0, updated_at: 0 },
  { id: 3, code: "old", label: "Deprecated", dimension: "mass", dimension_class: "mass", base_code: "kg", factor_to_base: 2,
    quantity_precision: 0, is_sellable: true, is_purchase_packaging: false, is_preset: false, is_active: false, created_at: 0, updated_at: 0 },
];

const SAMPLE_LOCATIONS: Location[] = [
  { id: 1, name: "Warehouse", rack: null, zone: "Godown", is_active: true, created_at: "2025-01-01" },
  { id: 2, name: "Counter", rack: null, zone: "Shop", is_active: true, created_at: "2025-01-01" },
];

beforeEach(() => {
  useSecurity.getState().setSession({ user: { id: 1, name: "Owner", role: "owner" }, locked: false, pinRole: "real" });
  tauriInvokeMock.mockReset().mockResolvedValue(undefined);
  locationsApiMocks.listLocations.mockReset().mockResolvedValue([]);
  locationsApiMocks.renameLocation.mockReset().mockResolvedValue(SAMPLE_LOCATIONS[0]);
  ipcMocks.addLocation.mockReset().mockResolvedValue(undefined);
  ipcMocks.removeLocation.mockReset().mockResolvedValue(undefined);
  locationsApiMocks.listSubLocations.mockReset().mockResolvedValue([]);
  ipcMocks.createSubLocation.mockReset().mockResolvedValue(undefined);
  ipcMocks.deactivateSubLocation.mockReset().mockResolvedValue(undefined);
  customerTypesApiMocks.listCustomerTypes.mockReset().mockResolvedValue([]);
  ipcMocks.addCustomerType.mockReset().mockResolvedValue([]);
  ipcMocks.removeCustomerType.mockReset().mockResolvedValue([]);
  unitsApiMocks.listUnits.mockReset().mockResolvedValue([]);
  unitsApiMocks.createUnit.mockReset().mockResolvedValue(SAMPLE_UNITS[0]);
  unitsApiMocks.updateUnit.mockReset().mockResolvedValue(SAMPLE_UNITS[0]);
  unitsApiMocks.deactivateUnit.mockReset().mockResolvedValue(undefined);
  apiMocks.listBrands.mockReset().mockResolvedValue([]);
  apiMocks.listBrandsPaged.mockReset().mockResolvedValue({ rows: [], total: 0 });
  apiMocks.createBrand.mockReset().mockResolvedValue(SAMPLE_BRANDS[0]);
  apiMocks.deactivateBrand.mockReset().mockResolvedValue(undefined);
  apiMocks.updateBrandCodePrefix.mockReset().mockResolvedValue(SAMPLE_BRANDS[0]);
  toastMocks.toast.success.mockReset();
  toastMocks.toast.error.mockReset();
});

/* ── 1. Soft-delete dependency handling ────────────────────────────── */

describe("Soft-delete dependency handling", () => {
  it("location removal calls ipc.removeLocation (soft-delete)", async () => {
    locationsApiMocks.listLocations.mockResolvedValue(SAMPLE_LOCATIONS);
    ipcMocks.removeLocation.mockResolvedValue(undefined);
    const user = userEvent.setup();
    const wrapper = createWrapper();
    render(<LocationsSettings />, { wrapper });

    await screen.findByText("Warehouse");

    const removeBtn = await screen.findByRole("button", { name: /remove.*warehouse/i });
    await user.click(removeBtn);
    await user.click(screen.getByRole("button", { name: "Remove" }));

    await waitFor(() => {
      expect(ipcMocks.removeLocation).toHaveBeenCalledWith("Warehouse");
    });
    expect(toastMocks.toast.success).toHaveBeenCalledWith("Location removed");
  });

  it("unit deactivation calls deactivateUnit (not delete)", async () => {
    unitsApiMocks.listUnits.mockResolvedValue(SAMPLE_UNITS);
    const user = userEvent.setup();
    const wrapper = createWrapper();
    render(<CatalogUnitsSettings />, { wrapper });

    await screen.findByText("kg");

    const deactivate = screen.getByRole("button", { name: "Deactivate Kilogram" });
    expect(deactivate).not.toBeDisabled();
    await user.click(deactivate);

    await waitFor(() => {
      expect(unitsApiMocks.deactivateUnit).toHaveBeenCalledWith(1);
    });
    await waitFor(() => expect(toastMocks.toast.success).toHaveBeenCalledWith("Unit deactivated"));
  });

  it("brand deactivation calls deactivateBrand (soft-delete)", async () => {
    apiMocks.listBrands.mockResolvedValue(SAMPLE_BRANDS);
    apiMocks.listBrandsPaged.mockResolvedValue({ rows: SAMPLE_BRANDS, total: SAMPLE_BRANDS.length });
    const user = userEvent.setup();
    render(<BrandAdmin role="owner" />, { wrapper: createWrapper() });

    await screen.findByText("Asian Paints");

    const deactivateBtns = screen.getAllByRole("button", { name: "Deactivate" });
    await user.click(deactivateBtns[0]);

    await waitFor(() => {
      expect(apiMocks.deactivateBrand).toHaveBeenCalledWith(1);
    });
    await waitFor(() => {
      expect(screen.getByText(/brand deactivated/i)).toBeInTheDocument();
    });
  });

  it("inactive units stay visible with reactivate instead of deactivate", async () => {
    unitsApiMocks.listUnits.mockResolvedValue(SAMPLE_UNITS);
    const wrapper = createWrapper();
    render(<CatalogUnitsSettings />, { wrapper });

    const inactive = within(await screen.findByRole("row", { name: /Deprecated/ }));
    expect(inactive.getByText("Inactive")).toBeInTheDocument();
    expect(inactive.queryByRole("button", { name: /^Deactivate/ })).not.toBeInTheDocument();
    expect(inactive.getByRole("button", { name: "Reactivate Deprecated" })).toBeInTheDocument();
    expect(screen.getAllByRole("button", { name: /^Deactivate/ })).toHaveLength(SAMPLE_UNITS.filter((u) => u.is_active).length);
    expect(unitsApiMocks.listUnits).toHaveBeenCalledWith(true);
  });
});

/* ── 2. Validation edge cases ──────────────────────────────────────── */

describe("Validation edge cases", () => {
  it("empty location name silently does nothing", async () => {
    const user = userEvent.setup();
    const wrapper = createWrapper();
    render(<LocationsSettings />, { wrapper });

    await screen.findByPlaceholderText(/New location name/);

    const addBtn = screen.getByRole("button", { name: "Add" });
    await user.click(addBtn);

    expect(ipcMocks.addLocation).not.toHaveBeenCalled();
  });

  it("whitespace-only location name silently does nothing", async () => {
    const user = userEvent.setup();
    const wrapper = createWrapper();
    render(<LocationsSettings />, { wrapper });

    await screen.findByPlaceholderText(/New location name/);

    await user.type(screen.getByPlaceholderText(/New location name/), "   ");
    await user.click(screen.getByRole("button", { name: "Add" }));

    expect(ipcMocks.addLocation).not.toHaveBeenCalled();
  });

  it("empty unit code and label does not invoke createUnit (button disabled)", async () => {
    unitsApiMocks.listUnits.mockResolvedValue([]);
    const wrapper = createWrapper();
    render(<CatalogUnitsSettings />, { wrapper });

    const createBtn = await screen.findByRole("button", { name: "Add unit" });
    expect(createBtn).toBeDisabled();
    expect(unitsApiMocks.createUnit).not.toHaveBeenCalled();
  });

  it("brand prefix rejects special characters", async () => {
    apiMocks.listBrands.mockResolvedValue([]);
    const user = userEvent.setup();
    render(<BrandAdmin role="owner" />, { wrapper: createWrapper() });

    await screen.findByLabelText(/Brand name/i);

    await user.type(screen.getByLabelText(/Brand name/i), "Test Brand");
    await user.type(screen.getByLabelText(/Code prefix/i), "A@#");
    await user.click(screen.getByRole("button", { name: "Add brand" }));

    await waitFor(() => {
      expect(screen.getByText("Prefix must be alphanumeric.")).toBeInTheDocument();
    });
    expect(apiMocks.createBrand).not.toHaveBeenCalled();
  });

  it("brand prefix enforces max length via HTML attribute", async () => {
    apiMocks.listBrands.mockResolvedValue([]);
    render(<BrandAdmin role="owner" />, { wrapper: createWrapper() });

    await screen.findByLabelText(/Code prefix/i);

    const prefixInput = screen.getByLabelText(/Code prefix/i);
    expect(prefixInput).toHaveAttribute("maxlength", "4");
  });

  it("brand name required before add", async () => {
    apiMocks.listBrands.mockResolvedValue([]);
    const user = userEvent.setup();
    render(<BrandAdmin role="owner" />, { wrapper: createWrapper() });

    await screen.findByLabelText(/Brand name/i);

    await user.type(screen.getByLabelText(/Code prefix/i), "AB");
    await user.keyboard("{Enter}");

    await waitFor(() => {
      expect(screen.getByText("Brand name is required.")).toBeInTheDocument();
    });
    expect(apiMocks.createBrand).not.toHaveBeenCalled();
  });

  it("brand edit prefix validates empty prefix", async () => {
    apiMocks.listBrands.mockResolvedValue(SAMPLE_BRANDS);
    apiMocks.listBrandsPaged.mockResolvedValue({ rows: SAMPLE_BRANDS, total: SAMPLE_BRANDS.length });
    const user = userEvent.setup();
    render(<BrandAdmin role="owner" />, { wrapper: createWrapper() });

    await screen.findByText("Asian Paints");

    const editBtns = screen.getAllByRole("button", { name: "Edit prefix" });
    await user.click(editBtns[0]);

    const prefixInput = screen.getByDisplayValue("AP");
    await user.clear(prefixInput);
    await user.click(screen.getByRole("button", { name: "Save" }));

    await waitFor(() => {
      expect(screen.getByText("Prefix can't be blank.")).toBeInTheDocument();
    });
    expect(apiMocks.updateBrandCodePrefix).not.toHaveBeenCalled();
  });

  it("duplicate location name surfaces error alert", async () => {
    ipcMocks.addLocation.mockRejectedValue(new Error("duplicate name"));
    const user = userEvent.setup();
    const wrapper = createWrapper();
    render(<LocationsSettings />, { wrapper });

    await screen.findByPlaceholderText(/New location name/);
    await user.type(screen.getByPlaceholderText(/New location name/), "Warehouse");
    await user.click(screen.getByRole("button", { name: "Add" }));

    const alert = await screen.findByRole("alert");
    expect(alert).toHaveTextContent(/duplicate name/);
  });
});

/* ── 3. UI state edge cases ────────────────────────────────────────── */

describe("UI state edge cases", () => {
  it("Enter key in location input does not submit empty form", async () => {
    const user = userEvent.setup();
    const wrapper = createWrapper();
    render(<LocationsSettings />, { wrapper });

    const input = await screen.findByPlaceholderText(/New location name/);
    await user.click(input);
    await user.keyboard("{Enter}");

    expect(ipcMocks.addLocation).not.toHaveBeenCalled();
  });

  it("Enter key submits customer type form via combined keystroke", async () => {
    customerTypesApiMocks.listCustomerTypes.mockResolvedValue([]);
    ipcMocks.addCustomerType.mockResolvedValue(["Retailer"]);
    const user = userEvent.setup();
    const wrapper = createWrapper();
    render(<CustomerTypesSettings />, { wrapper });

    const input = await screen.findByPlaceholderText("New customer type");
    await user.click(input);
    await user.keyboard("Retailer{Enter}");

    await waitFor(() => {
      expect(ipcMocks.addCustomerType).toHaveBeenCalledWith("Retailer");
    });
  });

  it("Enter key on unit code alone does not submit (label required)", async () => {
    unitsApiMocks.listUnits.mockResolvedValue(SAMPLE_UNITS);
    const user = userEvent.setup();
    const wrapper = createWrapper();
    render(<CatalogUnitsSettings />, { wrapper });

    const codeInput = await screen.findByRole("textbox", { name: "Code" });
    await user.type(codeInput, "q");
    await user.selectOptions(screen.getByRole("combobox", { name: "Dimension" }), "mass");
    await user.type(screen.getByRole("spinbutton", { name: "Conversion factor" }), "100");
    await user.click(codeInput);
    await user.keyboard("{Enter}");

    expect(unitsApiMocks.createUnit).not.toHaveBeenCalled();
  });

  it("addLocation is invoked on second attempt after rejection", async () => {
    ipcMocks.addLocation
      .mockRejectedValueOnce(new Error("conflict"))
      .mockResolvedValueOnce(undefined);
    const user = userEvent.setup();
    const wrapper = createWrapper();
    render(<LocationsSettings />, { wrapper });

    const input = await screen.findByPlaceholderText(/New location name/);

    await user.type(input, "Dup");
    await user.click(screen.getByRole("button", { name: "Add" }));
    await waitFor(() => {
      expect(ipcMocks.addLocation).toHaveBeenCalledTimes(1);
    });

    await user.clear(input);
    await user.type(input, "NewLoc");
    await user.click(screen.getByRole("button", { name: "Add" }));

    await waitFor(() => {
      expect(ipcMocks.addLocation).toHaveBeenCalledTimes(2);
    });
    expect(ipcMocks.addLocation).toHaveBeenNthCalledWith(2, "NewLoc");
  });

  it("brand success message appears after add", async () => {
    apiMocks.listBrands.mockResolvedValue([]);
    apiMocks.createBrand.mockResolvedValue({ id: 3, name: "Nerolac", prefix: "NR", next_seq: 1 });
    const user = userEvent.setup();
    render(<BrandAdmin role="owner" />, { wrapper: createWrapper() });

    await screen.findByLabelText(/Brand name/i);

    await user.type(screen.getByLabelText(/Brand name/i), "Nerolac");
    await user.type(screen.getByLabelText(/Code prefix/i), "NR");
    await user.click(screen.getByRole("button", { name: "Add brand" }));

    await waitFor(() => {
      expect(screen.getByText(/brand added/i)).toBeInTheDocument();
    });
  });

  it("brand error clears on new submission", async () => {
    apiMocks.listBrands.mockResolvedValue([]);
    apiMocks.createBrand
      .mockRejectedValueOnce(new Error("duplicate"))
      .mockResolvedValueOnce(SAMPLE_BRANDS[0]);
    const user = userEvent.setup();
    render(<BrandAdmin role="owner" />, { wrapper: createWrapper() });

    await screen.findByLabelText(/Brand name/i);

    await user.type(screen.getByLabelText(/Brand name/i), "Test");
    await user.type(screen.getByLabelText(/Code prefix/i), "TS");
    await user.click(screen.getByRole("button", { name: "Add brand" }));
    await screen.findByText(/duplicate/);

    await user.clear(screen.getByLabelText(/Brand name/i));
    await user.type(screen.getByLabelText(/Brand name/i), "New Brand");
    await user.clear(screen.getByLabelText(/Code prefix/i));
    await user.type(screen.getByLabelText(/Code prefix/i), "NB");
    await user.click(screen.getByRole("button", { name: "Add brand" }));

    await waitFor(() => {
      expect(screen.queryByText(/duplicate/)).not.toBeInTheDocument();
    });
  });

  it("brand deactivate button is disabled while busy", async () => {
    apiMocks.listBrands.mockResolvedValue(SAMPLE_BRANDS);
    apiMocks.listBrandsPaged.mockResolvedValue({ rows: SAMPLE_BRANDS, total: SAMPLE_BRANDS.length });
    let resolveDeactivate: () => void;
    apiMocks.deactivateBrand.mockImplementation(
      () => new Promise<void>((resolve) => { resolveDeactivate = resolve; }),
    );
    const user = userEvent.setup();
    render(<BrandAdmin role="owner" />, { wrapper: createWrapper() });

    await screen.findByText("Asian Paints");

    const deactivateBtns = screen.getAllByRole("button", { name: "Deactivate" });
    await user.click(deactivateBtns[0]);

    await waitFor(() => {
      const allBtns = screen.getAllByRole("button", { name: "Deactivate" });
      allBtns.forEach((btn) => expect(btn).toBeDisabled());
    });

    resolveDeactivate!();
  });

  it("unit add invokes createUnit and is disabled until it completes", async () => {
    unitsApiMocks.listUnits.mockResolvedValue(SAMPLE_UNITS);
    let resolveCreate: (value: Unit) => void;
    unitsApiMocks.createUnit.mockImplementation(
      () => new Promise<Unit>((resolve) => { resolveCreate = resolve; }),
    );
    const user = userEvent.setup();
    const wrapper = createWrapper();
    render(<CatalogUnitsSettings />, { wrapper });

    const codeInput = await screen.findByRole("textbox", { name: "Code" });
    await user.type(codeInput, "q");
    await user.type(screen.getByRole("textbox", { name: "Label" }), "Quintal");
    await user.selectOptions(screen.getByRole("combobox", { name: "Dimension" }), "mass");
    await user.type(screen.getByRole("spinbutton", { name: "Conversion factor" }), "100");
    const add = screen.getByRole("button", { name: "Add unit" });
    await user.click(add);

    await waitFor(() => {
      expect(add).toBeDisabled();
      expect(unitsApiMocks.createUnit).toHaveBeenCalledWith({
        code: "q", label: "Quintal", dimension_class: "mass", base_code: "kg", factor_to_base: 100,
        quantity_precision: 0, is_sellable: true, is_purchase_packaging: false,
      });
    });

    resolveCreate!({ ...SAMPLE_UNITS[0], id: 5, code: "q", label: "Quintal", factor_to_base: 100, is_preset: false });
    await waitFor(() => expect(codeInput).toHaveValue(""));
  });
});

/* ── 4. Role-based access ──────────────────────────────────────────── */

describe("Role-based access", () => {
  it("does not expose unit mutations for a locked owner session", async () => {
    const { session, setSession } = useSecurity.getState();
    setSession({ ...session, locked: true });
    unitsApiMocks.listUnits.mockResolvedValue(SAMPLE_UNITS);
    render(<CatalogUnitsSettings />, { wrapper: createWrapper() });
    expect(await screen.findByText("Kilogram")).toBeInTheDocument();
    expect(screen.queryByRole("button", { name: "Add unit" })).not.toBeInTheDocument();
    expect(screen.queryByRole("columnheader", { name: "Actions" })).not.toBeInTheDocument();
  });

  it("BrandAdmin shows full UI for owner", async () => {
    apiMocks.listBrands.mockResolvedValue(SAMPLE_BRANDS);
    apiMocks.listBrandsPaged.mockResolvedValue({ rows: SAMPLE_BRANDS, total: SAMPLE_BRANDS.length });
    render(<BrandAdmin role="owner" />, { wrapper: createWrapper() });

    await screen.findByText("Asian Paints");

    expect(screen.getByLabelText(/Brand name/i)).toBeInTheDocument();
    expect(screen.getByLabelText(/Code prefix/i)).toBeInTheDocument();
    expect(screen.getByRole("button", { name: "Add brand" })).toBeInTheDocument();
    expect(screen.getAllByRole("button", { name: "Edit prefix" }).length).toBe(2);
    expect(screen.getAllByRole("button", { name: "Deactivate" }).length).toBe(2);
  });

  it("BrandAdmin shows restricted message for cashier", () => {
    render(<BrandAdmin role="cashier" />, { wrapper: createWrapper() });

    expect(screen.getByText(/Owners only\. Switch to an owner account/)).toBeInTheDocument();
    expect(screen.queryByRole("button", { name: "Add brand" })).not.toBeInTheDocument();
    expect(screen.queryByRole("button", { name: "Edit prefix" })).not.toBeInTheDocument();
    expect(screen.queryByRole("button", { name: "Deactivate" })).not.toBeInTheDocument();
  });

  it("BrandAdmin shows restricted message for stocker", () => {
    render(<BrandAdmin role="stocker" />, { wrapper: createWrapper() });

    expect(screen.getByText(/Owners only\. Switch to an owner account/)).toBeInTheDocument();
    expect(screen.queryByRole("button", { name: "Add brand" })).not.toBeInTheDocument();
  });

  it("non-owner BrandAdmin does not show brand table", () => {
    render(<BrandAdmin role="cashier" />, { wrapper: createWrapper() });

    expect(screen.queryByText("Configured brands")).not.toBeInTheDocument();
    expect(screen.queryByText("Asian Paints")).not.toBeInTheDocument();
  });
});
