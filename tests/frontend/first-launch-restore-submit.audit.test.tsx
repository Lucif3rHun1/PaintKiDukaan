import "@testing-library/jest-dom/vitest";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import { act, cleanup, fireEvent, render, screen, waitFor } from "@testing-library/react";
import userEvent from "@testing-library/user-event";

// Mock boundary: the real ipc object from shell/lib/ipc. No Tauri IPC runs.
// The real FirstLaunchRestore, RHF, zod schema and Zustand store run unmodified.
const ipcMocks = vi.hoisted(() => ({
  pickBackupFile: vi.fn(),
  restoreIntoFirstLaunch: vi.fn(),
  appBootstrap: vi.fn(),
}));
vi.mock("../../src/shell/lib/ipc", () => ({ ipc: ipcMocks }));

import { FirstLaunchRestore } from "../../src/lib/security/firstLaunchRestore";

// The former "AUDIT PIN" test in this file is now a regression assertion: the submit handler
// used to restore from any schema-valid submit, so a submit at the passphrase step restored
// the backup without the Confirm screen. Restore now runs only from the explicit Confirm step.

const DUMMY_PATH = "/dummy/backup.pkb2";
const DUMMY_PASSPHRASE = "dummy-passphrase-123"; // 19 chars, passes the 12-char schema
const DUMMY_NEW_PIN = "654321";

beforeEach(() => {
  ipcMocks.restoreIntoFirstLaunch.mockReset().mockResolvedValue(undefined);
  // Non-success boot state: keeps the real global security store untouched.
  ipcMocks.appBootstrap.mockReset().mockResolvedValue({ kind: "first_launch" });
  ipcMocks.pickBackupFile.mockReset().mockResolvedValue(null);
});

afterEach(() => {
  cleanup();
});

function renderRestore() {
  const onCancel = vi.fn();
  render(<FirstLaunchRestore onCancel={onCancel} />);
  return { onCancel };
}

describe("FirstLaunchRestore: normal pointer flow", () => {
  it("Continue from file step with a valid path and passphrase reaches the confirm screen without restoring", async () => {
    const user = userEvent.setup();
    renderRestore();

    await user.type(screen.getByLabelText("Backup file path"), DUMMY_PATH);
    await user.click(screen.getByRole("button", { name: "Continue" }));

    const passphrase = await screen.findByLabelText("Backup password");
    expect(passphrase).toHaveAccessibleDescription(/password that encrypted this file/);
    await user.type(passphrase, DUMMY_PASSPHRASE);
    await user.click(screen.getByRole("button", { name: "Continue" }));

    expect(await screen.findByRole("button", { name: "Restore and continue" })).toBeVisible();
    expect(screen.getByText("This will replace the starting shop data.")).toBeVisible();
    expect(screen.getByText(/Forgot PIN uses the shop recovery password saved when this backup was made/)).toBeVisible();
    expect(ipcMocks.restoreIntoFirstLaunch).not.toHaveBeenCalled();
  });
});

describe("FirstLaunchRestore: premature submit at the passphrase step", () => {
  it("does not invoke restore before the explicit Confirm step", async () => {
    // Why: the form onSubmit is handleSubmit(onSubmit) and onSubmit used to
    // restore from any schema-valid submit, so a submit at the passphrase step restored
    // the backup without the Confirm screen. Now only a submit on the Confirm step restores;
    // a premature submit is blocked by full-schema validation (the fresh-install
    // new owner PIN is required) and never restores.
    // This is a synthetic fireEvent.submit, not a native Enter keypress. It proves handler
    // behavior only, not browser behavior.
    const user = userEvent.setup();
    renderRestore();

    await user.type(screen.getByLabelText("Backup file path"), DUMMY_PATH);
    await user.click(screen.getByRole("button", { name: "Continue" }));
    await user.type(await screen.findByLabelText("Backup password"), DUMMY_PASSPHRASE);

    expect(screen.queryByRole("button", { name: "Restore and continue" })).not.toBeInTheDocument();

    const form = screen.getByLabelText("Backup password").closest("form");
    expect(form).not.toBeNull();
    fireEvent.submit(form as HTMLFormElement);

    // Let the async submit handler settle.
    await act(async () => {
      await new Promise((resolve) => setTimeout(resolve, 0));
    });

    // The premature submit never calls restore.
    expect(ipcMocks.restoreIntoFirstLaunch).not.toHaveBeenCalled();
    expect(ipcMocks.appBootstrap).not.toHaveBeenCalled();
    expect(ipcMocks.pickBackupFile).not.toHaveBeenCalled();
    // It does not reach the Confirm screen either: the new owner PIN is missing.
    expect(screen.queryByRole("button", { name: "Restore and continue" })).not.toBeInTheDocument();
  });
});

describe("FirstLaunchRestore: explicit Confirm step", () => {
  it("Restore and continue on the Confirm screen restores with the entered path, passphrase and NEW owner PIN", async () => {
    const user = userEvent.setup();
    renderRestore();

    await user.type(screen.getByLabelText("Backup file path"), DUMMY_PATH);
    await user.click(screen.getByRole("button", { name: "Continue" }));
    await user.type(await screen.findByLabelText("Backup password"), DUMMY_PASSPHRASE);
    await user.click(screen.getByRole("button", { name: "Continue" }));

    // Fresh install: no installed owner exists, so the copy takes a NEW
    // owner PIN — never the owner-verified path.
    await user.type(await screen.findByLabelText("New owner PIN"), DUMMY_NEW_PIN);
    await user.type(screen.getByLabelText("Confirm new owner PIN"), DUMMY_NEW_PIN);
    await user.click(await screen.findByRole("button", { name: "Restore and continue" }));

    await waitFor(() => expect(ipcMocks.restoreIntoFirstLaunch).toHaveBeenCalledTimes(1));
    expect(ipcMocks.restoreIntoFirstLaunch).toHaveBeenCalledWith(DUMMY_PATH, DUMMY_PASSPHRASE, DUMMY_NEW_PIN);
    expect(ipcMocks.appBootstrap).toHaveBeenCalledTimes(1);
  });

  it("Confirm without matching new PINs does not restore", async () => {
    const user = userEvent.setup();
    renderRestore();

    await user.type(screen.getByLabelText("Backup file path"), DUMMY_PATH);
    await user.click(screen.getByRole("button", { name: "Continue" }));
    await user.type(await screen.findByLabelText("Backup password"), DUMMY_PASSPHRASE);
    await user.click(screen.getByRole("button", { name: "Continue" }));

    await user.type(await screen.findByLabelText("New owner PIN"), DUMMY_NEW_PIN);
    await user.type(screen.getByLabelText("Confirm new owner PIN"), "000000");
    await user.click(await screen.findByRole("button", { name: "Restore and continue" }));

    expect(await screen.findByText("PINs do not match")).toBeVisible();
    expect(ipcMocks.restoreIntoFirstLaunch).not.toHaveBeenCalled();
  });
});

describe("FirstLaunchRestore: validation blocks submit", () => {
  it("synthetic form submit with a passphrase shorter than 12 characters does not invoke restore", async () => {
    // Why: firstLaunchRestoreSchema requires passphrase min 12. RHF resolver must block onSubmit.
    const user = userEvent.setup();
    renderRestore();

    await user.type(screen.getByLabelText("Backup file path"), DUMMY_PATH);
    await user.click(screen.getByRole("button", { name: "Continue" }));
    await user.type(await screen.findByLabelText("Backup password"), "short");

    const form = screen.getByLabelText("Backup password").closest("form");
    expect(form).not.toBeNull();
    fireEvent.submit(form as HTMLFormElement);

    expect(await screen.findByText("Backup password must be 12–256 characters.")).toBeVisible();
    expect(ipcMocks.restoreIntoFirstLaunch).not.toHaveBeenCalled();
    // The failed submit does not advance to the Confirm step either.
    expect(screen.queryByRole("button", { name: "Restore and continue" })).not.toBeInTheDocument();
  });
});
