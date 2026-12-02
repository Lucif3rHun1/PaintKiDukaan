import { describe, it, expect, vi, beforeEach } from "vitest";
import { render, screen, waitFor } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { QueryClient, QueryClientProvider } from "@tanstack/react-query";

const ipcMocks = vi.hoisted(() => ({
  addLocation: vi.fn(),
  removeLocation: vi.fn(),
  createSubLocation: vi.fn(),
  deactivateSubLocation: vi.fn(),
  addCustomerType: vi.fn(),
  removeCustomerType: vi.fn(),
}));

const unitsApiMocks = vi.hoisted(() => ({
  listSaleUnits: vi.fn(),
  createSaleUnit: vi.fn(),
  updateSaleUnit: vi.fn(),
  deactivateSaleUnit: vi.fn(),
  listPurchaseUnits: vi.fn(),
  createPurchaseUnit: vi.fn(),
  updatePurchaseUnit: vi.fn(),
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
vi.mock("../../src/domain/units/api", () => unitsApiMocks);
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

const SAMPLE_UNITS = [
  {
    id: 1,
    code: "kg",
    label: "Kilogram",
    quantity_precision: 3,
    is_active: true,
    created_at: "2025-01-01",
    updated_at: "2025-01-01",
  },
];

beforeEach(() => {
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
  unitsApiMocks.listSaleUnits.mockReset().mockResolvedValue([]);
  unitsApiMocks.createSaleUnit.mockReset().mockResolvedValue(1);
  unitsApiMocks.updateSaleUnit.mockReset().mockResolvedValue(undefined);
  unitsApiMocks.deactivateSaleUnit.mockReset().mockResolvedValue(undefined);
  unitsApiMocks.listPurchaseUnits.mockReset().mockResolvedValue([]);
  unitsApiMocks.createPurchaseUnit.mockReset().mockResolvedValue(1);
  unitsApiMocks.updatePurchaseUnit.mockReset().mockResolvedValue(undefined);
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
  it("renders sale and purchase empty states", async () => {
    render(<CatalogUnitsSettings />, { wrapper: createWrapper() });
    expect(await screen.findByText("No sale units")).toBeInTheDocument();
    expect(await screen.findByText("No purchase units")).toBeInTheDocument();
  });

  it("renders sale unit rows", async () => {
    unitsApiMocks.listSaleUnits.mockResolvedValue(SAMPLE_UNITS);
    render(<CatalogUnitsSettings />, { wrapper: createWrapper() });
    expect(await screen.findByText("kg")).toBeInTheDocument();
    expect(screen.getByText("Kilogram")).toBeInTheDocument();
  });

  it("creates a sale unit", async () => {
    const user = userEvent.setup();
    render(<CatalogUnitsSettings />, { wrapper: createWrapper() });
    await screen.findByText("No sale units");

    const codeInput = screen.getByPlaceholderText("e.g. ltr");
    const labelInput = screen.getByPlaceholderText("e.g. Litre");
    await user.type(codeInput, "ML");
    await user.type(labelInput, "Millilitre");
    await user.click(screen.getByRole("button", { name: "Add sale unit" }));

    await waitFor(() => {
      expect(unitsApiMocks.createSaleUnit).toHaveBeenCalledWith({
        code: "ml",
        label: "Millilitre",
        quantity_precision: 0,
      });
    });
  });

  it("normalizes sale unit code to lowercase", async () => {
    const user = userEvent.setup();
    render(<CatalogUnitsSettings />, { wrapper: createWrapper() });
    await screen.findByText("No sale units");

    const codeInput = screen.getByPlaceholderText("e.g. ltr");
    await user.type(codeInput, "abc");
    await user.type(screen.getByPlaceholderText("e.g. Litre"), "Unit");
    await user.click(screen.getByRole("button", { name: "Add sale unit" }));
    await waitFor(() => expect(unitsApiMocks.createSaleUnit).toHaveBeenCalledWith(expect.objectContaining({ code: "abc" })));
  });

  it("deactivates a sale unit", async () => {
    const user = userEvent.setup();
    unitsApiMocks.listSaleUnits.mockResolvedValue(SAMPLE_UNITS);
    render(<CatalogUnitsSettings />, { wrapper: createWrapper() });
    await screen.findByText("kg");

    await user.click(screen.getByRole("switch", { name: "Deactivate Kilogram" }));

    await waitFor(() => {
      expect(unitsApiMocks.deactivateSaleUnit).toHaveBeenCalledWith(1);
    });
  });

  it("disables Add when sale unit fields are empty", async () => {
    render(<CatalogUnitsSettings />, { wrapper: createWrapper() });
    await screen.findByText("No sale units");
    expect(screen.getByRole("button", { name: "Add sale unit" })).toBeDisabled();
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
    unitsApiMocks.listSaleUnits.mockResolvedValue(SAMPLE_UNITS);
    unitsApiMocks.listPurchaseUnits.mockResolvedValue([{ id: 7, label: "Carton" }]);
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
