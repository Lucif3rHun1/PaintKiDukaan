# Security policy serialization and destructive-control state (F-33 evidence)

Status: source-verified. Runtime UNVERIFIED. No trigger was executed. No wipe was run. No
profile, keychain, database, or IPC call was made. No source, test, or config was changed.
This document records facts. It does not approve any owner gate (O6) and does not apply a fix.

Sources:
- Security lane session `ses_dd6fa629dffe3urPDwxwj5YzFp` (F33 report, latest).
- Independent Verifier session `ses_dd6e51994ffedY3UkCiRxPX3pO` (latest "Verify destructive policy
  safety mismatch"). Verdict: ACCEPT the F-33 claim as a source-confirmed HIGH conditional
  data-loss and control-state defect. Broader than the original report: the display is wrong in both
  directions, and the hostile-response selector has the same defect.
- Tester session `ses_dd47ccb10ffeOWC32YrETIIdE1` (audit pins; the file now has 11 tests, 5 bug-present pins
  and 6 correct-contract cases, per the Verifier).
- Docs source re-check of the anchors below, this pass.

## 1. Read path (missing key)

- Backend `get_setting` returns `Ok(String::new())` for a missing key
  (`src-tauri/src/commands/settings.rs:126-127`). The frontend receives `""`, not `null`.
- `src/shell/lib/ipc.ts:242-249` (`getSecurityPolicy`):
  - `wipe_on_duress: Boolean(raw ?? true)`: `Boolean("")` is `false`. The `??` default never applies to `""`.
  - `wipe_timeout_minutes: Number(raw ?? 5)`: `Number("")` is `0`. The `??` default never applies.
  - Checked by shell one-liner (no app run): `Boolean("")` false, `Number("")` 0, `Boolean("false")` true.
- Effective backend default when the key is absent: `wipe_enabled` `true` and timeout `1`
  (`src-tauri/src/commands/auth/commands.rs:155-166`, `unwrap_or(true)` and `unwrap_or(1)`).
- The existing safe helpers are not used by this loader. `src/lib/settings.ts:31-59` (`loadBool`,
  `loadNumber`) guard with `!raw` and would return the fallback. The `SettingsFields.tsx` copies
  behave the same. The policy loader calls neither.

## 2. Persistence (restart)

- `security.*` keys are runtime-only by design (`settings.rs:25-29` doc comment).
- `sql_col_for` (`settings.rs:29-45`) has no `security.*` entry. The hydrate column list
  (`settings.rs:191-204`) does not include them. Verifier reports a test at `settings.rs:397` that
  asserts `sql_col_for("security.wipe_on_duress") == None`.
- Consequence: after restart the in-memory map has no `security.*` entries. The backend reverts to
  `true` and `1`. The UI shows `false` and `0` (missing key path above).
- Grep of `src-tauri/src` and `src` (Verifier): the three keys appear only in `ipc.ts:243-259`,
  `commands/auth/commands.rs:158-162`, and `security/mod.rs:153`. No SQL, keystore, file, or migration writes them.
  `src-tauri/migrations` does not exist. The scanned schema is `src-tauri/src/db/schema_final.sql`, with 0 `security` matches (see the master-health evidence, section 7).

## 3. In-session round trip (reverse mismatch)

- `set_setting` stores `Value::Bool(false)` in the map (`settings.rs:152-165`, `set_setting_impl`).
- `get_setting` serializes it to the JSON text `"false"` (`settings.rs:126`).
- `Boolean("false")` is `true`. After the owner saves OFF, the UI shows ON while the backend
  honors `false` in-session (`commands/auth/commands.rs:158-160`, `as_bool()`).

## 4. hostile_response (same defect, string form)

- The UI stores `"wipe"` (a JSON string). `get_setting` returns `"\"wipe\""`.
- `ipc.ts:250-251` compares the raw string: `hostileRaw === "warn" || hostileRaw === "wipe"`. The
  compare fails for the quoted form, so the UI shows `"lock"`.
- The backend reads with `as_str()` (`src-tauri/src/security/mod.rs:150-158`) and sees `"wipe"`.
- Backend `Wipe` maps to `WipeData` when the hostile score is at least 60
  (`src-tauri/src/security/hostile_env.rs:235-241`). UI label: "Delete — erase real data"
  (`src/shell/routes/settings/SystemSettings.tsx:439`).
- REFUTED as a shipped deletion path (Verifier counter-evidence, this revision): the hostile check
  compiles only with the non-default `antitamper` feature (`src-tauri/src/security/mod.rs:110-117`;
  `Cargo.toml:157, 167`). It is enabled only by the CI test step `ci.yml:66-67`. Even when enabled,
  `ResponseAction::WipeData` only logs (`security/mod.rs:175-177`). No caller performs deletion
  (`hostile_env.rs:232-241` returns the action only). The earlier "independent of PDE, not traced"
  wording is retired.
- Remaining hostile defect: the raw quoted compare shows `lock` for a stored `"wipe"`, and the label
  "Delete — erase real data" is misleading. Owner decides the label. No profile was queried.

## 5. Save path and values

- `SystemSettings.tsx:362` calls `ipc.updateSecurityPolicy(policy)` with the whole loaded state.
  `ipc.ts:256-259` issues three separate `setSetting` calls under `Promise.all`.
- Slider: `SystemSettings.tsx:405` `min={1}` and `max={30}`. The slider cannot emit `0`. A `0` in
  state can only come from the load coercion (section 1). A Save while the state is `0` writes `0`.
- Backend: `set_setting_impl` validates only SQL-mapped keys (`settings.rs:158-163`). `security.*` is not
  SQL-mapped, so `0` is accepted with no clamp. `spawn_duress_wipe` (`src-tauri/src/security/pin_entry.rs:179-198`)
  returns when `!wipe_enabled`. It computes `delay_secs = minutes * 60` (unchecked) and sleeps only if
  `delay_secs > 0`. Zero means immediate.
- Overflow: `minutes * 60` is unchecked. For very large inputs it can wrap in release. Arithmetic
  only, UNTESTED.
- Partial failure of the three non-atomic `setSetting` calls: UNVERIFIED. Not declared a confirmed bug.
- Owner-only write: `ipc_auth.rs:112-113`. `get_setting` ACL Stocker (`ipc_auth.rs:662-664`), with
  `setting_readable` (`settings.rs:114-116`) limiting `security.*` for non-owners.

## 6. Trigger preconditions (source)

- Duress wipe runs only after a Duress keywrap match (`pin_entry.rs:46-66`). A Duress row exists only
  after PDE provisioning.
- `disable_pde` (`src-tauri/src/security/pde.rs:244-250`) deletes the Decoy and Duress keywrap rows.
  With no Duress row the trigger cannot match.
- Native profile: the batch-2 manifest records PDE Disabled, delete-on-duress unchecked, timeout
  shown as 0 min (`docs/visual-consistency/evidence/native-tauri/NATIVE-BATCH2-MANIFEST.md:37`). That
  matches the coercion in section 1. The manifest is a record, not a live profile query. No claim is
  made that the current profile is actively armed, and no claim is made that PDE being disabled
  protects every destructive action.

## 7. Matrix (source-derived)

| Field | Frontend absent or empty (`ipc.ts:248-249`) | Backend absent (`commands.rs:155-166`) | Persisted across restart |
|---|---|---|---|
| `wipe_on_duress` | `""` → `false` (OFF shown) | `true` | No (runtime-only) |
| `wipe_timeout_minutes` | `""` → `0` ("0 min" shown) | `1` | No (runtime-only) |
| `hostile_response` | `"\"wipe\""` → shows `lock` | `"wipe"` | No (runtime-only) |

Cases A–E (Verifier):
- A. Display OFF, backend armed after restart: CONFIRMED by source. Runtime UNVERIFIED.
- B. In-session display ON after owner OFF: CONFIRMED by contract. New in the Verifier pass.
- C. Timeout displays 0, backend uses 1: CONFIRMED by code.
- D. Hostile `"wipe"` displays `lock`: CONFIRMED by contract. Runtime UNVERIFIED.
- E. Backend accepts 0 minutes, immediate wipe after duress entry: CONFIRMED by code. NOT reproduced.

## 8. Tester audit pins (HISTORICAL snapshot: 10 tests at that time; current file has 11, see section 12)

File: `tests/frontend/security-policy-serialization.audit.test.ts` (6886 bytes, mtime 13:43 on 30 Nov).
- Command: `pnpm vitest run tests/frontend/security-policy-serialization.audit.test.ts`.
  This pass: exit 0, `Test Files 1 passed (1)`, `Tests 10 passed (10)`, 5.79 s. Exit code is verified this pass.
- Mock boundary: `vi.spyOn(ipc, "getSetting")` and `vi.spyOn(ipc, "setSetting")` on the real `ipc`
  object. `getSecurityPolicy` and `updateSecurityPolicy` run unmodified. A fake backend mirrors
  `settings.rs:118-129`: absent key → `""`, stored value → JSON text.
- Pins (green = bug present; update, do not delete, when fixed):
  - Absent keys give `wipe_on_duress: false`, `wipe_timeout_minutes: 0`.
  - Stored `"false"` gives `wipe_on_duress: true`.
  - Round trip: save `wipe=false`, then load gives `true`.
  - Stored `"\"warn\""` gives `hostile_response: "lock"`.
- Correct-behavior cases (green): `"true"` and `"10"` parse correctly. Unknown hostile value falls
  back to `lock`. `null` gives defaults. Outbound values are unchanged. `loadBool` and `loadNumber`
  parse correctly with fallback. Helpers are correct; the bug is in the inline `ipc.ts` code.
- Not proven: red-before-fix. No fixed revision exists, so the pins were not flipped. Pass proves
  the bug is present, not that a fix works.
- Not run this pass: full `pnpm test` and `tsc -b` for this file's scope.

## 9. Count note

- HISTORICAL (before the restore-form pins), Verifier-reported: full `pnpm test` exit 0, 68 files, 587 tests passing. Superseded by 590 tests / 69 files in `verification-matrix.md` (Final validation). Prior 67 / 576 plus the
  11-test policy file. Docs focused run of the policy file this pass: exit 0, 11 passed.
- The earlier "586 in 68" estimate in an earlier draft is superseded and is not a result.

## 10. Limitations

- Runtime display, restart behavior, stored contents, and the native screenshot are UNVERIFIED.
- `src-tauri/migrations` does not exist. The writer search covered `src-tauri/src` and `src`, including `db/schema_final.sql`.
- Overflow and partial-save failure are unverified (section 5).
- Trigger path for hostile wipe not traced end to end (section 4).
- No defensive or forensic efficacy assessment is made. No purge method is discussed.

## 11. Fix options (for the owner; not applied, not approved)

1. Persist `security.*` in SQL and hydrate it at unlock (owner gate O6 and the O1-style persistence decision).
2. Decode values with `loadBool` and `loadNumber`, and decode `hostile_response` as a typed enum.
   Show an explicit unknown state instead of defaults.
3. Clamp the backend to 1–30 minutes and reject `0`.
4. Block Save until the policy fields are confirmed loaded, and verify each write by read-back.
5. Safest interim (owner decision): disable automatic destructive flows until the owner approves
   a typed and validated policy.

## 12. Revision (Verifier counter-evidence, this pass)

- Hostile wipe deletion: REFUTED as a shipped path (section 4). Duress path: HIGH conditional on a
  Duress keywrap row and runtime `wipe_enabled`.
- Policy test file `tests/frontend/security-policy-serialization.audit.test.ts`: 11 tests, 11 pass
  (Docs focused run this pass: exit 0, `Tests 11 passed (11)`). Earlier "10 pass" figures in sections 8 and 9
  are history.
- HISTORICAL Verifier integrated checks (fresh at the time, reported): full `pnpm test` exit 0, 68 files, 587 tests passing (current: 590 / 69, see `verification-matrix.md`)
  (prior 67 / 576, plus 11). `pnpm exec tsc -b` exit 0. `pnpm lint` exit 0. `pnpm build`
  (`check:sql && tsc -b && vite build`) exit 0, 23.14 s. Production bundle contains 0 showcase fixture
  literals and 0 bridge endpoint `127.0.0.1:1422` matches. Rust not rerun in that lane.
- Migrations: `src-tauri/migrations` does not exist. The scanned schema is `src-tauri/src/db/schema_final.sql`. No claim is made that all historical migrations were scanned.

