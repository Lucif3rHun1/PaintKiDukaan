//! Interim fail-closed policy for the app's destructive paths.
//!
//! Owner-approved interim hardening (2026-11-30). This is NOT the v2 backup
//! format and NOT the approved reset design (owner gates O1/O2/O6 are still
//! open). Until those exist, every destructive path that can fire without a
//! verified owner credential is disabled and reports a stable public error
//! instead of touching a file.
//!
//! What the policy disables:
//! - `wipe_and_reset` (F-01): it deleted the database, the keystore sidecar
//!   and the audit log with no secret at all — its only guard was "no session
//!   exists", which is the state the lock and keystore-error screens are in.
//! - `restore` and `restore_into_first_launch` (F-02b, F-02c, F-32): the v1
//!   restore rejects a legitimate keyed envelope at the unkeyed integrity gate
//!   and accepts an unkeyed plaintext envelope over the live database. There is
//!   no safe restore to ship yet, so both refuse before any file operation.
//! - The destructive `wipe` lockout action (F-18, F-19) and the duress wipe
//!   (F-33): both used to delete the database, the keystore and the owner's
//!   backup envelopes. They now refuse and log.
//!
//! What the policy leaves alone: first-launch setup, PIN unlock, the
//! recovery-passphrase unlock (`restore_from_recovery`), backup creation,
//! test-restore, the audit log and every recovery artifact. No existing
//! backup, snapshot or audit log is deleted or modified by it.
//!
//! The messages below are the stable public contract for the refusal. They
//! are intentionally free of paths, SQL text and other internals.
//!
//! Owner-facing text for the UI lane (the backend only ships the reason, the
//! screen has to state it):
//! - "Erase & Start Fresh" is disabled — "In-app data reset is disabled until
//!   it requires a verified owner credential. Nothing was deleted."
//! - Backup restore is disabled — "Backup restore is disabled until a
//!   verified, owner-bound restore flow is available. Your data was not
//!   changed."

/// Public reason returned by the `wipe_and_reset` command.
pub const WIPE_RESET_UNAVAILABLE: &str =
    "in-app data reset is disabled until it requires a verified owner credential";

/// Public reason returned by the `restore` and `restore_into_first_launch`
/// commands.
pub const RESTORE_UNAVAILABLE: &str =
    "backup restore is disabled until a verified, owner-bound restore flow is available";

/// Log reason for a refused destructive lockout action.
pub const LEGACY_WIPE_ACTION_REFUSED: &str =
    "the destructive 'wipe' lockout action is disabled; the lockout is applied without deleting data";

/// Log reason for the refused duress wipe.
pub const DURESS_WIPE_REFUSED: &str =
    "automatic duress deletion is disabled; the duress PIN still opens the decoy database and no data was deleted";
