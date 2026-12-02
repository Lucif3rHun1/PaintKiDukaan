# Shade formulas (`#/formulas`, `#/formulas/new`, `#/formulas/:id`) — per-page plan (proposal)

Status: **PROPOSAL, not implementation.** Desktop 1280 light: list **60**, detail-1 **62**; new **UNSCORED** (captured on the wrong route). Provisional, Obscura, first viewport. Canonical routes: `src/lib/routes.ts:29–31` (`formulas`, `newFormula` = `#/formulas/new`, `formula(id)`).

Captures: `formulas--list--1280-light.png`, `formulas--detail-1--1280-light.png` (scored); `formulas--new--1280-light.png` (UNSCORED, wrong route; the capture does not show the new-formula page); `recapture--formulas--new--1280-light.png` (another lane's recapture; captured, unscored, not reviewed); `formulas--detail-1--375-light.png` (captured, unscored).

## Plan
1. New formula: re-capture `#/formulas/new` after confirming the route in the browser against `routes.ts:30`. Do not score the current capture.
2. Detail (62): long formula with many tint lines is the likely overflow case (VISUAL_QA_MATRIX "Shade formulas"). Measure the tint-line table at 1280 and 375.
3. List (60): no defect listed; collect child report differences before change.

## Acceptance (later)
- `formulas--new` re-captured on `#/formulas/new` and scored.
- Tint-line table: no overflow with a long formula fixture, measured.
- Light and dark; Designer re-review gives new scores.

## Unverified
- Tint arithmetic (data); WCAG; full-page.

## Per-file findings (later desktop review, verbatim)

Canonical per-file table: `evidence/desktop-review-per-file.md`. Scores are provisional, Obscura, not confirmed bugs.

| Capture | Score | Differences | Suggestions | Status |
|---|---|---|---|---|
| `formulas--list--1280-light.png` | 60 | rows absent | verify rows | verdict JSON written (revise) |
| `formulas--new--1280-light.png` | UNSCORED | list instead of form | recapture,NO verdict JSON | UNSCORED: no verdict JSON; recapture pending Designer |
| `formulas--detail-1--1280-light.png` | 62 | date fields ~18px wide | date minwidth | verdict JSON written (revise) |

## Responsive, dark and recapture findings (integration; verbatim from verdict JSON)

Canonical JSON: `evidence/verdicts/`. Provisional: Obscura, first viewport, internal DESIGN.md consistency; WCAG unmeasured. Source column names the session that produced the value.

| Capture | Score | Verdict | Differences | Suggestions | Source |
|---|---|---|---|---|---|
| `formulas--detail-1--375-light.png` | 64 | revise | From/To date inputs collapsed to ~18px wide (-12); Copy ID and Edit buttons ~32px high, under 44px (-4); Table headers beyond viewport (-6); Top nav labels clipped (-4) | Date input min width; 44px actions at 375; Table scroll inside card | IntegrityVerifier |
| `recapture--formulas--new--1280-light.png` | 72 | revise | New formula form is clear: Shade ID and Name on one row, Retail price below, Cancel and Save at the bottom right.; 'Mixed on a base' checkbox is the browser default native checkbox, unbranded against the rest of the form.; Retail price row has a ₹ prefix and value, aligned correctly. | Replace the native checkbox with a shared Checkbox primitive (see components-framework-plan).; Align the Shade ID input height with the Name input (both shown at the same height here). | Recapture session |

## Runtime notes (General)

- `formulas/new`: fits without main-scroll overflow. No bottom capture is needed or claimed.
