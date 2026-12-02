# Findings

Status: COMPLETED scoped source audit with runtime gaps (Verifier DONE; product
REJECTED). Lanes DONE, canary DONE (Verifier fresh-ran 7/7), Verifier DONE.
Command-level handlers are pinned (10 pins, isolated run, Verifier). Runtime
bootstrap, keychain, and UI behavior remain open.
Scales and threat models: `README.md`.

Paths are relative to the repo root unless shown otherwise. "Verified" means
read in code during this package. "Lane" means reported by a review lane and not
re-read here. Claims that were withdrawn or corrected are listed at the end,
not left in the findings they affect.

Index (severity, confidence):

| ID | Title | Severity | Confidence |
|---|---|---|---|
| F-01 | `wipe_and_reset` deletes the DB with no PIN and no backup | HIGH | CONFIRMED (code); not executed |
| F-02a | Keyed backup helper fails on mixed state; legacy live-path mismatch | HIGH (functional) | Helper canary 10 pass; command pins 10 pass (defect pinned) |
| F-02b | Legit keyed-envelope restore rejected; no product-usable restore (no keywrap written) | HIGH (functional) | Helper canary + command pins; keywrap gap is code proof |
| F-02c | Attacker-built PKB1 envelope (attacker-chosen passphrase) installs an unkeyed live file via public first-launch restore | MEDIUM (conditional) | Source + command pins; precondition corrected |
| F-32 | Public first-launch restore guard checks legacy name only; wipe runs before decrypt; decoy deleted; second DB written | MEDIUM (availability, decoy integrity) | Source + command pins; wrong-passphrase wipe and oracle are code proof |
| F-33 | Duress destructive-policy display and persistence mismatch (duress path only). Hostile half REFUTED as a deletion path; remaining hostile item is a misleading UI label | HIGH, conditional on a Duress keywrap row (duress path only) | SOURCE-CONFIRMED (Security; Verifier ACCEPT with counter-evidence); policy tests 11/11 pass; runtime UNVERIFIED |
| F-34 | Master health reports a fixed Healthy overall, with fixed-zero operational values, and stub network fields. Measured data is partly accurate; the aggregate is not | MEDIUM (operational diagnostics, false assurance; not exploit) | SOURCE-CONFIRMED (parent CodeGraph read; Docs re-read); runtime NOT observed beyond a visual manifest note |
| F-35 | Formula form saves a stale price when F9 is pressed while the price field is focused and not blurred (MoneyInput commits only on blur or Enter) | MEDIUM (financial correctness; not a security or backend vulnerability) | SOURCE-CONFIRMED (Docs reads); native A/B runtime OBSERVED on fake data (Debugger, sanitized); PRE-FIX: no automated regression test. CURRENT (2026-11-30): fix IMPLEMENTED in `FormulaForm` only, 4 local regression tests (`tests/frontend/formula-f9-price.test.tsx`) pass in the 595 / 70 run. Live native F9 and other F9 callers UNVERIFIED |
| F-03 | Root `minisign.key` tracked in git | HIGH (hygiene); forgery impact CONDITIONAL | CONFIRMED (tracked); LANE (header) |
| F-04 | Decrypted keystore written to temp, survives hard kill | MEDIUM | CONFIRMED (sweep); LANE (write) |
| F-05 | Lockout escalation is ineffective after the first window | MEDIUM | CONFIRMED (code); runtime UNVERIFIED |
| F-06 | Lockout counter has no monotonic anchor (older authenticated sidecar restored) | MEDIUM | CONFIRMED (persisted row seeds bootstrap, `commands.rs:78-84`); rollback INFERRED; untested |
| F-07 | Offline PIN attack on recovered auth material | MEDIUM | CONFIRMED (parameters); release timing observed on one machine, no attacker-cost claim |
| F-08 | Session log not scrubbed on lock; plaintext mirror | MEDIUM | CONFIRMED (no scrub call); LANE (mirror) |
| F-09 | Receipt PDFs persist in plaintext temp | MEDIUM | CONFIRMED |
| F-10 | DB residue survives reset | MEDIUM | CONFIRMED (list); LANE (creation) |
| F-11 | Four owner-gated raw PIN unwraps bypass the lockout counter | LOW | CONFIRMED (code); owner-session precondition |
| F-12 | Staff login can lock out the owner | MEDIUM (availability) | CONFIRMED (shared handler); LANE (path) |
| F-13 | RETIRED (session-log role claim withdrawn) | n/a | n/a |
| F-14 | Dev browser bridge trusts client `Origin` (debug only) | LOW | CONFIRMED (gate); LANE (check) |
| F-15 | Secure-delete claims stronger than the platform allows | LOW (documentation) | CONFIRMED (design); Apple sources unfetched |
| F-16 | macOS Keychain item not removed on reset | LOW | CONFIRMED (name); LANE (no delete path) |
| F-17 | 16 Cargo advisories (cargo audit rerun by Security lane; Verifier pending) | Per advisory (see section) | SCANNER COPIED; counts verified; reachability classification, not verified exploits |
| F-30 | Frontend prod advisories: zod (high), dompurify via jsPDF (moderate, low) | HIGH (scanner), reachability unverified | SCANNER COPIED; counts verified; Verifier pending |
| F-31 | pnpm 11.9.0 ignores `package.json` `pnpm.overrides` | LOW (config drift) | CONFIRMED (verified) |
| F-18 | Duress and auto-wipe path destroys data by design | INFO (owner decision) | LANE |
| F-19 | Latent `wipe` lockout action | INFO | CONFIRMED (branch); LANE (no writer) |
| F-20 | Documentation and test drift | LOW | CONFIRMED |
| F-21 | Decoy and duress layers recovery-wrapped with empty passphrase | MEDIUM (deniability) | LANE (code proof) |
| F-22 | Legacy keystore blobs use a derived key from public inputs | LOW to MEDIUM | LANE; prevalence UNKNOWN |
| F-23 | Signing secrets reach the build step on every `master` push | MEDIUM | LANE (ci.yml read) |
| F-24 | Log sinks: second plaintext file, default caps, release filter, leak-check gaps | MEDIUM | LANE (corrected), plugin source read |
| F-25 | Uninstall and reset cover only part of app data | MEDIUM | LANE (hooks.nsh, paths) |
| F-26 | Idle lock depends on the frontend timer | LOW | LANE; runtime UNVERIFIED |
| F-27 | PoC guards rewritten to current code, 10 pass (history: 3 pass, 7 stale fail) | Test status (not a security result) | Verifier continuation; string-anchored guards, not exploit proof |
| F-28 | Updater check and apply are Stocker-level | LOW | LANE (ACL read) |
| F-29 | macOS self-integrity check shells bare `codesign` (PATH-dependent) | PENDING, severity PATH-dependent | Verifier continuation (source read); fix NOT implemented |

---

## F-01 `wipe_and_reset` deletes the database with no PIN and no backup

- Severity: HIGH. Confidence: CONFIRMED (code). Runtime: NOT executed (destructive).
- Evidence:
  - `src-tauri/src/commands/auth/commands.rs:105-119` (verified). The only check is
    `session.is_some()`. It then calls `recovery::wipe_existing_setup`.
  - `src-tauri/src/commands/recovery.rs:21-51` (verified). Removes the DB, `-wal`,
    `-shm`, the `.keystore`, `.al`, and the decoy `pkb_cache_v2.db`. No snapshot.
  - ACL: `src-tauri/src/security/acl_generated.rs:17` and `ipc_auth.rs:102` list
    `wipe_and_reset` as `owner`. The comment at `commands.rs:99-104` says the
    owner check is unsatisfiable here, so the handler does not call `authorize`.
    The ACL entry is therefore inert.
  - Contrast: `first_launch_setup_at_path` refuses to run when a DB exists
    (`recovery.rs:137` onward; lane cites `:155-157`).
- Preconditions: the app is locked or in the keystore-error phase, so no session
  exists. Any code running in the webview can invoke the command. Lane A read
  it as reachable from "any webview JS".
- Verified vs inferred: guard, file list, and inert ACL are verified. The
  reachability from a compromised webview is inferred from the IPC surface.
- Impact: irreversible loss of this machine's shop data. Only off-device backups
  survive.
- Interim status (2026-12-01, source-read; NOT a fix of the finding): the
  current `wipe_and_reset` refuses with `Forbidden` before any IO and deletes
  nothing (`commands/auth/commands.rs:127-138`; policy
  `security/destructive_policy.rs`). The finding stays HIGH and the product
  stays REJECTED until the owner-gated reset design lands. Full record:
  `evidence/interim-fail-closed-hardening.md` section 2.
- Remediation (proposal; not applied):
  1. Require the current owner PIN or recovery passphrase, verified through the
     same counter `unlock` uses (see F-05, F-11).
  2. Run `backup_before_wipe` first, as the `wipe` lockout branch does
     (`lockout.rs:152-159`).
  3. Keep the UI confirmation.
  4. Add a test that a PIN-less call deletes nothing.

---

## F-02a Keyed backup helper fails; no envelope is produced

- Severity: HIGH (functional data safety). Confidence: helper canary DONE
  (10 tests, all passing). Command level CONFIRMED by 10 pins in
  `tests/rust/backup_command_audit.rs` (isolated HOME, serial, Verifier run). The
  pins pass by reproducing the defect as documented; they are not fix tests.
  Command pins relevant here: `backup_now` with a derived-name live DB fails with
  "backup failed: no live database to back up"; `backup_now` with a legacy-name
  live DB fails with "backup failed: rusqlite: backup is not supported with
  encrypted databases" (raw SQLCipher text reaches the caller, `backup.rs:250`).
  Runtime (bootstrap, keychain, UI) is not covered by these pins.
- Evidence:
  - Caller chain (read in source): `do_backup` (`commands/backup.rs:173-266`)
    resolves the live path, snapshots with
    `snapshot::snapshot_via_backup_api(&live_db, dek, &temp_path)` (`:250`),
    then wraps with `encrypt_snapshot` (`:252`).
  - `snapshot_via_backup_api` (`backup/snapshot.rs:17-43`, read): opens the
    source without a key, applies `PRAGMA key` only when a DEK is passed, opens
    the destination without a key, then runs the rusqlite backup API.
  - Canary result (final report, session `ses_dd6f68db6ffehNtU5idrs6QoWb`):
    keyed source plus DEK returns
    `Err("rusqlite: backup is not supported with encrypted databases")`. The
    destination stays 0 bytes. No envelope is produced. The mixed-plaintext
    suspicion does NOT reproduce on this path.
  - Pins recorded by the canary: rusqlite 0.40.1, libsqlite3-sys 0.38.1
    (bundled SQLCipher, SQLite 3.51.3). Enforcement point:
    `libsqlite3-sys-0.38.1/sqlcipher/sqlite3.c:84496` ("both plaintext or both
    encrypted").
  - Second failure, source-read only: `do_backup` resolves the live path with
    `resolve_live_db_path` (`commands/backup.rs:519-524`), which returns the
    legacy name `paintkiduakan.db`. `migrate_legacy_names` (`lib.rs:159`) renames
    that file to the derived name at startup. On a migrated install
    `do_backup` therefore fails earlier with
    "backup failed: no live database to back up" (`:220-223`), before the helper
    is reached. Not run.
- Net: no working backup path in the current build. A user who relies on backup
  can lose data silently.
- Current blockers (2026-12-01, source-read): the command still resolves the
  legacy live name (absent after migration) and the keyed snapshot path still
  fails on encrypted databases; v2 is NOT implemented. The keystore-name
  mismatch (`<db>.<ks_ext>` written vs `<db>.keystore` read) separately blocks
  unlock on legacy installs with data preserved. Full record:
  `evidence/interim-fail-closed-hardening.md` section 6.
- Secondary (canary): `err_str` (`commands/backup.rs:157-159`) returns
  `BackupError` Display text, so Rust-side strings reach the frontend raw, for
  example "rusqlite: backup is not supported with encrypted databases" and
  `io:` or `rusqlite:` errors. Own messages such as "backup failed: no live
  database to back up" are not raw SQL. The raw forwarding conflicts with
  `src-tauri/AGENTS.md` rule 6 (no raw SQL errors to the frontend).
- Remediation (proposal, no production change yet and no production remediation
  applied): repair the keyed copy path first (keyed-to-keyed strategy, for
  example keyed destination via `Db`, `VACUUM INTO`, or `sqlcipher_export`), then
  resolve the legacy and derived path mismatch, then update the command pins that
  pin the defect (they must flip when the defect is fixed). Owner decides whether
  to ship the fix.

## F-02b Legit keyed-envelope restore is rejected before the swap

- Severity: HIGH (functional). Confidence: source read, helper canary, and
  command pins (CONFIRMED for the pinned routes). Pins: a keyed envelope with a
  legacy-name live DB fails at the unkeyed gate with "file is not a database" and
  the live file is kept; a plaintext envelope with only the derived DB fails at the
  swap with a raw "No such file" error.
- Evidence:
  - Caller chain (read in source): `restore` (`commands/backup.rs:352-399`)
    decrypts with `decrypt_and_verify` (`:369-371`), runs an UNKEYED
    `PRAGMA quick_check` (`:377-387`), then calls
    `atomic_swap(&live_db, &temp_path)` (`:389`). No rekey, reopen, or further
    check follows the swap (`:389-398`).
  - Canary test `keyed_envelope_is_rejected_by_restore_gate_but_opens_with_dek`:
    a real `Db::open` database wrapped by `encrypt_snapshot` decrypts fine, then
    fails the unkeyed `quick_check` with "file is not a database" before any
    swap. The same bytes open with the DEK. The envelope is sound; the gate
    rejects it.
  - Canary test `keyed_bodied_envelope_fails_quick_check_before_swap`: same gate
    behavior on the same check the command runs.
  - Canary test `atomic_swap_onto_absent_legacy_live_path_fails_without_install`:
    `atomic_swap` (`backup.rs:426-457`, read) on the absent legacy path returns
    `Err`, installs nothing, and leaves the candidate file in place. So
    `restore` fails at the swap on migrated installs.
  - `restore_into_first_launch` (`commands/backup.rs:409-452`, read) has NO
    `quick_check` at all, so keyed envelopes would install there. Traced from
    source only, not command-tested.
  - Test-only note: the unit tests at `commands/backup.rs:541`, `:588`, `:593`,
    `:598` call `encrypt_snapshot` and `decrypt_and_verify` directly. They do
    not exercise the `AppHandle` commands.
- Impact: there is no command path that restores a legit keyed envelope on a
  migrated install. `restore` rejects it at the gate or at the swap.
- The restore gate does NOT imply encrypted at rest. A gate that rejects keyed
  bodies says nothing about what it accepts (see F-02c).
- Product completeness (code proof, runtime unverified). The keyed first-launch
  pin installs and migrates a DB, but the test supplies the DEK. A fresh install has
  no DEK. The restore writes no keywrap row. On the next launch, `keywrap::read`
  returns `AppError::NoKeywrap` (`db/keywrap.rs:216-231`). The bootstrap wipe
  branch matches only `Db(QueryReturnedNoRows)` (`commands/auth/commands.rs:61-63`),
  so `NoKeywrap` leads to `KeystoreError` with data preserved (`:70-73`). A
  keyed first-launch restore is therefore installed but not product-usable. It is
  not a working restore. A future format (D3) must carry DEK binding (see the plan).
- Remediation: none applied. After the path mismatch is resolved, the restore
  gate needs a keyed check. Owner decides.

## F-02c Attacker-built PKB1 envelope installs an unkeyed live file (conditional)

- Severity: MEDIUM, conditional on the preconditions below. NOT HIGH on the
  default path. Confidence: source read, helper canary, and command pins
  (CONFIRMED for the pinned behavior).
- CORRECTION (supersedes all earlier text in this section). The earlier version said
  the attacker needs the owner's recovery passphrase. That is WRONG. The envelope key
  is derived from whatever passphrase its creator chose. An attacker can build a
  valid PKB1 envelope with an attacker-chosen passphrase. The command decrypts the
  supplied archive with the caller's passphrase (`commands/backup.rs:439-441`). No
  owner secret is checked, and nothing binds the envelope to this shop's keywrap,
  DEK, or device. Decryption success is the only check: SHA-256 over the ciphertext,
  then AEAD (`src-tauri/src/backup.rs:318-360`).
- Evidence:
  - ACL is `public`: `security/acl_generated.rs:25` and `security/ipc_auth.rs:137-138`.
    The body (`commands/backup.rs:409-452`) never calls `authorize`.
  - Key candidates on first launch: only the supplied passphrase exists
    (`restore_key_candidates`, `commands/backup.rs:284-302`).
  - Path check: `canonicalize_and_validate_path` (`commands/backup.rs:34-41`)
    checks only that the path exists and is a file. There is no directory allowlist.
    `validate_envelope_magic` (`:43-58`) checks magic and a version in 1..10.
  - Tauri 2 default: all commands registered with `invoke_handler` are callable from
    every window and webview unless `AppManifest::commands` restricts them
    (v2.tauri.app/security/capabilities, fetched during this pass). This repo has no
    `AppManifest` (grep). `build.rs` calls `tauri_build::build()` and the RBAC codegen.
    `capabilities/default.json` grants core and plugin permissions only. It does not
    restrict app commands. CSP `script-src 'self'` (`tauri.conf.json:28-30`) blocks
    external script, so a webview attacker needs an in-app script injection.
  - Registration is unconditional in release: `lib.rs:583`.
  - Pinned command behavior: a plaintext-bodied envelope installs an unkeyed file and
    returns Ok (`backup_command_audit.rs:378-407`, `first_launch_plaintext_envelope_persists_unkeyed_after_migration`).
    `Db::open` refuses the file. The plaintext canary stays readable. The file is not
    wiped.
  - Canary test `plaintext_restored_live_file_is_refused_by_db_open_and_not_wiped`
    (helper level) pins the same post-swap state.
- Preconditions:
  1. An IPC-capable caller: any webview script that can invoke app commands. That needs an in-app script injection, or a compromised webview.
  2. A readable PKB1-shaped file at a path the caller can name. No owner credential, no owner passphrase, and no local write to the app directory are needed for the IPC path.
  3. A plaintext-body envelope built by the caller with a passphrase the caller chose.
- Impact: attacker-chosen unkeyed plaintext at the legacy or derived DB path on first launch. `Db::open` refuses it, so the impact is integrity and availability of first-launch restore. The owner's secret is not exposed. Data exfiltration is not claimed. Derived-DB overwrite is not claimed (see F-32 for the derived-DB case).
- Severity raised to HIGH only if the attacker also controls a matching keystore in the app directory. That requires local same-user write and is not the default case.
- Minor notes (same finding, not new CVEs; labelled as observations):
  - Body read is unbounded. `decrypt_and_verify` calls `read_to_end` into a `Vec` (`src-tauri/src/backup.rs:327-328`). Memory scales with file size. This is an availability note and applies only when the file is readable and PKB1-shaped.
  - Argon2 header parameters ARE bounded: m at most 524,288 KiB (512 MiB), t at most 16, p at most 4 (`backup/envelope.rs:155-162`). An earlier implied claim that all parameters are unbounded is WITHDRAWN.
  - Version check is inconsistent: `validate_envelope_magic` accepts versions 1 to 10 (`commands/backup.rs:43-58`), but `Pkb1Header::read` requires `version == PKB1_VERSION` (`backup/envelope.rs:98-99`). The reader rejects everything else. This is a consistency note, not a bound issue.
  - Rate limiting: UNVERIFIED. No per-call throttle was found in the restore handlers as read here. The global IPC guard was not read, so absence is not proven. Each call runs one Argon2 derivation at header parameters. This is low.
- Remediation (proposal, not applied): restrict the restore command to owner or a verified bound check; decrypt and verify before any wipe or write; reject unencrypted bodies at the helper boundary; bound the body size; align the version check with the reader. Owner decides the fix (see the plan, gated).

## F-32 Public first-launch restore guard checks the legacy name only; wipe runs before decrypt

- Severity: MEDIUM (availability and decoy integrity; the decoy effect applies only when PDE is provisioned). Second-DB write: LOW to MEDIUM. Confidence: source read and command pins; code proof for the wrong-passphrase wipe and the oracle, runtime UNVERIFIED.
- Entry: IPC `restore_into_first_launch` (`lib.rs:583`, ACL `public`, `security/acl_generated.rs:25`).
- Preconditions: any IPC-capable caller (see F-02c for the webview condition) and any readable PKB1-shaped file path. No owner secret is needed.
- Reachable path, in order (`commands/backup.rs:419-452`, read):
  1. `:419-426`: the target is the LEGACY name `paintkiduakan.db` only. The command refuses if that file exists.
  2. `:428-429`: path canonicalization and magic check.
  3. `:432`: `wipe_existing_setup(&target_db)` runs. It removes the legacy family (`paintkiduakan.db`, `-wal`, `-shm`, `.keystore`, `.al`) and the FIXED decoy name `pkb_cache_v2.db` (`commands/recovery.rs:21-35`).
  4. `:439-441`: decrypt with the supplied passphrase. The wipe already happened. A wrong passphrase still wipes.
- Not touched by the command: the derived live DB (`db_name()`), the derived keystore (`ks_ext()`), and the derived `.al`. Migration does not overwrite either. `migrate_legacy_names` (`security/app_paths.rs:126-156`) renames only when `old.exists() && !new.exists()`. With both present it does nothing (pinned: `backup_command_audit.rs:320-343`, `first_launch_restore_ignores_derived_live_db_and_writes_legacy_path`).
- Second DB write (pinned): with the derived live DB present and the legacy name absent, the guard passes. The command writes a second DB at the legacy name. On the next launch the migration does not rename it, because the derived name exists. The second DB persists unmoved. The command is public and needs no session, so it can run while unlocked.
- Decoy effect (code proof, runtime unverified): on a live PDE install, the fixed-name decoy `pkb_cache_v2.db` is deleted by the wipe. `unlock` then falls back to the real path for the decoy DEK (`commands/auth/commands.rs:180-185`), so `Db::open` fails with `AppError::Db` rather than `WrongPin`. That distinct error is a deniability oracle. The duress wipe path runs before that open (`pin_entry.rs:179-223`; see F-18).
- Wrong-passphrase effect (code proof, runtime unverified): a wrong passphrase on the first-launch path still removes the legacy family and the decoy before decryption fails.
- Supporting safety note (frontend, not a new finding): the first-launch restore form submits to `restoreIntoFirstLaunch` with no active-step guard (`src/lib/security/firstLaunchRestore.tsx:102-106, 142-144`). A valid submit at the passphrase step, before the confirm screen, reaches this command. One runtime probe saw one Enter `submit` at the passphrase step with the final restore button absent. Restore was blocked before IPC. The engine and native-WebView path are UNVERIFIED. See `evidence/restore-form-confirmation.md`. This note does not change the F-32 backend findings above.
- Impact: availability and decoy integrity. The derived live DB and its keystore are not overwritten. No owner secret or derived keystore is exposed. Data exfiltration and derived-DB overwrite are not claimed.
- Frontend guard (2026-11-30): IMPLEMENTED locally in `src/lib/security/firstLaunchRestore.tsx` (`step !== 2` guard; restore runs only from the confirm step). This does NOT fix F-32. The backend pre-decrypt wipe, legacy-name guard, and second-DB write remain OPEN.
- Remediation (proposal, not applied): check the derived path and the decoy and keystore state before any wipe; decrypt and verify before any wipe; require an owner-bound check before a wipe; restrict the command to the first-launch phase. Owner decides (see the plan, gated; the plan is frozen pending Critic review).
- Namespace note: `.omo/notepads/owner-audit/learnings.md:55` contains an unrelated "F32 [LOW]" in a different namespace. This is the security audit's F-32 only.

## F-33 Duress destructive-policy display and persistence mismatch (HIGH, conditional, duress path only)

- Severity: HIGH, conditional. The real deletion path is the DURESS path only. It needs a Duress
  keywrap row (PDE provisioned) and runtime `wipe_enabled` true. Hostile half: REFUTED as a shipped
  deletion path. It is now a misleading safety-label defect. Its severity is owner-decided (see the
  hostile item below).
- Confidence: SOURCE-CONFIRMED. Security lane and independent Verifier (`ses_dd6e51994ffedY3UkCiRxPX3pO`,
  ACCEPT with counter-evidence). Policy test file: 11 of 11 pass (Verifier and Docs focused run, exit 0).
  Runtime UNVERIFIED. No trigger was executed. No profile was queried. No wipe was run.
- Full evidence: `evidence/security-policy-serialization.md`.

### Duress path (conditional, HIGH)

- Real deletion path: `security/pin_entry.rs:46-66` matches the Duress keywrap row. `spawn_duress_wipe`
  (`:179-223`) deletes after `minutes * 60` seconds. The gate is the Duress keywrap row, not the UI flag.
- `disable_pde` (`src-tauri/src/security/pde.rs:244-256`) deletes the Decoy and Duress keywrap rows
  (`:249-250`). That removes the duress route only. It does not touch any other wipe path.
- Display and persistence defects (source):
  1. Missing key: `get_setting` returns `""`, not null (`src-tauri/src/commands/settings.rs:126-127`).
     `src/shell/lib/ipc.ts:248-249` applies `Boolean(raw ?? true)` and `Number(raw ?? 5)`. `??` does not
     apply to `""`, so the UI shows OFF and `0 min`. Backend effective default when absent: `true` and `1`
     (`src-tauri/src/commands/auth/commands.rs:155-166`).
  2. Persistence: `security.*` keys are runtime-only (`settings.rs:25-29`). They are not in the SQL
     column map (`settings.rs:29-45`) or the hydrate list (`settings.rs:191-204`). After restart the
     backend reverts to `true` and `1`. The UI shows OFF and `0`. If a Duress row exists, the duress wipe is
     armed while the UI shows OFF.
  3. In-session reverse: a stored `false` serializes to `"false"`, and `Boolean("false")` is `true`.
     The owner saves OFF and the UI reloads ON.
  4. Save writes the whole loaded state (`SystemSettings.tsx:362`, `ipc.ts:256-259`). A loaded `0` can
     be saved. The backend accepts `0` with no clamp (`settings.rs:158-163`). `delay_secs = 0` means
     the duress wipe runs immediately (`pin_entry.rs:179-198`).
  5. Arithmetic: `minutes * 60` is unchecked. Overflow is UNTESTED.
  6. The three `setSetting` calls are non-atomic. Partial failure is UNVERIFIED. Not declared a bug.
- Preconditions: a Duress keywrap row (PDE provisioned and not disabled), and runtime `wipe_enabled` true.
  The current profile state was NOT queried. Do not assume it is armed or disarmed.

### Hostile path (REFUTED as a shipped deletion path)

- The hostile check runs only with the non-default `antitamper` feature. The stub without it is at
  `src-tauri/src/security/mod.rs:110-117`. `Cargo.toml` default features are `custom-protocol` only
  (`:157`). `antitamper = []` is at `:167`.
- `antitamper` is enabled only by the CI test step `ci.yml:66-67` (`cargo test --features antitamper --lib`).
  No release workflow enables it.
- Even when enabled, `ResponseAction::WipeData` only logs (`src-tauri/src/security/mod.rs:175-177`,
  "wipe requested (score >= 60)"). No caller performs deletion. `WipeData` references: `mod.rs:175` (log),
  `hostile_env.rs:41` (enum), `hostile_env.rs:237` (return), `hostile_env.rs:417` (test assertion).
- `hostile_env.rs:232-241` returns the action only. It does not execute it.
- Earlier drafts said the hostile wipe was independent of PDE and "not traced end to end". That was an
  inferred claim. Source now refutes a shipped hostile deletion path. Retired to history.
- Remaining hostile defect: the UI compares the raw quoted string (`ipc.ts:250-251`), so a stored
  `"wipe"` shows `lock`. The label "Delete — erase real data" (`SystemSettings.tsx:439`) is false for
  shipped builds. This is misleading safety copy. The owner decides whether to remove or rename the
  label, and whether the option exists. No new data-erase behavior is proposed.

### Remediation (PROPOSED; owner gate O6; not approved; not implemented)

- Duress: safely disable automatic destructive flows until the owner approves a typed, validated,
  persisted policy. Decode values with the typed helpers. Show an explicit unknown state. Block Save until
  fields are confirmed loaded.
- Hostile: owner decides the UI label (remove or rename to accurate text).
- No wiring of a missing deletion feature. No purge-efficacy work. This is a data-loss and control-state
  item, not a forensic-purge item.

## F-34 Master health shows Healthy from a fixed value and fixed-zero operational metrics (MEDIUM, operational)

- Severity: MEDIUM. Operational diagnostics with false assurance. Not an exploit, not a security control.
- Confidence: SOURCE-CONFIRMED by the parent's CodeGraph read of `master_health` (`src-tauri/src/hardening.rs:83-166`)
  and a Docs re-read of the same lines. Frontend rendering confirmed (`src/shell/health/MasterHealthPage.tsx`).
  Runtime NOT observed. The only observation is a native batch-3 visual manifest record (Healthy, 0 h ago,
  no closed day recorded). No fault was injected and no profile was queried.
- Full evidence: `evidence/master-health-diagnostics.md`.
- Defect:
  1. The overall status is a literal `"ok"` (`hardening.rs:115`). It does not depend on any check. The UI Healthy
     badge follows it (`MasterHealthPage.tsx:23-24`).
  2. Operational metrics are literal zeros (`hardening.rs:160-164`): `day_close_age_hours`, `low_stock_count`,
     `pending_sales`. A zero renders as "0 h ago" for day close (`MasterHealthPage.tsx:65`), and as counts elsewhere.
     Negative values are the only "Never" sentinel (`MasterHealthPage.tsx:13`).
  3. Network fields are literal stubs (`hardening.rs:155-158`): `mdns_active` false, `lan_ip` empty, `connected_devices` 0.
  4. `auto_lock_policy` is a literal `"ok"` (`hardening.rs:128`). `webview2` is `"unknown"` and `sqlcipher` is `"bundled"` as literals.
  5. Measured fields are real but do not feed the aggregate: `db_integrity` from `PRAGMA quick_check`
     (`:130-153`), `rows_count` from `COUNT(*)`, and backup age from in-memory state (`:98-101`).
     A query error gives `db_integrity = "error"` (`:146`), or `"no database"` (`:147`). Neither changes `overall` (`:115`).
  6. Derived-state mismatch (source): `master_health` reads only in-memory backup state. `backup_status` falls back
     to persisted settings (`src-tauri/src/commands/backup.rs:486-490`). After a restart the health screen can show
     "never" for a shop with backups. Runtime NOT observed.
- Preconditions: none beyond opening the screen. No fault or corruption needs to be present.
- Impact: the screen can show Healthy while the integrity check fails, and can show "0 h ago" or zero counts
  with no measurement behind them. This gives false assurance to the owner.
- Scope limits: a backup-health display is not proof of a working restore (F-02a and F-02b remain open).
  A correct-looking zero on one profile is not a measurement. Windows BitLocker is shown as `unknown` off Windows
  and is not evaluated here.
- Remediation (PROPOSED; Phase 2 Backend and Frontend; no implementation approved):
  - Derive `overall` from the real checks, using the worst actual result. Show "unavailable" explicitly, never green.
  - Show unmeasured operational values as unknown, not zero. Use the existing negative-sentinel convention only where the UI already supports it.
  - Map an invalid or failing integrity check to not Healthy.
  - A missing backup is "unknown" or a negative sentinel, never a zero age.
  - Follow the existing `MasterHealth` interfaces and downstream types. Change semantics only with the interfaces
    updated. No blanket null insertion.
  - Tests: no day close maps to "Never" or unknown, not "0 h ago". Invalid integrity maps to not Healthy.
    A missing backup maps to unknown or negative.
  - Not an O-gated policy change. No new authorization or gate.

## F-35 Formula F9 saves a stale price when the price field is not blurred (MEDIUM, financial correctness)

- Severity: MEDIUM. Financial-correctness defect in the frontend commit order. Not a security finding and not
  a backend vulnerability. Blast radius beyond the formula form is NOT established (see below).
- Confidence: SOURCE-CONFIRMED by Docs reads of `src/domain/formulas/FormulaForm.tsx:35, 62, 75, 94, 177` and
  `src/components/ui/MoneyInput.tsx:56-76, 94-97, 102-107`. Native A/B runtime OBSERVED by the Debugger
  (`ses_dd4476bcafferVELiiGtL6FVu2`) on fake formula 9001. Sanitized reports are referenced at their approved-temp
  paths and not copied. PRE-FIX: no automated regression test existed. CURRENT (2026-11-30): 4 local regression tests (`tests/frontend/formula-f9-price.test.tsx`) pass in the 595 / 70 run; see the Local fix bullet below.
- Full evidence: `evidence/formula-f9-commit-order.md`.
- Mechanism: the F9 shortcut (`FormulaForm.tsx:94`, `allowInInputs: true`) calls `requestSubmit()` without blurring
  the focused field. `MoneyInput` emits the parent `onChange` only on blur or Enter (`MoneyInput.tsx:102-107`).
  Typing updates local display only (`:94-97`). The form therefore submits the previous `price` state.
- Runtime (fake data): unblurred F9 saved `0`. The blurred control (Tab, then F9) saved the typed `2500`. Hypothesis
  that accessibility set-value fails to reach React was rejected (the display showed the typed value).
- Backend: not the cause. `validate_price` (`src-tauri/src/commands/formulas.rs:109-113`) checks only negatives. The
  update stores the given value.
- Blast radius (census, not exhaustive): CONFIRMED in `FormulaForm.tsx`. CANDIDATES with the same F9-plus-MoneyInput
  pattern, NOT proven affected: `src/domain/customers/PaymentForm.tsx`, `src/pos/dayClose/CloseDayPage.tsx`,
  `src/pos/purchases/InwardPage.tsx`, `src/pos/sales/ReturnPage.tsx`, `src/pos/sales/SalesPage.tsx`.
  `src/domain/items/ItemForm.tsx` uses a different F9 path (not verified). No F9 site found for `VendorPaymentForm.tsx`,
  `Cart.tsx`, or `SplitPayment.tsx` in the census. Census is not proof of absence.
- Impact: a financial value can be saved that differs from what the user typed, when F9 is used without leaving
  the field. Do not state a tender loss or a specific monetary impact. The impact is conditional on the path.
- Local fix (2026-11-30): IMPLEMENTED in `FormulaForm.tsx` only (`flushSync` blur, then `requestSubmit`; invalid-amount guard).
  `MoneyInput` unchanged. Regression tests: `tests/frontend/formula-f9-price.test.tsx` (4 tests, pass in the 595 / 70 run).
  Live native F9 path and other F9 callers stay UNVERIFIED and NOT globally fixed. Severity unchanged (MEDIUM). Evidence section 9.
- Remediation (historical proposal; superseded by the local fix above; the larger plan stays unapproved): commit the pending value before submit, inside the
  established F9 path, with no global contract break. A one-line `blur(); requestSubmit()` is NOT verified
  (React batching). Changing `MoneyInput` to emit on every keystroke changes a shared contract; not mandated.
  The Frontend writer, after approval, picks the minimum verified fix. Regression tests desired: payload `250000`
  with F9 and no blur; the same with Tab; other F9 callers; partial input; validation; paise precision; shared reuse.
- Scope limits: no backend contract or schema change. No new dependency or wrapper. No cosmetic priority change.
  This item sits in Phase 2 correctness, before cosmetic items.

## F-03 Root `minisign.key` is tracked in git

- Severity: HIGH as hygiene. Forgery impact: CONDITIONAL. Confidence: CONFIRMED
  (tracked); LANE-REPORTED (encrypted header).
- Evidence:
  - `git ls-files -- minisign.key` returns the file (verified during this
    package). The file is at the repo root.
  - Lanes A and B: the file is in HEAD (blob `c313e5d`, added in commit
    `c443dad`, release v0.1.38). Its header marks an encrypted secret key. The
    check was boolean only. No key content was read or printed.
  - `.gitignore` lists the file, but tracking takes precedence. The ignore rule
    does nothing for a file already in the index.
  - Lane B: the file's key ID is `CB9D…` (from `minisign.pub`). Test keypairs
    `06E8…` and `9C84…` also exist. The active production updater public key is
    provided only in the CI secret. It was not visible to this package.
  - `PRODUCTION-READINESS-AUDIT.md` (tracked, lane B read line 46) says the root
    key is not the active updater key. The active key is said to be `FBD4…`.
    This claim is UNVERIFIED here. Do not treat it as confirmed.
- Preconditions: anyone with a clone or history copy.
- Impact: offline passphrase guessing on the encrypted key. If the key were
  cracked and it were the active signing key, a signed malicious update could
  pass the bundled updater. Neither condition is established. Do not state that
  the current production key is exposed or in use.
- Remediation (requires owner authorization for each step):
  1. Remove the file from the index in a reviewed commit (`git rm --cached`).
  2. Decide whether the root key is retired, rotated, or kept. Lanes disagree
     with the older doc; the owner decides with evidence about the CI key.
  3. Decide on history rewrite separately. This package does not recommend it.
  4. Handle untracked copies (`src-tauri/updater.key.bak`,
     `src-tauri/tests/keypair/minisign.key`, `tests/keypair/`) after a backup
     plan exists.

## F-04 Decrypted keystore is written to temp and survives a hard kill

- Severity: MEDIUM. Confidence: CONFIRMED for the sweep and skip rule
  (`keystore.rs:30-64`, verified); LANE-REPORTED for the write path.
- Evidence:
  - `src-tauri/src/commands/auth/keystore.rs:26` sets the prefix `pkb-ks-`.
  - `keystore.rs:30-36` documents the risk: the sidecar is decrypted on each
    keystore touch, and a leftover is the complete offline brute-force target.
  - `keystore.rs:37-64` (verified): the sweep runs once per process. It skips
    directories newer than 5 minutes. It secure-deletes the file and removes
    the directory for older ones.
  - Lane: `keystore.rs:163-192` writes decrypted SQLite to
    `$TMPDIR/pkb-ks-*/keystore.sqlite` on each open. The buffer is not zeroized.
    Drop at `:146` cleans up on normal exit.
- Preconditions: a hard kill (`taskkill /F`, OOM, power loss, panic abort). The
  file then stays until the next launch's sweep and the 5-minute guard.
- Impact: the keystore holds wrapped keys and salts. A same-user reader can
  attempt the offline attack in F-07. The contents are not a password.
- Remediation (proposal): keep decrypted material in memory. If a file is
  unavoidable, use an app-private directory with owner-only access. Remove the
  5-minute guard for directories this process created.

## F-05 Lockout escalation is ineffective after the first window

- Severity: MEDIUM. Confidence: CONFIRMED (code); runtime UNVERIFIED.
- Evidence (verified unless marked):
  - `commands/auth/lockout.rs:37`: `LOCKOUT_BACKOFF_MINUTES = [15, 30, 60, 240, 1440]`.
  - `lockout.rs:135-142`: index = `attempts / max - 1`. Default `max` is 5
    (`lockout.rs:25`).
  - Counter reset on EXPIRY (CONFIRMED, code read in the Security reader review):
    `commands/auth/commands.rs:146` (unlock expiry), `commands.rs:560` (login
    expiry), `commands/auth/session.rs:56` (`verify_owner_pin` expiry). Each expiry
    path calls `clear_lockout`, which resets the in-memory counter to 0 and deletes the
    stored lockout row. The next window therefore starts again at 5 attempts.
  - Counter reset on SUCCESS (not expiry): `commands.rs:229` (unlock), `commands.rs:628`
    (login), `session.rs:63` (verify), and `recovery.rs:454` (restore success). The
    wipe branch resets at `lockout.rs:163`. An earlier draft listed `recovery.rs:454` and
    `session.rs:64` as expiry sites. That was WRONG and is corrected here.
  - `db/keywrap.rs:414-417` (verified): `clear_lockout` runs
    `DELETE FROM lockouts WHERE user_id = ?1`.
  - Test coverage: `lockout.rs:361-364` asserts the constant array only. No test
    asserts escalation across windows.
- Derived rate (arithmetic, not a measurement): 5 attempts per 15-minute window
  gives 480 attempts per day. This is the rate if escalation never applies and
  there is no sidecar rollback (F-06). It is a bound on the design, not a
  timed result. For a 6-digit owner PIN (`validate_owner_pin`, see F-05 note),
  the full space at that rate is about 2,083 days, or 5.7 years, as a worst-case
  figure. The expected figure is half that. Do not treat these as supported
  claims without a live lockout test.
- PIN length: `validate_owner_pin` accepts exactly 6 ASCII digits (verified below).
- Remediation: do not reset the cumulative count on expiry. Reset only on a
  successful unlock. Add a test that escalates across at least two windows.
- Reader enumeration DONE (`evidence/lockout-reader-review.md`, 14 grep hits, 8 real
  call sites). The escalation finding above is unchanged. The code path is confirmed.

### F-05 note: PIN validation (verified)

- `src-tauri/src/commands/auth/lockout.rs:47-53`: `validate_owner_pin` returns
  `InvalidPinFormat` unless the PIN is exactly 6 ASCII digits.
- `src-tauri/src/error.rs:62-63`: `InvalidPinFormat` displays
  "PIN must be exactly 6 digits".
- Tests `lockout.rs:325-352` (verified): accept `000000`, `123456`, `999999`;
  reject `12345`, `1234567`, `12345a`, `abcdef`, and the empty string.
- `src-tauri/src/commands/recovery.rs:402` (verified): the recovery path also
  calls `validate_owner_pin` on `new_pin`.

## F-06 Lockout counter has no monotonic anchor

- Severity: MEDIUM. Confidence: INFERRED (code path, lane A); untested.
- Evidence: `record_failed_attempt` (`lockout.rs:110-114`) writes the counter
  through `write_lockout_to_keystore` (`keystore.rs:214-222`). The whole sidecar
  is sealed as one blob. No monotonic counter exists in that path.
  - On non-Windows, the sealing key is a random 32-byte key in the keyring
    (`dpapi_keystore.rs` `create_key`).
  - On Windows, DPAPI is used in user scope (`CRYPTPROTECT_UI_FORBIDDEN` only,
    `dpapi_keystore.rs:102`; no LOCAL_MACHINE flag).
  - `clock_guard.rs` keeps a high-water mark for clock rollback, stored beside
    the database. The lockout counter does not use it.
  - No test covers restoring an older sidecar.
- Preconditions: a same-user process restores an older copy of the sidecar (and
  the Keychain or DPAPI key still opens it). Not tested.
- Restart behavior (CONFIRMED, code read): `app_bootstrap` seeds the in-memory counter from
  the persisted lockout row (`commands/auth/commands.rs:78-84`). A restart therefore does NOT
  clear the lockout or the counter. An earlier draft said restart resets the count. That was
  WRONG and is withdrawn.
- Rollback (still INFERRED, untested): restoring an OLDER authenticated sidecar restores an
  OLDER persisted count, which the seed then reads. No monotonic anchor was found.
- Impact: a rollback resets the cumulative count, so the online limit in F-05
  no longer applies. Offline guessing remains bounded only by F-07 cost.
- Remediation: bind the counter to an OS secure store or TPM with a monotonic
  value. Or document the limit as accepted risk. Reuse the clock high-water
  pattern only after review.

## F-07 Offline PIN attack on recovered auth material

- Severity: MEDIUM. Confidence: CONFIRMED (parameters). Release-mode timing is an
  observation on one loaded machine (see the last bullet). It is NOT an attacker cost.
- Evidence:
  - `crypto/kdf.rs:26-31` (verified): PIN KDF is Argon2id v0x13, `m = 64 MiB`,
    `t = 3`, `p = 1`, output 32 bytes. Lane A confirmed the parameters against
    the OWASP cheat sheet's Argon2id minimums (19 MiB/t=2/p=1 or 12 MiB/t=3/p=1).
    The OWASP guidance reads: calculating a hash should take less than one second.
  - Staff verifier is the raw KEK (`commands/auth/commands.rs:397-404`, verified;
    `commands.rs:401-403` stores it). The raw KEK is already Argon2id output.
    An attacker who reads it gets no faster guess than the Argon2 derivation
    itself. This is defense in depth, not a break. The fix is still worth making
    (see below).
  - Owner verifier is `SHA-256(KEK)` (`keywrap.rs:165-172`, lane A). It is
    stored but never compared. The owner check is the AES-GCM unwrap (F-07 note).
  - Comments in `kdf.rs:1-8` and `kdf.rs:28` say about 0.5 s per attempt and
    about 6 days for the 6-digit space. These are source comments. No benchmark
    supports them, and this package does not treat them as facts.
- Release-mode timing (Tester harness, `evidence/kdf-release-timing.{md,json}`,
  production `derive_pin_kek`, fixed fake input, fixed salt, compile excluded,
  Apple M1 Pro, loaded host). Original run: PIN 91.4 / 89.7 / 111.5 ms; RECOVERY
  435.1 ms. Verifier independent run with the same binary: PIN 96.3 / 97.4 / 100.2
  ms; RECOVERY 440.7 ms. Two observations agree in order of magnitude. They are
  NOT a guess rate, NOT an attacker-cost estimate, and NOT an extrapolation. The
  harness prints the determinism check (`true`) and asserts only the length.
- Benchmark status (debug profile, not a release guess rate): lane A ran
  `cargo test --lib crypto::kdf::tests::pin_kek_is_deterministic -- --exact`
  three times. Each run performs two derivations, so six in total. Internal
  times were 3.23 s, 3.45 s, and 3.20 s. Wall times were 19,632 ms (including
  compile), 4,559 ms, and 3,537 ms. Debug builds are not representative of
  release timing. Do not turn these numbers into a guess rate.
- Preconditions: the attacker has the sidecar plaintext, which needs the OS user
  context (DPAPI or Keychain). With FileVault off, a stolen disk can give that.
  FileVault is ON on the dev host. Other machines are not checked.
- Impact: recovery of the owner PIN, which opens the DEK and the database.
- Remediation: measure the KDF in release mode on target hardware. Then decide
  on owner-secret length. Replace the raw staff KEK with `SHA-256(KEK)`
  (migration below).
- Staff verifier migration (proposal, no change made): store
  `pin_verifier_for_kek(derived)`. Compare with `ct_eq` in `login_user`. On a
  successful login, rewrite a legacy raw-KEK value. Only `login_user` reads
  `users.pin_verifier`. Writers are `create_user` and the decoy row in
  `pde.rs:105-110`, which uses zeros.
- Owner check note: `pin_entry.rs:49-79` derives a KEK for every keywrap row and
  attempts an unwrap. There is no early return on a match (lane A). The
  migration branch at `:85-117` runs once per legacy install.

## F-08 Session log is not scrubbed on lock, and it duplicates audit events in plaintext

- Severity: MEDIUM. Confidence: CONFIRMED (no scrub call from lock); LANE (mirror).
- Evidence:
  - `src-tauri/src/session.rs:118` defines `scrub_now`. A grep of
    `src-tauri/src` (verified) shows callers only in `session.rs` (lines 148,
    287). The lock path in `commands/auth/commands.rs` does not call it.
  - Lane B: `obs/mod.rs:112-125` mirrors audit events into a plaintext
    `session.log` at warn level for SECURITY and AUDIT events, even though the
    encrypted `.al` exists. Lane B: `app_paths.rs:118` gives the log an opaque
    name. See F-24 for the second log file.
- Impact: audit events stay readable in plaintext after lock. The full set of
  logged field values has not been reviewed (see F-24).
- Remediation: scrub or rotate on lock and on reset. Decide whether a plaintext
  duplicate is needed. Keep the audit trail, redact sensitive fields, and limit
  file access.

## F-09 Receipt PDFs persist in plaintext in temp

- Severity: MEDIUM. Confidence: CONFIRMED.
- Evidence:
  - `src-tauri/src/commands/printing.rs:514-519` (verified): the non-Windows
    branch writes `$TMPDIR/paintkiduakan/pkb-receipt-{sale_id}.pdf` with
    `File::create`. Nothing deletes it.
  - The function is `cmd_print_receipt_dev` (`printing.rs:491`). The name
    suggests a dev path, but the body has no debug gate. Lane B reports
    registration at `lib.rs:599` for every build (not re-read here).
  - Lock and reset do not clear the directory.
- Impact: each receipt remains recoverable from temp. The file name carries the
  sale ID.
- Remediation: debug-gate the command, or delete the file after printing. Clear
  the directory on lock and reset.

## F-10 Database residue survives reset

- Severity: MEDIUM. Confidence: CONFIRMED (reset list, verified at
  `recovery.rs:22-33`); LANE (creation and generations).
- Evidence:
  - `recovery.rs:22-33` (verified): the reset list is DB, `-wal`, `-shm`,
    `.keystore`, `.al`, and the decoy `pkb_cache_v2.db`. It does not include the
    families below.
  - Lane A: `backup.rs:427-455` (`atomic_swap`) keeps a full `.prev` copy. Lane
    B: no prune code exists (grep).
  - Lane B: `db/mod.rs:1535-1560` (`backup_before_wipe`) writes
    `.pre-wipe-<epoch>.bak`, kept indefinitely.
  - Lane B: `backup.rs:196-199` defaults to `*.pkb1` envelopes, which reset does
    not remove.
  - Lane B, macOS metadata only: three DB generations with keystores sit in
    `~/Library/Application Support/in.paintkiduakan.master/`. Reset removes only
    the active generation. Also `pkb_cache_v2.db-wal` and `-shm` exist without
    the decoy file. `wipe_existing_setup` lists only `pkb_cache_v2.db`, so its
    WAL and SHM survive.
- Decryptability: the lanes call these files ciphertext. Whether the DEK is
  also present was not checked. Keep MEDIUM until checked.
- Remediation: reset must list and remove every family, or the docs must say
  which families survive by design. Prune `.prev`.

## F-11 PIN change path bypasses lockout accounting

- Severity: LOW. Confidence: LANE-REPORTED.
- Evidence (CONFIRMED, Security reader review). Four owner-gated raw calls to
  `keywrap::unwrap_with_pin`. None increments a counter or checks the lockout window:
  - `src-tauri/src/commands/auth/commands.rs:346` (`change_pin`; owner check `:325`).
  - `src-tauri/src/commands/recovery.rs:373` (`set_recovery_passphrase`; chain `:349-388`,
    `authorize` `:354`, 12-character check `:357`, unwrap `:373`).
  - `src-tauri/src/security/pde.rs:341` (`change_decoy_pin`; `authorize` Owner).
  - `src-tauri/src/security/pde.rs:374` (`change_duress_pin`; `authorize` Owner).
  - Also `pde.rs:43` (`reject_pin_collision`): owner-gated, no counting. LOW.
- Precondition: an owner session. A wrong PIN here returns `WrongPin` without advancing
  any counter. Only `verify_owner_pin` (`session.rs`, one caller `return_sale.rs:704`) is a
  lockout-aware owner check.
- Severity: LOW. Confidence: CONFIRMED (code).
- Remediation: route these checks through the same counter as `unlock`.

## F-12 Staff login can lock out the owner

- Severity: MEDIUM (availability). Confidence: CONFIRMED (shared handler);
  LANE (path).
- Evidence:
  - `login_user` is `public` (`ipc_auth.rs:56-58`, verified).
  - Lane A: `commands/auth/commands.rs:538-642` uses the same failure counter as
    owner unlock. On the fifth failure `handle_lockout` (`lockout.rs:147-149`,
    verified) clears the DB handle and session for everyone.
  - Owner unlock is gated by the same lockout (`commands.rs:139-147`, verified).
  - No test calls `login_user` (lane A grep of `src/` and `tests/`).
- Shared counter (CONFIRMED, code read): `login_user` increments the same in-memory
  counter as `unlock` (`commands.rs:606-610`) and persists it (`:611`). Bootstrap seeds
  that counter from the persisted row (`commands.rs:78-84`).
- Impact: wrong staff PINs can block the owner. The lane describes this as
  repeatable. Runtime is unverified.
- Remediation: separate counters per user. Or do not close the DB on a staff
  lockout.

## F-13 RETIRED

The session-log role claim (any signed-in role can read logs) was withdrawn.
`cmd_read_session_logs` is Owner-gated (`ipc_auth.rs:831-832`, verified) and
`require_auth` enforces the ACL. See the corrections table. The ID is kept so
cross-references stay stable.

## F-14 Dev browser bridge trusts a client-set `Origin` header (debug only)

- Severity: LOW. Confidence: CONFIRMED (gate, verified at `lib.rs:393-394` and
  `dev_bridge.rs:27`); LANE (origin check at `dev_bridge.rs:70`, forwarding `:95`).
- Impact: only in a debug build run on a shop machine. Any local process can
  send `Origin`.
- Remediation: keep the gate. Note in the debug-build docs that the bridge is
  unsafe on shared machines.

## F-15 Secure-delete claims are stronger than the platform allows

- Severity: LOW (documentation risk). Confidence: CONFIRMED (overwrite design,
  `anti_forensic.rs:18-60`); Apple behavior UNVERIFIED from primary sources.
- Evidence: `anti_forensic::secure_delete` overwrites in place. Callers include
  the lockout wipe (`lockout.rs:160-161`), keystore drop, log rotation, and decoy
  cleanup. A separate family in `security/secure_delete.rs` (`secure_delete_hdd`,
  `_ssd`, `_auto`) was not reviewed.
- Primary-source limit: Apple's APFS and FileVault pages returned HTTP 429 and
  were not fetched. The copy-on-write and key-destruction claims rest on search
  excerpts only. Do not treat them as established.
- Impact: any doc or comment that promises erasure is wrong on APFS or SSD. No
  erasure guarantee is made here.
- Remediation: document the limit. Do not claim crypto-erase as a guarantee
  until the primary source is read and the key lifecycle is audited (F-16).

## F-16 macOS Keychain item not removed on reset

- Severity: LOW. Confidence: CONFIRMED (name construction,
  `dpapi_keystore.rs:234`); LANE (no delete path found).
- Evidence: service `paintkiduakan-master`, account `keystore-aes-key-v1-<hash>`.
  No delete path in reset or wipe.
- Impact: the key stays in the user's Keychain after reset. Access needs the
  login session, or the login password when FileVault is off.
- Remediation: delete the Keychain item in the reset path, after the DB and
  keystore are removed. Keychain ACL behavior was not tested (out of scope).

## F-17 Dependency advisories (cargo audit, rerun by the Security lane)

- Severity: per advisory. Reachability is separate from the scanner flag.
  Confidence: scanner output COPIED to `evidence/cargo-audit-2026-11-30.json`
  (SHA-256 `09da502d…`); counts verified from that JSON. The Security lane re-ran
  `cargo audit` on 2026-11-30. The Verifier independently reran it with
  `--no-fetch` (same 16 advisory IDs, 617 dependencies, DB 1,590). Counts and
  hashes ACCEPTED. Reachability is NOT settled (see the table).
- Full table, patched versions, primary URLs, and per-crate chains:
  `evidence/dependency-audit.md` sections 3 to 4.
- Counts (verified): 16 vulnerabilities; 16 warnings (unmaintained 10, unsound
  5, yanked 1); 617 lockfile dependencies; advisory database
  `05e4504a…` (1,590 advisories). CVSS vector present for 10 advisories, absent
  for 6. No CVSS score computed; no severity band invented.

| Advisory | Crate @ version | Patched | Runtime reachability (classification) |
|---|---|---|---|
| RUSTSEC-2026-0459 | libsqlite3-sys 0.38.1 | >=0.39.0 | Runtime (`rusqlite` → app; `bundled-sqlcipher`). Local precondition per lane; exploit not verified |
| RUSTSEC-2026-0346 | rustls 0.23.41 | >=0.23.46 | Runtime, updater path. App does not Debug-print rustls types (not exhaustively grepped). Not confirmed reachable |
| RUSTSEC-2026-0285 | rustls 0.23.41 | >=0.23.45 | Runtime, updater path, network. Medium |
| RUSTSEC-2026-0348 | rustls 0.23.41 | >=0.23.46 | NOT active: needs non-default `brotli`; no brotli edge (inferred) |
| RUSTSEC-2026-0349 | rustls 0.23.41 | >=0.23.46 | Runtime, updater path, network (AV:N/AC:H) |
| RUSTSEC-2026-0382 | rustls-webpki 0.103.13 | >=0.103.16 (or 0.104 alpha) | Runtime, updater HTTPS path. Medium |
| RUSTSEC-2026-0383 | webpki-root-certs 1.0.8 | >=1.0.10 | Runtime, updater path; per-platform root use not verified |
| RUSTSEC-2026-0594 | cookie 0.18.1 | >=0.18.3 | Runtime graph via tauri; no `fork()` in app source (verified). Tauri/wry internals not inspected |
| RUSTSEC-2026-0235 | rkyv 0.7.46 | >=0.8.17 | Lock-only; not built (rust_decimal rkyv feature inactive, per lane) |
| RUSTSEC-2026-0592 | url 2.5.8 | >=2.5.9 | Runtime graph. No app `url::` calls (lane). Precondition sits in Tauri internals, not inspected |
| RUSTSEC-2026-0548 | zip 4.6.1 | >=9.0.5 | Windows MSVC only, behind updater signature check (see F-03 for key status). Not on macOS or Linux hosts checked |
| RUSTSEC-2026-0429, -0367, -0368, -0369, -0545 | zip 4.6.1 | >=9.0.0 | Same as RUSTSEC-2026-0548 |

- Caveats: "not confirmed reachable" is not "unreachable". The zip path depends on
  the minisign verification being correct. The active production updater public
  key is not visible to this package.
- Remediation (owner approval required; NOT applied): `cargo update -p <crate>`
  per affected crate, `cargo tree` to check duplicates, then re-run `cargo audit`
  and record the output. The `src-tauri/AGENTS.md` rule applies to new dependencies.

## F-30 Frontend production advisories: zod (high) and dompurify via jsPDF

- Severity: zod HIGH per scanner (memory exhaustion, constrained collections);
  dompurify MODERATE (1) and LOW (5) per scanner. Reachability: zod NOT verified;
  dompurify path NOT invoked by app source per grep. Confidence: scanner output
  copied to `evidence/pnpm-audit-2026-11-30.json` (SHA-256 `92a97244…`); counts
  verified from that JSON; the Verifier reran `pnpm audit` (56 advisories, same
  IDs and severities). Counts ACCEPTED. Reachability NOT settled.
- Evidence (verified):
  - `zod` 3.25.76 installed; fix is `>=4.6.6`, a major bump. Non-test imports:
    `src/App.tsx`, `src/lib/security/pin.ts`. Reachability depends on whether
    user or IPC input can produce oversized constrained collections. Not verified.
  - `dompurify` 3.4.11 reached via `jspdf@4.2.1` (`.>jspdf>dompurify`). jsPDF is
    imported from `src/pos/print.ts` and `src/lib/pdf.ts`. A grep of `src/`
    (non-test) for `.html(` returned no matches. The sanitization path is not
    invoked by app source. This is NOT proof for all library internals.
- Dev-flagged advisories (49 of 56, including 2 critical `tinypool`) are not
  reachability findings. See `evidence/dependency-audit.md` section 7.
- Remediation (owner decision; NOT applied): zod major-version migration with
  compatibility work; dompurify patch within the jsPDF range or a jsPDF update
  after compatibility review. Do not claim the zod issue is unreachable without an
  input-size analysis.

## F-31 pnpm configuration: package.json overrides ignored by pnpm 11.9.0

- Severity: LOW (configuration drift). Confidence: CONFIRMED (verified:
  `pnpm --version` 11.9.0; `package.json` `pnpm` block present; the WARN line
  appears on every pnpm call).
- Evidence (verified):
  - `package.json` `pnpm.overrides` = `{ "xlsx": "npm:@e965/xlsx@^0.20.3" }`.
    pnpm 11.9.0 ignores it.
  - `pnpm-workspace.yaml` (tracked) `overrides:` = xlsx, `vite ^6.4.3`,
    `vitest ^3.2.6`. This is the location pnpm 11 reads. `pnpm-lock.yaml` line 8
    records the xlsx override.
  - Installed `vite` 6.4.3 and `vitest` 3.2.7 (verified `node_modules`).
- Correction: the Security lane reported that overrides were not applied. The
  workspace overrides are effective. The stale `package.json` block is redundant.
- Remediation (NOT applied): confirm `pnpm-workspace.yaml` as the single location,
  remove the `package.json` block in the config owner's change, then re-run
  `pnpm audit --json` and record the output. Do not treat the `package.json` block as a control.

## F-18 Duress and auto-wipe path destroys data by design

- Cross-reference (F-33): the displayed duress and timeout policy can disagree with the armed
  backend policy (default-value coercion and restart loss). That is a separate control-state defect.
  See F-33.

- Severity: INFO (owner decision). Confidence: LANE-REPORTED.
- Evidence (lane A, code read): `security/pin_entry.rs:179-223` schedules removal
  of the real DB after `wipe_timeout_minutes`. The default is 1 minute
  (`commands.rs:160-164`, verified). It deletes the real keywrap row, deletes
  `.pkb1` backup envelopes (`commands.rs:139-152`, `215-217`), and clears
  Windows shell traces and thumbnails (`:219-220`).
- Assessment: this is a destructive feature. Its effectiveness is not reviewed
  here, and no guidance is given on evading it or on related forensic behavior.
  The safety question is whether a wrong PIN, a mistake, or a third party can
  destroy shop data. That is the owner's decision.
- Remediation (proposal): require owner confirmation and a backup before any
  scheduled deletion, or remove the feature. If it stays, document in the owner
  docs that it deletes data by design.

## F-19 Latent `wipe` lockout action

- Cross-reference (F-33): the UI string compare for `hostile_response` is a separate raw-setting defect.
  The lockout `wipe` action here is not the same setting. See F-33.

- Severity: INFO. Confidence: CONFIRMED (branch, `lockout.rs:151-166`, verified);
  LANE (no writer).
- Evidence: when the action is `wipe`, the fifth failure snapshots the DB
  (`backup_before_wipe`) and then removes the DB and keystore with
  `secure_delete`. The default is `timeout` (`keystore.rs:237`, lane). No UI writer
  exists. Tests set `wipe` (`lockout.rs:462`, `:557`, lane).
- Impact: if the action is ever written to `wipe`, five wrong PINs remove the live
  DB. A snapshot is taken first, and restore depends on the recovery passphrase.
- Remediation: restrict the setting to a deliberate owner action with a warning,
  or remove the branch.

## F-20 Documentation and test drift

- Severity: LOW. Confidence: CONFIRMED.
- Evidence:
  - Root `AGENTS.md` says "CSP is null". `src-tauri/tauri.conf.json:29`
    (verified) sets a CSP. The config is correct.
  - Root `AGENTS.md` and `src-tauri/AGENTS.md` mention `release.yml`. Only
    `.github/workflows/ci.yml` exists (lane A).
  - `src-tauri/AGENTS.md` lists `commands/auth.rs` and `commands/recovery.rs` as
    flat files. `commands/auth/` is a directory (verified by listing).
  - `tauri.conf.json:33-38` has `"pubkey": ""`. `lib.rs:228` reads
    `env!("TAURI_UPDATER_PUBKEY")` (lane A). The config value appears unused.
  - Root `AGENTS.md` describes the roadmap item for `write_wipe_marker` as
    planned. Lane B reports it exists at `commands/updater.rs:236-259` and is
    registered at `lib.rs:625`. The roadmap is stale on this item.
  - `docs/ReleaseLogPolicy.md` says debug logs are stripped by the `log` crate in
    release. See F-24. The statement is false for this build.
  - `PRODUCTION-READINESS-AUDIT.md` and `AUDIT-REPORT.md` are tracked or
    gitignored audit artifacts. Their claims are not used as evidence here.
- Remediation: the owning writers correct these. This package does not edit
  root docs.

## F-21 Decoy and duress layers recovery-wrapped with the empty passphrase

- Severity: MEDIUM (deniability and confidentiality of the decoy layer).
  Confidence: LANE-REPORTED (code proof in lane A, read directly from `pde.rs`).
- Evidence (lane A):
  - `src-tauri/src/security/pde.rs:151` and `:214` derive the KEK with
    `derive_pin_kek("", rec_salt, RECOVERY)`.
  - `pde.rs:344` and `:377` unwrap with `unwrap_with_recovery(row, "")`.
  - Owner-gated commands use the same call.
- Preconditions: the attacker has the sidecar and the DB. No secret is needed.
- Impact: one 256 MiB Argon2 operation opens the decoy DEK. The existence of the
  PDE layer can therefore be detected, which weakens deniability. Shop data is not
  claimed to be readable by this path without the decoy's own rows.
- Remediation: owner decision. Options: bind the decoy wrap to a secret the
  owner holds, or document the limit.

## F-22 Legacy keystore blobs use a derived key from public inputs

- Severity: LOW to MEDIUM (depends on prevalence). Confidence: LANE-REPORTED;
  prevalence UNKNOWN.
- Evidence (lane A, `dpapi_keystore.rs` non-Windows `dpapi_decrypt`, lines
  `:355-364`): legacy blobs fall back to
  `derive_key = SHA-256(constant ‖ machine-id ‖ db_id)`. The comment says these
  inputs are public. On macOS the machine ID is `kern.uuid` via sysctl.
- Impact: not-yet-upgraded sidecars can be opened by a party who can read the
  machine ID and DB ID. How many installs still carry legacy blobs is unknown.
- Remediation: count legacy blobs in the field, migrate them, then remove the
  fallback.

## F-23 Signing secrets reach the build step on every `master` push

- Severity: MEDIUM (conditional on who can push to `master`). Confidence:
  LANE-REPORTED (`ci.yml` read, names only, no values).
- Evidence (lane A): the verify step (`ci.yml:263-297`) is gated to tag pushes.
  The build step (`ci.yml:311-314`) receives the signing key and password in its
  environment. Its job condition is `if: push || workflow_dispatch` (`ci.yml:137`).
  Lane A says the tag gate does not apply to the build step, so build scripts
  such as `beforeBuildCommand` see the secrets on every `master` push.
- Also (lane A): the minisign binary is fetched with `curl` (`ci.yml:243`, `:248`)
  without a checksum check shown.
- Remediation: restrict the signing step to tag refs, or use a protected GitHub
  environment. Pin and verify the minisign binary by checksum.

## F-24 Log sinks: a second plaintext file, default caps, release filter, leak-check gaps

- Severity: MEDIUM. Confidence: LANE-REPORTED (lane B correction), plugin
  source read locally (`tauri-plugin-log-2.8.0/src/lib.rs:50-51, 46-48, 514-516`).
- Evidence:
  - Every `log::` line also goes to `~/Library/Logs/in.paintkiduakan.master/PaintKiDukaan.log`.
    The plugin's default targets are stdout and the log directory, and `.target()`
    adds to them (lane B). The earlier claim that all logs go only to `session.log`
    was wrong.
  - The file-size cap is the plugin default of 40,000 bytes with `KeepOne`
    rotation. The app does not call `max_file_size` (grep). An earlier 10 MB
    figure was wrong. Whether `rotate_log` is ever called is unverified.
  - Release filtering is runtime only. `Cargo.toml` sets `log = "0.4"` with no
    `release_max_level_*` feature. `lib.rs:181` gates in code. Lane B says
    `docs/ReleaseLogPolicy.md` is wrong on this point. Any debug-level line
    compiled in is present in the binary.
  - Release persisted (warn or error) fields reviewed by lane B: `lib.rs:267`
    panic message; `ipc_auth.rs:873`, `:926`, `:932` command names; `security/mod.rs:124`
    `debug_report.evidence`; `db/mod.rs:315` migration warning (table and column
    names); `db/mod.rs:1546-1553` backup paths; `pin_entry.rs:167-174` duress
    wipe errors; `obs/mod.rs:112-125` audit mirror. Frontend warn or error:
    `App.tsx:212`, `:224`, `ItemSearchInput.tsx:249`, `pos/print.ts:55`, `:596`, `:780`,
    `barcodes/usePrintBatch.ts:45`, `:114`, `AppErrorBoundary.tsx:71` (message,
    stack, component stack).
  - Debug builds (Info, filtered out in release at `lib.rs:181`): `recovery.rs:172-176`
    logs PIN and passphrase lengths and the shop name; `recovery.rs:178` logs the
    absolute DB path. Lengths and names are not secrets, but the absolute path is
    a location leak in debug logs.
  - `scripts/leak-check.sh` scans only `log::(info|debug|trace)!` for
    `value|password|passphrase|secret|token|key=`. It skips `warn!` and `error!`,
    the levels that persist in release, and it skips `format!` interpolation.
    The check is therefore weaker than its name suggests.
  - Personal or auth fields in release logs: none confirmed by code. Field values
    inside `Error.stack` and printer or label error text from `pos/print.ts` remain
    unverified.
- Remediation: put a release level filter in `Cargo.toml` or the logger
  configuration. Set an explicit size policy for the log file. Remove the second
  file or document it. Extend the leak check to warn and error and to
  interpolation. Correct `ReleaseLogPolicy.md`.

## F-25 Uninstall and reset cover only part of app data (Windows code)

- Severity: MEDIUM. Confidence: LANE-REPORTED (code read; Windows runtime not
  checked).
- Evidence (lane B):
  - `installer/hooks.nsh` (tracked; gitignored status in the earlier draft was
    wrong for this file; lane B says it is present and tracked), lines `114-127`:
    `pkbPostUninstall` runs `RMDir /r "$APPDATA\in.paintkiduakan.master"` only if
    the wipe marker exists.
  - Logs use `dirs::data_local_dir()` (`lib.rs:146`), so on Windows they sit under
    `%LOCALAPPDATA%`, not `%APPDATA%`. Scheduled backups default to
    `data_local_dir()\paintkiduakan\backups` (`backup.rs:196-199`). The hook covers
    neither.
  - The marker is written by `write_wipe_marker` (`commands/updater.rs:236-259`).
    The marker is set only if the user earlier invoked `cmd_request_data_wipe`.
    Otherwise uninstall performs no data action. `install_cleanup.rs:76`
    deliberately skips the data-dir wipe.
  - `purge_app_data()` is referenced only in a doc comment (`anti_forensic.rs:314`).
    No caller found.
- Impact: after uninstall, logs and backups under `%LOCALAPPDATA%` can remain.
  Whether the user expects that is a product decision.
- Remediation: owner decision on uninstall scope. Document the current behavior.
  If the wipe is intended, extend the hook to `%LOCALAPPDATA%` and the backup
  directory, and test it on Windows.

## F-26 Idle lock depends on the frontend timer

- Severity: LOW. Confidence: LANE-REPORTED; runtime UNVERIFIED.
- Evidence (lane A): frontend idle lock at `App.tsx:121-122` (`THIRTY_SECONDS`,
  `FIFTEEN_MINUTES`) and `:269-305` (listeners, `lock()` IPC, then `setPhase("locked")`).
  Backend idle expiry is 30 minutes (`lockout.rs:41`), checked lazily in
  `build_session` (`lockout.rs:79-106`) and in `authorize` (`ipc_auth.rs:888`).
  No server-side timer exists.
- Gap: if the JS timer is suspended (sleep or throttle) and no IPC call arrives,
  the DB stays decrypted in memory. Whether the frontend polls `current_session`
  (`auth/session.rs:23-26`, public) was not checked.
- Remediation: add a backend timer, or make the frontend poll the backend
  session state. Test with sleep and throttle.

## F-27 PoC guards rewritten to current code (test status, not a security result)

- Severity: none as a security result. Test status: 10 passed, 0 failed
  (Verifier continuation, `cargo test --test poc_security`).
- History: the suite was 3 passed, 7 failed on stale assertions. The 7 stale
  asserts were inverted to current-guard locks; names kept; no skip, delete, or
  ignore added; historical context kept in comments. Diff touched
  `src-tauri/tests/poc_security.rs` only (314 additions, 243 removals, per the
  Verifier report). Production under `src-tauri/src/` untouched.
- Guards locked per test (Verifier report): S-2 authorize plus ACL plus roles;
  S-5 five PDE functions authorize plus Owner ACL; R-3 Windows and system tools
  via `sys_tool::resolve` with the bare blocklist enforced; R-4 signed and
  trusted derived from verifier status; R-15 `dpapi_keystore` declared, wired,
  machine ID plus entropy; A-10 plaintext refused, decrypt-then-tempfile-only;
  S-16 SecuritySettings Owner RoleGuard plus PDE and `set_setting` Owner ACL.
- Limit: these tests are STRING-ANCHORED source guards. They assert code shape,
  not runtime exploit resistance. They do not prove brute-force or PATH-hijack
  resistance. No full security approval follows from them.
- Earlier history kept: lane A ran `poc_s5_pde_commands_have_no_authorize` when
  it failed at `poc_security.rs:222` on two assertions false in the current
  code (`pde.rs:14` imports `ipc_auth`; `pde.rs:245`, `:282`, `:311`, `:330`,
  `:363` call `authorize`). The failure was classified test-debt, reported not
  hidden, and is now resolved by the rewrite.
- Earlier claim withdrawn: the earlier statement that PDE commands had no
  `authorize` check was false. See the corrections table.

## F-28 Updater check and apply are Stocker-level

- Severity: LOW. Confidence: LANE-REPORTED (`ipc_auth.rs:836-841` read by lane A).
- Evidence: `cmd_update_check` and `cmd_update_apply` have `min_role: Role::Stocker`.
  Any signed-in role can trigger a check or an apply.
- Mitigation: the bundled updater verifies the signature before install (see F-17,
  zip path). Apply still restarts the app and runs an update the signature check
  accepted.
- Remediation: owner decision on the minimum role for apply. Owner-only apply is
  the usual choice.

## F-29 macOS self-integrity check shells bare `codesign` (pending)

- Severity: PENDING, PATH-dependent. Confidence: source read (this package,
  `self_integrity.rs:378-394`); not runtime-tested.
- Evidence: `verify_authenticode_inner` on macOS calls
  `std::process::Command::new("codesign")` at two sites (`:382` for
  `--verify --deep --strict`, `:390` for `-dv`). The name is resolved through
  `PATH`, not an absolute path. A process with a controlled `PATH` could
  redirect the check to another binary.
- Qualifier: exploitability depends on who controls the environment the app
  launches in. On a normal macOS install `PATH` resolves to the system binary.
  This is a hardening gap, not a demonstrated bypass.
- Proposed (NOT implemented): use the absolute path `/usr/bin/codesign`. Owner
  approves any production change.
- No fix claim is made here. No runtime brute-force or hijack test was run.

---

## Withdrawn and corrected claims

These statements appeared in earlier drafts or lane reports and are now
retired or replaced. Do not cite them.

| Earlier claim | Status | Corrected statement | Evidence |
|---|---|---|---|
| F-34 (new) | n/a | Health screen Healthy and zero operational values are fixed literals, not measurements. Measured data is partly accurate and does not feed `overall` | `src-tauri/src/hardening.rs:115, 128, 155-164` |
| F-33 hostile wipe is an independent HIGH deletion path (earlier, inferred, "not traced") | REFUTED | No shipped hostile deletion path. `antitamper` is off by default and enabled only in a CI test step. `WipeData` only logs. Hostile item is a misleading UI label | `Cargo.toml` `:157, :167`; `ci.yml:66-67`; `security/mod.rs:110-117, 175-177`; `hostile_env.rs:232-241` |
| `read_lockout_from_keystore` has "14 calls" | WITHDRAWN | 14 grep hits = 1 definition, 3 imports, 1 re-export, 1 test, 8 real call sites | `evidence/lockout-reader-review.md` section 1 |
| No restart seed; restart resets the lockout counter (INFERRED, F-06) | WITHDRAWN | `app_bootstrap` seeds the in-memory counter from the persisted row. Restart does not clear the counter | `src-tauri/src/commands/auth/commands.rs:78-84` |
| `recovery.rs:454` and `session.rs:64` are expiry clears (F-05) | CORRECTED | `recovery.rs:454` is restore success. `session.rs:64` is verify success. Expiry clears are `commands.rs:146`, `commands.rs:560`, `session.rs:56` | `evidence/lockout-reader-review.md` section 1b |
| F-11 `set_recovery_passphrase` verify chain at `recovery.rs:349-368` | CORRECTED | Chain spans `recovery.rs:349-388`; unwrap at `:373` | `src-tauri/src/commands/recovery.rs:349-388` |
| F-11 limited to two raw calls | CORRECTED | Four owner-gated raw calls: `commands.rs:346`, `recovery.rs:373`, `pde.rs:341`, `pde.rs:374` | `evidence/lockout-reader-review.md` section 2 |
| F-02c precondition: attacker needs the owner's recovery passphrase | WITHDRAWN | The attacker builds a valid PKB1 envelope with an attacker-chosen passphrase. No owner secret is checked. Preconditions: IPC-capable caller and a readable PKB1 file. MEDIUM conditional | `src-tauri/src/backup.rs:318-360`; `src-tauri/src/commands/backup.rs:409-452`, `:439-441`; `src-tauri/src/security/acl_generated.rs:25` |
| "Command-level restore UNVERIFIED" for F-02a/F-02b/F-02c | RETIRED | Command pins (10, isolated, serial) pass and pin the defects as documented. Runtime bootstrap, keychain, and UI remain unverified | `tests/rust/backup_command_audit.rs`; Verifier command review |
| Keyed first-launch restore is "the only usable command route" | CORRECTED | It installs and migrates a DB when the test supplies the DEK. Product usability needs a keywrap that the restore does not write. Next launch maps to KeystoreError (code proof) | `db/keywrap.rs:216-231`; `commands/auth/commands.rs:61-73` |
| Argon2 parameters in the envelope are unbounded | WITHDRAWN | m at most 512 MiB, t at most 16, p at most 4 are enforced | `backup/envelope.rs:155-162` |
| Restore command requires an authorized session (earlier ACL note) | CORRECTED | `restore_into_first_launch` is public; `restore` is owner | `security/ipc_auth.rs:133-138` |
| First-launch restore guard protects an existing DB | CORRECTED | The guard checks the legacy name only. The wipe runs before decrypt. The derived DB is not touched, but a second DB can be written (F-32) | `commands/backup.rs:419-452`; `security/app_paths.rs:126-156` |
| `cmd_read_session_logs` readable by any signed-in role, including stocker | WITHDRAWN (F-13 retired) | Owner-gated. `require_auth` enforces ACL | `ipc_auth.rs:831-832`; `acl.generated.ts:193` says owner |
| PDE commands had no `authorize` call and were unprotected | WITHDRAWN | All PDE commands call `ipc_auth::authorize` and are Owner in the ACL. The claim came from the stale `poc_s5` | `pde.rs:245`, `:282`, `:311`, `:330`, `:363`; `ipc_auth.rs:719-731` |
| Staff raw KEK is a severe exposure that makes the offline attack faster | SEVERITY LOWERED | Raw KEK is Argon2id output. Exposure gives no faster guess. Defense in depth. Replace it anyway | Lane A; OWASP cheat sheet via lane A |
| Owner verifier is raw or directly comparable | CORRECTED | Owner verifier is `SHA-256(KEK)`. It is stored but never compared. The owner check is the AES-GCM unwrap | `keywrap.rs:165-172`; `wrap.rs:58-65`; `keywrap.rs:424-438`; `pin_entry.rs:49-79` |
| Six-digit exhaustion of about 5.8 days at 0.5 s per guess | RETIRED | Source comments only, unmeasured. No timing claim is supported | `kdf.rs:1-8`, `:28`; debug benchmark does not apply |
| Escalation is dead code with 480 attempts per day as a supported rate | RESTATED | Code path reads as ineffective. The 480 figure is arithmetic under no-rollback and no-benchmark assumptions, not a measured rate | `lockout.rs:135-142`; `keywrap.rs:414-417` |
| Backup plaintext in temp is HIGH and confirmed | SPLIT and DOWNGRADED | F-02a (functional HIGH, helper canary DONE, command level pinned). F-02b (functional HIGH restore failure). F-02c (MEDIUM conditional, crafted body only; no production path or history found). No confirmed normal-path backup plaintext leak | Canary session `ses_dd6f68db6ffehNtU5idrs6QoWb`; `commands/backup.rs:173-266`, `:352-399`, `:409-452`; `backup/snapshot.rs:17-43` |
| Bootstrap needed a crash-repair wipe of the family when the keystore had no keywrap row | WITHDRAWN | The branch was unreachable (`keywrap::read` maps no-rows to `NoKeywrap`, never `Db(QueryReturnedNoRows)`); it is now removed and bootstrap returns `KeystoreError` with data preserved | `db/keywrap.rs:226, 244`; `commands/auth/commands.rs:54-80` |
| Minisign key is an active signing key with forgery impact | DOWNGRADED to conditional | Hygiene HIGH. Forgery impact requires the key to be the active updater key and the passphrase to be cracked. Active CI key not visible | F-03; lane B `PRODUCTION-READINESS-AUDIT.md` check |
| Release log stripping of debug lines is done by the `log` crate | WITHDRAWN | Runtime filter only, no `release_max_level_*` feature | `Cargo.toml`; `lib.rs:181` |
| All logs go to `session.log` only | CORRECTED | Second plaintext file `PaintKiDukaan.log` under `~/Library/Logs` | Lane B; plugin source |
| Log file cap is 10 MB with rotation | CORRECTED | Plugin default 40,000 bytes, `KeepOne`. App does not set a cap | Plugin source `:46-48`; `lib.rs` grep |
| `write_wipe_marker` is only planned | CORRECTED | Exists and is registered | `commands/updater.rs:236-259`; `lib.rs:625` |
| `leak-check.sh` covers release leaks | CORRECTED | Covers only info, debug, trace; misses warn, error, interpolation | Lane B read of script |
| Release workflow is `release.yml` | CORRECTED | Only `ci.yml` exists | Lane A; directory listing |
| Lane B hit on a phone-shaped number in a test is a real user record | CORRECTED | Synthetic test fixture. Not a real record. Value not reproduced | Lane B classification |
| Lane B's earlier name of a synthetic seed row was printed | DISCLOSED | Names printed in a lane transcript. Synthetic seed data only. Not repeated here | Lane B disclosure |
| Lane B R-15 and NEW-V3 items from the older recheck file | CORRECTED | R-15 falsified. NEW-V3 is false for the keystore path (`commands/auth/keystore.rs:16` imports `dpapi_keystore`). NEW-V2 not verified | Lane B read of recheck JSON |

---

## Positive controls

These are read in code or reported by a lane. They limit risk. They do not
establish the whole system is secure.

- First launch refuses when a DB exists (`recovery.rs:137` onward).
- Owner PIN check tries every keywrap row with no early return (`pin_entry.rs:49-79`).
- Constant-time compare on the staff verifier (`commands.rs:603-604`, lane A);
  dummy KDF for unknown users (`:584-593`, lane A).
- Lockout enforced on unlock, login, `verify_owner_pin`, and recovery.
- Idle expiry checked server-side in `build_session` and `authorize` (F-26 for the timer gap).
- Plaintext keystore refused (`keystore.rs:169-175`, lane).
- Recovery passphrase minimum of 12 characters enforced backend-side (`recovery.rs:169`).
- PIN log lines record length only at release levels (`recovery.rs:173-176`).
- Dev bridge is debug-only and env-gated (`lib.rs:393-394`; `dev_bridge.rs:27`, verified).
- Release log level is error or warn in the configured policy (`lib.rs:83`, lane). See F-24 for the runtime-filter caveat.
- CI verify step is tag-gated and prints lengths, not values (`ci.yml:263-297`, lane A). See F-23 for the build step.
- SQLCipher raw-hex DEK in `Zeroizing` (`db/mod.rs:65-71`, lane B); `temp_store=MEMORY` (`:107`).
- Lock clears DB, session, and recovery passphrase (`commands/auth/commands.rs:297-299`, lane).
- No HTTP or telemetry crate in `Cargo.toml` beyond the updater endpoint (lane B).
- `localStorage` `pkb:` holds preferences only (`src/lib/storage.ts`, lane B).
- Updater signature verification precedes archive extraction (plugin `updater.rs:712`, `:899`, lane A).
- macOS FileVault is ON on the dev host (lane B, `fdesetup status`).

## Gaps that limit these findings

See `verification-matrix.md`. The main gaps: the backup canary continuation
and command-level restore trace are open; Windows runtime is not checked; no
release-mode KDF timing exists; no live lockout, wipe, or rollback test was run;
the production updater public key was not visible; and many artifact contents
were classified by category only.
