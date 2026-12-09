import { fireEvent, render, screen } from "@testing-library/react";
import { describe, expect, it, vi } from "vitest";

import { QtyInput } from "./QtyInput";
import { normalizePhone } from "../../domain/customers/CustomerForm";

describe("QtyInput precision", () => {
  it("precision 3 → step 0.001, decimal keypad, rounds typed input", () => {
    const onChange = vi.fn();
    render(<QtyInput value={1} precision={3} onChange={onChange} />);
    const input = screen.getByRole("spinbutton");
    expect(input).toHaveAttribute("step", "0.001");
    expect(input).toHaveAttribute("inputmode", "decimal");
    fireEvent.change(input, { target: { value: "1.23456" } });
    expect(onChange).toHaveBeenLastCalledWith(1.235);
  });

  it("precision 0 → step 1, numeric keypad, rounds to integer", () => {
    const onChange = vi.fn();
    render(<QtyInput value={1} precision={0} onChange={onChange} />);
    const input = screen.getByRole("spinbutton");
    expect(input).toHaveAttribute("step", "1");
    expect(input).toHaveAttribute("inputmode", "numeric");
    fireEvent.change(input, { target: { value: "2.6" } });
    expect(onChange).toHaveBeenLastCalledWith(3);
  });
});

describe("normalizePhone", () => {
  it.each([
    ["+91 98765 43210", "9876543210"],
    ["098765 43210", "9876543210"],
    ["9123456789", "9123456789"],
    ["98a76", "9876"],
  ])("%s → %s", (raw, out) => expect(normalizePhone(raw)).toBe(out));
});
