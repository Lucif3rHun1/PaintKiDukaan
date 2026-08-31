// The sales counter must have exactly one barcode-scan listener live at a
// time: ItemSearchInput's `scanEnabled` is driven by `!anyOpen`, so this
// asserts the gating signal the page depends on.
import { describe, it, expect } from "vitest";
import { renderHook, act } from "@testing-library/react";
import { useSaleDialogs, type SaleDialog } from "../../src/pos/sales/SaleDialogs";

describe("useSaleDialogs", () => {
  it("starts closed so scanning is enabled", () => {
    const { result } = renderHook(() => useSaleDialogs());
    expect(result.current.open).toBeNull();
    expect(result.current.anyOpen).toBe(false);
  });

  it.each<SaleDialog>(["customer", "item", "formula"])(
    "suppresses scanning while the %s dialog is open",
    (which) => {
      const { result } = renderHook(() => useSaleDialogs());

      act(() => result.current.setOpen(which));
      expect(result.current.anyOpen).toBe(true);

      act(() => result.current.setOpen(null));
      expect(result.current.anyOpen).toBe(false);
    },
  );

  it("only ever holds one dialog open", () => {
    const { result } = renderHook(() => useSaleDialogs());
    act(() => result.current.setOpen("item"));
    act(() => result.current.setOpen("formula"));
    expect(result.current.open).toBe("formula");
  });
});
