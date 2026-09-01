// The inward pad must have exactly one barcode-scan listener live at a time:
// ItemSearchInput's `scanEnabled` is driven by `!anyOpen`, so this asserts the
// gating signal the page depends on.
import { describe, it, expect } from "vitest";
import { renderHook, act } from "@testing-library/react";
import { useInwardDialogs, type InwardDialog } from "../../src/pos/purchases/InwardDialogs";

describe("useInwardDialogs", () => {
  it("starts closed so scanning is enabled", () => {
    const { result } = renderHook(() => useInwardDialogs());
    expect(result.current.open).toBeNull();
    expect(result.current.anyOpen).toBe(false);
  });

  it.each<InwardDialog>(["vendor", "item"])(
    "suppresses scanning while the %s dialog is open",
    (which) => {
      const { result } = renderHook(() => useInwardDialogs());

      act(() => result.current.setOpen(which));
      expect(result.current.anyOpen).toBe(true);

      act(() => result.current.setOpen(null));
      expect(result.current.anyOpen).toBe(false);
    },
  );

  it("only ever holds one dialog open", () => {
    const { result } = renderHook(() => useInwardDialogs());
    act(() => result.current.setOpen("vendor"));
    act(() => result.current.setOpen("item"));
    expect(result.current.open).toBe("item");
  });
});
