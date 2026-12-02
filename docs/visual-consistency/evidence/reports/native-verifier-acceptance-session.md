# Exported report: session ses_dd6e51994ffedY3UkCiRxPX3pO (Verifier acceptance of native verdicts, RAW)

Source: `opencode session export ses_dd6e51994ffedY3UkCiRxPX3pO` (approved temp folder; export sha256 f9c3eeabe69fc8d04629f73f38bf5bf8566e499542ecc5f6c5a5d685bc9abb95). Raw assistant text parts, unedited, kept for history. Tool-call parts omitted.

---

Security audit verify — read docs, source, canary tests.

Audit docs read. Now verifying claims and running canary.

Core checks done. Now spot-checking decisive source lines.

Status: DONE
Verdict: ACCEPT (report fidelity) / REJECTED (implemented product security — HIGH findings stand) / UNVERIFIED (broad coverage gaps below)

Result:
- Docs `docs/security-audit/{README,findings,verification-matrix,artifact-inventory}.md` fidelity verified. No 4-digit PIN, no 21-day, no raw secrets (only generic test vectors `000000`/`123456`/`999999` naming code-test inputs, findings.md:285), no overly broad secure-delete claims (explicit disclaimers findings.md:461-463, artifact-inventory.md:101-108), no anti-forensic/duress efficacy claims, no law-enforcement non-recovery guarantees. Severity downgrades and withdrawn-claims table accurate.
- Product security REJECTED for acceptance: F-01 HIGH (wipe no-PIN/no-backup), F-02a/F-02b HIGH functional (no working backup/restore path), F-02c MEDIUM conditional confirmed. All reproduced or code-confirmed, not headings-only.
- New canary 7/7 PASS fresh run (20.0s). Full Rust suite PASS: lib 389, rust 187, cross_os 15, sale-return 5+1, doctests 2 (1 ignored). Clippy clean (23.1s, no warnings). tsc -b exit 0.
- Stale `poc_security`: 3 pass / 7 fail, classified test-debt not security result. Targeted `poc_s5` FAIL confirmed at poc_security.rs:222 (stale `ipc_auth` assertion; `pde.rs:14` imports it, authorize calls at :245/:282/:311/:330/:363, ACL Owner at ipc_auth.rs:719-731). Full-suite 7 failures likewise stale PoC assertions (r3/r4/s2/a10/r15/s16). Reported, not hidden, not fixed (out of scope).

Evidence:
- Canary: `cargo test --test rust backup_snapshot_canary` → `7 passed; 0 failed` (src-tauri/tests/rust/backup_snapshot_canary.rs:91-287, fake canary only, tempdir only).
- Full: `cargo test` → lib `389 passed`, rust `187 passed`, cross_os `15 passed`, others pass, 0 failed outside poc suite.
- poc: `cargo test --test poc_security` → `3 passed; 7 failed`; `poc_s5` panics at `:222`.
- Clippy: `cargo clippy --all-targets` → Finished, no warnings.
- tsc: `pnpm exec tsc -b` → exit 0. pnpm lint/test not run (working tree dirty; see Remaining).
- F-01: commands/auth/commands.rs:100-119 (no-session guard only, inert ACL comment) + recovery.rs:21-50 (6-file remove list, no snapshot). No PIN/backup. Code only, not executed (destructive).
- F-02a: backup/snapshot.rs:17-43 (opens source unkeyed, DEK optional) + commands/backup.rs:519-524 legacy path + canary C1/C9. F-02b: restore gate backup.rs:377-387 unkeyed quick_check + post-swap :389-398 (no rekey/reopen). F-02c: conditional, passphrase-gated, no production path.
- F-03: `git ls-files -- minisign.key` → tracked; content never read. Forgery impact conditional (active CI key unverified).
- F-05/F-07: lockout.rs:135-142 backoff math + clear sites; kdf.rs:26-31 (64MiB/t3/p1); validate_owner_pin exactly-6 (lockout.rs:47-53, error.rs:62-63). Timing comments unmeasured; debug bench not a rate.
- F-08/F-09/F-24: scrub_now callers session.rs only; printing.rs:514-519 temp receipt no delete, no debug gate in body; plugin-log second file/dir caps lane-reported, source-greps consistent.
- F-17: NOT re-run (no network download per scope; no JSON in repo). Lane-reported 16 advisories remain UNVERIFIED here.
- Grep docs for `4-digit|21.day|irrecoverable|non.recover|guarantee` → only correct disclaimers. No secrets beyond test-vector names.

Remaining:
- Command-level `AppHandle` do_backup/restore/restore_into_first_launch UNVERIFIED (needs Tauri handle; owner-approved disposable-profile run). Final validation owner: Backend/General.
- Windows runtime (DPAPI, spool, NSIS hook, %LOCALAPPDATA%) UNVERIFIED. Owner: Windows QA.
- Release-mode KDF timing, live lockout escalation/rollback, idle-timer sleep test UNVERIFIED. Owner: General (disposable profile).
- cargo audit F-17 UNVERIFIED (not re-run; needs advisory DB). Owner: Security.
- pnpm lint + frontend test suite not run in this pass (tree dirty: M App.tsx/main.tsx, untracked SecurityPhaseShowcase). Owner: Frontend/Verifier before DONE.
- poc_security 7 stale failures need Tester rewrite. No security sign-off implied.

Reason: all assigned criteria evidence-backed; failures classified not hidden. Product REJECTED blocks overall acceptance until F-01/F-02a/F-02b fixed and command-level coverage run.

Repair (one, bounded): verification-matrix.md:88 + check-6 note ("This package did not re-run the tests" / "Tests not run here") now stale — Verifier ran canary 7/7, full cargo suite, clippy, tsc. Writer should update those two lines with exit codes above.

Final test validation — inspecting rewritten PoC guards and rerunning.

Status: DONE
Verdict: ACCEPT (test rewrite fidelity) / REJECTED (product security — F-01/F-02 HIGH remain) / UNVERIFIED (broad gaps unchanged)

Result:
- Tester rewrite valid. All 7 stale asserts inverted to current-guard locks, names kept, no skip/delete/ignore added, historical context kept in comments. Diff 314+/243- in `src-tauri/tests/poc_security.rs` only; `src-tauri/src/**` production untouched (status shows only pre-existing tree dirt + test files).
- Guards locked per test: S-2 authorize+ACL+roles (receipt/dev Cashier, raw Stocker); S-5 five PDE fns authorize + Owner ACL; R-3 Windows/system tools via `sys_tool::resolve`, bare-blocklist enforced; R-4 signed/trusted derive from verifier status, no `let signed = true`; R-15 dpapi_keystore declared+wired+machine-id+entropy; A-10 plaintext refused, decrypt-then-tempfile-only; S-16 SecuritySettings Owner RoleGuard + PDE/set_setting Owner ACL.
- Guard tests are string-anchored source guards, not runtime exploit proof. Label kept in report.
- Residual: macOS `self_integrity.rs:382,:390` bare `Command::new("codesign")` 2 sites confirmed. New pending finding, severity PATH-dependent. No production fix (read-only scope).

Evidence:
- `cargo test --test poc_security` → 10 passed, 0 failed (was 3/7). Includes rewritten 7 + untouched r1/s6/s1.
- `cargo clippy --test poc_security` → no warnings/errors.
- `pnpm exec tsc -b` → exit 0. `pnpm lint` → exit 0. `pnpm test` → 66 files, 571 passed.
- Full Rust reuse (production unchanged): lib 389, rust 187, cross_os 15, balance 5, null-date 1, doctests 2 pass (prior run this state). Correct count: PoC suite is 10 tests, not "7 fail stale" — stale framing retired.
- No keychain/native/active-profile writes; tests use tempdir/fake material. No browser/DB touch (General owns foreground).
- F-01/F-02 HIGH unchanged by this rewrite. No regressions introduced.

Remaining:
- Docs `docs/security-audit/**` test-matrix update (stale counts, new R-3 residual, guard-not-exploit label) — writer owner, not this pass.
- Command-level AppHandle backup/restore, Windows runtime, release KDF timing, cargo audit — still UNVERIFIED.
- R-3 residual codesign `/usr/bin/codesign` mapping — needs owner-approved production fix proposal.
- Final validation owner for product: Verifier/General on integrated state.

Reason: every criterion evidence-backed with exact exits. Report changes required in docs matrix; source-guard tests assert code shape, not actual brute-force/PATH-hijack resistance. No full security approval given.


Reading the evidence files and the production source they claim to cover.

Now checking hashes, counts, DB commit, and the override config against the copied files.

Copied JSON checks out. Rerunning cargo audit offline against the local DB to confirm counts, writing to temp only.

Cargo rerun matches. Running pnpm audit to temp next.

Pnpm rerun matches. Checking the KDF harness provenance and that nothing leaked into the repo.

Harness determinism is printed, not asserted. Running the existing release binary once to check the printed values.

Last check: the Windows zip ordering claim, against the plugin source in the local cargo registry.

Status: DONE
Verdict: ACCEPT (dependency and KDF evidence fidelity, with caveats). REJECTED remains for overall product security: F-01 and F-02a/F-02b HIGH are unchanged by this lane. Nothing here calls the product secure.

Result:
- Dependency evidence: counts, hashes, DB commit, and override config match the copied JSON and the local advisory DB. Fresh offline reruns match the same counts and advisory IDs.
- Correct counts: Cargo 16 vulns, 16 warnings (10 unmaintained, 5 unsound, 1 yanked), 617 deps. pnpm 56 advisories (2 critical, 19 high, 26 moderate, 9 low), 474 total deps, 7 prod-flagged (zod high 1; dompurify moderate 1, low 5), 49 dev-flagged.
- Overrides: `package.json` `pnpm.overrides` (xlsx only) is ignored by pnpm 11.9.0. Live overrides are in `pnpm-workspace.yaml` and `pnpm-lock.yaml` line 8 (xlsx, vite ^6.4.3, vitest ^3.2.6). Doc correction confirmed.
- Windows zip: signature first is confirmed in plugin source. `download()` calls `verify_signature` at `updater.rs:712`, `install()` is at `:718`, and `extract_zip` is at `:899`, reached via `install_inner`. Caveat: this is plugin code, not app code. App-side callers were not checked.
- DOMPurify: no non-test `dompurify` reference in `src/`. No non-test `.html(` call in `src/`. This is a limited finding: it does not prove library internals never reach it.
- KDF: production `derive_pin_kek` is the real code (`kdf.rs:27-31`, PIN 64 MiB / t=3 / p=1; RECOVERY 256 MiB). The temp harness uses a path dep on `src-tauri` with fixed fake input `bench-fixed-nonsecret-input` and salt 32×`0xA5`. Length is asserted (`main.rs:17`). Determinism is printed only, not asserted (`main.rs:27`).
- KDF rerun (this pass, same release binary, host load avg 8.98/13.18): PIN 96.3, 97.4, 100.2 ms; RECOVERY 440.7 ms. Recorded run: PIN 91.4/89.7/111.5 ms; RECOVERY 435.1 ms. Same order of magnitude. This is a timing observation, not an attacker rate.

Evidence:
- SHA-256 (copied files, recomputed): `cargo-audit-2026-11-30.json` `09da502d…5e71c`, 70,603 bytes. `pnpm-audit-2026-11-30.json` `92a97244…566c91`, 48,077 bytes. `kdf-release-timing.json` `ea71fb41c4e01ecc…` (prefix). All match `dependency-audit.md` §9 where cited.
- Advisory DB: `git -C ~/.cargo/advisory-db rev-parse HEAD` = `05e4504a7e156a2c313ce29dd5b4c15cd76ce1dc`, commit date 2026-11-29T23:07:58+01:00. Copied Cargo JSON shows `advisory-count` 1590 and the same commit.
- Cargo rerun: `cargo audit --no-fetch --json` (local DB, no network), exit 1, stderr 0 bytes. 16 vulns, identical sorted advisory IDs to the copied JSON, 617 deps, 1590 advisories, warnings 10/5/1. Its JSON had no `database.last-commit` field, so DB commit was verified via git only.
- pnpm rerun: `pnpm audit --json`, exit 1, stderr only the known `pnpm.overrides` WARN. Totals and severities match. Same 56 advisory keys. Prod-flag set of 7 matches.
- Repo: `git status` on `src-tauri/src`, `Cargo.toml`, `Cargo.lock`, `package.json`, `pnpm-workspace.yaml`, `pnpm-lock.yaml` is clean. No production or config writes by this lane.
- Temp outputs (not in repo): `$T/verif-cargo-audit.json` and `.err`, `$T/verif-pnpm-audit.json` and `.err`. `$T` is the approved opencode temp dir. No secrets or key material printed.

Corrections for Docs (distinct from the pending command-test work):
1. `dependency-audit.md` §2/§8: note the rerun JSON under `--no-fetch` lacks `database.last-commit`. Commit proof is `git rev-parse` only.
2. `kdf-release-timing.md` / `.json`: "self_checks … pass" for determinism is a printed `true`. Length is asserted. Reword to "printed true; length asserted".
3. Add the second observed run (96–100 ms PIN, 441 ms RECOVERY, under load 8.98/13.18) or state a single run only.
4. `dependency-audit.md` §6 claims installed `vite` 6.4.3 and `vitest` 3.2.7 from `node_modules`. Not re-verified here. Mark as lane-reported.
5. `dependency-audit.md` §5 claims zod imports in `src/App.tsx` and `src/lib/security/pin.ts`. Not re-grepped here. Mark as lane-reported.

Remaining:
- UNVERIFIED here: installed vite/vitest/zod versions and zod import sites (Docs/Security re-grep). Tauri/wry internals (cookie fork, url origin, rustls Debug). Windows install cfg for zip. App-side `install()` caller check. Release bundle contents. CI signing key and production updater pubkey. Latest-version comparison.
- Owner decisions, not automatic: zod 4.x major upgrade; remove `package.json` `pnpm.overrides` block (config owner change, then re-audit).
- Clean up prior-pass temp `/tmp/lint_out.txt` and the verif temp files above.
- Pending command-level `AppHandle` backup/restore, Windows runtime, and release KDF in-app route (`cargo test --release`): still open.
- If source or Cargo/pnpm lock changes, rerun scanners before reusing this result.

Reason: copied scanner JSON and KDF evidence verified against live local data, and reruns reproduce the counts and IDs. Results are point-in-time (DB 05e4504a…, 2026-11-30). Advisory reachability flags are not exploit proof. KDF numbers are a single-machine timing observation, not attacker cost. No full security approval.

Inspecting the command-audit test file and its registration before running anything.

The file is clear. Before running it, checking the handler paths it pins: keystore/keyring touches and the exact error strings.

Handler paths confirmed. Checking that the code reached by these commands never hits keychain, DPAPI, or the real profile.

Only the dpapi module touches keyring. None of the three command paths or `Db::open` reach it. Listing the tests without running them.

Ten ignored, zero run by default. Running the 10 audit pins in isolated HOME, serial, pinned toolchain.

All 10 pass. Checking the evidence: real-profile untouched, no canary/secret text in output, then removing my temp HOME.

Output clean: no canary text, no keyring mention. Checking the real profile read-only, then the helper canaries and default Rust suite.

Canary now reports 9 tests, not 7: two new `keyed_source_to_keyed_dest_*` tests appeared. Checking whether production source changed under this audit.

Production `src-tauri/src` is clean in git. The canary file was edited at 08:31:37, during this audit window. Running the remaining default-suite and clippy steps with a shell-safe command.

Default suite green at 189 passed, 10 ignored. Clippy shows one warning in the `rust` test target. Locating it.

Two warning sites are in the new test files. Pulling the exact messages.

Clippy now fails to compile the `rust` test target: `backup_snapshot_canary.rs:398` uses `PASS`, which is private to the audit module. The file is changing under me. Re-checking the compile state and mtime.

Build compiles again at 08:33:34, but `rust.rs` and the canary were both edited minutes apart by another lane. Confirming what the canary now contains at the flagged line.

The canary is now 10 tests and no longer references `PASS`, so it changed again mid-review. Pinning file hashes and rerunning the full set against this one state: default suite, clippy, canary, then the isolated audit.

Final state: default 190 passed / 10 ignored, canary 10/10, audit 10/10, clippy exit 0 with one warning. Locating that warning.

Status: DONE
Verdict: ACCEPT (backend command-level pin evidence). Product stays REJECTED: all 10 pins pass by reproducing defects. F-01, F-02a, F-02b, F-02c remain unfixed. Pass here means "defect still present as documented", not "fixed".

Result (10/10 pins pass, isolated HOME, serial):
- `backup_now` derived live DB: fails `"backup failed: no live database to back up"`, no envelope. Confirmed (backup.rs:220-223).
- `backup_now` legacy-name live DB: fails `"backup failed: rusqlite: backup is not supported with encrypted databases"`. Raw SQLCipher text reaches caller (backup.rs:250). Confirmed.
- `restore` plaintext envelope, derived DB only: decrypts, passes unkeyed quick_check, fails at `atomic_swap` with raw "No such file". Confirmed (backup.rs:377-389).
- `restore` plaintext envelope, legacy DB present: returns Ok, unkeyed file at legacy path, `.prev` kept. Confirmed (F-02c command level).
- `restore` keyed envelope, legacy DB present: `"backup failed: rusqlite: file is not a database"`, live file kept. Confirmed (F-02b).
- `restore` wrong passphrase: `"backup failed: decryption failed"`, live kept. Confirmed.
- `restore_into_first_launch` with derived DB present: succeeds, writes second DB at legacy name. Guard checks legacy path only (backup.rs:419-426). Confirmed. NEW finding: see Docs corrections.
- `restore_into_first_launch` keyed envelope: installs, `migrate_legacy_names` renames, `Db::open` with DEK works. Only usable command route. Confirmed.
- `restore_into_first_launch` plaintext envelope: after migration, unkeyed file at derived name, `Db::open` refuses, canary readable, not wiped. Confirmed (F-02c).
- `precondition_derived_name_differs_from_legacy_name`: passes.

Test inspection (before run):
- `isolated_app()` asserts canonical HOME under `temp_dir()` before any path use. Uses `mock_context` with identifier `in.paintkiduakan.master`. Does not call `app_bootstrap`.
- Keyring/DPAPI calls sit in `security/dpapi_keystore.rs` plus `pin_entry.rs`, `pde.rs`, `recovery.rs:515`, and `commands/auth/keystore.rs`. None are on the three command paths or `Db::open`. Inspected by grep, not by runtime trace.
- `Db::open(path, dek)` takes the key directly. No keystore read.

Evidence (exact):
- Default `cargo test --test rust backup_command_audit -- --list`: 10 tests listed. Default run: `10 ignored`, 0 run.
- Isolated run: `TMPDIR=$T HOME=$H RUSTUP_HOME=/Users/lucif3rhun1/.rustup CARGO_HOME=/Users/lucif3rhun1/.cargo cargo test --test rust backup_command_audit -- --ignored --test-threads=1`. Exit 0. `10 passed; 0 failed; finished in 86.13s` (final run). Output: `canary_hits=0`, `keyring` mentions 0. Full log: `$T/audit-run-final.txt`.
- Real profile: read-only check. `~/Library/Application Support/paintkiduakan` holds only `backups/` (mtime Jun 19, before this run).
- Default `cargo test --test rust`: exit 0, `190 passed; 0 failed; 10 ignored`.
- Helper canaries: `cargo test --test rust backup_snapshot_canary`: `10 passed; 0 failed`. Count is now 10, not 7 (see Reason).
- `cargo clippy --all-targets`: exit 0, 1 warning: `backup_command_audit.rs:88:5` `drop(state)` (`drop_non_drop`). Test-only, no product impact.
- Pinned hashes at final run: `tests/rust.rs` `982745c1…`, `backup_command_audit.rs` `8cbbadac…`, `backup_snapshot_canary.rs` `5377614d…`. `src-tauri/src` clean in git.

Remaining:
- Temp HOME dirs left in `$T` (`pkb-audit-home.4sxg` and the final-run dir; path in `$T/audit-home-path.txt`). Delete removal was rejected by shell permission. Owner or General removes them.
- Earlier `/tmp/lint_out.txt` from prior pass: remove.
- Not verified here: frontend display of raw errors; Windows DPAPI and spool; release build of these routes; Keychain-backed `dpapi_keystore` routes (not in these commands).
- Clippy warning fix: Tester (`drop(state)` at audit:88).

Docs and architect corrections (pending, not written by me):
1. Replace "backup/restore command-level UNVERIFIED" with the 10 pinned results above. Blanket "restore always broken" is wrong: keyed first-launch restore works (single usable route).
2. Mark F-02a command level CONFIRMED for both live-name branches. Include the raw-error mapping evidence.
3. Mark F-02b command level CONFIRMED: legacy-named keyed envelope fails at unkeyed gate; derived-only plain envelope fails at swap.
4. F-02c: command level CONFIRMED (legacy plain install; first-launch plaintext persists after migration). Still conditional on holding the passphrase.
5. NEW finding for Security severity: `restore_into_first_launch` is ACL `public` (ipc_auth). Its guard checks only the legacy file name. With the derived DB present, a public caller can write a second DB at the legacy path (test `first_launch_restore_ignores_derived_live_db_and_writes_legacy_path`). Severity and exploitability are Security's call.
6. Canary doc: 10 tests now (two `keyed_source_to_keyed_dest_*`, one `k1_wal_*`). Update the "7" references.
7. Note the clippy warning as test-only debt.

Reason:
- The canary and `rust.rs` changed during review by another lane. Canary mtime 08:31:37 and 08:33:33. A mid-review run failed to compile (`backup_snapshot_canary.rs:398` used `PASS`, private to the audit module). That error was gone by the final run. Final counts and results are pinned to the hashes above.
- Pins reproduce current behavior only. They are not acceptance tests and do not prove exploitability.
- No fix applied. No UI, browser, keychain, or real-profile writes. No secrets or canary values printed.

Starting with the current docs text and the code anchors, CodeGraph first.

The current docs already carry an F-32 and a rewritten F-02c. Locating those sections and the `envelope.rs` / `backup.rs` parser anchors.

F-02c and F-32 are concrete. Now checking each anchor against source: ACL, registration, the parser, the wipe, the decoy oracle, and the Tauri manifest and capabilities.

Parser bounds and the version split match the docs. Next: ACL, registration, the wipe and decoy-fallback paths, the keystore error path, and the Tauri manifest.

ACL, registration, capabilities, and CSP match. Redoing the `AppManifest` grep (zsh glob failed), then checking the wipe, decoy fallback, and keystore-error anchors.

The bootstrap branch at `auth/commands.rs:61-73` depends on what `read_keywrap_from_keystore` returns for a missing or empty sidecar. Checking that mapping and the unlock path's `db_path` origin.

Keystore path confirmed: a missing sidecar yields `NoKeywrap`, not the wipe branch's `Db(QueryReturnedNoRows)`, so bootstrap hits `KeystoreError`. Now the Tauri primary-doc claim on default command exposure, plus the `UnlockResult` origin.

Tauri's primary doc quote matches the F-02c wording and supports "no `AppManifest` means app commands are callable from all windows". One last read: the `pin_entry.rs` target selection for the decoy role.

Code path confirmed. Last step: doc consistency across all four security docs for old owner-passphrase wording and the other known stale claims.

Doc consistency found one live stale owner-passphrase line and two anchor path/line slips. Checking the clippy item and current line 88 state before writing up.

Status: DONE
Verdict: ACCEPT for F-02c and F-32 as a scoped source-audit report, with three material doc fixes below. Product remains REJECTED (F-01, F-02a, F-02b HIGH unchanged). Runtime bootstrap, unlock oracle, keychain, and UI stay unverified.

Result:
- F-02c correction holds. Attacker-chosen passphrase, no owner secret checked, AEAD success is the only gate after an unkeyed SHA-256 trailer. `decrypt_and_verify` is at `src-tauri/src/backup.rs:318-414`, not `commands/backup.rs`. Restore `ACL public` at `security/acl_generated.rs:25` and `security/ipc_auth.rs:137-138`. Handler body `commands/backup.rs:409-452` has no `authorize` call. Registration `lib.rs:582-583` sits inside the `invoke_handler` list (402+), with no `cfg` gate in 574-590.
- F-32 anchors verified in order: legacy-name guard `:419-426`, path/magic `:428-429`, `wipe_existing_setup` `:432`, passphrase decrypt `:439-441`. Wipe list `commands/recovery.rs:21-35` (legacy family plus fixed `pkb_cache_v2.db`). Migration only renames when `old && !new` (`security/app_paths.rs:130`, `:143`).
- Decoy oracle, code proof only: decoy PIN targets the decoy path (`security/pin_entry.rs:63`). If it was deleted, `commands/auth/commands.rs:179-185` opens the real path with the decoy DEK. `Db::open` error maps to `AppError::Db`, not `WrongPin`. Runtime still unverified.
- Keyed first-launch restore does not make a usable fresh install. The `.keystore` is wiped at `:432` and not rewritten. `open_keystore` (`commands/auth/keystore.rs:163-194`) creates an empty temp DB. `keywrap::read` maps no-rows to `NoKeywrap` (`db/keywrap.rs:216-231`), so bootstrap takes `KeystoreError` (`commands/auth/commands.rs:61-73`). Doc claim correct.
- Parser: `Argon2 m ≤ 524288 KiB (512 MiB)`, `t 1..16`, `p 1..4` (`backup/envelope.rs:155-162`). Version split confirmed: `validate_envelope_magic` accepts 1..10 (`commands/backup.rs:53`), reader requires `== PKB1_VERSION` (`envelope.rs:98-99`). Two distinct notes, both correct. `read_to_end` is unbounded (`backup.rs:327-328`).
- Tauri primary doc (fetched `v2.tauri.app/security/capabilities/`) quote: "By default, all commands that you registered in your app (using the tauri::Builder::invoke_handler function) are allowed to be used by all the windows and webviews of the app. To change that, consider using AppManifest::commands." `AppManifest` grep is empty in `src`, `build.rs`, `tests`. `capabilities/default.json` (windows `main`) grants core and plugin permissions only. CSP `script-src 'self'` at `tauri.conf.json:29`. Claim correct.
- Pins are not rerun, per direction. The earlier 10/10 result belongs to backup_command_audit.rs hash `8cbbadac…`. The file now hashes `078ee213…`. Line 88 `drop(state)` is gone, and focused `cargo clippy --test rust` is clean (no warnings). No runtime effect expected.

Doc fixes (material):
1. `verification-matrix.md:96` (C5): still says "Requires the recovery passphrase." Old owner-passphrase claim. Replace with: requires only a passphrase the envelope builder chose; no owner secret.
2. `findings.md:848` withdrawn table: `commands/backup.rs:318-360` → `backup.rs:318-360`. Path error.
3. `findings.md:223`: `backup.rs:326-328` → `backup.rs:327-328`. Line slip.

Minor, optional: `findings.md:226` "No rate limit on the IPC" is not backed by a grep. Mark as unverified or add the grep.

Evidence:
- Clippy focused: `cargo clippy --test rust` no warnings/errors (current state).
- Pins: 10/10 passed earlier on hash `8cbbadac…` (isolated, exit 0). Not repeated.
- Docs grep across README, findings, artifact-inventory, verification-matrix: F-02c/F-32 wording consistent except items 1-3. `REMEDIATION-PLAN.md` (outside the four) has no owner-passphrase claim.
- Side observation (no doc claim depends on it): the bootstrap wipe branch at `auth/commands.rs:61-73` matches `AppError::Db(QueryReturnedNoRows)`. `keywrap::read` never emits that, so the branch looks unreachable from this path. Architect/Security may want it.

Remaining:
- Runtime unverified: `app_bootstrap` with real keystore, decoy oracle, keychain prompts, UI after restore.
- The HIGH escalation condition in F-02c ("matching keystore in app dir") is conditional; not verified here.
- Pins tied to the old audit-file hash; rerun on final state if owner wants the hash pinned.
- Temp HOME dirs from earlier isolated runs still in `$T`; removal was blocked by shell policy. Owner or General removes.

Reason: all anchors checked against current source. Three doc corrections needed. No new exploit, no profile, IPC, or keychain access, no source/doc/key/history writes. This closes the security report's scoped source fidelity only, not a security approval.

@73@

Reading the component, both `loadString` helpers, the IPC wrapper, and the backend setter.

Component reads raw, not decoded, confirming the reported quote bug. Checking who uses each `loadString`, the existing `ShopSettings.test.tsx` contract, and the doc IDs the user named.

The named section is `REMEDIATION-PLAN.md §15` (line 397). Reading it, and the visual-consistency quote evidence, to check provenance.

§15 cites the Tester session, not the Designer session that the native review cites. Checking the remaining line anchors and running the checks in one batch.

All four checks pass. Two remaining items: whether `ses_dda1ddcf…` (the §15 visual-review ID) exists anywhere in the docs, and whether production source changed during this lane.

Status: DONE
Verdict: ACCEPT the five test pins as scoped source evidence. Not a product fix. One doc correction required: `REMEDIATION-PLAN.md §15` line 428 conflates two session IDs.

Result:
- Focused `pnpm vitest run tests/frontend/shop-name-json-setting.test.tsx`: exit 0, 5/5 pass.
- Full `pnpm test`: exit 0, 67 files, 576 tests pass, 0 fail (prior pass was 66/571; +1 file, +5 tests, matches).
- `pnpm exec tsc -b`: exit 0, 0 `error TS` lines.
- `pnpm lint`: exit 0. Only the known `pnpm.overrides` WARN.
- Real backend contract matches the test's assumption. `get_setting` returns `serde_json::to_string(v)` for stored values (`src-tauri/src/commands/settings.rs:124-128`). Missing key returns `Ok(String::new())`, not `null`.
- Test 1 (`"Paint House"` → `Paint House`) and test 3 (`"  Paint House"` → whitespace kept) are real decoding assertions on `loadString` (`src/lib/settings.ts:17-27`). Not tautological: JSON.parse produces the decoded value. Test 2 (fallback) passes via `!raw` in `loadString`, so it covers both `null` and `""`. Its premise (`null` for missing) is not the backend's exact value. Harmless, but the contract comment is inexact.
- KNOWN BUG component pins (`ShopInfoSettings` at `src/shell/routes/settings/ShopSettings.tsx:19`) mock only `ipc.getSetting`/`ipc.setSetting` (`../../src/shell/lib/ipc`), so components are real. `toast` is mocked (feedback module, not IPC; acceptable). The read is raw at `:26`. Save writes `setSetting("shop_name", '"Paint House" Ltd')` at `:85`. Both assertions are the defect text, so they pass while the bug exists. Pins prove the defect at the boundary only; no DB rows queried.
- Two `loadString` copies have the same logic but are not textually identical. `src/lib/settings.ts:17` and `src/shell/routes/settings/components/SettingsFields.tsx:29`. Callers differ: `printOrDownload.ts`, `HardwareSettings.tsx` use SettingsFields; `barcodes/seed.ts`, `BulkLabelsPage.tsx` use lib/settings. Dedupe must keep the falsy→fallback and JSON.parse-else-raw semantics.
- Existing `src/shell/routes/settings/ShopSettings.test.tsx:74` mocks `getSetting` returning raw `"Paint House"` (no JSON quotes). That contradicts the backend contract the new file pins. It passes either way.
- Unfixed raw readers the new file does not cover (source-confirmed): `src/shell/AppShell.tsx:126` (header `shop_name`, raw `ipc.getSetting`), `ShopSettings.tsx:27-29` (phone, gstin, address).

Evidence (provenance):
- `§15` (REMEDIATION-PLAN.md:397) cites Tester session `ses_dd532dee8ffexMIXbWGmxydorc` for the test file. That ID appears only in REMEDIATION-PLAN.md. Test file matches the 5 tests above.
- Visual quote evidence (`F1 literal quotes`, `native-review.md:11`) comes from Designer session `ses_dd534ec72ffeGgleTTVgNzB8iT` (`native-review.md:3`, `native-designer-session.md`). Separate source from §15's Tester citation.
- `ses_dda1ffae7ffelBF7UzIffyPKra` is the recapture session (`recapture-review.md:19`, `recapture-session.md:1`).
- `§15` line 428 says the native designer review is "session `ses_dda1ddcf4ffe7oN3kLit24I9zy`". That ID appears nowhere in visual-consistency docs. The designer session is `ses_dd534…`. Conflation; correct it.
- §15 anchors: `:19`, `:26`, `:85`, `src/lib/settings.ts:17`, `SettingsFields.tsx:29`, `AppShell.tsx:126` all match source. `:27-29` is accurate for phone/gstin/address. Loose only: `shop_name` is `:26` and phone/gstin/address are `:27-29`.
- Production source unchanged in this window: `ShopSettings.tsx` mtime Sep 26 03:27, `settings.ts` Jul 21, `SettingsFields.tsx` Jul 19, `AppShell.tsx` Sep 26 04:06, `commands/settings.rs` Sep 26 02:40. All predate this lane. No source, doc, or DB write made by me.

Remaining:
- Doc: `§15` line 428 session ID and ownership. Replace `ses_dda1ddcf…` with Designer `ses_dd534…` (or mark native review unpersisted). Keep Tester `ses_dd532…` for the test file.
- Test design (Tester, not this lane): known-bug pins encode the defect as passing. A fix flips them, and they are not `it.fails`. Consider `it.fails`-style or explicit `todo` so the suite stays honest. Not required for acceptance.
- Coverage gaps: no component test for AppShell header or ShopSettings phone/gstin/address raw reads. Existing `ShopSettings.test.tsx:74` uses raw-value mock.
- Code-derived (not runtime) propagation risk: after one Settings save with displayed quotes, stored `shop_name` would hold quote characters. Receipts (`printOrDownload.ts`) and labels decode via `loadString`, so they would show the quotes too. Conditional on user saving; DB row not queried. UI/data issue, not security.
- Not verified: whether `shop_name` is in the `state.settings` HashMap that `get_setting` reads (SQL-column path in `set_setting_impl`). Not traced.
- Native capture / UI runtime and `AppShell` runtime not verified. Designer batch 2 pending (per §15).

Reason: exact counts and exits from the four checks above; test assertions read against the component, IPC mock, helper, and backend return path. The five tests reproduce the reported defect at the IPC boundary. No product fix, no runtime proof, no security finding. Quote display is UI/data, not HIGH security.

@83@

Starting with the verdict package layout, counts, and the JSON schema.

Counts: 4 pass (all at 90), 16 revise (scores 78–89, all under 90), 0 fail. Checking the index, the PNG filenames, and dimensions.

Index claims need checking against the JSON, the PNGs, and the plan. One discrepancy already: `audit-items-list-light-1280` is listed as theme `dark`. Checking all 20 programmatically.

The PNG "missing" results come from my working directory, not the docs: the index paths are relative to `docs/visual-consistency/`, and `sips` confirmed all 20 files exist at 1280×800 or 1024×800. The theme mismatch is real. Re-checking paths from the correct root, then the plan links and the older manifest.

All 16 revise rows link to plan groups, and the capture numbers in the plan match the index. Reading the old manifest, the plan header, and the four representative screenshots.

The payment dialog shows the real dim backdrop, and the cart shows the Amount column clipped under a contained scrollbar. Two more checks: the brands-top image (for the top-vs-bottom claim), and the shop-info screenshot (its `pass 90` verdict should be checked against the visible quote text).

Shop-info's `pass 90` is design-only: F1 quotes are visibly present in the screenshot and excluded from the score, as documented. Last batch: plan source-file references, the canonical and fixture verdict counts, and the F1 wording in the plan.

Status: DONE
Verdict: ACCEPT for the 20-verdict artifact package, bounded scope. One metadata error must be fixed in `index.md`. Not a product approval, not a full native review.

Result:
- 20 JSON files in `native-verdicts/`. Every file has the identical six keys: `category_match`, `differences`, `reasoning`, `score`, `suggestions`, `verdict`.
- Counts: 4 pass, all at 90 (customers-list-populated, item-saved-detail, settings-shopinfo, unlock-customers). 16 revise, scores 78–89, all under 90. 0 fail.
- Index table: 20 rows. Score and verdict match the JSON in every row. Each row's stem matches its screenshot name. Viewport matches the filename in every row.
- Theme metadata error: `audit-items-list-light-1280` is listed as theme `dark` in `index.md`. Filename, `NATIVE-AUDIT-MANIFEST.md` ("light"), and JSON reasoning ("Light theme structure") all say light. Only that one row is wrong.
- PNGs: all 20 referenced files exist (checked from `docs/visual-consistency/`). Dimensions via `sips`: 1280×800 for 18 files, 1024×800 for `audit-items-list-dark-1024` and `audit-settings-appearance-dark-1024`. These match the viewport in the index.
- Plan: `pages/native-plans.md` has 11 groups. Those 11 match the index's group set. The 16 revise rows map to groups as: catalog-brands 2, items-list 1, shared-header-icons 2, settings-appearance 2, sales-cart 2, sales-list 1, item-form 2, vendor-form-dialog 1, payment-dialog 1, customer-detail 1, vendor-detail 1 = 16. No orphan groups, no missing group refs. The plan names 17 distinct `src/` files; all exist.
- Canonical verdicts: 106 JSON (`evidence/verdicts/`). Fixture verdicts: 24 JSON (`evidence/security-fixture-verdicts/`). Both match the index's statement.
- Screenshot SHA-256 (first 12 hex) for the four I viewed: payment dialog `cccfe94ecd1a`, brands-bottom `32b110f693d9`, brands-top `43b459512f93`, sales-cart `78ccc957c43d`, focus-ring `705ffdef9c6a`, shop-info `05b38fd3f45e`, items-list-light `0e5c7ff4c54e`.

Image inspection (read only; no browser, no native control):
- Payment dialog (`customer-payment-dialog-dark-1280`): real dim backdrop over the Customers page. Balance ₹2,450.00. Amount 0.00 default, UPI selected, Cancel and Record payment F9 visible. Dim backdrop claim holds. 0.00 default matches the manifest "No payment recorded"; I treat it as intentional.
- Brands bottom vs top (`catalog-brands-bottom` / `-top`): top shows heading, add-brand form, search, and first rows (Asian→Indigo). Bottom shows the table's last rows through Snowcem plus helper text. Different real content, not stale pixels. Claim holds.
- Sales cart (`sales-cart-dark-1280`): populated row (Test Emulsion 4 L, stock 20, qty 1, ₹2,450). The cart table has a contained horizontal scrollbar. The Rate column is clipped at the right and the Amount column is not visible. Matches score 78 and the plan's "Amount stays visible" requirement, which is unmet in this capture.
- Focus ring (`focus-ring-tab-vendor-dark-1280`): blue ring on the Phone field after Tab. Visual only, no AX proof. Claim holds as scoped.
- Row render (`customers-list-populated`, `sales-cart`): rows render natively. Superseded Obscura "empty body" claim holds.
- Shop info (`settings-shopinfo-dark-1280`): visible literal quotes in header, Shop name `" PKB Local Test Shop"`, Phone `"9876543210"`, Address `"Test Lane 1, Test City 123456"`. The JSON scores this `pass 90` and excludes F1 from the design score. Documented, consistent. Header quotes appear in every capture screenshot I viewed.

Evidence for provenance:
- Designer `ses_dd534ec72ffeGgleTTVgNzB8iT` is the producer named in `index.md`, `native-review.md:3`, `pages/native-plans.md`, and `reports/native-designer-session.md`. Consistent.
- `NATIVE-AUDIT-MANIFEST.md` is the complete manifest. `MANIFEST.md` in the same folder is marked "PARTIAL" (only locked screen captured; four views BLOCKED). It is a historical earlier state. Mark it superseded.

Remaining:
- Doc fix (material, index only): `index.md` row `audit-items-list-light-1280` theme `dark` → `light`.
- Doc fix (minor provenance, not product failure): `native-review.md:11` and `native-plans.md:97` say F1 runtime proof "not established" and quote the Designer's source-path guess. Add a link to `REMEDIATION-PLAN.md §15` (code + five pins). Keep "stored contents unverified".
- Doc fix (optional): mark `evidence/native-tauri/MANIFEST.md` as superseded by `NATIVE-AUDIT-MANIFEST.md`.
- Observation, not a doc fix: the POS sale card shows "Balance due —" for Test Customer A, while the Customers screen (`customers-list-populated`) shows ₹2,450.00 for the same customer and the bill shows Balance due ₹2,450.00. Cause not traced. Route to Frontend/data check.
- Not re-viewed here: light-theme header icon contrast (F2). The dashboard-light and items-list-light captures were not opened. F2 remains visual-only, unmeasured, no source fix.
- Not verified: stored contents of F1 quotes (see `REMEDIATION-PLAN.md §15`); AX focus state; WCAG; any 375 native claim (N/A).
- Pending: native batch 2 (concurrent, not reviewed here). Final native validation after batch 2 and the Designer/Docs follow-up.

Reason: counts, index-to-JSON, index-to-filename, plan links, and dimensions checked against files on disk. Four images inspected as representative evidence. Only one material metadata error found (theme). I did not repeat the full visual review.

@94@
