# Lockout reader review and envelope census (point-in-time, 2026-11-30)

Status: source-only evidence. No runtime test was run for this review. No file was written
in the repo or in the home directory. No source, config, test, or key was changed.
Source: Security lane session `ses_dd6fa629dffe3urPDwxwj5YzFp` (final message, "Close lockout
reader evidence gap"), with the source lines re-checked by the Docs pass. Findings are
factual notes. They are not policy or design decisions.

## 1. `read_lockout_from_keystore` (14 grep hits in `src-tauri/src`)

Breakdown of the 14 hits: 1 definition, 3 imports, 1 re-export, 1 test-only, and 8 real
call sites. "14 calls" is wrong and is withdrawn.

| # | Location | Kind | Role |
|---|---|---|---|
| 1 | `commands/auth/lockout.rs:16` | import | none |
| 2 | `commands/auth/lockout.rs:111` | call | `record_failed_attempt`: reads the persisted row, then overwrites `failed_attempts` with the in-memory value (`:110-114`) |
| 3 | `commands/auth/lockout.rs:131` | call | `handle_lockout`: reads action and base minutes, writes `locked_until` |
| 4 | `commands/auth/lockout.rs:258` | call | `current_lockout_until`: durable window read |
| 5 | `commands/auth/lockout.rs:281` | call | `read_deception_flag` |
| 6 | `commands/auth/lockout.rs:291` | call | `set_deception_flag`: read-modify-write |
| 7 | `commands/auth/lockout.rs:422` | test | test-only |
| 8 | `commands/auth/keystore.rs:208` | definition | `pub(crate) fn read_lockout_from_keystore` |
| 9 | `commands/auth/commands.rs:16` | import | none |
| 10 | `commands/auth/commands.rs:78` | call | `app_bootstrap`: SEED (`:80` assigns `failed_attempts` from the persisted row) |
| 11 | `commands/auth/mod.rs:33` | re-export | none |
| 12 | `commands/recovery.rs:10` | import | none |
| 13 | `commands/recovery.rs:103` | call | `recovery_lockout_gate`: reads `locked_until` only |
| 14 | `commands/recovery.rs:118` | call | `record_recovery_failure`: persisted `+= 1` (`:119`) |

Breakdown check: 1 definition (#8) + 3 imports (#1, #9, #12) + 1 re-export (#11) +
1 test (#7) + 8 calls (#2, #3, #4, #5, #6, #10, #13, #14) = 14.

### 1a. Counter seed and read/write paths (verified)

- Seed: `app_bootstrap` (`commands/auth/commands.rs:78-84`) reads the persisted lockout row
  and assigns `state.failed_attempts`. A missing row keeps 0. A read error other than
  "no rows" returns the error. This is the only seed site.
- In-memory default: 0 (`commands/auth/types.rs:186`).
- PIN doors increment the in-memory counter, then persist it with `record_failed_attempt`:
  - `unlock`: `commands.rs:262-264` (+1), `:267` (record), `:269-271` (deception threshold),
    `:273-275` (lockout at max).
  - `login_user`: `commands.rs:606-610` (+1), `:611` (record), `:612-614` (lockout),
    `:615-617` (deception).
  - `verify_owner_pin`: `commands/auth/session.rs:69-73` (+1), `:74` (record), `:75-77` (lockout),
    `:78-80` (deception).
- `record_failed_attempt` (`lockout.rs:110-114`) overwrites the persisted tally with the
  in-memory value. The persisted count is not incremented from the persisted state.
- Only `record_recovery_failure` (`recovery.rs:117-126`) increments the persisted row (`:119`).
- Durable window enforced across restart: `unlock` `commands.rs:139-147`, `login_user`
  `:553-561`, `verify_owner_pin` `session.rs:49-57`, recovery gate `recovery.rs:102-113`.
- Narrow fail-open note (code proof only; LOW): `recovery_lockout_gate` (`recovery.rs:103`)
  and `record_failed_attempt` (`lockout.rs:111`) use `unwrap_or_else(default_lockout_row)`.
  A read failure is treated as "no lockout". Unlock fails closed on the same read. Reachable
  only if the `lockouts` table is corrupt while `keywrap` stays readable. The app has no
  file-write path to that state.

### 1b. Counter reset sites (verified)

- `lockout.rs:163` (wipe branch; files deleted).
- `lockout.rs:270` inside `clear_lockout`, which also clears the sidecar row.
- `commands.rs:229` (unlock success), `commands.rs:146` (unlock expiry, before the PIN is tried).
- `commands.rs:560` (login expiry), `commands.rs:628` (login success).
- `session.rs:56` (verify expiry), `session.rs:63` (verify success).
- `recovery.rs:454` (restore success, in memory, plus clear).
- Effect: the escalation index (`lockout.rs:135-142`) sees `attempts == max` on each window, because
  expiry resets the cumulative count to 0 before the next window. This is F-05.

### 1c. Door return values (verified)

- `unlock`: `Ok(UnlockResult)` on success. `Err(LockedOut{until})` at the gate (`commands.rs:142-144`).
  Wrong PIN gives `Err(WrongPin)`. At threshold, `handle_lockout` returns `LockedOut` or `Wiped`.
  Deception does not short-circuit.
- `login_user`: `Ok(Session)` on success. `LockedOut` at the gate (`:556-558`). Unknown user gives
  `WrongPin` without counting (`:592`). Mismatch counts, then `WrongPin` (`:618`).
- `verify_owner_pin`: `Ok(())` on success. Deception flag gives `WrongPin` before the lockout gate
  (`session.rs:43-45`). `LockedOut` at the gate. Mismatch counts, then `WrongPin`.
  Its only caller is `commands/sales/return_sale.rs:704`.
- `restore_from_recovery`: `LockedOut` from `recovery_lockout_gate` (`recovery.rs:415`). Wrong
  passphrase calls `record_recovery_failure` (`:424`), then `WrongRecoveryPassphrase`. Success
  clears (`:454`, `:458`).

## 2. Raw PIN unwrap callers (owner-gated; LOW; no counter)

These call `keywrap::unwrap_with_pin` directly. None increments a counter or checks
`current_lockout_until`. All are owner-gated. Precondition: an owner session.

| Location | Function | Gate |
|---|---|---|
| `commands/auth/commands.rs:346` | `change_pin` | owner check at `:325`, validation `:331` |
| `commands/recovery.rs:373` | `set_recovery_passphrase` | `authorize` at `:354`, 12-character check at `:357`, DB handle `:361-368`, keywrap read `:372`, verify comment `:371`, unwrap `:373`. Chain spans `recovery.rs:349-388` |
| `security/pde.rs:341` | `change_decoy_pin` | `authorize` Owner |
| `security/pde.rs:374` | `change_duress_pin` | `authorize` Owner |

Also `security/pde.rs:43` (`reject_pin_collision`) unwraps other rows with a candidate PIN.
It is owner-gated and does not count. LOW.

Lockout-aware path: only `verify_owner_pin` (session.rs) is rate-limited. Its only caller is
`return_sale.rs:704`.

## 3. Staff user wrong-PIN path (factual note)

A wrong PIN for an unknown staff user takes the dummy KDF path. It does NOT increment the
counter. This matches `login_user` `commands.rs:592` (unknown user gives `WrongPin` without
counting). This is a factual observation, not a new confirmed attack claim.

## 4. Envelope census (point-in-time, scoped, header bytes only)

Method: directory listing plus the first 8 bytes of each top-level file, checked for the PKB1
magic. No file content was retained or reported. Counts only.

| Location | Present | Top-level files | PKB1 magic | Other |
|---|---|---|---|---|
| `~/Library/Application Support/paintkiduakan/backups` (default target, `backup.rs:195`) | yes | 0 | 0 | 0 |
| `~/Library/Application Support/in.paintkiduakan.master` (app data) | yes | 11 | 0 | 11 non-PKB1 |
| `~/Library/Application Support/paintkiduakan` (legacy product dir) | yes | 0 | 0 | 0 |
| `$TMPDIR/pkb-audit-home.*` (approved audit canaries) | none | 0 | 0 | 0 |
| `src-tauri/tests/**/*.pkb1` (repo fixtures) | none | 0 | 0 | 0 |

- Version field: none found, so no version counts.
- Scope: NOT scanned: Windows and `%LOCALAPPDATA%` default targets, any other folder, cloud
  paths, home-wide paths.
- Disclosed scope deviation: the app-data directory is user-data territory. Only the first 8
  bytes of its 11 top-level files were read, to classify them.
- Meaning: zero PKB1 envelopes in the scanned locations. This is NOT a guarantee for
  unscanned locations. The v1 compatibility policy remains an owner gate, unchanged.
