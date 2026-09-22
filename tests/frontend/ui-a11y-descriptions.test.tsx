/**
 * ui-a11y — the error/description wiring that three separate audit findings
 * landed on: a Field error that was swallowed into the accessible *name*, a
 * MoneyInput rejection that only existed as a `title` tooltip, and a toast
 * live region that was born at the same instant as its first message.
 */
import { describe, it, expect, vi } from "vitest";
import { render, screen } from "@testing-library/react";
import userEvent from "@testing-library/user-event";

import { Field } from "../../src/components/ui/Field";
import { MoneyInput } from "../../src/components/ui/MoneyInput";
import { Toaster } from "../../src/components/ui/Toaster";

describe("Field description wiring", () => {
  it("describes the control with the error instead of naming it", () => {
    render(
      <Field label="PIN" required error="PIN must be exactly 6 digits">
        <input />
      </Field>,
    );

    const input = screen.getByRole("textbox");
    expect(input).toHaveAttribute("aria-invalid", "true");
    expect(input).toHaveAttribute("aria-required", "true");

    const describedBy = input.getAttribute("aria-describedby");
    expect(describedBy).toBeTruthy();
    expect(document.getElementById(describedBy!)?.textContent).toBe(
      "PIN must be exactly 6 digits",
    );
    // The message must live outside the <label>, or it becomes the name.
    expect(input.closest("label")?.textContent).not.toContain("6 digits");
  });

  it("describes the control with the hint when there is no error", () => {
    render(
      <Field label="GSTIN" hint="Optional. 15 characters.">
        <input aria-label="GSTIN" />
      </Field>,
    );

    const input = screen.getByRole("textbox");
    expect(input).not.toHaveAttribute("aria-invalid");
    const describedBy = input.getAttribute("aria-describedby");
    expect(document.getElementById(describedBy!)?.textContent).toBe(
      "Optional. 15 characters.",
    );
  });
});

describe("MoneyInput rejection feedback", () => {
  it("shows a readable message, not just a red border", async () => {
    const user = userEvent.setup();
    render(<MoneyInput value={12300} onChange={vi.fn()} />);

    const input = screen.getByRole("textbox");
    await user.clear(input);
    await user.type(input, "1,2oo");
    await user.tab();

    const message = screen.getByText("Enter a valid amount");
    expect(input).toHaveAttribute("aria-describedby", message.id);
    expect(input).not.toHaveAttribute("title");
  });
});

describe("Toaster live regions", () => {
  it("mounts both regions before the first message exists", () => {
    render(<Toaster />);
    // Empty on purpose: a region created in the same commit as its first
    // child is not announced.
    expect(screen.getByRole("status")).toBeInTheDocument();
    expect(screen.getByRole("alert")).toBeInTheDocument();
  });
});
