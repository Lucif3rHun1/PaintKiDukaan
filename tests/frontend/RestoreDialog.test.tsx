import { describe, it, expect, vi, beforeEach } from "vitest";
import { render, screen, within } from "@testing-library/react";
import userEvent from "@testing-library/user-event";

const apiMocks = vi.hoisted(() => ({
  restoreExisting: vi.fn(),
  testRestore: vi.fn(),
}));
vi.mock("../../src/shell/backup/api", async (importOriginal) => ({
  ...((await importOriginal()) as Record<string, unknown>),
  restoreExisting: apiMocks.restoreExisting,
  testRestore: apiMocks.testRestore,
}));

import { RestoreDialog } from "../../src/shell/backup/RestoreDialog";

describe("RestoreDialog", () => {
  beforeEach(() => {
    apiMocks.restoreExisting.mockReset().mockResolvedValue(undefined);
    apiMocks.testRestore.mockReset().mockResolvedValue({ ok: true, db_quick_check: "ok", message: "" });
  });

  it("enables Recover only after a passing test of the current file and password", async () => {
    const user = userEvent.setup();
    render(<RestoreDialog open onClose={vi.fn()} onDone={vi.fn()} />);
    const recover = screen.getByRole("button", { name: /Recover…/ });
    expect(recover).toBeDisabled();
    expect(screen.getByLabelText("Backup password")).toHaveAccessibleDescription(/password that encrypted this file/);
    expect(screen.getByLabelText("Current owner PIN")).toBeInTheDocument();
    expect(screen.getByText(/current owner PIN and local security keys stay unchanged/)).toBeVisible();

    await user.type(screen.getByPlaceholderText("/abs/path/to/backup.pkb2"), "/b/shop.pkb2");
    await user.type(screen.getByLabelText("Backup password"), "long-enough-secret-1");
    await user.type(screen.getByLabelText("Current owner PIN"), "123456");
    await user.click(screen.getByRole("button", { name: "Test recover" }));
    expect(await screen.findByText("Backup verified")).toBeInTheDocument();
    expect(recover).toBeEnabled();

    // A different password was never tested.
    await user.type(screen.getByLabelText("Backup password"), "4");
    expect(recover).toBeDisabled();
  });

  it("refuses a v1 envelope with a clear reason and never calls test or restore", async () => {
    const user = userEvent.setup();
    const onDone = vi.fn();
    render(<RestoreDialog open onClose={vi.fn()} onDone={onDone} />);

    await user.type(screen.getByPlaceholderText("/abs/path/to/backup.pkb2"), "/b/shop.pkb1");
    await user.type(screen.getByLabelText("Backup password"), "long-enough-secret-1");
    await user.type(screen.getByLabelText("Current owner PIN"), "123456");
    expect(screen.getByRole("button", { name: "Test recover" })).toBeDisabled();
    expect(screen.getByText(/V1 backup cannot be restored here/)).toBeInTheDocument();
    expect(apiMocks.testRestore).not.toHaveBeenCalled();
    expect(apiMocks.restoreExisting).not.toHaveBeenCalled();
    expect(onDone).not.toHaveBeenCalled();
  });

  it("requires explicit final confirmation: cancel never restores, confirm does", async () => {
    const user = userEvent.setup();
    const onClose = vi.fn();
    const onDone = vi.fn();
    render(<RestoreDialog open onClose={onClose} onDone={onDone} />);

    await user.type(screen.getByPlaceholderText("/abs/path/to/backup.pkb2"), "/b/shop.pkb2");
    await user.type(screen.getByLabelText("Backup password"), "long-enough-secret-1");
    await user.type(screen.getByLabelText("Current owner PIN"), "123456");
    await user.click(screen.getByRole("button", { name: "Test recover" }));
    expect(await screen.findByText("Backup verified")).toBeInTheDocument();

    await user.click(screen.getByRole("button", { name: /Recover…/ }));
    const confirmTitle = await screen.findByText("Apply recovery?");
    expect(apiMocks.restoreExisting).not.toHaveBeenCalled();

    const confirmDialog = confirmTitle.closest('[role="dialog"]');
    expect(confirmDialog).not.toBeNull();
    await user.click(within(confirmDialog as HTMLElement).getByRole("button", { name: "Cancel" }));
    expect(apiMocks.restoreExisting).not.toHaveBeenCalled();

    await user.click(screen.getByRole("button", { name: /Recover…/ }));
    await user.click(await screen.findByRole("button", { name: "Apply recovery" }));
    expect(apiMocks.restoreExisting).toHaveBeenCalledWith({
      envelopePath: "/b/shop.pkb2",
      passphrase: "long-enough-secret-1",
      ownerPin: "123456",
    });
    expect(onDone).toHaveBeenCalled();
  });

  it("never leaks the selected path in the displayed error", async () => {
    const user = userEvent.setup();
    const secretPath = "/b/secret-shop.pkb2";
    apiMocks.testRestore.mockRejectedValueOnce(new Error(`open ${secretPath}: denied`));
    render(<RestoreDialog open onClose={vi.fn()} onDone={vi.fn()} />);

    await user.type(screen.getByPlaceholderText("/abs/path/to/backup.pkb2"), secretPath);
    await user.type(screen.getByLabelText("Backup password"), "long-enough-secret-1");
    await user.click(screen.getByRole("button", { name: "Test recover" }));

    const alert = await screen.findByText("Recovery check failed");
    expect(alert.parentElement?.textContent).not.toContain(secretPath);
  });
});
