# Formula F9 saves a stale price when the price field is not blurred (F-35 evidence)

Status (2026-11-30 update): the F-35 local fix is IMPLEMENTED in `FormulaForm` only (section 9). The
sections below describe the state BEFORE that fix, except where marked. Native live behavior after the fix is
UNVERIFIED. Other F9 forms are UNVERIFIED and NOT globally fixed.

Original status (pre-fix): source-confirmed by Docs reads of the exact paths below. Runtime observed by the Debugger in a
native A/B probe on FAKE test data only (formula 9001 "Visual QA formula"). The sanitized Debugger
reports are referenced at their approved-temp paths and are NOT copied here. This file records facts. It does
not approve a fix, does not change any gate, and does not add a regression test.

Sources:
- Debugger session `ses_dd4476bcafferVELiiGtL6FVu2`. Sanitized reports, read by Docs, not copied:
  `$TMPDIR/opencode/pkb-price-diagnosis/source-findings.md`, `gui-probe-report.md`, `control-report.md`.
  Raw AX JSON and PNG captures in the same directory are NOT used or reproduced here.
- Docs source reads (paths and lines below).

## 1. Source path (CONFIRMED)

- `src/domain/formulas/FormulaForm.tsx:35`: `const [price, setPrice] = useState(initial?.retail_price_paise ?? 0);`
- `src/domain/formulas/FormulaForm.tsx:62` and `:75`: payload `retail_price_paise: price`.
- `src/domain/formulas/FormulaForm.tsx:94`: `useShortcut({ key: "F9", scope: "global", allowInInputs: true, ... onMatch: () => formRef.current?.requestSubmit() })`.
  F9 submits WITHOUT a blur of the focused input.
- `src/domain/formulas/FormulaForm.tsx:177`: `<MoneyInput value={price} min={0} onChange={setPrice} required />`.
- `src/components/ui/MoneyInput.tsx:56-76` (`commitValue`): the only path that calls `onChange` for a
  parsed value. Empty input with `required` sets invalid. Otherwise it calls `onChange(nextPaise)` at `:75`.
- `MoneyInput.tsx:94-97`: typing updates LOCAL display only (`setDisplay`). No `onChange`.
- `MoneyInput.tsx:98-100`: focus sets display only.
- `MoneyInput.tsx:102-105`: `onBlur` calls `commitValue`, which emits the parent `onChange`.
- `MoneyInput.tsx:106-107`: Enter calls `blur()`, which commits.

Result: the parent `price` state changes only on blur or Enter. An F9 save made while the field is focused and
not blurred sends the previous state, which is `0` for a new formula or the stored value for an edit.

## 2. Backend (CONFIRMED not the cause)

- `src-tauri/src/commands/formulas.rs:109-113`: `validate_price` rejects only negative values.
- The `update` function (around `:331-348`) stores `retail_price_paise` as given (`params!`, `:331-348` region).
- Existing tests pass explicit prices. The backend performs no transform on this path.
- Backend contract or schema change: NOT needed for this bug.

## 3. Native runtime (fake data; sanitized report)

- Fake formula 9001 "Visual QA formula". No real money, no print, no production data, no source change.
- The sanitized probe report records the edit dialog opening with the price field at 0.00. The Debugger's
  brief also mentions a 2500.00 entry saving as 0; that wording is not in the sanitized report and is not relied on here.
- Unblurred probe: edit dialog opened (price 0.00). Select-all, then type `2500`. The tool returned
  `INTERACTION_FAILED` with `mutation_dispatched=true`, but the field DID change to `2500`. A second type
  call without a fresh read was not a retry; it appended, producing `25002500`. This blind append is
  disclosed here. This is NOT the value of the saved repro, which is stated separately below.
  F9 with the field still focused gave toast "Updated 9001", dialog closed, detail `₹0.00`.
- Control (fresh form, same fake formula): select-all, type `2500` once. Tool reported the same failure
  envelope with `mutation_dispatched=true`, and a FRESH accessibility read showed `2500`. Tab then gave
  `2,500.00` (blur commit). F9 then gave toast "Updated 9001" and detail `₹2,500.00`.
- Saves in the diagnostic session: 2 total (unblurred F9 saved 0; blurred F9 saved 2500). The prior owner save
  at 0 is not counted here.
- Final fixture state: formula 9001 retail price `2500` (fake).
- Automation note: the tool returned a failure envelope even when the mutation had applied. The rule is: read
  fresh state before any retry. Do not retry a type or a save on a failure envelope without a fresh read.

## 4. Hypotheses

- H1 (stale state submitted by F9 without blur): CONFIRMED by the control. Blurred F9 saved the typed value. Unblurred F9 saved the stale state.
- H2 (accessibility set-value not reaching React onChange): REJECTED. The display showed `2500`, and the
  blurred control saved `2500`, so the typed value reached React state.
- Backend transform: NOT a factor (section 2).
- The bug is a source behavior (F9 bypasses the blur commit). It is not a delivery-only artifact of the automation.

## 5. Blast radius (census, NOT exhaustive)

- CONFIRMED site: `FormulaForm.tsx` (F9 at `:94`, MoneyInput at `:177`).
- CANDIDATE sites with the same pattern (F9 allowed in inputs and a MoneyInput on the form). Not proven affected:
  - `src/domain/customers/PaymentForm.tsx`: `allowInInputs: true` at `:84`. The F9 registration at `:93` passes the local callback `save` directly as `onMatch`. `save` (`:90`) calls `formRef.current?.requestSubmit()`. MoneyInput amount at `:145`. Whether the field is blurred before the save is UNVERIFIED for this site.
  - `src/pos/dayClose/CloseDayPage.tsx`: F9 at `:182` opens the confirm dialog (not a direct submit); MoneyInput counted at `:302`, cash in `:309`, cash out `:312`.
  - `src/pos/purchases/InwardPage.tsx`: F9 at `:149` calls `submit(false)`; MoneyInput import at `:19`.
  - `src/pos/sales/ReturnPage.tsx`: F9 at `:280` calls `submit()`; MoneyInput import at `:13`.
  - `src/pos/sales/SalesPage.tsx`: F9 at `:222` calls `submit(false)`; MoneyInput import at `:10`.
- UNVERIFIED, ItemForm: the only verified item is the submit button labelled with the shortcut `F9` (`src/domain/items/ItemForm.tsx:541`). The census did not establish which handler is registered for F9 at that site, or its behavior. Not classified as the same or a different path. Do not treat it as safe or as affected.
- No F9 registration found in this census: `VendorPaymentForm.tsx` (MoneyInput at `:66`), `Cart.tsx` (MoneyInput at `:126`, `:141`),
  `SplitPayment.tsx` (MoneyInput at `:187`). Census is not proof of absence in other files.
- UNVERIFIED: whether any shortcut is suppressed inside text inputs at a given site. The shortcut layer's `allowInInputs` check (`src/lib/shortcuts.ts:52`) applies only where a handler is registered with that flag and wired to the form. Each site's wiring is not verified here.
- Do NOT claim that every candidate is affected. Do NOT claim high tender loss from this hypothetical.

## 6. Fix candidate (historical proposal; superseded by the local fix in section 9)

- Candidate: commit the pending value before submit, inside the established F9 path, without a global
  contract break.
- NOT VERIFIED: a one-line `blur(); requestSubmit()`. React batching may still leave state stale at submit time.
  Any fix must be verified by a test that checks the submitted payload.
- Emitting `onChange` on every keystroke would change the shared `MoneyInput` contract and its partial or invalid
  text behavior. Not mandated here.
- The Frontend writer, after approval, picks the minimum verified fix.
- Regression tests desired (for the approved fix; not written now): desired paise `250000` submitted with F9
  and no blur; the same with Tab; other F9 callers; partial input; validation; paise precision; shared
  reuse of `MoneyInput`.
- Backend: no contract or schema change for this bug.
- No new dependency. No new `MoneyInput` wrapper. No page rewrite.

## 7. Tests (status)

- HISTORICAL, PRE-FIX state: no automated regression test existed for this case. CURRENT (2026-11-30, final Verifier `ses_dd6e51994ffedY3UkCiRxPX3pO`): `tests/frontend/formula-f9-price.test.tsx` has 4 local regression tests, included in the 595 tests / 70 files run. Earlier 590 / 69 (and 587 / 68) runs predate these tests. Earlier note, kept for history: the 590 / 69 suite did not
  include it. Do not describe the Debugger's runtime checks as Tester pins.
- The Debugger's native A/B probes are runtime evidence on fake data, not automated tests.
- 2026-11-30 update: regression tests now exist in `tests/frontend/formula-f9-price.test.tsx` (4 tests; see section 9).
  The earlier statement "no automated regression test" applies to the pre-fix state only.

## 8. Limitations

- Native observations: one fake formula, one form session per run, automation tool envelopes.
- Blast-radius census is grep-based. Not exhaustive.
- The Debugger reports are sanitized summaries. Raw captures were not reviewed by Docs and are not reproduced.
- No real money, no printing, and no production data were involved.

## 9. Local implementation (2026-11-30, addendum)

Status: IMPLEMENTED locally in `src/domain/formulas/FormulaForm.tsx` only. Verifier-reported, independently
accepted in the final Verifier run `ses_dd6e51994ffedY3UkCiRxPX3pO`.

- Change: on F9 the form calls `flushSync(() => active.blur())`, then `requestSubmit()`. An invalid-amount
  guard checks the price input `input[inputmode="decimal"][aria-invalid="true"]` (`FormulaForm.tsx:53-70`).
  The guard blocks submit while the amount is invalid. The price input has `inputMode` decimal and `aria-invalid`.
- Shared `src/components/ui/MoneyInput.tsx`: UNCHANGED.
- Regression tests: `tests/frontend/formula-f9-price.test.tsx`, 4 tests: create and edit each with typed `2500`
  and F9 save `250000` paise; Tab-then-F9 parity; invalid amount blocked.
- Checks (Verifier-reported, 2026-11-30): `pnpm test` 595 tests, 70 files, all pass. `pnpm lint` 0. `pnpm exec tsc -b`
  0 (project tsconfig covers `src` only; the new test file is NOT strictly type-checked by that command). Build
  (`check:sql && tsc -b && vite build`) 0 in 5.43 s.
- Red baseline: the pre-fix failing run was reported by the writer. It was NOT independently rerun.
- NOT verified: live native F9 path after the fix; other F9 callers (PaymentForm, CloseDayPage, InwardPage,
  ReturnPage, SalesPage, ItemForm). Those are UNVERIFIED and NOT globally fixed. No backend change.
- Test scope: the earlier "no automated regression test" statement (section 7) is historical for the pre-fix state.
