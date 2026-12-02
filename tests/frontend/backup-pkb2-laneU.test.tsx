import "@testing-library/jest-dom/vitest";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import { act, cleanup, render, screen, waitFor } from "@testing-library/react";
import userEvent from "@testing-library/user-event";

const apiMocks = vi.hoisted(() => ({
  listTargets: vi.fn(),
  backupNow: vi.fn(),
  restoreExisting: vi.fn(),
  testRestore: vi.fn(),
  status: vi.fn(),
  hasRamPassphrase: vi.fn(),
  clearRamPassphrase: vi.fn(),
}));
vi.mock("../../src/shell/backup/api", async (importOriginal) => ({
  ...((await importOriginal()) as Record<string, unknown>),
  listTargets: apiMocks.listTargets,
  backupNow: apiMocks.backupNow,
  restoreExisting: apiMocks.restoreExisting,
  testRestore: apiMocks.testRestore,
  status: apiMocks.status,
  hasRamPassphrase: apiMocks.hasRamPassphrase,
  clearRamPassphrase: apiMocks.clearRamPassphrase,
}));

import { BackupPanel } from "../../src/shell/backup/BackupPanel";
import type { BackupMetadata, BackupStatus } from "../../src/shell/lib/ipc";
import { useSecurity } from "../../src/lib/security/state";

function deferred<T>() {
  let resolve!: (value: T) => void;
  let reject!: (reason?: unknown) => void;
  const promise = new Promise<T>((res, rej) => {
    resolve = res;
    reject = rej;
  });
  return { promise, resolve, reject };
}

function statusOf(over: Partial<BackupStatus> = {}): BackupStatus {
  return {
    last_backup_unix_ms: Date.now(),
    last_test_restore_unix_ms: null,
    backup_age_hours: 1,
    targets: [],
    interval_hours: 6,
    retention_count: 7,
    is_due: false,
    last_backup_portable: null,
    ...over,
  };
}

beforeEach(() => {
  vi.clearAllMocks();
  apiMocks.listTargets.mockResolvedValue([]);
  apiMocks.status.mockResolvedValue(statusOf());
  apiMocks.hasRamPassphrase.mockReturnValue(false);
});

afterEach(() => {
  cleanup();
  useSecurity.getState().reset();
});

describe("Lane U: scheduled pause without credential", () => {
  it("shows visibly PAUSED while no RAM credential is held", async () => {
    apiMocks.hasRamPassphrase.mockReturnValue(false);
    render(<BackupPanel />);
    expect(await screen.findByText("Scheduled backups paused")).toBeInTheDocument();
    expect(screen.getByText(/nothing runs silently while paused/i)).toBeInTheDocument();
  });

  it("hides the paused banner once a RAM credential is held", async () => {
    apiMocks.hasRamPassphrase.mockReturnValue(true);
    apiMocks.listTargets.mockResolvedValue([
      { id: "t", label: "Local", kind: "local", path: "/data/backups", available: true },
    ]);
    render(<BackupPanel />);
    await screen.findByText("Backup protection is ready");
    expect(screen.queryByText("Scheduled backups paused")).toBeNull();
  });
});

describe("Lane U: passphrase floor and no silent success", () => {
  it("blocks a short password client-side and never calls backup", async () => {
    const user = userEvent.setup();
    render(<BackupPanel />);
    await screen.findByText("Back up now");

    await user.type(screen.getByPlaceholderText("Used to protect this backup"), "short1");
    await user.click(screen.getByRole("button", { name: "Back up now" }));

    expect(await screen.findByText(/at least 12 characters/)).toBeInTheDocument();
    expect(apiMocks.backupNow).not.toHaveBeenCalled();
  });

  it("blocks backup without the owner PIN and never calls backup", async () => {
    const user = userEvent.setup();
    render(<BackupPanel />);
    await screen.findByText("Back up now");

    await user.type(
      screen.getByPlaceholderText("Used to protect this backup"),
      "long-enough-secret-1",
    );
    await user.click(screen.getByRole("button", { name: "Back up now" }));

    expect(await screen.findByText(/6-digit owner PIN/)).toBeInTheDocument();
    expect(apiMocks.backupNow).not.toHaveBeenCalled();
  });

  it("a refused backup shows the error and names the explicit Skip — no success, no held credential", async () => {
    const user = userEvent.setup();
    apiMocks.backupNow.mockRejectedValueOnce(new Error("backup failed: no recovery passphrase on file"));
    render(<BackupPanel />);
    await screen.findByText("Back up now");

    await user.type(
      screen.getByPlaceholderText("Used to protect this backup"),
      "long-enough-secret-1",
    );
    await user.type(screen.getByPlaceholderText("Owner PIN for this backup"), "123456");
    await user.click(screen.getByRole("button", { name: "Back up now" }));

    expect(await screen.findByText("Backup action failed")).toBeInTheDocument();
    expect(apiMocks.backupNow).toHaveBeenCalledWith("long-enough-secret-1", "123456");
    expect(screen.getByText(/explicit Skip at day close/)).toBeInTheDocument();
    expect(screen.queryByText("Backup created")).toBeNull();
  });
});

describe("Lane U: lock drops frontend RAM credential", () => {
  it("locking clears the RAM credential so the panel asks again", async () => {
    apiMocks.hasRamPassphrase.mockReturnValue(true);
    apiMocks.listTargets.mockResolvedValue([
      { id: "t", label: "Local", kind: "local", path: "/data/backups", available: true },
    ]);
    render(<BackupPanel />);
    await screen.findByText("Backup protection is ready");
    expect(screen.queryByText("Scheduled backups paused")).toBeNull();

    act(() => {
      useSecurity.getState().setPhase("locked");
    });

    await waitFor(() => expect(apiMocks.clearRamPassphrase).toHaveBeenCalled());
  });

  it("a lock during the backup await keeps the panel paused after success resolves", async () => {
    // The in-flight success may still report the backup; only credential
    // retention must not happen — the panel must stay PAUSED, never flip to
    // ready on a stale hold. (The refill itself is guarded in api.backupNow;
    // covered against the real memory in backup-pkb2-api.test.ts.)
    const user = userEvent.setup();
    const d = deferred<BackupMetadata>();
    apiMocks.backupNow.mockReturnValueOnce(d.promise);
    render(<BackupPanel />);
    await screen.findByText("Scheduled backups paused");

    await user.type(screen.getByPlaceholderText("Used to protect this backup"), "long-enough-secret-1");
    await user.type(screen.getByPlaceholderText("Owner PIN for this backup"), "123456");
    await user.click(screen.getByRole("button", { name: "Back up now" }));

    act(() => {
      useSecurity.getState().setPhase("locked");
    });
    await act(async () => {
      d.resolve({
        envelope_path: "/b/shop.pkb2",
        size_bytes: 1,
        created_at_unix_ms: 1,
        argon2_m_cost_kib: 1,
        argon2_t_cost: 1,
        argon2_p_cost: 1,
        plaintext_db_len: 1,
        ciphertext_sha256_hex: "ab",
      });
    });

    expect(apiMocks.clearRamPassphrase).toHaveBeenCalled();
    expect(screen.getByText("Scheduled backups paused")).toBeInTheDocument();
    expect(screen.queryByText("Backup protection is ready")).toBeNull();
  });
});
