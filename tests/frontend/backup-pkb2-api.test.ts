import { describe, expect, it, vi, beforeEach } from "vitest";

const ipcMocks = vi.hoisted(() => ({
  backupNow: vi.fn(),
  restore: vi.fn(),
  testRestore: vi.fn(),
  verifyOwnerPin: vi.fn(),
  restoreIntoFirstLaunch: vi.fn(),
}));
vi.mock("../../src/shell/lib/ipc", () => ({ ipc: ipcMocks }));

import {
  RECOVERY_PASSPHRASE_MIN_LENGTH,
  clearRamPassphrase,
  describePassphraseProblem,
  hasRamPassphrase,
  holdPassphraseInRam,
  isLegacyV1Envelope,
  isMissingCredentialError,
  restoreExisting,
  restoreFresh,
  sanitizeBackupError,
  testRestore,
  backupNow,
} from "../../src/shell/backup/api";
import { useSecurity } from "../../src/lib/security/state";
import type { BackupMetadata } from "../../src/shell/lib/ipc";

function deferred<T>() {
  let resolve!: (value: T) => void;
  let reject!: (reason?: unknown) => void;
  const promise = new Promise<T>((res, rej) => {
    resolve = res;
    reject = rej;
  });
  return { promise, resolve, reject };
}

const META: BackupMetadata = {
  envelope_path: "/b/shop.pkb2",
  size_bytes: 1,
  created_at_unix_ms: 1,
  argon2_m_cost_kib: 1,
  argon2_t_cost: 1,
  argon2_p_cost: 1,
  plaintext_db_len: 1,
  ciphertext_sha256_hex: "ab",
};

function unlockSession() {
  useSecurity.getState().setSession({
    user: { id: 1, name: "owner", role: "owner" },
    locked: false,
    pinRole: "real",
  });
  useSecurity.getState().setPhase("unlocked");
}

beforeEach(() => {
  vi.clearAllMocks();
  clearRamPassphrase();
  useSecurity.getState().reset();
});

describe("Lane U: backup API contracts", () => {
  it("enforces the 12-character passphrase floor", () => {
    expect(RECOVERY_PASSPHRASE_MIN_LENGTH).toBe(12);
    expect(describePassphraseProblem("short")).toContain("12");
    expect(describePassphraseProblem("long-enough-secret-1")).toBeNull();
  });

  it("detects v1 envelopes and refuses them", () => {
    expect(isLegacyV1Envelope("/b/shop.pkb1")).toBe(true);
    expect(isLegacyV1Envelope("/b/shop.PKB1")).toBe(true);
    expect(isLegacyV1Envelope("/b/shop.pkb2")).toBe(false);
  });

  it("testRestore refuses v1 without touching IPC", async () => {
    await expect(testRestore("/b/shop.pkb1", "long-enough-secret-1")).rejects.toThrow(/v1/i);
    expect(ipcMocks.testRestore).not.toHaveBeenCalled();
  });

  it("sanitizes unix and windows paths out of errors", () => {
    expect(sanitizeBackupError(new Error("open /b/secret-shop.pkb2: denied"))).not.toContain(
      "/b/secret-shop.pkb2",
    );
    expect(sanitizeBackupError(new Error(String.raw`open C:\shop\secret.pkb2: denied`))).not.toContain(
      "secret.pkb2",
    );
    expect(sanitizeBackupError(new Error("backup failed: refused"))).toContain("refused");
  });

  it("RAM credential is hold-until-cleared and never implied", () => {
    expect(hasRamPassphrase()).toBe(false);
    holdPassphraseInRam("short");
    expect(hasRamPassphrase()).toBe(false);
    holdPassphraseInRam("long-enough-secret-1");
    expect(hasRamPassphrase()).toBe(true);
    clearRamPassphrase();
    expect(hasRamPassphrase()).toBe(false);
  });

  it("existing restore verifies the owner PIN before restoring", async () => {
    ipcMocks.verifyOwnerPin.mockResolvedValue(undefined);
    ipcMocks.restore.mockResolvedValue(undefined);
    await restoreExisting({
      envelopePath: "  /b/shop.pkb2  ",
      passphrase: "long-enough-secret-1",
      ownerPin: "123456",
    });
    expect(ipcMocks.verifyOwnerPin).toHaveBeenCalledWith("123456");
    expect(ipcMocks.restore).toHaveBeenCalledWith("/b/shop.pkb2", "long-enough-secret-1");
  });

  it("fresh restore carries the NEW owner PIN, never the owner-verified path", async () => {
    ipcMocks.restoreIntoFirstLaunch.mockResolvedValue(undefined);
    await restoreFresh({
      envelopePath: "/b/shop.pkb2",
      passphrase: "long-enough-secret-1",
      newPin: "654321",
    });
    expect(ipcMocks.restoreIntoFirstLaunch).toHaveBeenCalledWith("/b/shop.pkb2", "long-enough-secret-1", "654321");
    expect(ipcMocks.verifyOwnerPin).not.toHaveBeenCalled();
  });

  it("detects missing-credential failures for the type-phrase-or-Skip offer", () => {
    expect(isMissingCredentialError(new Error("backup failed: no recovery passphrase on file"))).toBe(true);
    expect(isMissingCredentialError(new Error("RAM holds no credential"))).toBe(true);
    expect(isMissingCredentialError(new Error("disk full"))).toBe(false);
  });

  it("leaves wrong/short/truncated passphrase errors generic", () => {
    expect(isMissingCredentialError(new Error("wrong passphrase"))).toBe(false);
    expect(isMissingCredentialError(new Error("bad passphrase"))).toBe(false);
    expect(isMissingCredentialError(new Error("Recovery passphrase must be at least 12 characters"))).toBe(false);
    expect(isMissingCredentialError(new Error("envelope truncated"))).toBe(false);
  });

  it("sanitizes bare envelope filenames and spaced paths, keeps the reason", () => {
    expect(sanitizeBackupError(new Error("open secret-shop.pkb2: denied"))).toBe(
      "open selected file: denied",
    );
    expect(
      sanitizeBackupError(new Error("cannot read /user/docs/my shop.pkb2: unreadable")),
    ).not.toMatch(/my shop|docs/);
    expect(
      sanitizeBackupError(new Error(String.raw`cannot read C:\backups\my shop.pkb1: failed`)),
    ).not.toMatch(/my shop|backups/);
    expect(sanitizeBackupError(new Error("backup failed: refused"))).toBe("backup failed: refused");
  });

  it("restoreExisting refuses v1 before any PIN check or IPC call", async () => {
    await expect(
      restoreExisting({
        envelopePath: "/b/shop.pkb1",
        passphrase: "long-enough-secret-1",
        ownerPin: "123456",
      }),
    ).rejects.toThrow(/v1/i);
    expect(ipcMocks.verifyOwnerPin).not.toHaveBeenCalled();
    expect(ipcMocks.restore).not.toHaveBeenCalled();
  });

  it("restoreFresh refuses v1 without any IPC call", async () => {
    await expect(
      restoreFresh({
        envelopePath: "/b/shop.pkb1",
        passphrase: "long-enough-secret-1",
        newPin: "654321",
      }),
    ).rejects.toThrow(/v1/i);
    expect(ipcMocks.restoreIntoFirstLaunch).not.toHaveBeenCalled();
  });

  it("holds the credential when the session stays unlocked across the backup", async () => {
    unlockSession();
    ipcMocks.backupNow.mockResolvedValue(META);
    await backupNow("long-enough-secret-1", "123456");
    expect(ipcMocks.backupNow).toHaveBeenCalledWith("long-enough-secret-1", "123456");
    expect(hasRamPassphrase()).toBe(true);
  });

  it("a lock during the backup await never refills the credential on success", async () => {
    unlockSession();
    const d = deferred<BackupMetadata>();
    ipcMocks.backupNow.mockReturnValue(d.promise);
    const pending = backupNow("long-enough-secret-1", "123456");
    // Real lock event before the IPC resolves — the panel listener clears.
    useSecurity.getState().setPhase("locked");
    clearRamPassphrase();
    d.resolve(META);
    await pending;
    expect(hasRamPassphrase()).toBe(false);
  });

  it("lock followed by immediate relock still never refills (monotonic epoch)", async () => {
    unlockSession();
    const d = deferred<BackupMetadata>();
    ipcMocks.backupNow.mockReturnValue(d.promise);
    const pending = backupNow("long-enough-secret-1", "123456");
    useSecurity.getState().setPhase("locked");
    clearRamPassphrase();
    unlockSession();
    d.resolve(META);
    await pending;
    expect(hasRamPassphrase()).toBe(false);
  });
});
