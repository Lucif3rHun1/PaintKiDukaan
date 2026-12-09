import { useState } from "react";
import { fireEvent, render, screen, waitFor, within } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { describe, expect, it, vi } from "vitest";
import {
  VariationPickerDialog,
  type VariationPickerDialogProps,
} from "../../src/components/ui/VariationPickerDialog";

const variations = [
  { id: 9, label: "9 mm", unitLabel: "sheet", stockQty: 50, stockDisplay: "50 sheets · 1,600 sqft" },
  { id: 12, label: "12 mm", unitLabel: "sheet", stockQty: 0 },
  { id: 15, label: "15 mm", unitLabel: "sheet", stockQty: 0.5, canSelect: false },
  { id: 18, label: "18 mm", unitLabel: "sheet", stockQty: 3 },
  { id: 21, label: "21 mm", unitLabel: "sheet", stockQty: 2 },
];

function setup(overrides: Partial<VariationPickerDialogProps> = {}) {
  const props: VariationPickerDialogProps = {
    isOpen: true,
    onClose: vi.fn(),
    onSelect: vi.fn(),
    groupName: "Plywood",
    variations,
    mode: "sale",
    ...overrides,
  };
  render(<VariationPickerDialog {...props} />);
  const dialog = screen.getByRole("dialog", { name: "Plywood" });
  return { ...props, dialog, card: (name: string) => within(dialog).getByRole("button", { name }) };
}

describe("VariationPickerDialog", () => {
  it("shows the shared price once and announces unit and stock on a card", () => {
    const { dialog, card } = setup({ sharedPriceLabel: "₹250 / sqft" });

    expect(dialog).toHaveAttribute("aria-modal", "true");
    expect(dialog).toHaveAccessibleDescription("Shared price: ₹250 / sqft");
    expect(within(dialog).getAllByText(/₹250/)).toHaveLength(1);
    expect(card("9 mm")).toHaveAccessibleDescription("Unit: sheet Stock: 50 sheets · 1,600 sqft");
    expect(within(card("9 mm")).queryByText(/₹/)).not.toBeInTheDocument();
  });

  it("shows per-card prices and lets the cashier choose a variation that needs a price", async () => {
    const { card, onSelect, onClose } = setup({
      variations: [
        { ...variations[0], priceLabel: "₹300 / sheet" },
        { ...variations[3], requiresPrice: true },
      ],
    });

    expect(within(card("9 mm")).getByText("₹300 / sheet")).toBeVisible();
    expect(within(card("18 mm")).getByText("Enter price")).toBeVisible();
    expect(card("18 mm")).toHaveAccessibleDescription(/Enter price/);
    await userEvent.click(card("18 mm"));
    expect(onSelect).toHaveBeenCalledExactlyOnceWith(18);
    expect(onClose).not.toHaveBeenCalled();
  });

  it("blocks unavailable sale cards, including positive stock that cannot make a whole sheet", async () => {
    const { card, onSelect } = setup();

    expect(card("12 mm")).toBeDisabled();
    expect(within(card("12 mm")).getByText("Out of stock")).toBeVisible();
    expect(card("15 mm")).toBeDisabled();
    expect(within(card("15 mm")).getByText("Insufficient stock")).toBeVisible();
    await userEvent.click(card("12 mm"));
    await userEvent.click(card("15 mm"));
    expect(onSelect).not.toHaveBeenCalled();
  });

  it.each([0, -1, NaN, Infinity])("blocks sale with %s stock even when canSelect is true", async (stockQty) => {
    const { card, onSelect } = setup({
      variations: [{ ...variations[1], stockQty, canSelect: true }],
    });

    expect(card("12 mm")).toBeDisabled();
    await userEvent.click(card("12 mm"));
    expect(onSelect).not.toHaveBeenCalled();
  });

  it("lets inward select a zero-stock variation even when canSelect is false", async () => {
    const { card, onSelect } = setup({
      mode: "inward",
      variations: [{ ...variations[1], canSelect: false }],
    });

    expect(card("12 mm")).toBeEnabled();
    expect(card("12 mm")).toHaveAccessibleDescription("Unit: sheet Stock: 0 sheet");
    await userEvent.click(card("12 mm"));
    expect(onSelect).toHaveBeenCalledExactlyOnceWith(12);
  });

  it("opens on the first available card and skips disabled cards during keyboard navigation", async () => {
    const user = userEvent.setup();
    const { card, onSelect } = setup({ variations: [variations[1], variations[0], ...variations.slice(2)] });

    expect(card("9 mm")).toHaveFocus();
    await user.keyboard("{ArrowDown}");
    expect(card("18 mm")).toHaveFocus();
    await user.keyboard("{ArrowUp}");
    expect(card("9 mm")).toHaveFocus();
    await user.keyboard("{ArrowRight}");
    expect(card("18 mm")).toHaveFocus();
    await user.keyboard("{ArrowLeft}");
    expect(card("9 mm")).toHaveFocus();
    await user.keyboard("{End}");
    expect(card("21 mm")).toHaveFocus();
    await user.keyboard("{Home}{Enter}");
    expect(onSelect).toHaveBeenCalledExactlyOnceWith(9);
  });

  it("handles an empty group and leaves Close focused", () => {
    const { dialog } = setup({ variations: [] });

    expect(within(dialog).getByRole("heading", { name: "No variations found" })).toBeVisible();
    expect(within(dialog).getByRole("button", { name: "Close" })).toHaveFocus();
  });

  it("closes once with Escape and restores focus to the trigger", async () => {
    const user = userEvent.setup();
    const onClose = vi.fn();
    const onSelect = vi.fn();

    function Harness() {
      const [open, setOpen] = useState(false);
      return (
        <>
          <button type="button" onClick={() => setOpen(true)}>Open Plywood</button>
          <VariationPickerDialog
            groupName="Plywood"
            variations={variations}
            mode="sale"
            isOpen={open}
            onClose={() => { onClose(); setOpen(false); }}
            onSelect={onSelect}
          />
        </>
      );
    }

    render(<Harness />);
    const trigger = screen.getByRole("button", { name: "Open Plywood" });
    expect(screen.queryByRole("dialog")).not.toBeInTheDocument();
    await user.click(trigger);
    const dialog = screen.getByRole("dialog", { name: "Plywood" });
    await user.keyboard("{Escape}");
    await waitFor(() => expect(dialog).not.toBeVisible());
    // The shared jsdom <dialog> shim does not emit a native close event.
    fireEvent(dialog, new Event("close"));
    expect(onClose).toHaveBeenCalledTimes(1);
    expect(onSelect).not.toHaveBeenCalled();
    expect(trigger).toHaveFocus();
  });
});
