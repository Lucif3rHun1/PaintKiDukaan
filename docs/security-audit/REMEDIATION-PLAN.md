# Remediation plan (DRAFT, OWNER-GATED, NOT IMPLEMENTED)

Status: **OWNER-GATED DRAFT. NOT APPROVED. NOT IMPLEMENTATION-READY. NOT IMPLEMENTED.**
No source, config, test, dependency, key, history, or commit was changed to produce this
plan. No commit happens automatically. Every commit, merge, and release needs an explicit
owner gate. Owner gates O1 to O10 are unapproved as larger designs; narrow
explicit approvals (interim fail-closed policy; backup-format principle, see
section 18) do not approve them.

Review trail:
- Architect consolidated plan, session `ses_dd59ff4b9ffepHPdfAUVba043y` (final).
- Critic review, session `ses_dd59cc622ffeB61mDFO6xM8ofO`. Latest verdict: **ACCEPT as
  owner-gated DRAFT** (final bounded review, message 39 of that session). The eight material
  points are closed in text. Critic states the plan is not implementation-ready; O1 still stops
  implementation until approved. Earlier verdict REVISE is historical (patches applied in section 13).
- Product security remains **REJECTED** on the HIGH findings F-01, F-02a, F-02b, and F-33
  (F-33 is HIGH and conditional on the duress path only; see section 16).
- N4 native foreground audit permission is ALREADY GRANTED. Execution is active. No owner
  approval is gated for it.
- Security caller-reader inspection is CLOSED with persisted findings, including F-33 and section 16.
  Its bootstrap restart-seed absence claim is WITHDRAWN (source counter-evidence; `findings.md`
  withdrawn table). The lockout source closure exists.

The source audit is accepted for fidelity. This plan does not claim that the
product is secure.

Read with: `README.md`, `findings.md`, `verification-matrix.md`, `evidence/`.

## 0. Summary of this revision

- F-01 (unauthenticated `wipe_and_reset`) stays HIGH and OPEN until the L-B lane
  merges atomically. An optional minimal interim fix is listed as gate O2a (section 7).
- Lockout wipe branch: abort before ANY delete if the pre-action backup fails. Take the
  DEK before the handle is cleared. Rejecting new writes of the `wipe` action alone is
  not sufficient.
- Secret-loss matrix adds "passphrase lost, PIN known" (section 5). Current code has no
  lockout accounting on that PIN check (F-11), so the route is not yet rate-limited.
- Frontend `wipeAndReset` moves from Phase 2 into the L-B atomic gate. The secret
  argument is required. No optional or default secret argument.
- Restore needs multi-file atomicity: a staged generation, a commit marker, and a
  rollback journal. The commit order is part of O1. If O1 does not approve it,
  implementation STOPS. Safety is not claimed without it.
- F-02c: the attacker builds a valid envelope with a passphrase of their choosing. No
  owner secret is required.
- F-32 is the public first-launch guard (legacy-name check, wipe before decrypt).
  It replaces the placeholder "NEW-DERIVED".
- Command-level pins (10): the 10 known HANDLER pins are verified (isolated run, serial). They
  pin the defects as documented, not fixes. Not verified: the real keystore, the frontend
  caller, and the product bootstrap path.
- F-12 is OPEN until O4 is approved and its restart test passes. It is not "fixed in Phase 1".
- F-13 retired. K1 closed as a mechanism only.

## 1. Evidence basis

Verified in source for this revision (line numbers from the current tree):
- `commands/auth/lockout.rs:145-160`: the wipe branch clears the DB handle (`:148`), then
  calls `backup_before_wipe`. On failure it logs "continuing with wipe" (`:157-159`) and
  then secure-deletes (`:160`).
- `commands/auth/lockout.rs:266-273`: `clear_lockout` resets the in-memory counter AND
  clears the deception flag. Its doc comment says the flag clears only on a successful owner unlock.
- `commands/auth/session.rs:56`: expiry calls `clear_lockout`. `:63-64`: success resets
  the counter and clears again. `:69-72`: failures increment the in-memory counter only.
- `security/ipc_auth.rs:996`: the in-memory counter starts at `Mutex::new(0)` before bootstrap.
  Reader enumeration DONE (`evidence/lockout-reader-review.md`): `read_lockout_from_keystore`
  has 14 grep hits = 8 real call sites. Bootstrap seeds the counter from the persisted row
  (`commands/auth/commands.rs:78-84`). The earlier "seeding INFERRED" note is superseded.
- `commands/auth/commands.rs:107-110`: `wipe_and_reset` checks only "no session".
- `src/lib/security/acl.generated.ts:19` and the Rust mirror `security/ipc_auth.rs:102`: `wipe_and_reset` is `owner`.
- `src/shell/lib/ipc.ts:135`: `wipeAndReset: () => invoke<void>("wipe_and_reset")` takes no arguments.
- `src/App.tsx:357-362`: `doWipe` calls `shellIpc.wipeAndReset()` with no arguments.
- `commands/recovery.rs:349-388`: `set_recovery_passphrase(current_pin, new_passphrase)`
  is owner-gated and enforces 12 characters. It verifies the current PIN with
  `unwrap_with_pin` and does not touch the lockout counter (F-11).

Carried from the earlier evidence (not re-run in this revision):
- K1 mechanism test passes (`k1_wal_source_to_zero_byte_keyed_tempfile_then_envelope_roundtrip`).
- Helper canary 10/10. Command pins 10/10 (isolated HOME, serial; ignored by default).
- Default `cargo test --test rust`: 190 passed, 10 ignored (Verifier-reported).
- Dependency counts and KDF observations as recorded in `evidence/`.

## 2. K1: keyed-to-keyed backup (mechanism proven, fix open)

- Proof: a real `Db::open` WAL source is copied to a zero-byte `NamedTempFile` opened with
  the SAME DEK and the same cipher pragmas. `Backup::new` is accepted, the result opens
  with `Db::open`, passes keyed `quick_check`, and the envelope round-trips.
- Current production helper `snapshot_via_backup_api` (`backup/snapshot.rs:17-43`) opens
  the destination WITHOUT a key. That is mixed state, so the call fails (F-02a).
- Mechanism (label: MECHANISM ONLY): when the DEK is `Some`, key the destination in the same
  function, using the same pragmas as `Db::open`. A two-line change does not fix backup.
  The whole path also needs the envelope (section 4), the derived-path authority
  (section 8, L-A), and fixed error strings.
- Acceptance tests (Critic patch): `Db::open(restored, dek)` succeeds. No plaintext
  temp file remains after the call.
- Fallback if the same-DEK backup is rejected: `ATTACH ... KEY` plus `sqlcipher_export`.
  Check the current docs (find-docs) before writing the fix. Not run in this revision.
- No `snapshot_keyed` module is proposed. The independent-key variant was tested and is
  not adopted.

## 3. Safety invariants (every lane)

1. Verify the envelope AND the restored DB before any wipe or swap (keyed `quick_check`,
   metadata check).
2. Fail closed for EVERY destructive action: wipe lockout branch, reset, restore. Abort
   before ANY delete if the pre-action backup fails. Snapshot failure never proceeds.
   The abort-on-snapshot-failure rule applies only when a DEK exists (section 6).
3. Take the DEK before clearing any handle.
4. One derived-path authority. The legacy name is read-only, for migration only.
5. Never overwrite an existing live DB except through an explicit, verified restore.
6. No plaintext DEK or DB on disk at any stage. No unauthenticated destructive IPC.
7. No raw SQL, `rusqlite:`, or `io:` text to the frontend. No erasure guarantees (F-15).
8. Accountability logs are preserved: redact, gate, retain. No scrub-all on lock.
9. Rollback never depends on the backup command succeeding (section 7).

## 4. Envelope v2 (PROPOSED, gate O1; not current behavior)

- Header, authenticated as AAD: magic, version, app id, DB schema version, creation time,
  KDF id and parameters, salt, nonce, payload size.
- Bounded, unauthenticated header parse runs FIRST. It allowlists the KDF id, caps memory,
  time, and parallelism, checks salt length, and caps header and payload size. It rejects
  before any key derivation.
- AEAD covers header AND payload. The payload holds the 32-byte DEK, the keyed snapshot
  bytes, and restore metadata. After decryption, restore re-verifies the snapshot with a
  keyed `quick_check` and a metadata check. Row count alone is not trusted.
- KDF floor (O1 must set it): at least the current recovery parameters (256 MiB, t=3, p=1).
  The RECOVERY derivation measured about 441 ms on one loaded machine. That is a timing
  observation, not a guarantee. Minimum recovery passphrase stays 12 characters under
  the current policy. O1 reviews it explicitly.
- v1 existence is UNKNOWN. Run a metadata census (counts only, no secret read) before
  promising v1 compatibility. If the census finds none, state explicit non-support.
- Restore staging and commit order: section 5.

## 5. Restore atomicity and secret-loss matrix

### 5a. Restore atomicity (PROPOSED; O1 must approve the commit order)

- Stage the complete generation (DB family, keystore with a bound keywrap) in a private
  directory. Verify the staged generation before any live change.
- Write a journal and a commit marker.
- Ordered moves: DB family first, keystore LAST. The keystore move is the commit point.
- Fence DB handles during the swap.
- Startup: run journal recovery BEFORE opening anything. Roll back unless every step is
  committed. Remove staging.
- Old instance (a generation exists): keep the old generation until commit. Roll back on failure.
- Fresh install (no old generation): on failure the result is an unconfigured or
  keystore-error state with recoverable staging. It is never an "old live" state.
- Fresh-install PIN comes from the owner setup wizard. It is never stored in the backup.
- Windows failure tests (locked files, rename failure) are required.
- If O1 does not approve the ordering or the pointer format, mark the implementation STOP.
  Safety is not proven without it.

### 5b. Matrix (PROPOSED unless marked CURRENT)

| Situation | Result |
|---|---|
| Normal unlock | CURRENT: works |
| PIN lost, passphrase known, same install | Counter-gated `restore_from_recovery` (CURRENT path; route through the lockout rules in L-B) |
| Passphrase lost, PIN known, owner unlocked | `set_recovery_passphrase(current_pin, new_passphrase)`. CURRENT code verifies the PIN with NO lockout counter (F-11). Route the PIN check through the counter first. Then reset via passphrase door |
| Passphrase lost, locked | Unlock with the PIN first, then rotate the recovery passphrase |
| PIN AND passphrase lost, same install | No webview IPC wipe. Owner decision (section 6, O2 and O3) |
| New machine, v2 envelope, passphrase known | Fresh restore. DEK rewrapped under new KEKs. PIN from setup wizard |
| v2 without passphrase, or v1 without DEK, on fresh install | Explicit refusal |
| Tampered header or payload | AEAD failure. Live DB untouched |
| Interrupted restore | Staged cleanup. Fresh install: recoverable staging, not "old live" |
| Derived and legacy DB both present, or DB exists on first-launch restore | Refuse. No second DB (F-32) |

CURRENT behavior, for the record (command pins): a keyed first-launch restore installs
and migrates a DB only because the TEST supplies the DEK. A product fresh install has no
DEK, so the result is not usable (F-02b). A plaintext envelope on a legacy-name install
is accepted (F-02c). A keyed envelope on a legacy-name install fails at the unkeyed gate
(F-02b). A plaintext envelope with only the derived DB fails at the swap (F-02a/F-02c).
These are defects. The pins hold them in place.

## 6. Reset authorization (PROPOSED, gates O2 and O3; not approved)

Decision table (Critic patch):
- Forgot PIN, passphrase known: passphrase door. Snapshot via the unwrapped DEK. Then reset.
- Forgot passphrase, PIN known and unlocked: section 5 route (rotate under the PIN door),
  then the passphrase door. The PIN door may also be used directly, if the owner chooses.
- Forgot both: no in-app destructive path is proposed by default. Owner options (O3):
  (a) irrecoverable local reset by a documented manual process outside the app, with a
  warning; (b) uninstall-based reset (an OS-level action outside the privileged app);
  (c) an in-app wipe only after an OS-level confirmation outside the webview.
- No unauthenticated fallback. No backup-skipping path. Forgot-both does not get a
  silent wipe.
- Snapshot failure proceeds NEVER. Abort-on-snapshot-failure applies when a DEK exists.
- Reset requires a verified door. The secret argument is mandatory (section 8, L-B).

## 7. Interim F-01 mitigation (OPTIONAL, owner gate O2a)

- F-01 (`wipe_and_reset` with no secret) stays HIGH and OPEN until the L-B lane merges
  atomically. L-A (format) may take longer and can prolong the risk.
- Optional interim (only if the owner approves): fail closed. Reject `wipe_and_reset` when
  no verified door is provided, in ONE change that covers backend, ACL, and frontend
  callers. No auth bypass. No backup-skipping default.
- This document does not claim the user accepts the risk. No production change without a gate.
- The full reset contract (sections 5 and 6) stays DRAFT.

## 8. Ordered work (one owner per file per phase; at most 4 lanes; shared files serial)

### Phase 1 lanes

- **L-A. Backend backup and restore, derived-path authority (gate O1 first).**
  Files: `commands/backup.rs`, `backup/{snapshot,envelope,restore}.rs`,
  `security/app_paths.rs` (single authority; no `ActiveDbPaths` abstraction unless review
  finds six or more callers), and the `commands/recovery.rs` `wipe_existing_setup` body.
  Work order:
  1. Keyed destination mechanism (section 2) with the canary acceptance test.
  2. v2 envelope (section 4) after O1.
  3. Verify the envelope before any wipe in `restore_into_first_launch` (`commands/backup.rs:431-432` wipes before decrypt today).
  4. Keyed gate on `restore`. Derived-path check and all-families check before any mutation (F-32, first-launch phase only).
  5. Fixed error strings in `err_str` (no raw SQLCipher text to the caller).
  6. `resolve_live_db_path` (`commands/backup.rs:519`) uses the derived name.
  Tests: flip the command pins where they pin defects. New tests: `fresh_install_v2_roundtrip`,
  `v1_fresh_without_dek_refuses`, `header_tamper_fails_aead`,
  `kdf_params_outside_allowlist_rejected_before_derive`, `derived_present_first_launch_refuses`,
  `first_launch_wipe_only_after_verify`, `restore_commit_order_rolls_back_on_failure`.
  Production check: `cargo test --test rust backup`, clippy clean.

- **L-B. Backend auth, reset, lockout, AND the frontend reset call (ONE atomic release gate).**
  Files: `commands/auth/{lockout,session,commands}.rs`, the `db/keywrap.rs` clear sites,
  `recovery.rs` secret hunks, `security/ipc_auth.rs` `COMMAND_ACL`,
  `src/lib/security/acl.generated.ts`, `src/App.tsx` (`doWipe`), `src/shell/lib/ipc.ts`
  (`wipeAndReset`). Single owner per file. No parallel L-C work on `lib.rs` or bootstrap.
  Frontend and backend merge in the same change. The secret argument is REQUIRED. No
  optional or default argument. No build may exist with only one half.
  Items:
  - Wipe branch (`lockout.rs:145-160`): take the DEK BEFORE the handle is cleared (`:148`).
    Return `Err` before ANY `secure_delete` if `backup_before_wipe` fails. Also reject
    writes of the `wipe` action. Rejection alone is insufficient.
  - Expiry (`session.rs:56`, `lockout.rs:266-273`): clear only the lockout row. Do NOT clear
    the counter or the deception flag on expiry. Both clear only on verified success.
  - Counter (F-06, F-12): reader enumeration DONE (8 call sites; bootstrap seeds from the
    persisted row). Restart test `counter_survives_restart` is a PLANNED test, not present in
    the tree. F-12 stays OPEN until O4 is approved and tested. No in-memory fallback.
  - F-11: route `set_recovery_passphrase` and `change_pin` PIN checks through the same counter.
  - Reset: verified door required. Abort on snapshot failure when a DEK exists.
  - Tests: `escalates_across_windows`, `counter_survives_restart`, `success_clears_only`,
    `reset_without_secret_deletes_nothing`, `reset_aborts_when_backup_fails`,
    `wipe_branch_aborts_when_backup_fails`, `preexisting_configured_wipe_value_aborts_before_delete`,
    `staff_counter_persistent` (after O4).
  - Deception and duress: no change that improves duress or auto-erase. Safest default is to
    disable automatic destructive paths (O6, owner decision).
  - Stop conditions: no secret in argv. If O2 is not approved, hold the reset hunk.
  - F-16 Keychain cleanup is the LAST step of L-B, after the final data commit. App-owned keys
    only. No blanket keychain delete. Scope per O7.

- **L-C. Backend residue and log privacy.**
  Files: `commands/auth/keystore.rs` (private 0700, PID-locked directory; sweep only
  unheld directories), `commands/printing.rs` (receipt handling), `obs/mod.rs` and the
  `lib.rs` log builder (redact secrets, owner-only access, retention per O5),
  `scripts/leak-check.sh` (cover `warn!` and `error!`, and interpolation). No audit-log wipe.
  HOLD on receipt deletion: read the actual receipt dev PDF consumer first (it may be an
  asynchronous viewer). Do not change product behavior from this document.

- **L-D. Docs only.** `docs/security-audit/**` and `docs/ReleaseLogPolicy.md`. Edits to
  root or shared `AGENTS.md` need owner approval.

### Phase 2 (after Phase 1; the frontend wipe call moved into L-B)

- Frontend correctness first (F-35; local fix IMPLEMENTED 2026-11-30, see section 17; the larger plan is not approved; evidence `evidence/formula-f9-commit-order.md`):
  the formula form (and other F9 callers after a grep census) can save a stale amount when F9 is pressed while a MoneyInput is focused and unblurred. Commit the pending value before submit, inside the established F9 path. The minimum verified fix is chosen by the Frontend writer after approval. Regression tests cover submit without blur or with Tab, other F9 callers, partial input, validation, and paise precision. This item comes before any cosmetic item in Phase 2.
- Frontend restore safety (frontend guard IMPLEMENTED 2026-11-30, see section 17; backend F-32 still OPEN; the larger plan is not approved; evidence `evidence/restore-form-confirmation.md`): reject or advance a premature submit at the passphrase step until the explicit Confirm step. Never call restore from the file or passphrase step, even when all fields are schema-valid. Keep normal Continue validation and keyboard access. Only an explicit Confirm submission may invoke restore. When repaired, convert the AUDIT PIN test in `tests/frontend/first-launch-restore-submit.audit.test.tsx` to expect no call. Do not mandate a global Enter trap. This does not substitute for the backend restore fixes (O1, O2) or owner consent.
- Backend: absolute `/usr/bin/codesign` (F-29). Staff verifier migration to `SHA-256(KEK)`
  (F-07, tied to O4). `cmd_update_apply` restricted to Owner (F-28, owner decision).
- Frontend: idle poll (F-26). Token-level contrast fixes in `src/index.css`. No change to
  shared `Field`, `Input`, or `Table` without native evidence.
- Backend and Frontend diagnostics (F-34; PROPOSED, not implemented; evidence `evidence/master-health-diagnostics.md`):
  derive `overall` from the real checks (worst actual result; "unavailable" is shown explicitly, never green).
  Show unmeasured operational values as unknown, not zero. Map invalid or failing integrity to not Healthy.
  A missing backup is unknown or a negative sentinel, never a zero age. Follow the existing `MasterHealth`
  interfaces and downstream types. No blanket null insertion. Tests cover day close (not "0 h ago"), integrity,
  and backup absence. This is a Phase 2 item; it does not change any owner gate.
- Frontend, string-setting readers (evidence addendum below; PROPOSED, not implemented):
  reuse the existing decoding helper for string settings. Check every actual caller by grep
  first. Preserve the backend `get_setting` contract and the money and data formats. No
  blanket API change.
- CI: restrict the signing environment to tags (F-23). Pin the minisign checksum, for owner review.

### Phase 3 (owner-gated only)

- F-03: untrack the root `minisign.key` and decide rotation, in one commit, no history rewrite (O10).
- Dependency upgrades (O8): patch versions first. libsqlite3-sys compatibility check.
  zip (Windows path patched at `>=9.0.5`) and rkyv (lock-only) per the audit (F-17, F-30).
- Retention of `.prev`, `.pkb1`, and `.pre-wipe` (F-10, O5).
- Uninstall scope and Windows QA (F-25, O9).

## 9. Owner gates

- **O1.** v2 format contract: envelope shape, KDF floor and caps (section 4), durable commit
  order and rollback journal (section 5a), Windows failure tests. Implementation stops without it.
- **O2.** Reset door policy (section 6).
- **O2a.** Optional interim F-01 fail-closed change (section 7). Only if the owner approves.
- **O3.** Forgot-both option (a), (b), or (c) (section 6). Wording of the manual path.
- **O4.** Staff per-user persistent counter and migration. F-12 stays OPEN until approved and tested.
- **O5.** Log and second-file retention and encryption (L-C, F-08, F-24).
- **O6.** Duress and auto-wipe: safest is to disable the automatic destructive paths. Owner decides (F-18, F-19, F-21, F-33). CRITICAL and OPEN for prioritization; see §16. Not approved.
- **O7.** Keychain cleanup scope (F-16).
- **O8.** Major dependency upgrades (F-17, F-30).
- **O9.** Uninstall scope (F-25).
- **O10.** Signing-key untrack and rotation (F-03).
- **N4.** Native audit and execution. Authority is granted for the native foreground audit, not
  only the wizard. Execution is active. No permission is missing. Do not rotate credentials in
  a loop. The owner PIN never passes through agent tools (see section 11).

No automatic commits. Every commit needs an explicit owner gate.

## 10. Finding map (every ID checked against `findings.md`)

Phase 1:
- L-A: F-02a (mechanism K1 closed; the whole fix is open), F-02b, F-02c (attacker-chosen
  passphrase; no owner secret required), F-32 (public first-launch guard; wipe before decrypt;
  derived DB not overwritten).
- L-B: F-01 (OPEN until L-B merges; gate O2, optional O2a), F-05 (escalation cleared on
  expiry), F-06 (no monotonic counter), F-11 (PIN checks without counter), F-12 (OPEN until O4),
  F-16 (last step, O7).
- L-C: F-04, F-08 (O5), F-09 (HOLD), F-10 (family list; prune under O5), F-24 (O5).

Phase 2:
- Map entry: F-34 (diagnostics; Backend and Frontend; see the Phase 2 bullets). F-35 (frontend correctness; before cosmetic).
- F-07, F-23, F-26, F-28 (owner), F-29, F-31 (remove the stale `package.json` block, then re-audit; config owner change).

F-33 (HIGH conditional, duress path only; CRITICAL is a prioritization label, not a severity; OPEN; O6, §16). Not approved, not implemented.
Gated Phase 3:
- F-03 (O10), F-17 and F-30 (O8), F-18 (O6), F-19 (reject writes; disable per O6), F-21 (O6),
  F-22 (count legacy blobs first), F-25 (O9).

Docs:
- F-14, F-15, F-20.

Status markers:
- F-13 RETIRED.
- F-27 DONE (10 of 10 PoC guards, string-anchored source guards, not exploit proof).
- K1 CLOSED as a mechanism only.
- F-18 and F-19 are INFO; disposition is owner-decided.

Every finding F-01 through F-32 appears above (F-13 is retired).

## 11. Verification

- Recoverability: K1 and L-A injectors (byte flips, wrong secret, read-only snapshot
  directory, kill mid-write, dual DB, crash between ordered moves, Windows lock failures).
- Reset and wipe: L-B injectors (backup failure, preexisting configured wipe value).
- Lockout: clock injection and restart.
- Residue: kill -9, then file assertions.
- KDF: existing evidence only. No extrapolation.
- Final Verifier runs the full suite once on the integrated state and reports counts fresh.
  Do not hardcode totals. Known baselines (reported, not re-run here): frontend 571 tests in
  66 files; PoC 10 of 10; command pins 10 of 10 (ignored by default; run serially).
- Agent tooling: the owner PIN is never typed through agent tools. Test PIN rotation is a gate.

## 12. Proof versus proposal

| Item | Status |
|---|---|
| K1 keyed-to-keyed mechanism | PROOF: K1 test passes |
| 10 command pins reproduce the defects | PROOF: isolated run, 10 passed |
| Fix for keyed backup | PROPOSAL (section 2, L-A); not implemented |
| v2 envelope and KDF floor | PROPOSAL, O1 |
| Atomic restore commit order | PROPOSAL, O1; STOP if unapproved |
| Reset by PIN or passphrase | PROPOSAL, O2 |
| Interim F-01 fail-closed | OPTIONAL PROPOSAL, O2a |
| Passphrase rotation via PIN | CURRENT code exists; no lockout accounting (F-11) |
| Staff persistent counter | PROPOSAL, O4 (F-12 OPEN) |
| Lockout expiry fix | PROPOSAL (L-B); current behavior clears the counter and the deception flag (F-05) |
| Wipe branch fail-closed | PROPOSAL (L-B); current code continues after backup failure |
| Receipt deletion | HOLD |
| KDF timing | OBSERVATION on one loaded machine; no attacker rate |
| Dependency counts | Verifier rerun (reported); reachability NOT settled |
| `codesign` absolute path | PROPOSAL (F-29); not implemented |

## 13. Critic corrections record

Critic session `ses_dd59cc622ffeB61mDFO6xM8ofO` (historical REVISE verdict; the final verdict is ACCEPT as owner-gated DRAFT, see header). Applied in the REVISE round:

| # | Critic point | Applied in |
|---|---|---|
| 1 | F-01 open until L-B; optional minimal interim fix, owner gate | sections 0, 7, 9 (O2a), 10 |
| 2 | Wipe branch aborts before any delete; DEK before handle clear; named tests | sections 3, 8 (L-B), 11, 12 |
| 3 | Passphrase-lost / PIN-known route; locked-unlock rotate; PROPOSED | sections 5b, 6 |
| 4 | Frontend `wipeAndReset` into L-B atomic gate; secret required | sections 0, 8 (L-B), 9 |
| 5 | Restore atomicity: stage, verify, journal, ordered moves, fresh-install state, Windows tests, STOP | sections 4, 5a, 9 (O1) |
| 6 | O1 KDF floor, caps before derive, measured timing not a guarantee, v1 census | section 4 |
| 7 | F-12 OPEN until O4 approved and tested | sections 0, 8, 10 |
| 8 | F-32 numbering; attacker passphrase; pre-decrypt wipe; derived DB not overwritten; first-launch restriction; command pins verified; DEK-supplied test not usable | sections 0, 5b, 8, 10 |
| 9 | F-16 last in L-B; app-owned keys only; N4 authority granted, execution active | sections 8 (L-B), 9 |
| 10 | AEAD covers header and payload; keyed `quick_check` metadata; mapping all IDs | sections 4, 10 |

Earlier Critic points (Critic session `ses_dd59cc622ffeB61mDFO6xM8ofO`, first verdict)
also applied: the keyed-backup premise was corrected and the plaintext-temp claim
falsified; the reset decision table was added; lockout expiry clearing the deception flag
was added; the counter seeding question is marked INFERRED; the IPC and ACL contract change
is in L-B scope; the `snapshot_keyed` module is dropped.

Open Critic items (carried from the final ACCEPT, not blocking the DRAFT):
- O1 commit-order gate before any implementation.
- DONE: caller review of `read_lockout_from_keystore` (seeding CONFIRMED, `commands.rs:78-84`).
- DONE: F-11 citation rechecked (`recovery.rs:349-388`; unwrap at `:373`). Previously:
  the `unwrap_with_pin` call inside
  `set_recovery_passphrase` before L-B. Critic could not re-verify that call in its pass.
- Pointer format in section 5a is undefined. Owner gate O1 covers it.

## 14. Open items

- Owner gates O1, O2, O2a, O3 through O10, and the N4 authority are NOT approved.
- Critic final bounded review: DONE (ACCEPT as owner-gated DRAFT, see the review trail).
- Sidecar counter seeding: DONE (reader enumeration; `evidence/lockout-reader-review.md`).
- v1 envelope census: DONE, scoped (0 PKB1 in scanned locations; not a guarantee elsewhere). The v1 compatibility policy remains an owner gate, unchanged.
- Windows QA, keychain-backed routes, frontend display of raw errors, and runtime bootstrap
  with a real keystore: not verified.
- Temp HOME directories from the command-pin runs and the exported transcripts remain on
  disk in restricted temp. The owner or General removes them. Raw transcripts must not enter the repo.

## 15. Evidence addendum (2026-11-30): shop-name quote display

Evidence only. This addendum does not change any owner gate, policy, or approval. The owner-gated
DRAFT plan stays as accepted.

- Test provenance (separate from the review below): Tester session `ses_dd532dee8ffexMIXbWGmxydorc`
  added `tests/frontend/shop-name-json-setting.test.tsx` (5 tests). Current counts:
  - Docs focused run this pass: `pnpm vitest run tests/frontend/shop-name-json-setting.test.tsx`,
    5 passed, 0 failed.
  - Independent Verifier `ses_dd6e51994ffedY3UkCiRxPX3pO` (latest, accepted): focused 5/5; full
    `pnpm test` 67 files, 576 tests passing, 0 failing; `pnpm exec tsc -b` exit 0; `pnpm lint` exit 0.
  - These counts prove the five tests pass. They do not prove any bug is fixed.
- CONFIRMED at the component and IPC boundary (ipc mocked; components real):
  - `ShopInfoSettings` (`src/shell/routes/settings/ShopSettings.tsx:19`, read at `:26`) reads
    `shop_name` through raw `ipc.getSetting`. The input shows the JSON quote characters.
  - Save calls `setSetting("shop_name", '"Paint House" Ltd')` (`ShopSettings.tsx:85`), so the quotes
    are written back.
  - Both are pinned as KNOWN BUG expectations. No real DB rows were queried. No runtime UI proof.
- Backend contract (source): `get_setting` returns `serde_json::to_string(v)` for a stored value.
  A MISSING key returns `Ok(String::new())`, an empty string, not null (`src-tauri/src/commands/settings.rs:124-128`).
  The frontend type allows null. The tests mock null only. The backend empty-string contract is
  not mocked by these tests.
- Helpers: `loadString` exists in two places. `src/lib/settings.ts:17` and
  `src/shell/routes/settings/components/SettingsFields.tsx:29`. They are semantically the same but NOT
  textually identical. Both fall back on a falsy value (empty string or null) and fall back to the raw
  string when JSON parsing fails. Phase 2 must keep both behaviors and choose one canonical helper.
  Whitespace inside the decoded string is preserved. Whether leading whitespace should be trimmed is
  UNKNOWN. Do not trim blindly. The stored value's leading whitespace is unverified.
- Other raw readers, source-supported and NOT covered by these tests:
  - `src/shell/AppShell.tsx:126` (header `shop_name`, raw read). Runtime display unverified.
  - `src/shell/routes/settings/ShopSettings.tsx:27-29` (`phone`, `gstin`, `address`, raw reads).
    The data format is unverified.
  - The existing `ShopSettings.test` mocks raw `getSetting`. A future fix must review that mock. It is
    noted here, not edited.
- Phase 2 task (PROPOSED): switch string-setting readers to the decoding helper after a grep of all
  actual callers. Preserve the backend `get_setting` JSON contract (including the empty-string
  missing-key behavior), money formats, and data formats. No blanket API change.
- Test flip: the five audit pins currently pass and pin the bug. A passing pin proves the bug, not a
  fix. When the read path is fixed, the KNOWN BUG expectations must change to the decoded values
  (`"Paint House"` and `"Paint House Ltd"`). That is the fixed-state check.
- Classification: a UI data display issue, labelled UINATIVEQUOTE01. It is not a new security finding
  ID. No production fix has been requested.
- Native review: the designer review is persisted and DONE. The designer session is
  `ses_dd534ec72ffeGgleTTVgNzB8iT`. It is persisted at `docs/visual-consistency/evidence/native-review.md`,
  with the native verdicts index at `docs/visual-consistency/evidence/native-verdicts/index.md`. The
  persisting Docs writer session is `ses_dda1ddcf4ffe7oN3kLit24I9zy`. The review is NOT incorporated
  in this plan. Native batch 2 is pending.
- Source note from the earlier native report: the original "tool-quoted stored values" note is only
  partly confirmed. The component read bug is proven at the boundary. Stored contents and leading
  whitespace are unverified.

## 16. Safety addendum (F-33): destructive-control state (PROPOSED; O6 unapproved)

Addendum only. It does not approve O6 and does not apply a fix. It records the priority and the
recommended owner gate.

- Scope (Verifier counter-evidence, this revision): F-33 is HIGH and conditional on the DURESS path only.
  It needs a Duress keywrap row (PDE provisioned) and runtime `wipe_enabled` true. The hostile-wipe
  deletion path is REFUTED as shipped. No caller deletes data; `WipeData` only logs, and the hostile check
  is compiled only under the non-default `antitamper` feature, enabled only in a CI test step.
- Hostile remainder: a misleading UI label ("Delete — erase real data") and a raw quoted compare that shows
  `lock` for a stored `"wipe"`. The owner decides the label (remove or rename). No data behavior change is
  proposed.
- Status: CRITICAL, OPEN for prioritization. Not approved. Not implemented. The Tester policy test file has
  11 tests (5 bug-present pins, 6 correct-contract cases). All pass on the current code. The pins prove the
  bug is present, not that a fix works.
- Evidence: `evidence/security-policy-serialization.md` (section 12 revision) and `findings.md` F-33.
- Recommended owner gate (not implemented): safely disable automatic duress destructive flows until the
  owner approves a typed, validated, persisted policy.
- Required before any re-enable (proposal):
  - Typed decoding with the existing helpers (`loadBool`, `loadNumber`). Explicit unknown state, not defaults.
  - Block Save until all policy fields are confirmed loaded.
  - Persist `security.*` in SQL and hydrate it at unlock. Clamp the timeout to 1–30 and reject 0. Verify each
    write by read-back. Treat the three writes as one unit.
  - Tests: the bug-present pins flip to correct behavior only when a fix lands (update, do not delete).
- Scope limits: no wiring of a missing deletion feature, no purge-efficacy improvement, no claim that the
  current profile is armed or disarmed, and no claim that PDE being disabled protects every destructive action.
- No commit and no implementation. No change to the accepted draft's gates.

## 17. Local progress addendum 2 (2026-11-30)

Scope: dated local progress only. This addendum does not approve O1–O10, does not change the DRAFT status
in the header, and does not approve the larger redesign in sections 0–16.

- Implemented locally (Verifier-reported, final Verifier `ses_dd6e51994ffedY3UkCiRxPX3pO`; independently accepted):
  - F-35 (formula F9 stale price): `FormulaForm.tsx` only. Blur via `flushSync`, then submit; invalid-amount guard.
    `MoneyInput` unchanged. Tests: `tests/frontend/formula-f9-price.test.tsx` (4). Evidence:
    `evidence/formula-f9-commit-order.md` section 9.
  - First-launch restore, frontend guard: restore only from the confirm step (`firstLaunchRestore.tsx`, `step !== 2`).
    Tests: `tests/frontend/first-launch-restore-submit.audit.test.tsx` (4; the 3 bug pins converted to regressions).
    Evidence: `evidence/restore-form-confirmation.md` section 8. This does NOT fix F-32 (backend).
- Checks (Verifier-reported): `pnpm test` 595 tests, 70 files, all pass. `pnpm lint` exit 0. `pnpm exec tsc -b` exit 0
  (`src` only; new test files are not strictly type-checked by that command). `pnpm build` (`check:sql && tsc -b && vite build`)
  exit 0 in 5.43 s. No retries.
- Red baseline for the pre-fix test runs was reported by the writers and was NOT independently rerun.
- NOT verified: live native Enter and live native F9 after the fixes; other F9 callers (`PaymentForm`, `CloseDayPage`,
  `InwardPage`, `ReturnPage`, `SalesPage`, `ItemForm`) are UNVERIFIED and NOT globally fixed.
- Still OPEN and unchanged: F-01, F-02a, F-02b (HIGH; product REJECTED on these); F-33 (HIGH conditional, duress path only);
  F-32 backend (public pre-decrypt wipe; second-DB write); F-34 (MEDIUM operational; OPEN). Owner gates O1–O10 NOT approved.
  No destructive implementation was made.
- Not applied: no scores, no PNG evidence, no new finding count, no key changes, no commits.

## 18. Interim addendum (2026-12-01)

Scope: dated interim record only. This addendum does not approve O1–O10 as
larger designs, does not change the DRAFT status in the header, and does not
claim a working backup, a working restore, or production readiness. Full
record: `evidence/interim-fail-closed-hardening.md`.

- Independent Backend review ACCEPTED (`ses_dd230bacbffegCfQK3M1uu91hA`):
  reset/wipe, `backup`/`restore`/`restore_into_first_launch` fail closed
  (Forbidden/refused before IO); wrong-PIN and duress auto-deletion disabled
  with flags false while the decoy still opens; legit
  `restore_from_recovery` unchanged. That review's F1–F4 are its own labels,
  NOT this audit's finding IDs. No actual wipe or public-restore path runs;
  no working backup exists.
- Frontend policy contract ACCEPTED as a copy: strict JSON loader, 1..30
  range, missing-key safe defaults, write-forbid on invalid input before ANY
  set, legacy `false` write; UI shows no auto-deletion control, disabled
  slider, warn/lock-only selector, "opens decoy" copy, and a session-only
  toast. Type mirror comments (`PinRole`/`wipe_triggered` in
  `src/domain/types.ts`, `src/lib/types.ts`) corrected; contracts unchanged.
  Writer copy: 24 serialization + 5 UI regression tests.
- Narrow owner approvals: (a) safe policy — no automatic destructive
  wipes, no unauthenticated reset/restore at the reviewed entry points
  (wipe/reset/restore/lockout/duress/first-launch), preserve audit and
  recovery (the normal-`Db` unknown-schema SQL reset is a separate OPEN
  blocker, not covered); (b)
  versioned encrypted backup format with the DEK inside the encrypted payload
  and owner credentials before restore, existing archives preserved — design
  principle under Critic review, NOT implemented. NOT approved: signing-key
  rotation, history rewrite, production activation.
- Latest settled backup choices (design only): passphrase asked AGAIN after
  lock/restart; RAM-only scheduled backups PAUSE VISIBLY without a
  credential; day close is explicit Backup OR recorded Skip; restore stays
  DISABLED for staff with identities/history preserved; ALL v1 files
  preserved but normal v1 restore REFUSED; 6 Critic blockers under revision
  (Architect restarted). NO v2 implemented; NO DB activation; working
  backup plus rollback stays BLOCKED.
- Money scope: Formula/Restore local fixes are actual but inside the
  HISTORICAL 595/70 run. Shared `moneyEdit` helper plus DayClose guard are
  writer-focused checks (15 + 6), not a global fix. Adversary ordering review
  is terminal with NO_DEFECTS_REPRODUCED in scope (helper + 4 pages; 15
  supplied + 35 neighbor pass; native Enter UNVERIFIED). `InwardPage`
  unchanged. `Rat` math probe accepted with no
  defects (`10.50 = 21/2` correct as a rate, not paise).
- Still OPEN: F-02a creation broken, keystore-path mismatch on legacy
  installs (data preserved), no working restore, F-34 ops, other F9 sites,
  signing key. Product REJECTED on F-01, F-02a, F-02b, F-33 (HIGH conditional,
  duress path only).
