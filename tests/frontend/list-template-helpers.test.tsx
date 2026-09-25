import { act, fireEvent, render, renderHook, screen } from "@testing-library/react";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";

import { Money, PeriodDropdown, periodLabel, resolvePeriod } from "../../src/components/ui";
import { formatDateTime } from "../../src/lib/date";
import { useHashQuery, withLastQuery } from "../../src/lib/hooks/useHashQuery";

describe("formatDateTime", () => {
  beforeEach(() => {
    vi.useFakeTimers();
    vi.setSystemTime(new Date(2026, 8, 25, 12, 0));
  });
  afterEach(() => vi.useRealTimers());

  it("drops the year inside the current year and keeps it otherwise", () => {
    expect(formatDateTime(new Date(2026, 8, 24, 18, 31).getTime())).toBe("24 Sep 18:31");
    expect(formatDateTime(new Date(2025, 0, 5, 9, 4).getTime())).toBe("5 Jan 2025 09:04");
  });
});

describe("Money balance", () => {
  it("shows settled as a dash, credit as a muted advance, and money owed in red", () => {
    const { rerender, container } = render(<Money paise={0} balance="receivable" />);
    expect(container).toHaveTextContent("—");
    rerender(<Money paise={-5_000} balance="receivable" />);
    expect(container).toHaveTextContent("Advance ₹50.00");
    expect(container.firstChild).toHaveClass("text-muted-foreground");
    rerender(<Money paise={600} balance="receivable" />);
    expect(container.firstChild).toHaveClass("text-destructive");
    rerender(<Money paise={600} balance="payable" />);
    expect(container.firstChild).not.toHaveClass("text-destructive");
  });
});

describe("PeriodDropdown", () => {
  beforeEach(() => {
    vi.useFakeTimers({ toFake: ["Date"] });
    vi.setSystemTime(new Date(2026, 1, 10));
  });
  afterEach(() => vi.useRealTimers());

  it("opens custom dates even while the range still matches a preset", () => {
    render(<PeriodDropdown value={{ from: "2026-02-10", to: "2026-02-10" }} onChange={vi.fn()} allowCustom />);
    fireEvent.change(screen.getByLabelText("Select period"), { target: { value: "__custom__" } });
    expect(screen.getAllByText("Feb 10, 2026")).toHaveLength(2);
  });

  it("starts This FY on 1 April of the Indian financial year", () => {
    const onChange = vi.fn();
    render(<PeriodDropdown value={{ from: "", to: "" }} onChange={onChange} />);
    fireEvent.change(screen.getByLabelText("Select period"), { target: { value: "This FY" } });
    expect(onChange).toHaveBeenCalledWith("2025-04-01", "2026-02-10");
  });

  it("names the period for a summary line", () => {
    expect(periodLabel({ from: "2026-02-04", to: "2026-02-10" })).toBe("last 7 days");
    expect(periodLabel({ from: "2025-04-01", to: "2026-02-10" })).toBe("this FY");
    expect(periodLabel({ from: "2025-12-30", to: "2026-01-02" })).toBe("30 Dec 2025 – 2 Jan");
    expect(periodLabel({ from: "2026-01-02", to: "2026-01-02" })).toBe("2 Jan");
  });

  it("resolves All time to a range commands accept", () => {
    expect(resolvePeriod({ from: "", to: "" })).toEqual({ from: "1900-01-01", to: "9999-12-31" });
    expect(resolvePeriod({ from: "2026-01-01", to: "2026-01-31" })).toEqual({ from: "2026-01-01", to: "2026-01-31" });
  });
});

describe("useHashQuery", () => {
  it("reads the hash, writes only non-default values, and remembers them for Back", () => {
    window.history.replaceState(null, "", "#/sales?kind=final");
    const { result } = renderHook(() => useHashQuery({ kind: "", unpaid: "" }));
    expect(result.current[0]).toEqual({ kind: "final", unpaid: "" });

    act(() => result.current[1]({ unpaid: "1" }));
    expect(window.location.hash).toBe("#/sales?kind=final&unpaid=1");

    act(() => result.current[1]({ kind: "" }));
    expect(window.location.hash).toBe("#/sales?unpaid=1");
    expect(withLastQuery("#/sales")).toBe("#/sales?unpaid=1");
  });
});
