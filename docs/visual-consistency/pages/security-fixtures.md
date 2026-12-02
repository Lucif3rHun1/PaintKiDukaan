# Security phase fixtures — per-phase plans (PROPOSAL; fixture evidence only; no UI writes)

Status: **PROPOSAL.** Scores are normalized from the Designer's raw baseline-100 scores to the canonical baseline 90 (raw − 10). Fixtures are DEV-only, inert, real phase components. They are **not** live security flows. Verdicts and index: `../evidence/security-fixture-verdicts/` (24 files; 8 pass, 16 revise). These are separate from the 106 canonical capture verdicts.

Measured vs estimated: contrast values are **DOM-measured** where stated (General runtime). Every target height marked "est." is an **estimate from image pixel coordinates**, not a DOM measurement. Focus ring is **unmeasured** in Obscura. Disabled or inactive controls are not counted as contrast failures; applicability is for the Final Verifier.

Shared-component rule: reuse the existing `Button` and `Card` components; no new primitive; no colour values are chosen here (candidates come from the contrast calculator in a later lane).

## 1. first-launch, 375 light (TOP and BOTTOM) — canonical 86, revise

- Observed: step labels "Inventory" and "Emergency" crowd and truncate ("Emerge…") at 375. Raw deduction −4.
- Plan: shorten or wrap the step labels at 375 with the existing text pattern. Confirm in DOM that truncation is real (engine font metrics not ruled out).
- Acceptance: DOM check shows no truncation at 375 light (top and bottom); no new control.

## 2. restore-recovery, 375 light (TOP and BOTTOM) — canonical 86, revise

- Observed: `Next` is ~42 px (**est.**, image) against the 44 px primary mobile target. Raw deduction −4. `Next` is disabled on step 1; its target size still applies to the primary action.
- Plan: make the primary mobile action ≥44 px using the existing `Button` size. Measure in DOM before claiming.
- Acceptance: DOM-measured height ≥44 px at 375 light; no change at 1280.

## 3. locked, 1280 light and 375 light (TOP and BOTTOM) — canonical 74, revise

- Measured AA failures (DOM, General runtime, light): owner chip "owner" **4.132 FAIL**; cashier chip **4.344 FAIL** (both need 4.5 for text).
- Observed alignment: `Unlock` label sits high, not vertically centred (raw −4). Cause unknown; the Designer suggests a hidden second line from flex or line-height. Confirm in DOM.
- Plan: raise chip text contrast to ≥4.5 using existing semantic tokens; no colour value chosen here (C7 in `../components-framework-plan.md` §12). Centre the `Unlock` label after the DOM check on the button's flex and line-height.
- Acceptance: chip contrast ≥4.5 measured at 1280 and 375 light; `Unlock` label centred per DOM.

## 4. locked, 1280 dark (TOP and BOTTOM) — canonical 86, revise

- Observed: `Unlock` label not centred (raw −4). Dark chip contrast is **measured PASS** (6.4–7.2, General DOM), so the dark chips are not an open failure.
- Not measured: the dark `Unlock` label contrast (the Designer says it looks low; unmeasured). Measure before any claim.
- Plan: centre the label (same DOM check as §3); measure the dark `Unlock` label contrast.
- Acceptance: label centred at 1280 dark; dark `Unlock` contrast measured and recorded.

## 5. keystore-error, 1280 light (TOP and BOTTOM) — canonical 78, revise

- Measured AA failure (DOM, General runtime, light): reason text "Fixture reason: the security store could not be opened." on `surface-risk` **4.321 FAIL** (needs 4.5).
- Observed: action buttons ~38 px (**est.**) against 40 px standard (raw −2); button labels not vertically centred (raw −4).
- Plan: raise reason text contrast to ≥4.5 on the existing tint (C7, `../components-framework-plan.md` §12); set action buttons to 40 px; centre labels. Keep the shared `Button`. The destructive button `Erase & Start Fresh` **passes** (light 5.797, dark 5.569) and needs no change.
- Acceptance: reason contrast ≥4.5 measured; button height 40 px (DOM); labels centred at 1280.

## 6. keystore-error, 375 light (TOP and BOTTOM) — canonical 74, revise

- Measured AA failure: reason text **4.321 FAIL** (as §5).
- Observed: `Try PIN Unlock` ~38 px (**est.**) below the 44 px primary mobile target (raw −6); labels not centred (raw −4).
- Plan: raise reason contrast as §5; make `Try PIN Unlock` ≥44 px at 375 with the existing `Button` size; centre labels.
- Acceptance: DOM-measured primary button ≥44 px at 375; reason contrast ≥4.5 measured; labels centred.

## 7. keystore-error, 1280 dark (TOP and BOTTOM) — canonical 84, revise

- Observed: action buttons ~38 px (**est.**) vs 40 px (raw −2); labels not centred (raw −4). Dark reason-text contrast is **not measured**; not deducted and not claimed.
- Plan: set buttons to 40 px (DOM check); centre labels; measure dark reason-text contrast.
- Acceptance: DOM-measured button height 40 px; labels centred at 1280 dark; dark reason contrast measured.

## Not in scope of these plans (no under-90 action)

- first-launch 1280 light and dark, restore-recovery 1280 light and dark: canonical 90, pass (raw 100). No plan required.

## Unverified / limitations (carry forward)

- Focus ring: unmeasured (engine does not match `:focus-visible`). No focus-ring deduction is taken.
- Fixtures are inert: first-launch submit, unlock, recovery, and keystore callbacks are not exercised. No live flow is verified.
- Native Tauri capability: MISSING (user chose to connect; not actually available). Overall status **BLOCKED**.
- Diagnostic PNG (17): not new states. 11 are byte-identical to the locked captures; 6 `CONTRAST-SAMPLE` files differ and were not reviewed.
- Final Verifier applicability and acceptance: pending.
