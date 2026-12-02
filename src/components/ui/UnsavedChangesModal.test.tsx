import { describe, expect, it, vi } from "vitest";
import { fireEvent, render, screen } from "@testing-library/react";
import { UnsavedChangesModal } from "./UnsavedChangesModal";

describe("UnsavedChangesModal", () => {
  it("draftable: Save as Draft (primary) + Discard (danger) + Cancel", () => {
    const onSaveDraft = vi.fn();
    const onDiscard = vi.fn();
    const onCancel = vi.fn();
    render(<UnsavedChangesModal open onSaveDraft={onSaveDraft} onDiscard={onDiscard} onCancel={onCancel} />);

    fireEvent.click(screen.getByRole("button", { name: "Save as Draft" }));
    expect(onSaveDraft).toHaveBeenCalledOnce();
    fireEvent.click(screen.getByRole("button", { name: "Discard" }));
    expect(onDiscard).toHaveBeenCalledOnce();
    fireEvent.click(screen.getByRole("button", { name: "Cancel" }));
    expect(onCancel).toHaveBeenCalledOnce();
  });

  it("non-draftable: Discard + Cancel, no Save as Draft", () => {
    const onDiscard = vi.fn();
    const onCancel = vi.fn();
    render(<UnsavedChangesModal open onDiscard={onDiscard} onCancel={onCancel} />);

    expect(screen.queryByRole("button", { name: "Save as Draft" })).not.toBeInTheDocument();
    fireEvent.click(screen.getByRole("button", { name: "Discard" }));
    expect(onDiscard).toHaveBeenCalledOnce();
    fireEvent.click(screen.getByRole("button", { name: "Cancel" }));
    expect(onCancel).toHaveBeenCalledOnce();
  });

  it("Escape cancels (native dialog cancel → onCancel)", async () => {
    const onCancel = vi.fn();
    render(<UnsavedChangesModal open onDiscard={vi.fn()} onCancel={onCancel} />);

    const dialog = document.querySelector("dialog");
    expect(dialog).not.toBeNull();
    // InlineDialog arms close only after its enter animation frame.
    await new Promise((resolve) => requestAnimationFrame(resolve));
    await new Promise((resolve) => requestAnimationFrame(resolve));
    dialog!.dispatchEvent(new Event("cancel", { bubbles: true, cancelable: true }));
    expect(onCancel).toHaveBeenCalledOnce();
  });
});
