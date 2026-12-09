import { fireEvent, render, screen } from "@testing-library/react";
import { expect, it, vi } from "vitest";
import { MoneyInput } from "./MoneyInput";

it("commits integer milli-paise without rounding and rejects a sixth rupee decimal", () => {
  const change = vi.fn();
  render(<MoneyInput value={123_000_001} onChange={change} milliPaise ariaLabel="Rate" />);
  const field = screen.getByRole("textbox", { name: "Rate" });
  expect(field).toHaveValue("1,230.00001");
  fireEvent.focus(field);
  fireEvent.change(field, { target: { value: "1,23,456.78901" } });
  fireEvent.blur(field);
  expect(change).toHaveBeenCalledExactlyOnceWith(12_345_678_901);

  fireEvent.focus(field);
  fireEvent.change(field, { target: { value: "0.000001" } });
  fireEvent.blur(field);
  expect(change).toHaveBeenCalledTimes(1);
  expect(field).toHaveValue("0.000001");
  expect(screen.getByRole("alert")).toHaveTextContent("up to five decimal places in rupees");
});
