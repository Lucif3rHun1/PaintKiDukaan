import { describe, it, expect, vi, beforeEach } from "vitest";
import { render, screen, waitFor } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { QueryClient, QueryClientProvider } from "@tanstack/react-query";
import type { Unit } from "../../src/domain/units/api";
import { useSecurity } from "../../src/lib/security/state";

const ipcMocks = vi.hoisted(() => ({
  addLocation: vi.fn(),
  removeLocation: vi.fn(),
  createSubLocation: vi.fn(),
  deactivateSubLocation: vi.fn(),
  addCustomerType: vi.fn(),
  removeCustomerType: vi.fn(),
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

const itemsApiMocks = vi.hoisted(() => ({
  listBrands: vi.fn(),
  createBrand: vi.fn(),
  updateBrandCodePrefix: vi.fn(),
  deactivateBrand: vi.fn(),
}));

const categoriesApiMocks = vi.hoisted(() => ({
  listCategories: vi.fn(),
  listCategoriesPaged: vi.fn(),
  createCategory: vi.fn(),
  deactivateCategory: vi.fn(),
}));

vi.mock("../../src/shell/lib/ipc", () => ({ ipc: ipcMocks }));
vi.mock("../../src/domain/locations/api", () => locationsApiMocks);
vi.mock("../../src/domain/customerTypes/api", () => customerTypesApiMocks);
vi.mock("../../src/domain/items/api", () => itemsApiMocks);
vi.mock("../../src/domain/categories/api", () => categoriesApiMocks);
vi.mock("../../src/domain/units/api", () => ({
  ...unitsApiMocks,
  unitRegistryQuery: {
    queryKey: ["sale-units", "registry"],
    queryFn: () => unitsApiMocks.listUnits(true),
  },
}));
vi.mock("../../src/lib/feedback/toast", () => ({
  toast: { success: vi.fn(), error: vi.fn() },
}));

const tauriInvokeMock = vi.fn();
vi.mock("../../src/lib/security/tauri", () => ({
  tauriInvoke: (...args: unknown[]) => tauriInvokeMock(...args),
}));

import {
  LocationsSettings,
  CustomerTypesSettings,
  CatalogUnitsSettings,
  CatalogSettings,
} from "../../src/shell/routes/settings/CatalogSettings";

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

const SAMPLE_LOCATIONS = [
  { id: 1, name: "Warehouse", rack: null, zone: "Godown", is_active: true, created_at: "2025-01-01" },
];

const SAMPLE_UNITS: Unit[] = [
  {
    id: 1,
    code: "kg",
    label: "Kilogram",
    dimension: "mass",
    dimension_class: "mass",
    base_code: "kg",
    factor_to_base: 1,
    quantity_precision: 3,
    is_sellable: true,
    is_purchase_packaging: false,
    is_preset: true,
    is_active: true,
    created_at: 0,
    updated_at: 0,
  },
  { id: 2, code: "L", label: "Litre", dimension: "volume", dimension_class: "volume", base_code: "L",
    factor_to_base: 1, quantity_precision: 3, is_sellable: true, is_purchase_packaging: false,
    is_preset: true, is_active: true, created_at: 0, updated_at: 0 },
];

beforeEach(() => {
  useSecurity.getState().setSession({ user: { id: 1, name: "Owner", role: "owner" }, locked: false, pinRole: "real" });
  tauriInvokeMock.mockReset().mockResolvedValue(undefined);
  locationsApiMocks.listLocations.mockReset().mockResolvedValue([]);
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
  itemsApiMocks.listBrands.mockReset().mockResolvedValue([]);
  itemsApiMocks.createBrand.mockReset().mockResolvedValue(undefined);
  itemsApiMocks.updateBrandCodePrefix.mockReset().mockResolvedValue(undefined);
  itemsApiMocks.deactivateBrand.mockReset().mockResolvedValue(undefined);
  categoriesApiMocks.listCategories.mockReset().mockResolvedValue([]);
  categoriesApiMocks.listCategoriesPaged.mockReset().mockResolvedValue({ rows: [], total: 0 });
  categoriesApiMocks.createCategory.mockReset().mockResolvedValue(undefined);
  categoriesApiMocks.deactivateCategory.mockReset().mockResolvedValue(undefined);
});

describe("LocationsSettings", () => {
  it("renders empty state", async () => {
    render(<LocationsSettings />, { wrapper: createWrapper() });
    expect(await screen.findByText("No locations configured")).toBeInTheDocument();
  });

  it("adds a location", async () => {
    const user = userEvent.setup();
    render(<LocationsSettings />, { wrapper: createWrapper() });
    await screen.findByText("No locations configured");

    const input = screen.getByPlaceholderText(/New location name/i);
    await user.type(input, "New Location");
    await user.click(screen.getByRole("button", { name: "Add" }));

    await waitFor(() => {
      expect(ipcMocks.addLocation).toHaveBeenCalledWith("New Location");
    });
  });

  it("removes a location", async () => {
    const user = userEvent.setup();
    locationsApiMocks.listLocations.mockResolvedValue(SAMPLE_LOCATIONS);
    render(<LocationsSettings />, { wrapper: createWrapper() });

    await screen.findByText("Warehouse");
    await user.click(screen.getByRole("button", { name: "Remove Warehouse" }));
    await user.click(screen.getByRole("button", { name: "Remove", hidden: false }));

    await waitFor(() => {
      expect(ipcMocks.removeLocation).toHaveBeenCalledWith("Warehouse");
    });
  });

  it("disables Add when input empty", async () => {
    render(<LocationsSettings />, { wrapper: createWrapper() });
    await screen.findByText("No locations configured");
    expect(screen.getByRole("button", { name: "Add" })).toBeDisabled();
  });

  it("shows error on duplicate", async () => {
    const user = userEvent.setup();
    ipcMocks.addLocation.mockRejectedValue(new Error("duplicate name"));
    render(<LocationsSettings />, { wrapper: createWrapper() });
    await screen.findByText("No locations configured");

    await user.type(screen.getByPlaceholderText(/New location name/i), "Dup");
    await user.click(screen.getByRole("button", { name: "Add" }));

    expect(await screen.findByText(/duplicate name/)).toBeInTheDocument();
  });
});

describe("CustomerTypesSettings", () => {
  it("renders empty state", async () => {
    render(<CustomerTypesSettings />, { wrapper: createWrapper() });
    expect(await screen.findByText("No customer types configured")).toBeInTheDocument();
  });

  it("adds a customer type", async () => {
    const user = userEvent.setup();
    ipcMocks.addCustomerType.mockResolvedValue(["Retailer"]);
    render(<CustomerTypesSettings />, { wrapper: createWrapper() });
    await screen.findByText("No customer types configured");

    await user.type(screen.getByPlaceholderText("New customer type"), "Retailer");
    await user.click(screen.getByRole("button", { name: "Add" }));

    await waitFor(() => {
      expect(ipcMocks.addCustomerType).toHaveBeenCalledWith("Retailer");
    });
  });

  it("disables Add when empty", async () => {
    render(<CustomerTypesSettings />, { wrapper: createWrapper() });
    await screen.findByText("No customer types configured");
    expect(screen.getByRole("button", { name: "Add" })).toBeDisabled();
  });
});

describe("CatalogUnitsSettings", () => {
  it("renders one empty state for the registry", async () => {
    render(<CatalogUnitsSettings />, { wrapper: createWrapper() });
    expect(await screen.findByText("No units configured")).toBeInTheDocument();
    expect(screen.getAllByRole("table", { name: "Units" })).toHaveLength(1);
  });

  it("renders sale unit rows", async () => {
    unitsApiMocks.listUnits.mockResolvedValue(SAMPLE_UNITS);
    render(<CatalogUnitsSettings />, { wrapper: createWrapper() });
    expect(await screen.findByText("kg")).toBeInTheDocument();
    expect(screen.getByText("Kilogram")).toBeInTheDocument();
  });

  it("creates a sellable volume unit with the canonical base code", async () => {
    unitsApiMocks.listUnits.mockResolvedValue(SAMPLE_UNITS);
    const user = userEvent.setup();
    render(<CatalogUnitsSettings />, { wrapper: createWrapper() });

    await user.type(await screen.findByRole("textbox", { name: "Code" }), "cl");
    await user.type(screen.getByRole("textbox", { name: "Label" }), "Centilitre");
    await user.selectOptions(screen.getByRole("combobox", { name: "Dimension" }), "volume");
    await user.type(screen.getByRole("spinbutton", { name: "Conversion factor" }), "0.01");
    await user.click(screen.getByRole("button", { name: "Add unit" }));

    await waitFor(() => {
      expect(unitsApiMocks.createUnit).toHaveBeenCalledWith({
        code: "cl", label: "Centilitre", dimension_class: "volume", base_code: "L", factor_to_base: 0.01,
        quantity_precision: 0, is_sellable: true, is_purchase_packaging: false,
      });
    });
  });

  it("trims a unit code without changing its case", async () => {
    unitsApiMocks.listUnits.mockResolvedValue(SAMPLE_UNITS);
    const user = userEvent.setup();
    render(<CatalogUnitsSettings />, { wrapper: createWrapper() });

    await user.type(await screen.findByRole("textbox", { name: "Code" }), "  TestL  ");
    await user.type(screen.getByRole("textbox", { name: "Label" }), "Test unit");
    await user.selectOptions(screen.getByRole("combobox", { name: "Dimension" }), "volume");
    await user.type(screen.getByRole("spinbutton", { name: "Conversion factor" }), "1");
    await user.click(screen.getByRole("button", { name: "Add unit" }));
    await waitFor(() => expect(unitsApiMocks.createUnit).toHaveBeenCalledWith(expect.objectContaining({ code: "TestL" })));
  });

  it("deactivates a sale unit", async () => {
    const user = userEvent.setup();
    unitsApiMocks.listUnits.mockResolvedValue(SAMPLE_UNITS);
    render(<CatalogUnitsSettings />, { wrapper: createWrapper() });
    await screen.findByText("kg");

    await user.click(screen.getByRole("button", { name: "Deactivate Kilogram" }));

    await waitFor(() => {
      expect(unitsApiMocks.deactivateUnit).toHaveBeenCalledWith(1);
    });
  });

  it("disables Add when sale unit fields are empty", async () => {
    render(<CatalogUnitsSettings />, { wrapper: createWrapper() });
    await screen.findByText("No units configured");
    expect(screen.getByRole("button", { name: "Add unit" })).toBeDisabled();
  });
});

describe("CatalogSettings tab badges", () => {
  it("shows a count pill on every tab", async () => {
    itemsApiMocks.listBrands.mockResolvedValue([
      { id: 1, name: "Asian Paints", prefix: "AP", next_seq: 1 },
      { id: 2, name: "Berger", prefix: "BR", next_seq: 1 },
    ]);
    categoriesApiMocks.listCategories.mockResolvedValue([
      { id: 1, name: "Interior" },
      { id: 2, name: "Exterior" },
      { id: 3, name: "Wood" },
    ]);
    unitsApiMocks.listUnits.mockResolvedValue([
      SAMPLE_UNITS[0],
      { ...SAMPLE_UNITS[0], id: 7, code: "carton", label: "Carton", dimension: "count", dimension_class: "count",
        base_code: null, factor_to_base: null, quantity_precision: 0, is_sellable: false, is_purchase_packaging: true },
    ] satisfies Unit[]);
    locationsApiMocks.listLocations.mockResolvedValue(SAMPLE_LOCATIONS);
    customerTypesApiMocks.listCustomerTypes.mockResolvedValue([{ name: "Retail" }]);

    render(<CatalogSettings />, { wrapper: createWrapper() });

    expect(await screen.findByRole("tab", { name: /Brands\s*2/ })).toBeInTheDocument();
    expect(screen.getByRole("tab", { name: /Categories\s*3/ })).toBeInTheDocument();
    expect(screen.getByRole("tab", { name: /Units\s*2/ })).toBeInTheDocument();
    expect(screen.getByRole("tab", { name: /Locations\s*1/ })).toBeInTheDocument();
    expect(screen.getByRole("tab", { name: /Customer types\s*1/ })).toBeInTheDocument();
  });
});

describe("catalog load errors", () => {
  it("shows Retry instead of an empty list when locations fail to load", async () => {
    const user = userEvent.setup();
    locationsApiMocks.listLocations.mockRejectedValueOnce(new Error("db offline")).mockResolvedValue(SAMPLE_LOCATIONS);
    render(<LocationsSettings />, { wrapper: createWrapper() });

    expect(await screen.findByText("Couldn't load locations")).toBeInTheDocument();
    expect(screen.queryByText("No locations configured")).not.toBeInTheDocument();
    await user.click(screen.getByRole("button", { name: "Retry" }));
    expect(await screen.findByText("Warehouse")).toBeInTheDocument();
  });

  it("shows a sub-location load error inside its location, with Retry", async () => {
    const user = userEvent.setup();
    locationsApiMocks.listLocations.mockResolvedValue(SAMPLE_LOCATIONS);
    locationsApiMocks.listSubLocations.mockRejectedValueOnce(new Error("db offline")).mockResolvedValue([]);
    render(<LocationsSettings />, { wrapper: createWrapper() });

    await user.click(await screen.findByRole("button", { name: /^Warehouse/ }));
    expect(await screen.findByText("Couldn't load sub-locations")).toBeInTheDocument();
    await user.click(screen.getByRole("button", { name: "Retry" }));
    await waitFor(() => expect(screen.queryByText("Couldn't load sub-locations")).not.toBeInTheDocument());
    expect(locationsApiMocks.listSubLocations).toHaveBeenCalledWith(1);
  });

  it("shows Retry instead of an empty list when customer types fail to load", async () => {
    customerTypesApiMocks.listCustomerTypes.mockRejectedValue(new Error("db offline"));
    render(<CustomerTypesSettings />, { wrapper: createWrapper() });

    expect(await screen.findByText("Couldn't load customer types")).toBeInTheDocument();
    expect(screen.queryByText("No customer types configured")).not.toBeInTheDocument();
  });
});
