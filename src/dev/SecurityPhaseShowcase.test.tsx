import { act, render, screen } from "@testing-library/react";
import { afterEach, describe, expect, it } from "vitest";

import { SecurityPhaseShowcase } from "./SecurityPhaseShowcase";
import { useSecurity } from "../lib/security/state";

function openPhase(hash: string) {
  act(() => {
    window.location.hash = hash;
  });
  return render(<SecurityPhaseShowcase />);
}

describe("SecurityPhaseShowcase", () => {
  afterEach(() => {
    window.location.hash = "";
    useSecurity.getState().reset();
  });

  it("renders the real locked phase with fixture accounts", () => {
    openPhase("#/__security/locked");

    expect(screen.getByLabelText("Six digit PIN")).toBeInTheDocument();
    expect(screen.getByRole("radio", { name: "Asha — cashier" })).toBeInTheDocument();
    expect(screen.getByRole("link", { name: "Locked" })).toHaveAttribute("aria-current", "page");
    expect(useSecurity.getState().phase).toBe("locked");
  });

  it("renders the real first-launch and restore-recovery phases", () => {
    const first = openPhase("#/__security/first-launch");
    expect(screen.getByRole("navigation", { name: "Setup progress" })).toBeInTheDocument();
    first.unmount();

    openPhase("#/__security/restore-recovery");
    expect(screen.getByRole("heading", { name: "Restore with password" })).toBeInTheDocument();
    expect(useSecurity.getState().phase).toBe("restore-recovery");
  });

  it("labels the fixture as non-live", () => {
    openPhase("#/__security/locked");
    expect(screen.getByText("Dev audit fixture")).toBeInTheDocument();
  });

  it("renders the extracted keystore-error screen", () => {
    openPhase("#/__security/keystore-error");
    expect(screen.getByRole("heading", { name: "Security Store Unavailable" })).toBeInTheDocument();
    expect(screen.getByRole("link", { name: "Keystore error" })).toHaveAttribute("aria-current", "page");
    expect(useSecurity.getState().phase).toBe("keystore-error");
  });

  it("shows an explicit notice for an unknown phase", () => {
    openPhase("#/__security/unlocked");
    expect(screen.getByText("Unknown security phase")).toBeInTheDocument();
  });
});
