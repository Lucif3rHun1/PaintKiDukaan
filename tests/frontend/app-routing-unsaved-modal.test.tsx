// Esc while the Unsaved Changes modal is open must dismiss the modal, never
// fall through to the page's own Esc handler (SalesPage clears the whole cart).

import { describe, it, expect, vi } from "vitest";
import { render, screen } from "@testing-library/react";
import { UnsavedChangesModal } from "../../src/components/ui/UnsavedChangesModal";
import { isModalOpen, useShortcut } from "../../src/lib/shortcuts";

/** Stand-in for SalesPage's page-scope "Esc = clear cart" shortcut. */
function PageEscShortcut({ onEsc }: { readonly onEsc: () => void }) {
  useShortcut({ key: "Escape", description: "Clear cart", onMatch: onEsc });
  return null;
}

function pressEscape() {
  document.body.dispatchEvent(
    new KeyboardEvent("keydown", { key: "Escape", bubbles: true }),
  );
}

describe("UnsavedChangesModal", () => {
  it("swallows Esc: cancels the modal and leaves the page shortcut untouched", () => {
    const onCancel = vi.fn();
    const clearCart = vi.fn();

    const { rerender } = render(
      <>
        <PageEscShortcut onEsc={clearCart} />
        <UnsavedChangesModal open onSaveDraft={() => {}} onCancel={onCancel} />
      </>,
    );

    expect(isModalOpen()).toBe(true);

    pressEscape();
    expect(onCancel).toHaveBeenCalledTimes(1);
    expect(clearCart).not.toHaveBeenCalled();

    rerender(
      <>
        <PageEscShortcut onEsc={clearCart} />
        <UnsavedChangesModal open={false} onSaveDraft={() => {}} onCancel={onCancel} />
      </>,
    );

    // Scope released, so the page owns Esc again.
    expect(isModalOpen()).toBe(false);
    pressEscape();
    expect(clearCart).toHaveBeenCalledTimes(1);
  });

  it("hides Discard unless the caller can actually discard", () => {
    const { rerender } = render(
      <UnsavedChangesModal open onSaveDraft={() => {}} onCancel={() => {}} />,
    );
    expect(screen.queryByRole("button", { name: "Discard" })).not.toBeInTheDocument();

    rerender(
      <UnsavedChangesModal
        open
        onSaveDraft={() => {}}
        onDiscard={() => {}}
        onCancel={() => {}}
      />,
    );
    expect(screen.getByRole("button", { name: "Discard" })).toBeInTheDocument();
  });
});
