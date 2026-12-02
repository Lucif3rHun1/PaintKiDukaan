# Verification matrix

Status: COMPLETED scoped source audit with runtime gaps. Source fidelity ACCEPTED
with corrected anchors (Verifier, latest). F-33 added (HIGH conditional, duress path only; hostile deletion REFUTED; OPEN, CRITICAL prioritization; V33-V41). F-34 added (MEDIUM operational; source-confirmed; V42-V45). F-35 added (MEDIUM financial correctness; V46-V50). Lockout reader enumeration DONE (V27-V31). Product security REJECTED: F-01, F-02a,
F-02b stand at HIGH. Runtime gaps unchanged: bootstrap with a real keystore,
keychain, UI after restore, rate limiting (UNVERIFIED). Helper canary 10/10 and command
pins 10/10 (isolated, Verifier-reported). This matrix separates what this package
checked, what a lane reported, what the Verifier ran, and what is still
missing. A row marked "reported" is not re-verified here.

Current revision: 2026-12-01. The 595 / 70 frontend run below is HISTORICAL
(pre-current writes), not current green. No new full-suite claim is made here:
the Final Verifier (`ses_dd6e51994ffedY3UkCiRxPX3pO`) is ACTIVE on broad
integrated checks, results pending. Interim backend/frontend/test/CI state is
recorded in `evidence/interim-fail-closed-hardening.md` (lane-reported unless
marked source-read; not re-run by Docs).

Current frontend state (HISTORICAL 2026-11-30 run, final Verifier `ses_dd6e51994ffedY3UkCiRxPX3pO`, superseded by current writes): `pnpm test` 595 tests, 70 files, all pass; lint 0; tsc -b 0 (src only); build 0 in 5.43 s. Includes the F-35 and restore-frontend regressions (see Final validation). The paragraph below is the EARLIER 590 / 69 state, kept as history. Earlier Verifier-reported state (superseded):
Verifier-reported): `pnpm test` 590 tests, 69 files, 0 failed, including the 3 restore-form
audit tests (`tests/frontend/first-launch-restore-submit.audit.test.tsx`). The earlier
587 tests / 68 files (V39, security-policy-serialization.md) is HISTORICAL, before those
3 tests were added. The 3 restore tests pin the current bug as present with a mocked restore
call on a premature form submit. They are not a native Enter test and not a real restore.

## Scope and state

- Repo: `/Users/lucif3rhun1/Windows/Files/Scripts/PaintKiDukaan`. Snapshot 2026-11-30.
- Git: uncommitted working tree. This package did not stage, commit, or change any
  source or config. Write scope: `docs/security-audit/**` only.
- Platform: macOS (dev host). Windows is the production target and was not run.
- Lane A final text: message 34 (deepened pass). Lane B final text: message 55
  (bounded classification). Both lanes were read after their continuations
  completed.

## Raw exports (restricted; read this before handling)

- Export 1 (this round): `secaudit-v2/` under the approved temp directory, mode 700.
  Files: `laneA-raw.json`, `laneB-raw.json`, `laneA-text.md`, `laneB-text.md`, and
  two empty `.err` files. Raw JSON can hold the old test PIN.
- Export 0 (previous round): `secaudit/` under the same temp directory. Earlier
  attempt to delete it was blocked by a configuration policy. It still exists.
- This package did not attempt to delete either directory again, to avoid a policy
  bypass. The owner or parent must remove both after the Verifier pass.
- Nothing from the raw exports is in the repo. The four documents here were
  written from sanitized text. The lane reports' sensitive literals were not
  copied, and the old test PIN value is not in these documents.
- A lane transcript printed a few synthetic seed names during the classification
  pass (disclosure recorded by lane B). They are not real data and are not repeated.

## Checks run in this package

| # | Check | Command or method | Result | Used for |
|---|---|---|---|---|
| 1 | Export lane A | `opencode session export ses_dd6fa629dffe3urPDwxwj5YzFp` | Exit 0. 36 messages. Updated timestamp matches the final lane | Source of lane A |
| 2 | Export lane B | `opencode session export ses_dd6fa1ab9ffekiKmm17y6uOxuB` | Exit 0. 57 messages | Source of lane B |
| 3 | Extract assistant text | Python JSON parse; `text` items of assistant messages | Lane A: 30,186 characters. Lane B: 26,205 characters. Both extracts were read in full | Corrections and final findings |
| 4 | `validate_owner_pin` body | Read `src-tauri/src/commands/auth/lockout.rs:44-63` | Exact 6 ASCII digits: `pin.len() != 6 \|\| !all(is_ascii_digit)` → `InvalidPinFormat` | F-05 note |
| 5 | Error text | Read `src-tauri/src/error.rs:55-70` | `#[error("PIN must be exactly 6 digits")] InvalidPinFormat` at lines 62-63 | F-05 note |
| 6 | PIN tests | Read `lockout.rs:318-357` | `test_validate_owner_pin_accepts_six_digits` (lines 325-329: `000000`, `123456`, `999999`). `test_validate_owner_pin_rejects_bad_formats` (lines 331-353: `12345`, `1234567`, `12345a`, `abcdef`, empty). Read here; execution covered by the Verifier full run (V2) | F-05 |
| 7 | Recovery PIN validation | Read `commands/recovery.rs:396-409` | `validate_owner_pin(&new_pin)?` at line 402 | F-05 note |
| 8 | KDF comments | Read `crypto/kdf.rs:1-8`, `:26-31` | Module comment: "~0.5 s/row"; "6-digit space... ~6 days". Comments only; no benchmark behind them | F-07; retired as supported claims |
| 9 | PDE authorize calls | Read `security/pde.rs:14`; grep `ipc_auth` in `pde.rs` | `use crate::security::ipc_auth;` at line 14; `ipc_auth::authorize` calls at lines 245, 282, 311, 330, 363 | F-27; corrections table |
| 10 | PDE ACL | Read `security/ipc_auth.rs:715-731` | `get_pde_status`, `provision_decoy_db`, `change_decoy_pin`, `change_duress_pin` are `Role::Owner` | F-27; corrections table |
| 11 | Stale PoC test body | Read `tests/poc_security.rs:215-232` | First assertion: `pde_rs` must not contain `use crate::security::ipc_auth`. Second: must not contain `authorize`. Both are false now | F-27 |
| 12 | Session-log ACL | Read `ipc_auth.rs:829-833` | `cmd_read_session_logs` min_role `Role::Owner` | F-13 retired |
| 13 | `scrub_now` callers | Grep `scrub_now\(` in `src-tauri/src` | Callers only in `session.rs` (lines 148, 287). None in lock path | F-08 |
| 14 | Lockout clear callers | Read `session.rs:50-70`; grep `clear_lockout` | `clear_lockout` at `session.rs:56` and `:64`; `commands.rs:146` (unlock) | F-05 |
| 15 | Minisign tracking | `git ls-files -- minisign.key` | Returns `minisign.key` (tracked, repo root). Content not read | F-03 |
| 16 | CSP presence | `grep '"csp"' src-tauri/tauri.conf.json` | CSP present at line 29 | F-20 |
| 17 | Mapping of `commands/auth` | Directory listing | `commands/auth/` is a directory | F-20 |
| 18 | Prior `scrub_now` and log-cap claims | Reviewed text | Retained as corrected | Corrections table |

## Lane-reported checks (not re-run here)

| # | Check | Lane | Result as reported | Status here |
|---|---|---|---|---|
| L1 | `cargo test --lib crypto::kdf::tests::pin_kek_is_deterministic -- --exact` run 3 times (debug profile; 2 derivations per run, 6 total) | A | Internal 3.23 s, 3.45 s, 3.20 s. Wall 19,632 ms (incl. compile), 4,559 ms, 3,537 ms | Reported. **Debug only, not a release guess rate** |
| L2 | `cargo test --lib` bounded set: `lockout::tests::test_validate_owner_pin_*`, `test_max_failed_attempts_is_five`, `test_lockout_backoff_schedule_matches_spec`, `crypto::kdf::tests` | A (earlier pass) | 12 passed, 0 failed | Reported. Keyring-writing tests skipped by the lane |
| L3 | `cargo test --test poc_security poc_s5_pde_commands_have_no_authorize` | A | **FAILED** at the first assertion (`poc_security.rs:222`, ipc_auth import check). The `authorize` assertion also fails | History. Superseded by the Tester rewrite (V9): 10 passed, 0 failed. Baseline 3 passed, 7 failed kept for the record |
| L4 | `cargo audit --json` from workspace root | A (rerun 2026-11-30, dependency lane) | Exit 1. 16 vulnerabilities; 16 warnings (10 unmaintained, 5 unsound, 1 yanked); 617 lockfile deps; advisory DB `05e4504a…` (1,590). Output copied to `evidence/cargo-audit-2026-11-30.json` | Counts verified from the copy (V13). Independently reran by the Verifier with `--no-fetch` (V16): same 16 IDs, 617 deps, DB 1,590. Accepted |
| L5 | `cargo tree -i libsqlite3-sys@0.38.1 -e normal,build,dev` | A | `rusqlite v0.40.1` → app | Reported |
| L6 | `cargo tree -i rustls@0.23.41 -e normal,build,dev` | A | `tauri-plugin-updater` → `reqwest` → app; also `rustls-platform-verifier`, `tokio-rustls` | Reported |
| L7 | `cargo tree -i zip@4.6.1 -e normal,build,dev` and `--target all -e all` | A | Normal: nothing. With all targets and all edges: `tauri-plugin-updater` `zip` feature ← app default feature | Reported |
| L8 | Plugin source read: `tauri-plugin-updater` `updater.rs:712` (`verify_signature`), `:718` (`install`), `:899` (`extract_zip`) | A | Signature check precedes extraction | Reported (plugin source at the version in the lock) |
| L9 | OWASP Password Storage Cheat Sheet fetch | A | Argon2id minimums 19 MiB/t=2/p=1 or 12 MiB/t=3/p=1. "Less than one second" guidance | Reported |
| L10 | Tauri logging doc fetch: https://v2.tauri.app/plugin/logging/ | B | Fetched successfully | Reported |
| L11 | Local read of `tauri-plugin-log-2.8.0` source (`lib.rs:50-51`, `:46-48`, `:514-516`) | B | Default targets stdout and log dir; `DEFAULT_MAX_FILE_SIZE = 40000`; `KeepOne`; `.target()` only pushes | Reported |
| L12 | Apple APFS and FileVault primary pages | B | HTTP 429 twice. Not fetched | **Unverified**. Do not treat search excerpts as established |
| L13 | SQLCipher backup docs | B | Excerpts only (zetetic.net, SQLCipher issues) | **Unverified** in full |
| L14 | macOS read-only: `fdesetup status`, `tmutil destinationinfo`, `tmutil isexcluded`, `mdutil -s /`, `tmutil listlocalsnapshots /` | B | FileVault on; no destinations; data dir `[Included]`; Spotlight indexing enabled; three `com.apple.os.update-*` snapshots (truncated) | Reported |
| L15 | Artifact category scans (`api_key`, GST, phone-shape, key-header, token shapes) | B | `api_key` hits: substring `dpapi_keystore` (false positive) plus test fixtures and docs. GST: 5 files, placeholders and fixtures. Phone-shape: 39 files, synthetic seeds and fixtures. Private-key headers: 0 in searched trees. Minisign secret-key header: 3 files. Token shapes: 0 | Reported. No values reviewed |
| L16 | Two WebKit identifiers, three DB generations, orphan WAL/SHM, `session.prev.log`, `.tm` | B | Metadata only | Reported. Contents not read |
| L17 | `src-tauri/src/.omc/state/sessions/*` | B | Three files inside the source tree, gitignored, untracked | Reported. Contents not read |
| L18 | `cmd_update_check` and `cmd_update_apply` min role | A | `Stocker` (`ipc_auth.rs:836-841`) | Reported |
| L19 | CI read (`.github/workflows/ci.yml`; names only) | A | `ci.yml:137` build job condition; `:243`, `:248` curl fetch; `:263-297` tag-gated verify step; `:311-314` build step with secrets | Reported |

## Backend canary, final report (DONE, no production changes)

Final report from `ses_dd6f68db6ffehNtU5idrs6QoWb`, read in this package. The
canary added `src-tauri/tests/rust/backup_snapshot_canary.rs` (7 tests) and 3
lines of module registration in `src-tauri/tests/rust.rs`. No production files
were touched. No live database, keychain, or session was touched. The Verifier
fresh-ran the canary: 7 passed, 0 failed (see V1).

| # | Item | Reported result | Status here |
|---|---|---|---|
| C1 | Keyed source plus DEK through `snapshot_via_backup_api` | `Err("rusqlite: backup is not supported with encrypted databases")`. Destination 0 bytes. No envelope. No canary reaches disk | F-02a. Pins: rusqlite 0.40.1, libsqlite3-sys 0.38.1 (bundled SQLCipher, SQLite 3.51.3). Enforcement: `sqlcipher/sqlite3.c:84496` |
| C2 | Probe matrix (same temp dir, fake canary string, random keys) | Keyed src + DEK: Err, dest 0, no canary. Keyed src, no DEK: `Err("rusqlite: file is not a database")`. Plain src, no DEK: Ok, plaintext header, canary in clear. Plain src + DEK: same mixed-state error as C1 | F-02a, F-02c. The plaintext case needs an unkeyed source, which `Db::open` never produces |
| C3 | Legit keyed envelope through `decrypt_and_verify` plus unkeyed `quick_check` | Decrypts fine, then fails the unkeyed gate with "file is not a database" before any swap. Same bytes open with the DEK | F-02b. `restore` rejects legit envelopes |
| C4 | `atomic_swap` on an absent legacy live path | `Err`, installs nothing, candidate left in place | F-02b. `restore` fails at the swap on migrated installs |
| C5 | Crafted plaintext envelope (standalone `encrypt_snapshot` on a plaintext file) | Envelope carries no canary bytes. Wrong passphrase fails. Right passphrase yields an unkeyed file that passes the unkeyed `quick_check` and installs. Header `SQLite format 3\0` | F-02c. Requires only an artifact-builder-chosen passphrase; no owner recovery secret is required. No production path or `git log -S` history found that creates such a body |
| C6 | Post-swap state, plaintext body | `Db::open(live, dek)` returns `Err`. The canary stays readable without a key. The file is not wiped (wipe runs only after a successful key read) | F-02c |
| C7 | `restore` post-swap trace (`commands/backup.rs:389-398`) | `atomic_swap`, drop, `Ok(())`. No rekey, reopen, or reset. Source read only. Actual `AppHandle` command invocations UNVERIFIED | F-02b, F-02c |
| C8 | `restore_into_first_launch` | No `quick_check` (`commands/backup.rs:409-452`). Keyed envelopes would install there. Source read only, not command-tested | F-02b |
| C9 | `do_backup` live-path resolution | `resolve_live_db_path` returns legacy `paintkiduakan.db` (`commands/backup.rs:519-524`). `migrate_legacy_names` (`lib.rs:159`) renames it at startup. Source read only, not run | F-02a. Migrated installs likely fail earlier with "backup failed: no live database to back up" |
| C10 | `restore_envelope` helper (`backup/restore.rs:36-86`) | Exists as a `pub` helper with the same decrypt, unkeyed gate, and swap steps. The `commands/backup.rs` `restore` path implements its own inline version; it does not call this helper (grep: no caller in `commands/`) | Caller trace. Command behavior in F-02b and F-02c refers to the inline path |
| C11 | Frontend test suite | 571 passing, from the last visual pass (parent-reported). Not a fresh security-Verifier run | Not re-run here. Not used as evidence. A dirty tree alone does not block a run, but this pass did not run it |
| C12 | Canary test count | 7 passing. The earlier interim report said 4; three tests were added (post-swap refusal, legit keyed-envelope gate, absent-legacy swap). Verifier fresh-ran 7/7 (V1) | Supersedes the old "4 pass" figure |
| C13 | Raw SQL errors to the frontend | `err_str` returns `BackupError` Display. Rust-side strings reach the frontend raw. Own messages such as "backup failed: no live database to back up" are not raw SQL. Conflicts with `src-tauri/AGENTS.md` rule 6 | F-02a secondary. Not fixed |

## Final Verifier run (DONE, from `ses_dd6e51994ffedY3UkCiRxPX3pO`)

Read in this package from the Verifier's final report (msg 14). Exact commands
and results as reported; nothing re-run or reworded beyond format:

| # | Command | Result as reported |
|---|---|---|
| V1 | `cargo test --test rust backup_snapshot_canary` | 7 passed, 0 failed (20.0 s). Fake canary string only, tempdir only |
| V2 | `cargo test` (full suite) | lib 389 passed, rust 187 passed, cross_os 15 passed, sale-return 5+1 passed, doctests 2 passed (1 ignored). 0 failed outside the poc suite |
| V3 | `cargo test --test poc_security` (first pass) | 3 passed, 7 failed. `poc_s5` panics at `poc_security.rs:222`. Failures classified as stale PoC assertions (r3, r4, s2, a10, r15, s16), not security regressions. Reported, not hidden. No fix applied in that pass. Baseline kept for the record; superseded by V9 |
| V4 | `cargo clippy --all-targets` | Finished, no warnings (23.1 s) |
| V5 | `pnpm exec tsc -b` | Exit 0 |
| V6 | `pnpm lint`, frontend test suite | NOT run in the Verifier pass (working tree dirty: modified `App.tsx`/`main.tsx`, untracked `SecurityPhaseShowcase`) |
| V7 | `cargo audit` (first Verifier pass) | NOT re-run by that pass. Superseded by the dependency lane rerun (L4, V13) and the Verifier rerun (V16) |
| V8 | Fidelity spot checks | No 4-digit PIN, no 21-day figure, no raw secrets (only test-vector names `000000`/`123456`/`999999` at findings.md:285), no broad secure-delete or non-recovery claims, no duress efficacy claims. Severity downgrades and the withdrawn-claims table check out |
| V9 | `cargo test --test poc_security` after Tester rewrite | 10 passed, 0 failed (7 rewritten stale asserts inverted to current-guard locks plus 3 unchanged: r1, s6, s1). Names kept; no skip, delete, or ignore; historical context kept in comments. Production under `src-tauri/src/` untouched. String-anchored source guards, not runtime exploit proof |
| V10 | `cargo clippy --test poc_security` | No warnings or errors (as reported) |
| V11 | `pnpm exec tsc -b`, `pnpm lint`, `pnpm test` (fresh) | tsc exit 0, lint exit 0, 571 tests passed across 66 files. Last visual pass also reported 571; this run is fresh |
| V12 | Full Rust suite reuse (production unchanged since first pass) | lib 389, rust 187, cross_os 15, balance 5, null-date 1, doctests 2 passed. Prior-run figures reused, not re-run in the continuation |
| V13 | Dependency lane evidence (`ses_dd6fa629dffe3urPDwxwj5YzFp`), verified from copied JSON | Cargo: 16 vulnerabilities, 16 warnings (10/5/1), 617 deps, DB `05e4504a…` (1,590). pnpm 11.9.0: 56 advisories; critical 2, high 19, moderate 26, low 9; prod-flagged 7 (zod high 1; dompurify moderate 1, low 5); dev-flagged 49. JSON parse OK. Copies: `evidence/cargo-audit-2026-11-30.json`, `evidence/pnpm-audit-2026-11-30.json`. Scanners NOT re-run by this package |
| V14 | `pnpm --version`; `package.json` and `pnpm-workspace.yaml` overrides; `node_modules` versions | pnpm 11.9.0. `package.json` `pnpm.overrides` (xlsx) ignored; `pnpm-workspace.yaml` overrides effective (xlsx, vite, vitest). Installed vite 6.4.3, vitest 3.2.7, zod 3.25.76 |
| V15 | Source greps (non-test) | `.html(` none in `src/`. `zod` imported in `src/App.tsx`, `src/lib/security/pin.ts`. `jspdf` imported in `src/pos/print.ts`, `src/lib/pdf.ts`. `fork()`, `zip::` none in `src-tauri/src`. `tauri-plugin-updater = "2"` at `src-tauri/Cargo.toml:42` |
| V16 | Verifier independent Cargo rerun (`cargo audit --no-fetch --json`, local DB) | Exit 1; stderr 0 bytes; 16 vulnerabilities; same sorted advisory IDs as the copied JSON; 617 dependencies; 1,590 advisories; warnings 10/5/1. The output has NO `database.last-commit` field. DB commit `05e4504a…` proven by `git -C ~/.cargo/advisory-db rev-parse HEAD` only. Not fabricated | Reported by the Verifier; accepted |
| V17 | Verifier independent pnpm rerun (`pnpm audit --json`) | Exit 1; stderr only the known `pnpm.overrides` WARN; 56 advisories; critical 2, high 19, moderate 26, low 9; prod-flagged 7; dev-flagged 49; same advisory keys and prod-flag set | Reported by the Verifier; accepted |
| V18 | Verifier KDF independent observation (same release binary, load 8.98/13.18) | PIN 96.3, 97.4, 100.2 ms; RECOVERY 440.7 ms. Compile excluded. Fake input and fixed salt. Recorded in `evidence/kdf-release-timing.json` under `independent_observed_run`. Original run preserved | Reported by the Verifier; Docs wrote the record. Not an attacker cost |
| V19 | Harness source read (`$TMPDIR/opencode/kdf-timing/src/main.rs`, read only) | Determinism is PRINTED (`self-check determinism_pin=… len=…`), not asserted. The length is asserted (`assert_eq!(k.len(), 32)` in `time_one`). Corrected in `kdf-release-timing.{md,json}` | Docs (this pass) |
| V20 | Docs-scope re-verification (this pass) | `node_modules`: vite 6.4.3, vitest 3.2.7, zod 3.25.76. Non-test imports: zod in `src/App.tsx`, `src/lib/security/pin.ts`; jsPDF in `src/pos/print.ts`, `src/lib/pdf.ts`; no non-test `.html(` in `src/`; no non-test `dompurify` reference. JSON copies SHA-256 match `dependency-audit.md` §9 | Docs (this pass) |
| V21 | Latest Verifier command review (`ses_dd6e51994ffedY3UkCiRxPX3pO`, 66 msgs, re-exported this pass) | Isolated HOME, serial: 10 command pins PASS (reproduce defects as documented). Default `cargo test --test rust`: 190 passed, 10 ignored. Helper canary 10/10. Clippy: the test-only `drop(state)` warning is gone (grep count 0 this pass; Fixer-reported fix). Keychain, bootstrap, and UI not covered | Verifier-reported; command-pin count and clippy-zero grep verified here |
| V22 | Restore collision lane (`ses_dd6fa629dffe3urPDwxwj5YzFp`, 58 msgs, exported this pass) | Source reads: `commands/backup.rs:34-58`, `:284-302`, `:419-432`, `:439-441`; `backup/envelope.rs:85`, `:155-162`; `backup.rs:326-329`; `security/app_paths.rs:126-156`; `commands/recovery.rs:21-35`; `db/keywrap.rs:216-231`; `commands/auth/commands.rs:55-75`, `:180-190`; `security/pde.rs:259-264`; `build.rs`; `capabilities/default.json`; `security/acl_generated.rs:25`; `security/ipc_auth.rs:133-138`. Each cited line re-read by the Docs pass | Verified by the Docs pass (this pass) |
| V23 | Tauri 2 capabilities documentation (fetched this pass, `https://v2.tauri.app/security/capabilities/`) | Default: all commands registered in `invoke_handler` are allowed from all windows and webviews. Restriction via `AppManifest::commands`. Repo has no `AppManifest` (grep) | Fetched this pass |
| V24 | Trust-boundary grep | `AppManifest` not present in `src-tauri` (*.rs, *.json). `build.rs` = `tauri_build::build()` plus RBAC codegen | Verified this pass |
| V25 | Keywrap bootstrap trace (code proof) | `keywrap::read` maps no-row to `NoKeywrap`. Bootstrap wipe branch matches `Db(QueryReturnedNoRows)` only. `NoKeywrap` returns `KeystoreError` with data preserved. Runtime NOT executed | Verified by source read this pass |
| V26 | Command-pin file provenance and clippy state | `src-tauri/tests/rust/backup_command_audit.rs` is now SHA-256 `078ee213…` (current file, computed this pass). The Verifier-pinned hash `8cbbadac…` belongs to the earlier version that contained a no-op `drop(state)`, which clippy flagged (`drop_non_drop`). The Fixer removed that no-op. The pin count stays 10. `8cbbadac…` is historical provenance from the Verifier report, not re-run here. Clippy-clean is Fixer- and Verifier-reported; not re-run in this pass. Test-behavior is unchanged by a no-op removal | Verifier-reported; hash computed this pass; not re-run |
| V27 | Lockout reader enumeration (`ses_dd6fa629dffe3urPDwxwj5YzFp` final, "Close lockout reader evidence gap") | `read_lockout_from_keystore`: 14 grep hits = 1 definition, 3 imports, 1 re-export, 1 test, 8 real call sites. Seed at `commands/auth/commands.rs:78-84` (only seed site). Full table in `evidence/lockout-reader-review.md` | Security lane-reported; line anchors re-checked by Docs this pass. DONE |
| V28 | Counter reset and expiry sites (Docs re-check) | Expiry clears: `commands.rs:146`, `commands.rs:560`, `session.rs:56`. Success clears: `commands.rs:229`, `commands.rs:628`, `session.rs:63`, `recovery.rs:454`. Wipe: `lockout.rs:163` | Docs re-check of anchors this pass; corrects the earlier `recovery.rs:454` and `session.rs:64` expiry claim |
| V29 | Raw PIN unwrap callers (F-11) | `commands.rs:346`, `recovery.rs:373` (chain `recovery.rs:349-388`), `pde.rs:341`, `pde.rs:374`. Owner-gated. No counter. `verify_owner_pin` is the only lockout-aware owner check; its only caller is `return_sale.rs:704` | Source re-check by Docs (anchors listed in `evidence/lockout-reader-review.md` section 2) |
| V30 | Test-name check: `counter_survives_restart` | NOT PRESENT in `src-tauri/src` or `src-tauri/tests` (grep). It is a PLANNED test, not an existing regression test. An earlier request to retain it as existing is not supported by the tree | Docs grep this pass |
| V31 | Envelope census (header-only, point-in-time, scoped) | Default backup target 0 files; app-data dir 11 top-level files, 0 PKB1 magic (first 8 bytes only); legacy dir 0; repo fixtures 0. Windows and home-wide NOT scanned. Zero PKB1 in scanned locations is NOT a guarantee elsewhere | Lane census; scope disclosed in `evidence/lockout-reader-review.md` section 4 |
| V32 | Frontend fresh check (shop-name quote addendum) | Docs focused run `pnpm vitest run tests/frontend/shop-name-json-setting.test.tsx`: 5 passed, 0 failed. Verifier `ses_dd6e51994ffedY3UkCiRxPX3pO` (latest): focused 5/5; full `pnpm test` 67 files, 576 tests pass, 0 fail; `pnpm exec tsc -b` exit 0; `pnpm lint` exit 0. Backend `get_setting` missing key returns `""` (`src-tauri/src/commands/settings.rs:126-127`). Pass counts are not fixed-state proof | Docs run this pass; Verifier-reported counts |
| V33 | F-33 source chain (Docs re-check, this pass) | `src/shell/lib/ipc.ts:242-259` (inline `Boolean`/`Number`/raw string compare); `src-tauri/src/commands/settings.rs:25-29, 29-45, 114-129, 152-165, 191-204`; `commands/auth/commands.rs:155-166`; `security/mod.rs:150-158`; `security/pin_entry.rs:46-66, 179-198`; `security/hostile_env.rs:235-241`; `security/pde.rs:244-250`; `SystemSettings.tsx:362, 405, 439`. Each anchor read this pass | Docs source re-check. Runtime UNVERIFIED |
| V34 | Tester pins, HISTORICAL snapshot (10 tests; superseded by V38, 11 tests) | `pnpm vitest run tests/frontend/security-policy-serialization.audit.test.ts`: exit 0, 1 file, 10 passed (5.79 s) at that time. Pins pass on current code; they prove the bug, not a fix. Full suite not re-run with this file | Docs run this pass; exit code verified |
| V35 | Verifier F-33 verdict (`ses_dd6e51994ffedY3UkCiRxPX3pO`, latest) | ACCEPT as source-confirmed HIGH conditional data-loss and control-state defect. Runtime UNVERIFIED. No wipe run. Broader than the original report (both directions; hostile selector) | Verifier-reported; cross-checked against the anchors in V33 |
| V36 | Security F-33 report (`ses_dd6fa629dffe3urPDwxwj5YzFp`, latest) | Source chain for default coercion, restart loss, reverse mismatch, hostile string compare, save path, zero-minute trigger. Duress preconditions per PDE. Hostile wipe source-supported only | Security lane-reported; anchors re-checked in V33 |
| V37 | Verifier counter-evidence (`ses_dd6e51994ffedY3UkCiRxPX3pO`, latest) | Hostile wipe deletion REFUTED as shipped: `antitamper` off by default (`Cargo.toml:157, 167`); enabled only by `ci.yml:66-67`; `WipeData` only logs (`security/mod.rs:175-177`); no deletion caller. Duress path stands HIGH conditional. Docs source re-check this pass: `Cargo.toml` features, `security/mod.rs:110-117, 175-177`, `hostile_env.rs:232-241, 417 (test assertion)`, `ci.yml:64-67` | Verifier-reported; anchors re-checked by Docs |
| V38 | Policy test file, focused run this pass | `pnpm vitest run tests/frontend/security-policy-serialization.audit.test.ts`: exit 0, `Test Files 1 passed (1)`, `Tests 11 passed (11)`. Log: approved temp `policy.txt` | Docs run this pass; exit code verified |
| V39 | HISTORICAL (before the restore-form pins; superseded by the 590/69 run in Final validation). Verifier integrated checks (fresh, reported at the time) | Full `pnpm test` exit 0, 68 files, 587 tests passing (prior 67 / 576 + 11). `pnpm exec tsc -b` exit 0. `pnpm lint` exit 0. `pnpm build` (`check:sql && tsc -b && vite build`) exit 0, 23.14 s. Bundle: 0 showcase fixture literals, 0 `127.0.0.1:1422` matches. Logs in approved temp `f33-*.txt`. Rust NOT rerun in that lane (prior 190 passed / 10 ignored; 10 isolated command pins; helper canary 10; focused clippy clean) | Verifier-reported; not re-run by Docs except V38 |
| V40 | Migrations scope (corrected) | `src-tauri/migrations` does not exist. The scanned schema is `src-tauri/src/db/schema_final.sql` (0 `security` matches). Searches covered `src-tauri/src` and `src`. No claim that all historical migrations were scanned. Not a blocker for the duress-path conclusion | Parent grep; Docs check (see V44) |
| V41 | Finding-ID cross-check (this pass) | 35 finding headings defined in `findings.md`; every F-ID reference across the audit docs resolves. F-33 is the only ID whose scope changed in this pass | Docs check this pass |
| V42 | F-34 source read (parent CodeGraph; Docs re-read this pass) | `src-tauri/src/hardening.rs:83-166`: `overall` literal `"ok"` (`:115`); `auto_lock_policy` `"ok"` (`:128`); network literals (`:155-158`); ops literal zeros (`:160-164`); `db_integrity` / `rows_count` measured (`:130-153`); fallbacks `"error"` (`:146`), `"no database"` (`:147`); backup state in-memory (`:89-101`). Frontend `MasterHealthPage.tsx:13, 23-24, 65-67, 87`. Read-only | Parent-reported and Docs-verified; runtime NOT observed |
| V43 | F-34 persisted-backup mismatch (source) | `master_health` reads `state.last_backup_unix_ms` only (`hardening.rs:89-101`). `backup_status` falls back to `cfg.last_backup_unix_ms` (`src-tauri/src/commands/backup.rs:486-490`) | Docs source read; restart behavior NOT observed |
| V44 | Schema scope (precise) | `src-tauri/migrations` does NOT exist (deterministic path check). Schema scanned: `src-tauri/src/db/schema_final.sql` (47 `CREATE TABLE`; 0 `security` matches). `src-tauri/src/db/migrations.rs` is test-only and absorbed into `SCHEMA_FINAL` (CodeGraph). No claim that every historical migration was examined | Parent grep and CodeGraph; Docs check |
| V45 | Native batch-3 visual manifest (HealthHealthy) | Observed "Healthy", "0 h ago" day close, with no closed day recorded. Consistent with the literal zero in source. Visual only. Not a measurement | Manifest observation (batch 3); not re-observed by Docs |
| V46 | F-35 source paths (Docs reads, this pass) | `src/domain/formulas/FormulaForm.tsx:35, 62, 75, 94, 177`; `src/components/ui/MoneyInput.tsx:56-76, 94-97, 98-100, 102-107`; `src-tauri/src/commands/formulas.rs:109-113` (validate), update region `:331-348` | Docs source re-read this pass. Runtime not re-run |
| V47 | F-35 native A/B (Debugger `ses_dd4476bcafferVELiiGtL6FVu2`, fake formula 9001) | Unblurred F9 saved 0; blurred control (Tab then F9) saved 2500; accessibility set-value hypothesis rejected; 2 diagnostic saves; one blind append (25002500) disclosed. Sanitized reports at `$TMPDIR/opencode/pkb-price-diagnosis/{source-findings,gui-probe-report,control-report}.md`, referenced, not copied | Debugger-reported; referenced paths; Docs did not copy raw captures |
| V48 | F-35 blast-radius census (grep, not exhaustive) | `allowInInputs` and F9 sites: FormulaForm (confirmed); PaymentForm.tsx:84,93,145; CloseDayPage.tsx:182,302,309,312; InwardPage.tsx:149,19; ReturnPage.tsx:263-280,13; SalesPage.tsx:205-222,10; ItemForm.tsx:259-265,541 (different path). No F9 site for VendorPaymentForm.tsx, Cart.tsx, SplitPayment.tsx | Docs grep this pass |
| V49 | F-35 automated coverage | Regression tests now exist (2026-11-30 local fix): `tests/frontend/formula-f9-price.test.tsx`, 4 tests, pass in the 595 / 70 run. Live native F9 path and other F9 forms UNVERIFIED. The earlier 590 / 69 run predates these tests; 587 / 68 is historical. Debugger native probes are runtime evidence, not tests | Status note; nothing run |
| V50 | Finding-ID count (this pass) | 37 finding headings defined (F-35 added). Every F-ID reference across the audit docs resolves. The count is of finding IDs, not of exploits | Docs check after the F-35 edit |

Verifier verdict: report fidelity ACCEPTED; implemented product security
REJECTED (F-01, F-02a, F-02b stand); broad runtime coverage UNVERIFIED.
Audit completion and product remediation are different things: this package is a
completed scoped source audit with runtime gaps. It is not a claim that
everything is secure, and it does not treat the audit as requiring all fixes
before the audit itself counts as done.

## Checks not performed

- No runtime lockout, login, rollback, idle-timer, or wipe test.
- No canary or write to backup, keystore, Keychain, or DB paths by this package.
- No `cargo test`, `cargo audit`, `pnpm` run, or dependency download by this package.
- No git history, commit, push, or rewrite. No key content read or printed.
- No browser or screenshot work.
- No KDF timing on Windows or on a quiet host. Two release-mode observations exist on one loaded Apple M1 Pro (see the Independent observation section).
- No Windows runtime.

## Gaps and open items

| Gap | Affects | Owner | Next step |
|---|---|---|---|
| Runtime layers above the command pins: `app_bootstrap` with a real keystore, keychain prompts, UI after restore, decoy-error oracle at runtime | F-02b, F-02c, F-32 | General, disposable profile, owner approval | Code proof only today. Pins cover the command handlers, not the bootstrap or UI |
| Active production updater public key | F-03 forgery impact | Owner (CI secret) | Confirm which key CI uses without printing it |
| Root `minisign.key` status (retire or keep) | F-03 | Owner | Decide with CI key evidence |
| Owner PIN lockout live test (escalation and rollback) | F-05, F-06 | General, on a disposable profile | Only with owner approval; no production DB |
| Release-mode KDF timing on target Windows hardware and a quiet host | F-07 | Tester or General | Two single-machine observations exist (evidence/kdf-release-timing). Not an attacker-cost measure |
| Log content review (field values) | F-24, F-08 | Security or General | Read fixed fields only, no user values |
| `wrap.rs` AES-GCM details and `pin_verifier_for_kek` body | F-07 | Security | Read the functions |
| Apple APFS and FileVault primary sources | F-15, artifact limits | Docs or Security | Fetch when the rate limit clears |
| SQLCipher backup docs in full | F-02a | Backend | Fetch and cite |
| Advisory IDs for `zip`, `cookie`, `rkyv`, `url`, `webpki-root-certs`, `rustls-webpki` | F-17 | Security | Confirm from `cargo audit --json` |
| Reachability of cookie, rkyv, url, rustls-webpki, webpki-root-certs | F-17 | Security | `cargo tree -i <crate> -e normal,build,dev` |
| Frontend idle lock with a suspended timer | F-26 | Frontend | Test with sleep |
| `poc_security` rewrite | DONE: 10 passed, 0 failed (V9). Baseline 3 passed, 7 failed kept in F-27 history. Tester | String-anchored guards only, not exploit proof; no security sign-off implied |
| R-3 residual: `codesign` PATH mapping | F-29 (pending) | Owner, then Backend | Propose absolute path `/usr/bin/codesign`. NOT implemented. Needs owner-approved production fix |
| `pnpm lint` and frontend test suite | Verifier ran them (V32): 67 files, 576 tests, lint 0. Historical 571 row is superseded | Frontend, then Verifier | Re-run only if source changes. Historical note: the last visual pass reported 571 passing |
| Reachability of the un-traced crates and the zod/dompurify paths | F-17, F-30 | Security or Backend | See the reachability column. Not settled. Scanner counts and IDs are accepted |
| Active production updater pubkey | F-03, F-17 | Owner | Unknown. Required for the zip signature mitigation to be fully evaluated |
| Windows runtime: temp ACL, spool, NSIS, `%LOCALAPPDATA%` | F-25, artifacts | Windows QA | Run uninstall and log-path checks on Windows |
| macOS Keychain ACL prompts and Spotlight per-folder exclusion | F-16, artifacts | macOS QA | Check on a test profile |
| Legacy derived-key sidecar prevalence | F-22 | Backend | Count legacy blobs in migration telemetry if available |


## Platform scope

- macOS (dev host): code and lane reads apply. Keychain path is macOS-specific.
  FileVault on. No Time Machine destination.
- Windows (production target): DPAPI path, `%TEMP%` ACL, spool, NSIS hook, and
  `%LOCALAPPDATA%` logs and backups. **Not checked.**
- Debug builds: dev bridge (F-14) and debug-only log lines (F-24) apply.
- Release builds: F-01, F-02a through F-02c, F-03 through F-12, F-17, F-21, F-23
  and F-24 apply to release unless marked debug only.

## Final validation

Current state (2026-12-01): Final Verifier `ses_dd6e51994ffedY3UkCiRxPX3pO`
resumed on Meta; broad new integrated checks are ACTIVE with NO new full-suite
claim yet. Backend test/CI counts are writer-reported and listed, not a fresh
suite (lib 416 = 415 default + 1 ignored; integration 190 default + 15
ignored; see `evidence/interim-fail-closed-hardening.md` section 3).
Frontend money/policy fixes are writer-focused checks, not a global claim.
Product state is unchanged: REJECTED on F-01, F-02a, F-02b, and F-33 (HIGH;
F-33 conditional, duress path only). F-34 OPEN. Narrow owner approvals
(interim fail-closed policy; backup-format design principle) do not approve
the larger O1–O10 designs.

Current results (2026-11-30, final Verifier `ses_dd6e51994ffedY3UkCiRxPX3pO`, Verifier-reported; no retries; not rerun by Docs; HISTORICAL, pre-current writes):
- `pnpm test`: 595 tests, 70 files, all pass. Includes `tests/frontend/formula-f9-price.test.tsx` (4) and the 4 restore-form tests in `tests/frontend/first-launch-restore-submit.audit.test.tsx` (the earlier 3 bug pins are converted to regressions).
- `pnpm lint`: exit 0. `pnpm exec tsc -b`: exit 0 (`src` only; new and changed test files are NOT strictly type-checked by that command; a restore-writer temp TS config check is NOT a final strict whole-tests check).
- `pnpm build` (`check:sql && tsc -b && vite build`): exit 0 in 5.43 s.
- Red baselines of the pre-fix runs: reported by writers, NOT independently rerun.
- NOT verified: live native Enter and live native F9 after the fixes; other F9 forms. Backend F-32 OPEN.
- Product state: REJECTED on F-01, F-02a, F-02b, and F-33 (HIGH; F-33 conditional, duress path only). F-34 OPEN. O1–O10 NOT approved.

Earlier results (superseded by the 595 / 70 run above; historical, 2026-11-30 earlier pass; Verifier-reported):
- `pnpm test`: 590 tests, 69 files, 0 failed, including the 3 restore-form audit pins. These pins assert the current bug (mocked restore call on a premature submit) and are not native Enter or real-restore tests.
- `pnpm lint`: exit 0.
- `pnpm exec tsc -b`: exit 0. Root tsconfig covers `src` only; the new test files are NOT strictly type-checked.
- `pnpm build` (`check:sql && tsc -b && vite build`): exit 0, 13.31 s. Fresh `dist` contains no DEV fixture markers, no `1422` match, no `__security` or `PKB_BROWSER_BRIDGE` marker. The production restore-recovery string is present as expected.
- Rust: NOT rerun. `src-tauri/src` git status is clean (exit 0) and mtimes are unchanged, so the earlier receipts are reused. No baseline hash is fabricated.
- Native scope: native visual and wizard counts are owned by `docs/visual-consistency` and are not verified here. The lane reports 82 native items plus 14 new final items pending review, separate from the 24 wizard and 16 P8R sets. This package does NOT claim full native DONE.
- Product state is unchanged: REJECTED on F-01, F-02a, F-02b, and F-33 (HIGH, conditional, duress path only). F-34 and F-35 stay unfixed. Owner gates O1 to O10 stay unapproved.

Earlier Final Verifier verdict (same session, prior pass). Its verdict:
fidelity ACCEPTED, product REJECTED, broad coverage UNVERIFIED. What remains is
product remediation and runtime coverage, not audit completion:

1. Verifier checked every link in the four documents. Done.
2. Verifier classified F-27 and confirmed the rewrite (10/0, string-anchored
   guards, history kept). No rerun needed.
3. Verifier confirmed the corrections table. Done.
4. Verifier confirmed no sensitive literal beyond test-vector names. Done.
5. Command-level handlers are pinned (10 tests). Runtime layers remain open.
   Helper canary DONE (Verifier fresh-ran 7/7).
