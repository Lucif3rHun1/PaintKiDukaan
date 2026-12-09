import { act, render, renderHook, screen, waitFor, within } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { QueryClient, QueryClientProvider } from "@tanstack/react-query";
import type { ReactNode } from "react";
import { beforeEach, describe, expect, it } from "vitest";
import {
  getItemPackaging,
  listPurchaseUnits,
  listSaleUnits,
  listUnits,
  setItemPackaging,
  type Unit,
} from "../../src/domain/units/api";
import { useSecurity } from "../../src/lib/security/state";
import { stepForPrecision, useUnitPrecision } from "../../src/lib/unitPrecision";
import { CatalogUnitsSettings } from "../../src/shell/routes/settings/CatalogSettings";

const piece: Unit = {
  id: 1, code: "pc", label: "Piece", dimension: "count", dimension_class: "count",
  base_code: "pc", factor_to_base: 1, quantity_precision: 0, is_sellable: true,
  is_purchase_packaging: false, is_active: true, is_preset: true, created_at: 0, updated_at: 0,
};
const metre: Unit = {
  ...piece, id: 2, code: "m", label: "Metre", dimension: "length", dimension_class: "length",
  base_code: "m", quantity_precision: 3,
};
const metreStock: Unit = {
  ...metre, id: 3, code: "ft", label: "Foot", factor_to_base: 0.3048, is_sellable: false,
  is_preset: false, is_active: false,
};
const carton: Unit = {
  ...piece, id: 4, code: "carton", label: "Carton", base_code: null, factor_to_base: null,
  is_sellable: false, is_purchase_packaging: true,
};
const units = [piece, metre, metreStock, carton];

function wrapper() {
  const client = new QueryClient({ defaultOptions: { queries: { retry: false } } });
  return ({ children }: { children: ReactNode }) => <QueryClientProvider client={client}>{children}</QueryClientProvider>;
}

beforeEach(() => {
  useSecurity.getState().reset();
  let rows = [...units];
  __tauriInvokeMock.mockImplementation(async (command, args) => {
    switch (command) {
      case "list_units": return args.include_inactive ? rows : rows.filter((unit) => unit.is_active);
      case "create_unit": {
        const unit = { ...piece, ...args.data, id: 5, dimension: args.data.dimension_class, is_preset: false };
        rows = [...rows, unit];
        return unit;
      }
      case "update_unit": {
        rows = rows.map((unit) => unit.id === args.id
          ? { ...unit, ...args.data, dimension: args.data.dimension_class }
          : unit);
        return rows.find((unit) => unit.id === args.id);
      }
      case "deactivate_unit": {
        rows = rows.map((unit) => unit.id === args.id ? { ...unit, is_active: false } : unit);
        return undefined;
      }
      case "set_item_packaging":
      case "log_frontend": return undefined;
      default: throw new Error(`Unexpected IPC: ${command}`);
    }
  });
});

describe("unit registry IPC and precision", () => {
  it("lists one registry and filters sellable and packaging legacy views", async () => {
    await expect(listUnits(true)).resolves.toEqual(units);
    expect(__tauriInvokeMock).toHaveBeenLastCalledWith("list_units", expect.objectContaining({ include_inactive: true }), undefined);
    await expect(listSaleUnits()).resolves.toEqual([piece, metre]);
    expect(__tauriInvokeMock).toHaveBeenLastCalledWith("list_units", expect.objectContaining({ include_inactive: false }), undefined);
    await expect(listPurchaseUnits()).resolves.toEqual([carton]);
    expect(__tauriInvokeMock).toHaveBeenLastCalledWith("list_units", expect.objectContaining({ include_inactive: false }), undefined);
  });

  it("uses a variation's basis quantity per package and exposes both response names", async () => {
    const packaging = {
      id: 10, item_id: 8, purchase_unit_id: carton.id, purchase_unit_label: carton.label,
      basis_qty_per_package: 2.5, qty_per_purchase_unit: 2.5,
    };
    __tauriInvokeMock.mockResolvedValueOnce([packaging]);
    await expect(getItemPackaging(8)).resolves.toEqual([packaging]);
    expect(__tauriInvokeMock).toHaveBeenLastCalledWith("get_item_packaging", expect.objectContaining({ item_id: 8 }), undefined);
    await setItemPackaging(8, carton.id, 2.5);
    expect(__tauriInvokeMock).toHaveBeenLastCalledWith(
      "set_item_packaging", expect.objectContaining({ item_id: 8, purchase_unit_id: carton.id, qty: 2.5 }), undefined,
    );
  });

  it("leaves precision unknown while loading and for absent codes", async () => {
    let resolveUnits!: (value: Unit[]) => void;
    __tauriInvokeMock.mockReturnValueOnce(new Promise<Unit[]>((resolve) => { resolveUnits = resolve; }));
    const { result } = renderHook(useUnitPrecision, { wrapper: wrapper() });
    expect(result.current.ready).toBe(false);
    expect(result.current.error).toBeNull();
    expect(result.current.precisionOf("pc")).toBeUndefined();
    expect(result.current.precisionOf("m")).toBeUndefined();

    await act(async () => resolveUnits(units));
    await waitFor(() => expect(result.current.ready).toBe(true));
    expect(result.current.precisionOf("pc")).toBe(0);
    expect(result.current.precisionOf("m")).toBe(3);
    expect(result.current.precisionOf("ft")).toBe(3);
    expect(result.current.precisionOf("mtr")).toBeUndefined();
    expect(result.current.precisionOf("unknown")).toBeUndefined();
    expect(stepForPrecision(0)).toBe(1);
    expect(stepForPrecision(3)).toBe(0.001);
  });

  it("exposes a failed registry without assigning precision", async () => {
    __tauriInvokeMock.mockRejectedValueOnce({ code: "internal", message: "Registry unavailable" });
    const { result } = renderHook(useUnitPrecision, { wrapper: wrapper() });
    await waitFor(() => expect(result.current.error).toMatchObject({ message: "Registry unavailable" }));
    expect(result.current.ready).toBe(false);
    expect(result.current.precisionOf("pc")).toBeUndefined();
  });

  it.each([
    { name: "null response", response: null },
    { name: "non-array response", response: { units } },
    { name: "invalid precision in a row", response: [piece, { ...metre, quantity_precision: 2 }] },
    { name: "missing required flag in a row", response: [{ ...piece, is_sellable: undefined }] },
  ])("rejects $name instead of reporting a ready registry", async ({ response }) => {
    __tauriInvokeMock.mockResolvedValueOnce(response);
    const { result } = renderHook(useUnitPrecision, { wrapper: wrapper() });
    await waitFor(() => expect(result.current.error).toMatchObject({ message: "Invalid unit registry response." }));
    expect(result.current.ready).toBe(false);
    expect(result.current.precisionOf("pc")).toBeUndefined();
    expect(result.current.precisionOf("m")).toBeUndefined();
  });
});

describe("catalog unit registry", () => {
  it.each(["cashier", "stocker"] as const)("shows units but hides registry mutations for %s", async (role) => {
    useSecurity.getState().setSession({ user: { id: 2, name: "Shop staff", role }, locked: false, pinRole: "real" });
    render(<CatalogUnitsSettings />, { wrapper: wrapper() });
    expect(await screen.findByRole("row", { name: /carton/i })).toHaveTextContent("Per item");
    expect(screen.queryByRole("columnheader", { name: "Actions" })).not.toBeInTheDocument();
    expect(screen.queryByRole("button", { name: "Add unit" })).not.toBeInTheDocument();
  });

  it("uses a same-dimension base and sends full create, edit and status payloads for owners", async () => {
    useSecurity.getState().setSession({ user: { id: 1, name: "Shop owner", role: "owner" }, locked: false, pinRole: "real" });
    const user = userEvent.setup();
    render(<CatalogUnitsSettings />, { wrapper: wrapper() });
    expect(within(await screen.findByRole("row", { name: /metre/i })).queryByRole("button", { name: "Edit Metre" })).not.toBeInTheDocument();

    await user.type(screen.getByRole("textbox", { name: "Code" }), "yd");
    await user.type(screen.getByRole("textbox", { name: "Label" }), "Yard");
    await user.selectOptions(screen.getByRole("combobox", { name: "Dimension" }), "length");
    expect(screen.getByRole("textbox", { name: "Base unit" })).toHaveValue("m");
    expect(screen.getByRole("button", { name: "Add unit" })).toBeDisabled();
    await user.type(screen.getByRole("spinbutton", { name: "Conversion factor" }), "0.9144");
    await user.selectOptions(screen.getByRole("combobox", { name: "Quantity precision" }), "3");
    await user.click(screen.getByRole("button", { name: "Add unit" }));
    await waitFor(() => expect(screen.getByRole("textbox", { name: "Code" })).toHaveValue(""));
    expect(await screen.findByRole("row", { name: /yard/i })).toHaveTextContent("0.9144 m");
    expect(__tauriInvokeMock).toHaveBeenCalledWith("create_unit", expect.objectContaining({ data: {
      code: "yd", label: "Yard", dimension_class: "length", base_code: "m", factor_to_base: 0.9144,
      quantity_precision: 3, is_sellable: true, is_purchase_packaging: false,
    } }), undefined);

    await user.click(screen.getByRole("button", { name: "Edit Foot" }));
    expect(screen.getByRole("textbox", { name: "Code" })).toHaveFocus();
    await user.clear(screen.getByRole("textbox", { name: "Label" }));
    await user.type(screen.getByRole("textbox", { name: "Label" }), "Linear foot");
    await user.click(screen.getByRole("button", { name: "Save unit" }));
    await screen.findByRole("button", { name: "Add unit" });
    const footData = {
      code: "ft", dimension_class: "length", base_code: "m", factor_to_base: 0.3048,
      quantity_precision: 3, is_sellable: false, is_purchase_packaging: false,
    };
    expect(__tauriInvokeMock).toHaveBeenCalledWith("update_unit", expect.objectContaining({
      id: metreStock.id, data: { ...footData, label: "Linear foot" },
    }), undefined);

    await user.click(screen.getByRole("button", { name: "Deactivate Carton" }));
    await waitFor(() => expect(screen.getByRole("button", { name: "Reactivate Carton" })).toBeEnabled());
    expect(__tauriInvokeMock).toHaveBeenCalledWith("deactivate_unit", expect.objectContaining({ id: carton.id }), undefined);
    await user.click(screen.getByRole("button", { name: "Reactivate Linear foot" }));
    expect(__tauriInvokeMock).toHaveBeenCalledWith("update_unit", expect.objectContaining({
      id: metreStock.id, data: { ...footData, label: "Linear foot", is_active: true },
    }), undefined);
  });

  it("keeps pack sizes per item, with no base or conversion on a packaging unit", async () => {
    useSecurity.getState().setSession({ user: { id: 1, name: "Shop owner", role: "owner" }, locked: false, pinRole: "real" });
    const user = userEvent.setup();
    render(<CatalogUnitsSettings />, { wrapper: wrapper() });
    await user.type(await screen.findByRole("textbox", { name: "Code" }), "crate");
    await user.type(screen.getByRole("textbox", { name: "Label" }), "Crate");
    await user.selectOptions(screen.getByRole("combobox", { name: "Unit type" }), "packaging");
    expect(screen.queryByRole("spinbutton", { name: "Conversion factor" })).not.toBeInTheDocument();
    expect(screen.queryByRole("checkbox", { name: "Sellable" })).not.toBeInTheDocument();
    await user.click(screen.getByRole("button", { name: "Add unit" }));
    expect(__tauriInvokeMock).toHaveBeenCalledWith("create_unit", expect.objectContaining({ data: {
      code: "crate", label: "Crate", dimension_class: "count", base_code: null, factor_to_base: null,
      quantity_precision: 0, is_sellable: false, is_purchase_packaging: true,
    } }), undefined);
  });

  it("offers retry instead of reporting a failed load as an empty registry", async () => {
    __tauriInvokeMock.mockRejectedValueOnce({ code: "internal", message: "Registry unavailable" });
    const user = userEvent.setup();
    render(<CatalogUnitsSettings />, { wrapper: wrapper() });
    expect(await screen.findByText("Registry unavailable")).toBeInTheDocument();
    expect(screen.queryByText("No units configured")).not.toBeInTheDocument();
    __tauriInvokeMock.mockResolvedValueOnce([]);
    await user.click(screen.getByRole("button", { name: "Retry" }));
    expect(await screen.findByText("No units configured")).toBeInTheDocument();
  });
});
