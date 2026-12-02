import { render, screen } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { describe, expect, it, vi } from "vitest";

import { KeystoreError, WIPE_DISABLED_NOTICE, wipeErrorMessage } from "./keystoreError";

describe("KeystoreError", () => {
  it("renders the backend reason, recovery action, and the disabled erase notice", () => {
    render(<KeystoreError reason="Keychain locked" onTryPin={vi.fn()} onWipe={vi.fn()} />);

    expect(screen.getByRole("heading", { name: "Security Store Unavailable" })).toBeInTheDocument();
    const alerts = screen.getAllByRole("alert");
    expect(alerts[0]).toHaveTextContent("Keychain locked");
    expect(alerts[1]).toHaveTextContent(WIPE_DISABLED_NOTICE);
    expect(screen.getByRole("button", { name: "Try PIN Unlock" })).toBeEnabled();
    expect(screen.getByRole("button", { name: "Erase & Start Fresh" })).toBeDisabled();
    expect(screen.getByText(WIPE_DISABLED_NOTICE)).toBeInTheDocument();
  });

  it("calls onTryPin once and never calls onWipe", async () => {
    const onTryPin = vi.fn();
    const onWipe = vi.fn(() => Promise.resolve());
    render(<KeystoreError reason="x" onTryPin={onTryPin} onWipe={onWipe} />);

    await userEvent.click(screen.getByRole("button", { name: "Try PIN Unlock" }));

    expect(onTryPin).toHaveBeenCalledTimes(1);
    expect(onWipe).not.toHaveBeenCalled();
  });

  it("offers no erase confirmation flow while erase is unavailable", () => {
    const onWipe = vi.fn(() => Promise.resolve());
    render(<KeystoreError reason="x" onTryPin={vi.fn()} onWipe={onWipe} />);

    expect(screen.getByRole("button", { name: "Erase & Start Fresh" })).toBeDisabled();
    expect(screen.queryByText(/This will permanently erase all data/)).not.toBeInTheDocument();
    expect(screen.queryByRole("button", { name: "Confirm Erase" })).not.toBeInTheDocument();
    expect(onWipe).not.toHaveBeenCalled();
  });
});

describe("wipeErrorMessage", () => {
  const disabledForbidden = {
    code: "forbidden",
    message: "forbidden: in-app data reset is disabled until it requires a verified owner credential",
    user_message: "Something went wrong.",
  };

  it("maps the known backend-disabled wipe to the owner-facing notice", () => {
    expect(wipeErrorMessage(disabledForbidden)).toBe(WIPE_DISABLED_NOTICE);
  });

  it("keeps extractError text for other backend errors instead of assuming Forbidden", () => {
    const other = { code: "forbidden", message: "forbidden: quota exceeded", user_message: "Something went wrong." };
    expect(wipeErrorMessage(other)).not.toBe(WIPE_DISABLED_NOTICE);

    const plain = new Error("socket closed");
    expect(wipeErrorMessage(plain)).toBe("socket closed");

    expect(wipeErrorMessage("nope")).toBe("nope");
  });
});
