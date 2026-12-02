# Security audit: authentication, locking, PIN brute force, forensic recovery, leak points

Status: **COMPLETED scoped source audit with runtime gaps (Verifier DONE;
product REJECTED).** The Verifier accepted report fidelity, rejected the
implemented product security (F-01, F-02a, F-02b stand), and left broad runtime
coverage unverified. This is a completed audit, not a claim that everything is
secure. Product remediation is separate work and is not silently required for
the audit to count as done.

Snapshot: 2026-12-01 (current revision). Working tree is uncommitted on top
of HEAD (see `verification-matrix.md`). The 2026-11-30 text is preserved below
as history where marked. Interim fail-closed hardening and narrow owner
approvals are recorded in `evidence/interim-fail-closed-hardening.md`; they do
not approve the larger O1–O10 designs, and the Final Verifier's broad
integrated checks are still pending with no new full-suite claim.

## Read this first

- Scope: authentication and PIN handling, lockout, data at rest, temp and log
  residue, backup and restore, the updater key, CI secret handling, and what a
  forensic examiner could recover from a stolen or seized machine.
- Defensive review only. The package records what data survives and where. It
  gives no steps for removing evidence, defeating logging, or recovering data.
- No source, config, or runtime data was changed. No commit, push, or dependency
  download. No database, Keychain, or keystore access. No destructive command.
- No PIN, passphrase, key material, phone number, or recovered value appears
  here. An old test PIN appeared in an earlier transcript and must be treated
  as exposed. Its value is not printed.
- Raw session exports are not in the repo. They sit in a restricted temp
  directory (see `verification-matrix.md`, "Raw exports"). Only sanitized text
  from the lane reports informs these documents.

## Documents

| File | Contents |
|---|---|
| `README.md` | This summary, scales, threat models, top actions |
| `findings.md` | One entry per finding with evidence, preconditions, verified vs inferred, impact, remediation; a table of withdrawn and corrected claims |
| `artifact-inventory.md` | Locations of DB, WAL/SHM, keystore, Keychain, temp, logs, backups, repo files; retention, lock/reset limits, and content status |
| `verification-matrix.md` | Checks run here, lane-reported results, test status, gaps, platform scope |
| `REMEDIATION-PLAN.md` | OWNER-GATED DRAFT, NOT APPROVED, NOT IMPLEMENTATION-READY. Critic final review ACCEPT as owner-gated DRAFT. Owner gates O1 to O10 and O2a unapproved. N4 execution active; permission granted |
| `evidence/dependency-audit.md` | Dependency scanner metadata, hashes, advisory DB state, counts, reachability classification |
| `evidence/cargo-audit-2026-11-30.json`, `evidence/pnpm-audit-2026-11-30.json` | Copied scanner output, unmodified, no secrets (see the evidence document) |
| `evidence/interim-fail-closed-hardening.md` | Interim fail-closed record (2026-12-01): refused destructive paths, narrow owner approvals, test/CI scoping, money-fix scope, and current blockers. Not an approval |

## Scales

**Severity** (impact if the stated condition holds):
- HIGH: irreversible shop-data loss, a functional data-safety failure, or key
  material whose exposure is a serious hygiene failure.
- MEDIUM: durable or recoverable sensitive data, or a stated control that
  is bypassable with a limited blast radius.
- LOW: hygiene, drift, or a weak control without a direct exploit.
- INFO: a latent or debug-only condition, or an owner decision.
- CONDITIONAL: the severity depends on a fact not yet established. The
  condition is named.

**Confidence**:
- CONFIRMED: read in code or config, with path and line, during this package or
  the lane (see the evidence column).
- LANE-REPORTED: reported by a review lane with evidence; not re-read here.
- PARENT-REPORTED: reported by the parent orchestrator from a canary or test run
  that this package did not re-run.
- INFERRED: a conclusion from code, not tested at runtime.
- UNVERIFIED: no completed evidence. Do not act on it as fact.

## Threat models

| Model | Attacker and goal | Main findings |
|---|---|---|
| T1 Casual user at the till | Accidental or curious use while the app is open | F-01 (destructive command reachable with no PIN), F-18 |
| T2 Other local account on the same machine | Read temp, log, or receipt files left by the app | F-04, F-08, F-09, F-24, F-16 |
| T3 Stolen machine, locked, FileVault off | Read at-rest data offline | F-03 (repo, not the machine), F-07, F-10, F-16, F-25. FileVault is ON on the dev host; other machines differ |
| T4 Stolen machine, FileVault on, offline | Brute-force the owner PIN from recovered auth material | F-04, F-07, F-21 |
| T5 Live local user, online guessing | Unlock by trying PINs | F-05, F-06, F-12, F-11 |
| T6 Forensic examiner with backups or Time Machine | Recover shop data after "reset" | F-02c (conditional, crafted body only), F-09, F-10, F-25; Time Machine has no destination configured on the dev host |
| T7 Holder of a repo clone | Abuse the updater signing material | F-03 (conditional forgery impact) |
| T8 Owner or insider using duress features | Destroy data on purpose | F-18 (owner decision, not a guide), F-33 (duress path only, conditional: UI can show the duress wipe OFF while the backend is armed) |
| T9 Signed-in staff user | Use update or log commands beyond intent | F-28 (updater check and apply are Stocker-level) |
| T10 Owner relying on the Master health screen | Believe the shop is healthy when a check fails or a value is not measured (false assurance; not an exploit) | F-34 (MEDIUM, operational): overall "Healthy" is a hardcoded `ok`; operational values are fixed zeros; integrity failures do not change overall. See `evidence/master-health-diagnostics.md` and `findings.md` F-34 |
| T11 Cashier or owner saving a formula or amount | Saves a value different from what was typed (financial correctness; not an exploit) | F-35 (MEDIUM): F9 while a price field is focused and unblurred saves the previous value. Blast radius beyond the formula form not established. See `evidence/formula-f9-commit-order.md` |

## Top actions

0. **URGENT, F-33 (HIGH, conditional, duress path only; CRITICAL prioritization): the duress wipe policy shown in the UI can disagree with the armed backend policy (missing-key coercion `""` to OFF/0, restart loss of `security.*`, `"false"` shown ON, save can write 0). The hostile-wipe deletion path is REFUTED as shipped (log-only; antitamper off by default). Its UI label "Delete — erase real data" is misleading. Safely disable automatic duress destructive flows until the owner decides O6. Not approved, not implemented. See `evidence/security-policy-serialization.md` and `REMEDIATION-PLAN.md` section 16.**
1. **F-01: Gate `wipe_and_reset` on a verified PIN or recovery passphrase and
   snapshot before deleting.** Current guard: "no session" only.
2. **F-02a, F-02b: Repair backup and restore (functional failures) before any
   backup is relied on.** The helper canary (10 tests) and the command pins (10
   tests) are DONE. The pins pin the defects; they are not fix tests. Runtime
   bootstrap, keychain, and UI behavior remain open. F-02c is MEDIUM conditional:
   an IPC-capable caller and a readable PKB1 file are enough. No owner passphrase
   is needed. F-32 (new): the public first-launch restore wipes the legacy family
   and the decoy before decrypt, and can write a second DB. A related frontend guard gap (passphrase-step submit reaching restore) is IMPLEMENTED locally 2026-11-30 (restore only from the confirm step); backend F-32 remains OPEN (supporting note: `evidence/restore-form-confirmation.md`; not a new finding). Do not apply
   production remediation until the owner approves the fix. Interim state
   (2026-12-01): `restore` and `restore_into_first_launch` now refuse before
   any file operation, but no working restore exists; backup creation is still
   broken (F-02a) and v2 is not implemented. See
   `evidence/interim-fail-closed-hardening.md`.
3. **F-03: Remove the tracked root `minisign.key` from the index, after owner
   authorization.** Decide rotation separately. Do not claim the current
   production key is known or compromised.
4. **F-04, F-09, F-24: Stop plaintext writes to temp and to the second log file.**
   Keep the keystore in memory. Debug-gate or delete the receipt PDF after print.
5. **F-05, F-06: Fix lockout escalation and anchor the counter.** Do not reset the
   cumulative count on expiry. Bootstrap seeds the counter from the persisted row
   (`commands/auth/commands.rs:78-84`); rollback to an older sidecar still stands.
6. **F-34 (MEDIUM, operational, false assurance; not an exploit): the Master health screen's Healthy badge is a hardcoded `ok` (`src-tauri/src/hardening.rs:115`). Operational values (day close, low stock, pending sales) and network fields are fixed zeros or stubs (`:155-164`). A failing integrity check does not change the overall status. Measured fields exist but do not feed the aggregate. Do not read the screen as a measurement. Phase 2 remediation is proposed in `REMEDIATION-PLAN.md`. See `evidence/master-health-diagnostics.md`.**
7. **F-35 (MEDIUM, financial correctness; not an exploit): on the formula form, F9 while the price field is focused and not blurred saves the previous price (`src/domain/formulas/FormulaForm.tsx:94, 177`; `MoneyInput.tsx:102-107`). Other F9 callers with the same pattern are candidates, not proven. Local fix IMPLEMENTED 2026-11-30 in `FormulaForm` only (`flushSync` blur before submit; invalid-amount guard; `MoneyInput` unchanged; 4 local regression tests in `tests/frontend/formula-f9-price.test.tsx`, pass in the 595 / 70 run). Live native F9 and other F9 callers are UNVERIFIED. The larger Phase 2 redesign is not approved. See `evidence/formula-f9-commit-order.md` section 9.**
8. **F-20, F-27, F-29: Correct stale docs; PoC guards now pass 10/10 as
   string-anchored checks.** The new pending item is the bare `codesign`
   call (F-29). Its fix is proposed, not implemented.
9. **F-17, F-30, F-31: Dependency work after owner approval. Scanner counts are
   Verifier-accepted; reachability is still unknown for several items.** 16 Cargo
   advisories (F-17; reachability differs per crate), 7 prod-flagged pnpm
   advisories (F-30; zod high, dompurify moderate and low; reachability not
   established), and the ignored `package.json` pnpm block (F-31). Scanner
   flags are not reachability. See `evidence/dependency-audit.md`.

## What this package does not establish

- That the app is secure. The product was REJECTED for acceptance. Multiple
  areas remain unmeasured or unread.
- That any runtime behavior (lockout, rollback, wipe, backup) happens as the
  code reads. None was exercised live.
- That the backup plaintext leak exists on a normal path. The canary did not
  reproduce it. F-02c records only the conditional crafted-body case.
- That the interim fail-closed refusals equal a working product. The reviewed
  destructive entry points (wipe/reset/restore/lockout/duress/first-launch)
  refuse before IO, but the normal-`Db` unknown-schema SQL reset is a separate
  OPEN blocker, backup creation is still broken, no working restore exists,
  and the Final Verifier's broad integrated checks are pending.
- That the production updater public key is the one in `minisign.key`.
- That any KDF timing applies to a real attacker. Two release-mode observations
  exist on one machine (`evidence/kdf-release-timing.md`). They are timing only.
- Platform behavior on Windows or with a real macOS Keychain prompt.

See `verification-matrix.md` for the full gap list.
