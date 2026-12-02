import { describe, it, expect, vi, beforeEach } from "vitest";
import { render, screen, waitFor } from "@testing-library/react";

const apiMocks = vi.hoisted(() => ({
  listTargets: vi.fn(),
  backupNow: vi.fn(),
  restoreExisting: vi.fn(),
  testRestore: vi.fn(),
  status: vi.fn(),
}));

vi.mock("../../src/shell/backup/api", async (importOriginal) => ({
  ...((await importOriginal()) as Record<string, unknown>),
  listTargets: apiMocks.listTargets,
  backupNow: apiMocks.backupNow,
  restoreExisting: apiMocks.restoreExisting,
  testRestore: apiMocks.testRestore,
  status: apiMocks.status,
}));
vi.mock("../../src/shell/backup/RestoreDialog", () => ({
  RestoreDialog: () => null,
}));

import { BackupPanel } from "../../src/shell/backup/BackupPanel";
import type { BackupStatus, BackupTarget } from "../../src/shell/lib/ipc";

const TARGETS: BackupTarget[] = [
  {
    id: "local-default",
    label: "Local (default)",
    kind: "local",
    path: "/data/backups",
    available: true,
  },
  {
    id: "scheduled-local",
    label: "Automatic (scheduled)",
    kind: "scheduled",
    path: "/data/backups",
    available: true,
  },
];

function statusOf(over: Partial<BackupStatus>): BackupStatus {
  return {
    last_backup_unix_ms: Date.now(),
    last_test_restore_unix_ms: null,
    backup_age_hours: 1,
    targets: TARGETS,
    interval_hours: 6,
    retention_count: 7,
    is_due: false,
    last_backup_portable: null,
    ...over,
  };
}

describe("BackupPanel staleness", () => {
  beforeEach(() => {
    vi.clearAllMocks();
    apiMocks.listTargets.mockResolvedValue(TARGETS);
  });

  it("warns with the elapsed hours when the last backup is past the interval", async () => {
    apiMocks.status.mockResolvedValue(
      statusOf({ backup_age_hours: 31.4, is_due: true }),
    );

    render(<BackupPanel />);

    const alert = await screen.findByText(/Backup protection needs attention/i);
    expect(alert).toBeTruthy();
    // Warning must name the age and the schedule, not rely on colour alone.
    expect(screen.getByText(/31\.4 hours ago/)).toBeTruthy();
    expect(screen.getByText(/6-hour schedule/)).toBeTruthy();
    expect(screen.getByText(/Overdue — 31\.4 h old/)).toBeTruthy();
  });

  it("warns that a backup is required when one has never run", async () => {
    apiMocks.status.mockResolvedValue(
      statusOf({ last_backup_unix_ms: null, backup_age_hours: 0, is_due: true }),
    );

    render(<BackupPanel />);

    expect(await screen.findByText(/Backup required/)).toBeTruthy();
    expect(screen.getByText(/No completed backup is recorded/)).toBeTruthy();
  });

  it("reports ready, with the schedule and retention, when the backup is fresh", async () => {
    apiMocks.status.mockResolvedValue(statusOf({ backup_age_hours: 2.5 }));

    render(<BackupPanel />);

    expect(await screen.findByText(/Backup protection is ready/i)).toBeTruthy();
    expect(
      screen.getByText(/every 6 hours and the last 7 are kept/),
    ).toBeTruthy();
    expect(screen.getByText(/2\.5 h old/)).toBeTruthy();
    expect(screen.queryByText(/Overdue/)).toBeNull();
  });

  it("warns when no backup target is available even if the backup is fresh", async () => {
    apiMocks.listTargets.mockResolvedValue([]);
    apiMocks.status.mockResolvedValue(statusOf({ targets: [] }));

    render(<BackupPanel />);

    await waitFor(() =>
      expect(screen.getByText(/No backup target is available/)).toBeTruthy(),
    );
  });
});
