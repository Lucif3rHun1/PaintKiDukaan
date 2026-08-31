import { describe, it, expect, vi } from "vitest";
import { render, screen } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { MoneyInput } from "../../src/components/ui/MoneyInput";

describe("MoneyInput invalid input", () => {
  it("does not silently commit 0 for unparseable text", async () => {
    const user = userEvent.setup();
    const onChange = vi.fn();
    render(<MoneyInput value={12300} onChange={onChange} />);

    const input = screen.getByRole("textbox");
    await user.clear(input);
    await user.type(input, "12o0");
    await user.tab();

    expect(onChange).not.toHaveBeenCalled();
    expect(input).toHaveAttribute("aria-invalid", "true");
    // The typed text is preserved so the cashier can see and fix it.
    expect(input).toHaveValue("12o0");
  });

  it("commits a real zero when the field is cleared", async () => {
    const user = userEvent.setup();
    const onChange = vi.fn();
    render(<MoneyInput value={12300} onChange={onChange} />);

    const input = screen.getByRole("textbox");
    await user.clear(input);
    await user.tab();

    expect(onChange).toHaveBeenCalledWith(0);
    expect(input).not.toHaveAttribute("aria-invalid");
  });

  it("rejects a value below min instead of writing it", async () => {
    const user = userEvent.setup();
    const onChange = vi.fn();
    render(<MoneyInput value={0} onChange={onChange} min={1000} />);

    const input = screen.getByRole("textbox");
    await user.clear(input);
    await user.type(input, "5");
    await user.tab();

    expect(onChange).not.toHaveBeenCalled();
    expect(input).toHaveAttribute("aria-invalid", "true");
  });

  it("commits and reformats a valid amount, clearing the invalid state", async () => {
    const user = userEvent.setup();
    const onChange = vi.fn();
    render(<MoneyInput value={0} onChange={onChange} />);

    const input = screen.getByRole("textbox");
    await user.clear(input);
    await user.type(input, "125.5");
    await user.tab();

    expect(onChange).toHaveBeenCalledWith(12550);
    expect(input).not.toHaveAttribute("aria-invalid");
  });
});
