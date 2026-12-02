# Restore form: submit before confirm (supporting safety note for F-32)

Status: supporting evidence for the frontend restore flow. This is not a new finding,
not a new F-number, and not an exploit. It is a frontend guard gap next to F-32. It
does not change F-32's backend findings. Update 2026-11-30: a local frontend fix is IMPLEMENTED (section 8).
Backend F-32 remains OPEN.

Scope of this note: what the code does, what two checks observed, and what they do not
prove. No source, test, profile, key, GUI, or raw session export was changed or stored.
No destructive flow was run. No restore or Confirm was executed.

## 1. Source read (current code)

File: `src/lib/security/firstLaunchRestore.tsx` (lowercase on disk).

- `:142-144` the `<form>` element uses `onSubmit={handleSubmit(onSubmit)}`.
- `:102-106` `onSubmit` has no active-step guard. It calls
  `ipc.restoreIntoFirstLaunch(input.envelopePath.trim(), input.passphrase)` directly.
- `goToConfirm` (`:97-100`) advances from the passphrase step only after `trigger("passphrase")`
  passes. The confirm step is a UI screen. The submit handler does not check it.

Consequence (code reading, handler level): any form submit that passes the zod schema
reaches the restore call. Whether a user can produce that submit at the passphrase step
depends on the browser and keyboard path, which Section 2 probes and Section 4 limits.

## 2. Runtime probe (single run, DONE)

Artifact: `docs/visual-consistency/evidence/runtime-measurements/wizard-step-fixtures/restore-enter-safety-probe.json`
(owned by the visual-consistency lane; read only here).

Setup recorded in the artifact:

- Isolated dev fixture. Actor: General `ses_dd3649402ffeng03MZj2vClDJi`. The lane reports it used
  the Obscura CLI over CDP, per a retained receipt kept outside the repo. The JSON itself has NO
  engine field. The field's absence does not mean the actor is unknown. The JSON describes only
  the fields it holds. The engine attribution comes from the receipt, which this docs lane did not
  independently verify.
- Dev server origin `127.0.0.1:1420`.
- Fresh hash `#/__security/first-launch`. `__TAURI_INTERNALS__` and `__TAURI__` both `undefined`.
- Network: one origin, `127.0.0.1:1420`, 286 requests. No `1422` request.
- Dummy backup path entered through the file step (length 31 recorded; value not stored).
- Passphrase entered at the passphrase step (length 31 recorded; value not stored).
- A capturing `submit` listener with `preventDefault` and `stopImmediatePropagation` was
  installed before typing. It blocked React and all IPC. `barrierInstalled: true`.

Observed:

| Point | Result |
|---|---|
| Before typing | heading "Restore from backup"; 1 password field; 0 submit buttons; final "Restore" button absent; active element `BODY` |
| At passphrase step | same heading and field count; active element `restorePassphrase`; final button absent |
| Enter | one `keyDown` and one `keyUp` Enter via `Input.dispatchKeyEvent` |
| Submit records | exactly one record: `eventTrusted: false`, `submitterTag: null`, active element `INPUT:password`, `inputBlockingCount: 1`, `phase: 1` |
| After | still "Restore from backup"; final button absent; no step change |

Reading: at the passphrase step, one Enter keypress produced one form `submit` event,
with the final restore button absent. The barrier stopped it before React ran. No
Confirm was clicked. No restore call was made.

## 3. Test evidence (handler level, synthetic) — HISTORICAL (pre-fix); current state in section 8

File: `tests/frontend/first-launch-restore-submit.audit.test.tsx` (3 tests). The file mocks
only `src/shell/lib/ipc`. The real component, React Hook Form, zod schema and store run.

| Test | Kind | Asserts |
|---|---|---|
| Normal pointer flow | pass | valid path and passphrase, then Continue, reaches the confirm screen; restore not called |
| `AUDIT PIN: synthetic form submit ...` | pass (pins current bug) | `fireEvent.submit(form)` at the passphrase step calls `restoreIntoFirstLaunch` with the dummy path and passphrase |
| Short passphrase (<12) | pass | `fireEvent.submit(form)` with a 5-character passphrase shows the validation message; restore not called |

The AUDIT PIN test is written to fail on purpose once the step guard lands. Its comment
states the expected future behavior. Current status (2026-11-30, final Verifier
`ses_dd6e51994ffedY3UkCiRxPX3pO`, Verifier-reported): the full `pnpm test` run is 590 tests,
69 files, 0 failed, and includes these 3 tests. The 3 tests are GREEN. The AUDIT PIN test
pins the bug as PRESENT: a mocked `restoreIntoFirstLaunch` is called on a premature form
submit. It is not a native Enter test and not a real restore. This docs lane did not rerun
the suite. The earlier 587 / 68 count is historical and predates these tests.

## 4. What the evidence does not prove

- **Engine and target are not independently proven.** The JSON has no engine field. The
  General lane's retained receipt attributes the Enter to Obscura CLI over CDP. This docs lane
  did not verify that receipt. Treat the attribution as lane-reported. The submit is untrusted (`eventTrusted: false`). A CDP `Input.dispatchKeyEvent`
  is synthesized input. It is not evidence of a real Chrome, WebView, or native keypress.
- **Native WebView behavior is unverified.** No check ran in the packaged Tauri app or
  in a real WebView on the target OS. The implicit Enter submission must be confirmed
  on the native engine before any exploit claim.
- **Handler-level tests are synthetic.** `fireEvent.submit` proves the handler behavior,
  not the browser's submit path.
- **No backend claim.** Nothing here tests `restore_into_first_launch`, the public
  pre-decrypt wipe, or the decoy/legacy-family removal. Those stay with F-32 under
  its own runtime UNVERIFIED label.
- **No visibility of the confirm step.** The confirm screen's absence at the passphrase
  step is the observed state. The probe does not test whether a visible Confirm button
  would change the submit path.
- **Typecheck coverage.** The root `tsconfig` includes only `src`. The new test file is
  not type-checked by `tsc -b`. Its green Vitest result does not imply type safety.

## 5. Combined claim (bounded)

The restore handler does not enforce that the confirm step is active. If a valid form
submission reaches the handler, restore is called. The absence of an in-UI Confirm button
at that step does not gate the handler. Whether ordinary keyboard input reaches the
handler through a native engine is UNVERIFIED. This note does not claim an exploit.

## 6. Proposed (now IMPLEMENTED locally in section 8; kept for history)

Frontend safety acceptance for Phase 2 (see `REMEDIATION-PLAN.md`):

- Reject or advance a premature submit at the passphrase step until the explicit Confirm
  step. Never call restore from the file or passphrase step, even when all fields pass the schema.
- Keep normal Continue validation and accessible keyboard operation.
- Only an explicit Confirm submission may invoke the restore function.
- Convert the AUDIT PIN test to expect no call when repaired. Keep the pointer and short-passphrase controls.
- Do not mandate a global Enter trap. Its accessibility effect is unverified.
- This frontend guard does not substitute for the backend restore and data-authorization
  fixes (O1, O2) or for owner consent.

## 7. Verification commands (this note)

- Read only: the probe JSON, the test file, `src/lib/security/firstLaunchRestore.tsx` lines 95-154.
- No test, build, or tool run was executed by this docs lane for this note.
- Final Verifier: rerun the focused file and the full suite on the unchanged state.

## 8. Local frontend fix (2026-11-30, addendum)

Status: IMPLEMENTED locally in `src/lib/security/firstLaunchRestore.tsx`. Verifier-reported and independently
accepted in the final Verifier run `ses_dd6e51994ffedY3UkCiRxPX3pO`.

- Change: a guard at `firstLaunchRestore.tsx:105` (`if (step !== 2)`). A submit at step 1 advances to the Confirm
  step without calling `restoreIntoFirstLaunch`. Only step 2 (explicit Confirm) calls restore.
- Tests: `tests/frontend/first-launch-restore-submit.audit.test.tsx`, 4 tests now: normal pointer flow; synthetic
  premature submit makes NO IPC call; explicit Confirm calls restore once; short invalid passphrase blocked.
  The three earlier bug-pinning tests (section 3) are converted to regressions. The 590 / 69 count is historical.
- Checks (Verifier-reported): `pnpm test` 595 tests, 70 files, all pass (this file included). The red baseline for
  the pre-fix run was reported by the writer and was NOT independently rerun.
- NOT verified: native Enter behavior in a real WebView or Chrome after the fix. The probe in section 2 is still
  the only runtime observation, and its engine attribution is lane-reported (see section 2).
- Scope: frontend guard only. Backend F-32 (public pre-decrypt wipe; legacy-name guard; second-DB write) remains OPEN.
- Typecheck: project `tsc -b` covers `src` only, so the new and changed test files are NOT strictly type-checked by
  that command. The restore writer reported a separate temporary TS config check of the test file. That check is
  NOT a final strict whole-tests check.

Sources: `restore-enter-safety-probe.json`; `tests/frontend/first-launch-restore-submit.audit.test.tsx`;
`src/lib/security/firstLaunchRestore.tsx:97-106, 142-144`.
