import { QueryClient, QueryClientProvider } from "@tanstack/react-query";
import { fireEvent, render, screen, waitFor } from "@testing-library/react";
import { beforeAll, beforeEach, describe, expect, it, vi } from "vitest";

import type { Draft } from "../../domain/types";

const api = vi.hoisted(() => ({
  getDraft: vi.fn(),
  listSalesPaged: vi.fn(),
  salesPeriodSummary: vi.fn(),
  convertToFbill: vi.fn(),
}));

vi.mock("../api", () => api);

import { SalesListPage } from "./SalesListPage";
import { hasMeaningfulDraftContent } from "./useSaleDraft";

function draft(formType: string, lines: readonly unknown[]): Draft {
  return {
    id: 1,
    user_id: 1,
    form_type: formType,
    data_json: JSON.stringify({ lines }),
    updated_at: 1,
    created_at: 1,
  };
}

function renderPage() {
  const queryClient = new QueryClient({
    defaultOptions: { queries: { retry: false, gcTime: 0 } },
  });
  return render(
    <QueryClientProvider client={queryClient}>
      <SalesListPage onCreate={vi.fn()} />
    </QueryClientProvider>,
  );
}

describe("SalesListPage", () => {
  beforeAll(() => {
    Object.defineProperty(window, "matchMedia", {
      writable: true,
      value: () => ({
        matches: false,
        addEventListener: vi.fn(),
        removeEventListener: vi.fn(),
      }),
    });
    vi.stubGlobal(
      "ResizeObserver",
      class {
        observe() {}
        unobserve() {}
        disconnect() {}
      },
    );
  });

  beforeEach(() => {
    vi.clearAllMocks();
    window.history.replaceState(null, "", "#/sales");
    api.getDraft.mockResolvedValue(null);
    api.listSalesPaged.mockResolvedValue({ rows: [], total: 0 });
    api.salesPeriodSummary.mockResolvedValue({
      count: 2,
      total_paise: 10_000,
      avg_paise: 5_000,
      paid_paise: 7_000,
    });
  });

  it("hides the draft action when the saved sale draft has no items", async () => {
    api.getDraft.mockResolvedValue(draft("sale", []));

    renderPage();

    await waitFor(() => expect(api.getDraft).toHaveBeenCalledWith("sale"));
    expect(api.getDraft).toHaveBeenCalledTimes(1);
    expect(screen.queryByRole("button", { name: /draft.*open/i })).not.toBeInTheDocument();
  });

  it("shows the draft action when the saved sale draft has items", async () => {
    api.getDraft.mockResolvedValue(draft("sale", [{ item_id: 7 }]));

    renderPage();

    expect(await screen.findByRole("button", { name: /draft.*open \(1 item\)/i })).toBeInTheDocument();
  });

  it("summarises the period's bills on one line", async () => {
    renderPage();

    const line = await screen.findByText((_, el) => el?.tagName === "P" && (el.textContent ?? "").startsWith("Bills,"));
    expect(line).toHaveTextContent(/Bills, last 7 days: 2.*₹100\.00.*collected ₹70\.00 \(70%\).*credit ₹30\.00.*avg ₹50\.00/);
  });

  it("keeps the table when the totals fail, with a Retry", async () => {
    api.salesPeriodSummary.mockRejectedValue(new Error("db locked"));

    renderPage();

    expect(await screen.findByText("Totals unavailable")).toBeInTheDocument();
    expect(screen.getByRole("button", { name: "Retry" })).toBeInTheDocument();
    expect(screen.getByRole("grid")).toBeInTheDocument();
  });

  it("filters to unpaid bills and records it in the hash", async () => {
    renderPage();
    await waitFor(() => expect(api.listSalesPaged).toHaveBeenCalled());

    fireEvent.click(screen.getByRole("button", { name: "Unpaid", pressed: false }));

    await waitFor(() =>
      expect(api.listSalesPaged).toHaveBeenLastCalledWith(
        expect.objectContaining({ filters: expect.objectContaining({ unpaid: true }) }),
      ),
    );
    expect(window.location.hash).toBe("#/sales?unpaid=1");
    expect(screen.getByRole("button", { name: "Unpaid", pressed: true })).toBeInTheDocument();
  });

  it("restores search, kind and unpaid from the hash, as after Back from a bill", async () => {
    window.history.replaceState(null, "", "#/sales?kind=final&unpaid=1&q=sharma");

    renderPage();

    await waitFor(() =>
      expect(api.listSalesPaged).toHaveBeenCalledWith(
        expect.objectContaining({
          search: "sharma",
          filters: expect.objectContaining({ status: "final", unpaid: true }),
        }),
      ),
    );
    expect(screen.getByRole("button", { name: "Bill", pressed: true })).toBeInTheDocument();
    expect(await screen.findByText("No bills match")).toBeInTheDocument();
  });

  it("clears search, kind and unpaid from the filtered empty state", async () => {
    window.history.replaceState(null, "", "#/sales?kind=final&unpaid=1&q=sharma");
    renderPage();

    fireEvent.click(await screen.findByRole("button", { name: "Clear filters" }));

    expect(window.location.hash).toBe("#/sales");
    await waitFor(() => expect(api.listSalesPaged.mock.lastCall?.[0]).not.toHaveProperty("search"));
    expect(api.listSalesPaged.mock.lastCall?.[0].filters).not.toHaveProperty("status");
    expect(api.listSalesPaged.mock.lastCall?.[0].filters).not.toHaveProperty("unpaid");
    expect(await screen.findByText("No bills in this period")).toBeInTheDocument();
  });
});

describe("sales draft content", () => {
  it("does not treat opening the form or adding a blank custom row as draft content", () => {
    expect(hasMeaningfulDraftContent([])).toBe(false);
    expect(
      hasMeaningfulDraftContent([
        {
          kind: "item",
          item_id: null,
          formula_id: null,
          item_name: "  ",
          display_name: "  ",
          qty: 1,
          price: 0,
          unit_type: "pcs",
          line_discount: 0,
          shade_note: null,
        },
      ]),
    ).toBe(false);
  });

  it("treats a selected item as meaningful draft content", () => {
    expect(
      hasMeaningfulDraftContent([
        {
          kind: "item",
          item_id: 7,
          formula_id: null,
          item_name: "Blue paint",
          display_name: "Blue paint",
          qty: 1,
          price: 5_000,
          unit_type: "pcs",
          line_discount: 0,
          shade_note: null,
        },
      ]),
    ).toBe(true);
  });
});
