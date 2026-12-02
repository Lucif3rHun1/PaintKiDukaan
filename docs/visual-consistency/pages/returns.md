# Returns (`#/sales/return`, `#/sales/return/new`, `#/sales/return/:id`) — per-page plan (proposal)

Status: **PROPOSAL, not implementation.** Desktop 1280 light: list **60**, new **56**, detail **56**. Provisional, Obscura, first viewport. Canonical routes from `src/lib/routes.ts:12–14` (`returns`, `newReturn`, `saleReturn(id)`).

Query on list: `from`, `to`, `q` (`src/shell/routing.ts`; not re-read for this revision). Captures: `returns--list--1280-light.png`, `returns--new--1280-light.png`, `returns--detail-1--1280-light.png` (scored); `returns--list--375-light.png` (captured, unscored).

## Plan
1. Detail (56) and new (56): line-item overflow and cart-like tight actions are the likely shared defects (overflow and tight actions priorities). Confirm in child report differences before change.
2. New return: check that the eligible/partial/invalid line states are visually distinct (VISUAL_QA_MATRIX "New return"). Measure the status text colors against backgrounds (WCAG unmeasured).
3. List (60): query state visible after applying `from`, `to`, `q`.

## Acceptance (later)
- Line-item table and action cluster: no overflow; target sizes measured.
- Return status distinguishable without color alone (text present).
- Light and dark, 375/768/1280; Designer re-review gives new scores.

## Unverified
- Refund amounts and stock reversal (data checks, not visual); WCAG; full-page.

## Per-file findings (later desktop review, verbatim)

Canonical per-file table: `evidence/desktop-review-per-file.md`. Scores are provisional, Obscura, not confirmed bugs.

| Capture | Score | Differences | Suggestions | Status |
|---|---|---|---|---|
| `returns--list--1280-light.png` | 60 | rows absent; icon clipped | verify rows | verdict JSON written (revise) |
| `returns--new--1280-light.png` | 56 | picker top clipped | contain card overflow | verdict JSON written (revise) |
| `returns--detail-1--1280-light.png` | 56 | collapsed table; Print clipped | table width/icon padding | verdict JSON written (revise) |

## Responsive, dark and recapture findings (integration; verbatim from verdict JSON)

Canonical JSON: `evidence/verdicts/`. Provisional: Obscura, first viewport, internal DESIGN.md consistency; WCAG unmeasured. Source column names the session that produced the value.

| Capture | Score | Verdict | Differences | Suggestions | Source |
|---|---|---|---|---|---|
| `returns--list--375-light.png` | 80 | revise | Returns rows not rendered for 1 return; empty-state absent (provisional, verify) (-6); Top nav labels clipped (-4) | Verify rows in Tauri with data; Nav label fallback | IntegrityVerifier |
