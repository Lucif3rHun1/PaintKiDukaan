# Interim fail-closed hardening (2026-12-01)

Status: interim source-read plus lane-reported record. Dated 2026-12-01. This is
not a finding, not a new F-number, not an exploit, and not a security
approval. It records what the interim fail-closed changes do, what they do not
do, and what still blocks a working backup and restore. No source, test,
profile, key, config, commit, or runtime state was changed to write this file.
No GUI was driven. No profile, Keychain, or credential was read. No secret is
printed here.

Source basis: Docs reads of the current tree on 2026-12-01 (paths and lines
below). Lane reports are attributed and were not re-run here: Backend
independent Security review `ses_dd230bacbffegCfQK3M1uu91hA` (ACCEPT of its own
F1–F4 review items); Frontend writers (policy and money fixes); Tester session
`ses_dd1bc7ab3ffe961Tr3ADSyxced` (test-header correction). Final Verifier
`ses_dd6e51994ffedY3UkCiRxPX3pO` is ACTIVE on broad integrated checks; no new
full-suite claim is made here. The 595 / 70 run is HISTORICAL (pre-current
writes), not current green.

Naming warning: the Backend review's F1–F4 are that review's own labels. They
are NOT this audit's finding IDs (F-01, F-02a, …). Do not map them blindly.

## 1. Owner approvals (narrow, explicit)

Approved (2026-12-01):

- Safe policy: no automatic destructive wipes and no unauthenticated
  reset/restore at the reviewed entry points (`wipe_and_reset`, restore
  paths, lockout `wipe` action, duress wipe, first-launch wipe). Audit
  logging, recovery artifacts, and recovery flows are preserved, not deleted.
  Qualification: this does NOT cover the automatic normal-`Db` unknown-schema
  RESET in `Db::open` (section 6 blocker). That path must still be removed or
  made fail-closed before production or backup activation.
- Versioned, encrypted backup format with the DEK inside the encrypted
  payload, and owner credentials required before restore. Existing archives are
  preserved. The format principle is APPROVED as a design under Critic review,
  not implemented and not activated. Concrete backup/recovery design has 6
  Critic blockers under revision; the Architect lane restarted (Meta session
  `ses_dd2274d1effe3ixw69HD2GK0qP`).

NOT approved: signing-key rotation, any history rewrite, production
activation, and the larger O1–O10 architecture. The blanket line "O1–O10
unapproved" elsewhere in this package now means the larger designs are
unapproved; it does not erase the two narrow approvals above.

Latest owner backup choices (settled, design only, not implemented):

- Ask for the passphrase AGAIN after lock or restart; scheduled backups are
  RAM-only and PAUSE VISIBLY without a credential. No silent backup.
- Day close offers an explicit Backup action OR a recorded Skip. Not silent.
- Restore stays DISABLED for staff. Identities and history are preserved; only
  an owner reset/reactivation path may proceed, under the approved design.
- Preserve ALL v1 files, but REFUSE normal v1 restore. Legacy recovery is a
  separate assessment, not a normal restore.

## 2. Backend interim behavior (source-read)

Fail-closed refusals, all before any file mutation:

- `wipe_and_reset` (`src-tauri/src/commands/auth/commands.rs:127-138`)
  refuses with `AppError::Forbidden` and the
  `destructive_policy::WIPE_RESET_UNAVAILABLE` reason. The command stays
  registered and its ACL row is unchanged, so the IPC contract does not move.
- `restore` (`src-tauri/src/commands/backup.rs:364-383`) and
  `restore_into_first_launch` (`:399-417`) refuse with the
  `RESTORE_UNAVAILABLE` reason after their ACL check and before any file
  operation. No envelope is decrypted, no path is wiped, nothing is renamed.
- Lockout: the legacy destructive `wipe` action is refused and the ordinary
  time-based lockout applies instead
  (`src-tauri/src/commands/auth/lockout.rs:180-192`). No snapshot is taken by
  the refusal path; the failure counter keeps counting toward the next window.
- Duress: `spawn_duress_wipe`
  (`src-tauri/src/security/pin_entry.rs:153-166`) records the refusal in the
  log and deletes nothing. `unlock` hardcodes `wipe_enabled = false` and
  `wipe_timeout = 0` (`commands/auth/commands.rs:183-184`), so persisted
  `security.wipe_on_duress` values gate nothing. The duress PIN still opens
  the decoy database (PDE evasion unchanged, not enhanced).
- Legit recovery is unchanged: `restore_from_recovery`
  (`src-tauri/src/commands/recovery.rs:445-494`) still unwraps with the
  recovery passphrase (counted on failure via `record_recovery_failure`) and
  rewraps with the new PIN.

Bootstrap and first-launch (source-read):

- The unreachable bootstrap wipe branch is physically removed. When the
  keystore has no keywrap row, `keywrap::read` maps "no rows" to
  `AppError::NoKeywrap` (`src-tauri/src/db/keywrap.rs:226, 244`), and
  bootstrap returns `Bootstrap::KeystoreError` with data preserved
  (`commands/auth/commands.rs:54-80`). The old "needed crash-repair wipe"
  claim is WITHDRAWN: the `NoKeywrap` mapping never matched the removed
  `Db(QueryReturnedNoRows)` branch.
- Fresh first launch at a path refuses orphaned recovery files instead of
  deleting them (`commands/recovery.rs:20-48`, `:212-219`). Both keystore
  names, the audit log, WAL, and SHM are checked. A clean directory sets up
  normally.
- `wipe_existing_setup` is `#[cfg(test)]` only
  (`commands/recovery.rs:56-57`). Production code has no routine that deletes
  the database, keystore, audit log, or decoy.

Removed dead surface (source-read):

- The unused v1 helper file `src-tauri/src/backup/restore.rs` is deleted and
  there is no `pub mod restore` in `src-tauri/src/backup.rs` (modules present:
  `chunked`, `envelope`, `kdf`, `scheduler`, `snapshot`).
- `atomic_swap` and `decrypt_and_verify` remain `pub` in `backup.rs`, but
  they have no live-restore IPC caller. `atomic_swap` is reached only by its
  own unit tests. `decrypt_and_verify` is reached by `test_restore`
  (`backup.rs:467-484`; command at `commands/backup.rs:422-436`), which
  decrypts into a temp file and runs `PRAGMA quick_check` without modifying
  the live database. That is not a restore path and not a new bypass.

## 3. Backend tests and CI (lane-reported, not re-run here)

- CI blocks on `cargo test --lib --tests`, then runs the isolated-HOME step:
  `cargo test --lib --test rust -- --ignored --test-threads=1`. The step
  captures the real `RUSTUP_HOME`/`CARGO_HOME` BEFORE `HOME` moves, so the
  toolchain and cargo cache stay usable under the sandboxed `HOME`
  (`.github/workflows/ci.yml`, blocking + isolated-HOME steps).
- The pre-existing hazard (default lib end-to-end test resolving the real
  app-data dir and wiping it) was fixed with `#[ignore]` plus an
  isolated-HOME/app-dir guard BEFORE any deletion and a production-identifier
  mock app (`commands/recovery.rs` module docs and
  `first_launch_setup_end_to_end_keystore_persists`; same header in
  `tests/rust/destructive_policy.rs`).
- OS credential-store scoping, from the test headers: the `mac` integration
  and lib suites on a developer Mac link WITHOUT `cfg(test)`, so they reach
  the REAL OS keystore/credential store. Those suites stay `#[ignore]`d
  (15 ignored: 10 in `backup_command_audit.rs`, 5 in
  `destructive_policy.rs`) and were NOT locally rerun under the standing
  prohibition. Ubuntu CI uses the `keyring` mock backend, which is the known
  safe host for them. Isolated `HOME` isolates FILES only; it does not
  isolate the OS credential store. The header correction is comment-only
  (Tester `ses_dd1bc7ab3ffe961Tr3ADSyxced`); the false "no real keyring"
  claim is being fixed in the header, not by changing test behavior.
- Local lib check (writer-reported): 1 ignored test PASS plus the outside-HOME
  safety guard stopping before mutations. Profiles metadata unchanged
  before/after. Listed counts (writer-reported, NOT a fresh suite): lib 416
  (415 default + 1 ignored); integration `rust` target 190 default + 15
  ignored. No real-Keychain or GUI proof is claimed.

## 4. Frontend policy contract (source-read)

Strict loader and writer in `src/shell/lib/ipc.ts`:

- `decodeStoredValue` (`:152-161`): strict `JSON.parse`; absent, blank, or
  malformed input yields `undefined`, never a coerced value.
- `getSecurityPolicy` (`:281-304`): timeout must be an integer in 1..30 or it
  falls back to 1; missing key falls back to `wipe_on_duress: false` (1) and
  `hostile_response: "lock"`. The stored deletion flag is never read, so a
  legacy stored `true` cannot arm deletion or leak into a save.
- `updateSecurityPolicy` (`:305-331`): rejects before ANY `set_setting`
  call — `wipe_on_duress: true` throws ("Automatic deletion is unavailable"),
  any hostile response other than `warn`/`lock` throws, and any timeout
  outside 1..30 throws. The write path always stores `false` for the deletion
  flag, disarming releases that left it on.
- Backend agrees: `security.*` keys are runtime-only (`commands/settings.rs:27-28`,
  `sql_col_for` has no `security.*` column, `:397` pins that). Restart loses
  them by design.

UI copy (`src/shell/routes/settings/SystemSettings.tsx`, source-read):

- No auto-deletion checkbox exists. The timeout slider is disabled. The
  emergency-response selector offers `warn`/`lock` only.
- The false pitch now reads "duress PIN opens the decoy shop" with an
  "Automatic deletion unavailable" banner (`:380-383`).
- Save toast is "Safety settings applied for this session" (`:361`),
  truthful because the keys are runtime-only, not SQL.
- Notices: `KeystoreError` maps ONLY the known backend-disabled `Forbidden`
  to the owner notice (`src/lib/security/keystoreError.tsx:16-21`); every
  other error keeps `extractError` text. The Erase button is disabled. The
  restore dialogs (`RestoreDialog.tsx:105-107`,
  `firstLaunchRestore.tsx:169-170`) show explicit temporarily-unavailable
  copy only; no navigation or deletion behavior was added.
- Contract comments corrected: `PinRole`/`wipe_triggered` mirror comments in
  `src/domain/types.ts` and `src/lib/types.ts` now state the interim rule
  (always false under the interim policy; duress opens the decoy). Field
  shapes are unchanged.

Tests (writer-reported; stable current copy): 24 policy serialization cases plus 5
UI cases, 29 passing. The last copy rewords the false pitch to "opens decoy"
and asserts the session-only toast. Docs mirror comments corrected; contracts
unchanged. Independent review of the contract is the
Backend Security ACCEPT (its F1–F4, not audit IDs) plus the active Final
Verifier; no fresh full-suite claim here — 595 / 70 stays HISTORICAL and new
current counts are unknown until the actual Verifier receipt.

## 5. Money fixes (writer-reported; scope-limited)

- Earlier and stable: Formula F9 local fix (4 tests) and the restore-form
  frontend guard (4 tests). Both are inside the HISTORICAL 595 / 70 run, which
  predates current writes and is not current green.
- New, writer-focused: shared `src/lib/moneyEdit.ts` helper
  (`commitPendingMoneyEdit`, `hasRejectedMoneyEdit`) adopted by
  `PaymentForm`, `ItemForm`, `SalesPage`, and `ReturnPage` (15 tests across
  the two shortcut-money-commit suites); `DayClose` invalid-amount guard (6
  new tests). `MoneyInput` shared component unchanged. F9 inside `ItemForm`
  inputs stays SUPPRESSED by `useFormShortcuts` (unchanged behavior, not a
  bug). POS settle waits one render for the tender refill after a shortcut
  commit (`SalesPage` settle effect).
- Adversary money-ordering review is TERMINAL: NO_DEFECTS_REPRODUCED (session
  `ses_dd1e328a9ffeDmNOV1TsxVQYp7`). Scoped outcome only: shared helper plus
  4 pages ordering, 15 supplied tests + 35 neighbor tests pass; typed valid
  amount, paid tender, dialog scope, repeated single IPC, and invalid-no-IPC
  all hold. Actual native Enter remains UNVERIFIED. No full global
  money-fixed claim.
- P1 `Rat` rational unit (`src-tauri/src/units/rat.rs`, 23 tests):
  independent math probe accepted, no math defects. Doc comment
  `10.50 = 21/2` (and `12.50 = 25/2`) is correct for a plain decimal rate —
  it is NOT a paise amount without `* 100`. All unit/measure prose stays in
  `docs/measurement-pricing/` (owner terminal), not here.

## 6. What still blocks (unchanged)

- F-02a backup CREATION is broken on two independent paths: the command
  resolves the legacy live name (`default_live_db_path` /
  `resolve_live_db_path` → `paintkiduakan.db`), which is absent after the
  startup migration to the derived name; and the keyed→unkeyed snapshot via
  the rusqlite backup API fails on encrypted databases. No envelope is
  produced on the current build. v2 is NOT implemented.
- Keystore path mismatch on legacy installs:
  `migrate_legacy_names` writes `<db>.<ks_ext>` while
  `keystore_path` reads `<db>.keystore`. Data is PRESERVED; unlock on legacy
  is blocked. Manual recovery remains the only path while backup/restore is
  disabled.
- Working backup plus rollback stays BLOCKED. No DB activation of the v2
  design. Measurement of a working backup is a P2 item.
- OPEN BLOCKER (backup Critic `ses_dd1cd257fffeHTldRACvwD0Nsz`, v2.1
  REJECTED, actual source): normal `Db::open` on an existing nonempty DB
  without the `_schema_final_applied` marker runs `backup_before_wipe` then
  `wipe_schema` (`src-tauri/src/db/mod.rs:83-89`; backup at `:1529-1559`,
  wipe at `:1823-1841`). Every user table is dropped and the schema is
  re-bootstrapped. The Backend F1–F4 acceptance covers selected PIN, reset,
  restore, and bootstrap branches ONLY and does not remove this path.
  File-level deletion routines operate on paths; a SQL `DROP TABLE` mutates
  pages inside the live file, so no `remove_file` sweep observes or prevents
  it. Data loss is possible even with the file preserved: the live tables are
  gone and only the `.pre-wipe-<epoch>.bak` file copy remains. This path must
  be removed or made fail-closed, with byte-preserving tests, before
  production or backup activation. Architecture v2.2 is being revised (B1:
  total journal/presence hash, stable prev names, fresh sealed keywrap staged
  before live, committed marker; B2: hard no-wipe). NO code fix yet; no
  "fixed" claim. Not a new finding ID and not a new exploit claim: it is the
  existing backup-design data-loss blocker stated against actual source.
- F-34 (Master health false assurance) is unfixed. Other F9 call sites are
  not globally fixed. The signing key (`minisign.key` tracked) is open and
  separate. Automatic-wipe and public-restore risks are MITIGATED as interim
  (disabled, refused before IO), not completed as usable reset/backup/product.

Sources: `src-tauri/src/security/destructive_policy.rs`;
`src-tauri/src/commands/auth/commands.rs:50-94, 127-138, 183-184`;
`src-tauri/src/commands/backup.rs:364-417, 422-436`;
`src-tauri/src/commands/auth/lockout.rs:180-192`;
`src-tauri/src/security/pin_entry.rs:153-166`;
`src-tauri/src/commands/recovery.rs:20-57, 212-219, 445-494`;
`src-tauri/src/db/keywrap.rs:226, 244`;
`src-tauri/src/backup.rs:324, 432, 467-484`;
`src/shell/lib/ipc.ts:152-161, 281-331`;
`src/shell/routes/settings/SystemSettings.tsx:380-431`;
`src/lib/security/keystoreError.tsx:7-21`;
`src-tauri/tests/rust/destructive_policy.rs` header;
`.github/workflows/ci.yml` blocking + isolated-HOME steps.
