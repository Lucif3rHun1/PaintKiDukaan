import { useState } from "react";
import { describe, it, expect, vi } from "vitest";
import { render, screen } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { MoneyInput } from "../../src/components/ui/MoneyInput";

function Harness({ initial = 0, onCommit }: { initial?: number; onCommit?: (v: number) => void }) {
  const [value, setValue] = useState(initial);
  return (
    <MoneyInput
      value={value}
      zeroLabel="-"
      onChange={(v) => {
        setValue(v);
        onCommit?.(v);
      }}
    />
  );
}

describe("MoneyInput zeroLabel", () => {
  it("idle shows empty with placeholder instead of 0.00", () => {
    render(<MoneyInput value={0} onChange={vi.fn()} zeroLabel="-" />);
    const input = screen.getByRole("textbox");
    expect(input).toHaveValue("");
    expect(input).toHaveAttribute("placeholder", "-");
  });

  it("without zeroLabel idle still shows 0.00", () => {
    render(<MoneyInput value={0} onChange={vi.fn()} />);
    expect(screen.getByRole("textbox")).toHaveValue("0.00");
  });

  it("focus keeps empty, typed value commits and shows", async () => {
    const user = userEvent.setup();
    const onCommit = vi.fn();
    render(<Harness initial={0} onCommit={onCommit} />);

    const input = screen.getByRole("textbox");
    await user.click(input);
    expect(input).toHaveValue("");

    await user.type(input, "50");
    await user.tab();

    expect(onCommit).toHaveBeenCalledWith(5000);
    expect(input).not.toHaveAttribute("aria-invalid");
    expect(input).toHaveValue("50.00");
  });

  it("clearing a typed value commits 0 and stays empty", async () => {
    const user = userEvent.setup();
    const onCommit = vi.fn();
    render(<Harness initial={5000} onCommit={onCommit} />);

    const input = screen.getByRole("textbox");
    expect(input).toHaveValue("50.00");
    await user.clear(input);
    await user.tab();

    expect(onCommit).toHaveBeenCalledWith(0);
    expect(input).toHaveValue("");
  });
});
