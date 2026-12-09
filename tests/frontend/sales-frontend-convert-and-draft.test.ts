// Guards for the convert-to-invoice tender rules and for the explicit draft
// write behind "Save as Draft". The tender rules mirror Rust
// `convert_quotation` / `validate_paid`. All amounts are paise.
import { describe, it, expect, vi, beforeEach } from "vitest";
import { renderHook as renderHookBare, act, waitFor } from "@testing-library/react";
import { QueryClient, QueryClientProvider } from "@tanstack/react-query";
import { createElement, type ReactNode } from "react";

// useSaleDraft reads sale-unit precision through React Query.
const renderHook = <T>(cb: () => T) => {
  const client = new QueryClient({ defaultOptions: { queries: { retry: false } } });
  const wrapper = ({ children }: { children: ReactNode }) =>
    createElement(QueryClientProvider, { client }, children);
  return renderHookBare(cb, { wrapper });
};

// Mock at the IPC boundary, not component level.
vi.mock("../../src/pos/api", () => ({
  saveDraft: vi.fn().mockResolvedValue(null),
  getDraft: vi.fn().mockResolvedValue(null),
  deleteDraft: vi.fn().mockResolvedValue(undefined),
  getSale: vi.fn().mockResolvedValue(null),
}));
vi.mock("../../src/domain/ipc", () => ({
  getCustomer: vi.fn().mockResolvedValue(null),
}));
vi.mock("../../src/lib/feedback/toast", () => ({
  toast: { error: vi.fn(), success: vi.fn(), warning: vi.fn(), info: vi.fn() },
}));

import { canConvertQuotation, useSaleDraft } from "../../src/pos/sales/useSaleDraft";
import { saveDraft } from "../../src/pos/api";
import type { Unit } from "../../src/domain/units/api";
import type { ItemSearchHit } from "../../src/pos/types";

const units: Unit[] = [{
  id: 1, code: "pc", label: "Piece", dimension: "count", dimension_class: "count",
  base_code: "pc", factor_to_base: 1, quantity_precision: 0, is_sellable: true,
  is_purchase_packaging: false, is_active: true, is_preset: true, created_at: 0, updated_at: 0,
}];

function hit(over: Partial<ItemSearchHit> = {}): ItemSearchHit {
  return {
    id: 1,
    sku_code: "SKU1",
    barcode: null,
    name: "Emulsion 1L",
    brand: "Asian",
    retail_price_paise: 25000,
    cost_paise: 20000,
    unit_code: "pcs",
    unit_label: "pcs",
    sell_unit: "pcs",
    current_qty: 10,
    ...over,
  };
}

beforeEach(() => {
  vi.clearAllMocks();
  globalThis.__tauriInvokeMock.mockImplementation(async (cmd: string) => cmd === "list_units" ? units : undefined);
  window.location.hash = "";
});

describe("canConvertQuotation", () => {
  // ₹8,400 quotation.
  const base = {
    total: 840000,
    paid: 840000,
    hasCustomer: true,
    flagged: false,
    acknowledged: false,
  };

  it("allows a tender that settles the bill", () => {
    expect(canConvertQuotation(base)).toBe(true);
  });

  it("allows a part payment when a customer can carry the balance", () => {
    expect(canConvertQuotation({ ...base, paid: 400000 })).toBe(true);
  });

  it("makes a walk-in pay in full", () => {
    expect(canConvertQuotation({ ...base, hasCustomer: false })).toBe(true);
    expect(canConvertQuotation({ ...base, hasCustomer: false, paid: 400000 })).toBe(false);
  });

  it("rejects a tender larger than the total", () => {
    expect(canConvertQuotation({ ...base, paid: 840001 })).toBe(false);
  });

  it("holds a flagged customer until the cashier acknowledges", () => {
    expect(canConvertQuotation({ ...base, flagged: true })).toBe(false);
    expect(canConvertQuotation({ ...base, flagged: true, acknowledged: true })).toBe(true);
  });
});

describe("useSaleDraft — saveDraftNow", () => {
  it("writes the cart now rather than relying on the 2 s autosave debounce", async () => {
    const { result } = renderHook(() => useSaleDraft({}));
    act(() => result.current.handleItemPick(hit()));

    await act(async () => {
      await result.current.saveDraftNow();
    });

    expect(vi.mocked(saveDraft)).toHaveBeenCalledTimes(1);
    const [formType, json] = vi.mocked(saveDraft).mock.calls[0];
    expect(formType).toBe("sale");
    expect(JSON.parse(json).lines).toHaveLength(1);
  });

  it("does not persist an empty cart", async () => {
    const { result } = renderHook(() => useSaleDraft({}));

    await act(async () => {
      await result.current.saveDraftNow();
    });

    expect(vi.mocked(saveDraft)).not.toHaveBeenCalled();
  });
});

describe("useSaleDraft — edit mode", () => {
  it("reports a missing sale instead of leaving a blank edit form", async () => {
    const { result } = renderHook(() => useSaleDraft({ editSaleId: 999999 }));
    expect(result.current.editLoad.loading).toBe(true);

    await waitFor(() => expect(result.current.editLoad).toEqual({ loading: false, error: "Bill #999999 doesn't exist." }));
    expect(result.current.lines).toEqual([]);
  });
});
