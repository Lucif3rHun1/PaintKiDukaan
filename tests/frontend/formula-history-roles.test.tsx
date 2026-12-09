import { QueryClient, QueryClientProvider } from "@tanstack/react-query";
import { fireEvent, render, screen, waitFor, within } from "@testing-library/react";
import type { ReactNode } from "react";
import { beforeEach, describe, expect, it, vi } from "vitest";
import { FormulaDetailsPage } from "../../src/domain/formulas/FormulaDetailsPage";
import { FormulasPage } from "../../src/domain/formulas/FormulasPage";
import { getFormula, listFormulaMetrics, listFormulaSalesPaged, listFormulasPaged } from "../../src/domain/formulas/api";
import type { Formula } from "../../src/domain/types";

vi.mock("../../src/domain/formulas/api", () => ({
  getFormula: vi.fn(),
  listFormulaMetrics: vi.fn(),
  listFormulaSalesPaged: vi.fn(),
  listFormulasPaged: vi.fn(),
}));

const shade: Formula = {
  id: 1,
  id_code: "8827",
  name: "Sage",
  with_base: false,
  base_item_id: null,
  base_item_name: null,
  retail_price_paise: 10000,
  is_active: true,
  created_at: 1751328000000,
  created_by_user_id: null,
  sales_count: 0,
  last_sold_at: null,
};

function renderPage(page: ReactNode) {
  const qc = new QueryClient({ defaultOptions: { queries: { retry: false, gcTime: 0 } } });
  render(<QueryClientProvider client={qc}>{page}</QueryClientProvider>);
}

describe("Formula history by role", () => {
  beforeEach(() => {
    vi.clearAllMocks();
    window.location.hash = "#/formulas";
    vi.mocked(getFormula).mockResolvedValue(shade);
    vi.mocked(listFormulaMetrics).mockResolvedValue({ total: 1, active: 1, inactive: 0 });
    vi.mocked(listFormulaSalesPaged).mockResolvedValue({ rows: [], total: 0 });
    vi.mocked(listFormulasPaged).mockResolvedValue({ rows: [shade], total: 1 });
  });

  it.each(["owner", "cashier", "stocker"] as const)("gates formula list columns for %s", async (role) => {
    renderPage(<FormulasPage role={role} />);
    const grid = await screen.findByRole("grid");
    expect(within(grid).getByRole("columnheader", { name: "Shade ID" })).toBeTruthy();
    for (const name of ["Sales", "Last sold"]) {
      expect(!!within(grid).queryByRole("columnheader", { name })).toBe(role === "owner");
    }
    expect(await screen.findByText("Total")).toBeTruthy();
  });

  it.each(["owner", "cashier", "stocker"] as const)("gates formula detail history and F5 refresh for %s", async (role) => {
    renderPage(<FormulaDetailsPage id={1} role={role} />);
    expect(await screen.findByRole("heading", { name: "8827 — Sage" })).toBeTruthy();
    const details = screen.getByRole("region", { name: "Details" });
    expect(within(details).getByText("Price")).toBeTruthy();
    for (const label of ["Sales", "Last sold", "Never"]) {
      expect(!!within(details).queryByText(label)).toBe(role === "owner");
    }
    expect(!!screen.queryByRole("region", { name: "Sales" })).toBe(role === "owner");
    if (role === "owner") expect(await screen.findByText("No sales yet")).toBeTruthy();

    fireEvent.keyDown(window, { key: "F5" });
    await waitFor(() => expect(getFormula).toHaveBeenCalledTimes(2));
    expect(listFormulaSalesPaged).toHaveBeenCalledTimes(role === "owner" ? 2 : 0);
  });
});
