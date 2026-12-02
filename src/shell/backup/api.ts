import {
  ipc,
  type BackupMetadata,
  type BackupStatus,
  type BackupTarget,
  type TestRestoreResult,
} from "../lib/ipc";
import { useSecurity } from "../../lib/security/state";
import { extractError } from "../../lib/extractError";

/**
 * Lane U (frontend) backup contracts for the approved PKB2 flow
 * (`docs/backup-recovery/PLAN.md`).
 *
 * No source has yet wired a working backup: every command below calls the
 * current backend signature, so today's backend refusal surfaces as a clear
 * error and the UI never claims success. Where the backend side is still
 * being built (lane B), the parameter object is marked EXPECTED and the
 * parent reconciles after both lanes land. Nothing here invents a silent
 * wire contract: extras are documented, failures are shown, success is
 * only reported on a resolved promise.
 */

/** Minimum recovery-passphrase length, enforced client-side and server-side (PLAN §4.1, D1). */
export const RECOVERY_PASSPHRASE_MIN_LENGTH = 12;

/** v1 envelope suffix. v1 files stay on disk but are never restored (D4). */
const LEGACY_V1_SUFFIX = /\.pkb1$/i;

export function isLegacyV1Envelope(path: string): boolean {
  return LEGACY_V1_SUFFIX.test(path.trim());
}

export const LEGACY_V1_REFUSAL =
  "This is a v1 backup. V1 files are kept on disk but cannot be restored here — pick a v2 backup. Nothing was changed.";

const MISSING_CREDENTIAL =
  /no recovery passphrase on file|holds no credential|no credential|passphrase required|missing passphrase/i;

/**
 * True when the backend refused for want of a credential (D1: offer phrase
 * entry or explicit Skip, never bypass). Anchored to the backend/plan
 * missing-credential strings — a wrong passphrase, a short passphrase, or
 * a truncated envelope stays generic and never maps here.
 */

/** True when the backend refused for want of a credential (D1: offer phrase entry or explicit Skip, never bypass). */
export function isMissingCredentialError(e: unknown): boolean {
  return MISSING_CREDENTIAL.test(extractError(e));
}

// Envelope filenames, bare or embedded in a path (no spaces): the suffix is
// specific enough that prose never matches.
const ENVELOPE_FILE = /[^\s"'()[\]{}<>;:,]*\.pkb[12]\b/gi;
// Absolute paths that may contain spaces, ending in a known backup suffix.
const SPACED_PATH = /(?:[A-Za-z]:\\|\/)[^\n"'()[\]{}<>]*?\.(?:pkb[12]|db|sqlite|keystore)\b/gi;
const ABS_PATH = /(\/[^\s"'()]+)+/g;
const WIN_PATH = /[A-Za-z]:\\[^\s"'()]+/g;

/**
 * Backend errors may echo filesystem paths. Render them without leaking the
 * selected path or filename into errors or toasts. Patterns stay targeted
 * to paths and envelope filenames; the stable reason text is preserved.
 */
export function sanitizeBackupError(e: unknown): string {
  return extractError(e)
    .replace(SPACED_PATH, "selected file")
    .replace(ENVELOPE_FILE, "selected file")
    .replace(ABS_PATH, "selected file")
    .replace(WIN_PATH, "selected file");
}

/** Null when the passphrase is usable, otherwise the message the UI shows. */
export function describePassphraseProblem(passphrase: string): string | null {
  if (passphrase.length < RECOVERY_PASSPHRASE_MIN_LENGTH) {
    return `Recovery password must be at least ${RECOVERY_PASSPHRASE_MIN_LENGTH} characters.`;
  }
  return null;
}

/** Typed parameter object for the existing-install restore (PLAN §4.1, D3). */
export interface ExistingRestoreRequest {
  envelopePath: string;
  passphrase: string;
  ownerPin: string;
}

/** Typed parameter object for the fresh-install restore (PLAN §4.1, D3). */
export interface FreshRestoreRequest {
  envelopePath: string;
  passphrase: string;
  newPin: string;
}

// ── RAM-only credential memory (D1) ─────────────────────────────────────────
// The recovery passphrase lives here only: module state, never persisted,
// never logged. Lock or restart drops it and the UI asks again.
//
// `ramEpoch` is monotonic: every clear bumps it, so an in-flight backup
// that resolves after a lock (even a lock followed by an immediate relock)
// can never refill the credential for a stale session.
let ramPassphrase: string | null = null;
let ramEpoch = 0;

/** Hold a passphrase in RAM after the user types it for a backup. */
export function holdPassphraseInRam(passphrase: string): void {
  ramPassphrase = passphrase;
}

/** Whether RAM currently holds a usable credential (scheduled backups run only then). */
export function hasRamPassphrase(): boolean {
  return ramPassphrase !== null && ramPassphrase.length >= RECOVERY_PASSPHRASE_MIN_LENGTH;
}

/** Drop the RAM credential (lock, teardown). Idempotent. Bumps the epoch. */
export function clearRamPassphrase(): void {
  ramPassphrase = null;
  ramEpoch += 1;
}

export function listTargets(): Promise<BackupTarget[]> {
  return ipc.listBackupTargets();
}

export async function backupNow(passphrase: string, ownerPin: string): Promise<BackupMetadata> {
  const epoch = ramEpoch;
  const meta = await ipc.backupNow(passphrase, ownerPin);
  // Hold only if no clear happened during the await AND the session is still
  // the same unlocked one. A lock (even with an immediate relock) bumps the
  // epoch via the lock listener's clear, so a stale success can never refill
  // the credential — and the toast below still reports the backup honestly
  // while the panel shows PAUSED until the password is typed again.
  // The passphrase never goes to logs here.
  const s = useSecurity.getState();
  if (epoch === ramEpoch && s.phase === "unlocked" && !s.session.locked) {
    holdPassphraseInRam(passphrase);
  }
  return meta;
}

/**
 * Existing-install restore: counter-aware owner-PIN check first, then the
 * current `restore` command. The local owner PIN and keywrap stay as they
 * are (D3); non-owner accounts are disabled by the backend, rows preserved.
 * V1 is refused at this boundary (D4) — before any PIN check or IPC call,
 * so no legacy file is ever consumed or mutated.
 */
export async function restoreExisting(req: ExistingRestoreRequest): Promise<void> {
  if (isLegacyV1Envelope(req.envelopePath)) {
    return Promise.reject(new Error(LEGACY_V1_REFUSAL));
  }
  await ipc.verifyOwnerPin(req.ownerPin);
  await ipc.restore(req.envelopePath.trim(), req.passphrase);
}

/**
 * Fresh-install restore: artifact phrase plus the NEW owner PIN (D3). Never
 * calls the owner-verified path — there is no installed owner to verify.
 * `new_pin` is EXPECTED (lane B adds it to `restore_into_first_launch`);
 * it is sent today so the call matches once B lands, and today's backend
 * refuses before reading it.
 */
export function restoreFresh(req: FreshRestoreRequest): Promise<void> {
  if (isLegacyV1Envelope(req.envelopePath)) {
    return Promise.reject(new Error(LEGACY_V1_REFUSAL));
  }
  return ipc.restoreIntoFirstLaunch(req.envelopePath.trim(), req.passphrase, req.newPin);
}

export function testRestore(envelopePath: string, passphrase: string): Promise<TestRestoreResult> {
  if (isLegacyV1Envelope(envelopePath)) {
    return Promise.reject(new Error(LEGACY_V1_REFUSAL));
  }
  return ipc.testRestore(envelopePath, passphrase);
}

export function status(): Promise<BackupStatus> {
  return ipc.backupStatus();
}
