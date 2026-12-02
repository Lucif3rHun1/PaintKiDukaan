# Health (`#/health`) and not-found — per-page plan (proposal)

Status: **PROPOSAL, not implementation.** Desktop 1280 light: health **82**, not-found **70**. Provisional, Obscura, first viewport. Health route: `#/health` (`src/lib/routes.ts:35`). `#/settings/system/master-health` redirects to `#/health` (`src/shell/routing.ts`).

Captures: `health--1280-light.png` (scored), `health--1280-dark.png`, `health--375-light.png` (captured, unscored); `not-found--1280-light.png` (scored), `not-found--375-light.png` (captured, unscored).

## Plan
1. Health (82): no defect is listed in the parent summary. Collect the child report differences before proposing any change. Do not add changes on the score alone.
2. Health: confirm long diagnostic detail wraps (VISUAL_QA_MATRIX "Master health" row). Measure only if the report names it.
3. Not-found (70): confirm the not-found page offers a route back to a valid page. Measure the link target and keyboard focus.

## Acceptance (later)
- Health: long diagnostic detail readable at 375, 768, 1280 (light and dark).
- Not-found: a visible, keyboard-reachable link to a valid route.
- Designer re-review gives new scores.

## Unverified
- Health detail content (no differences supplied); WCAG; dark and 375 scores.

## Per-file findings (later desktop review, verbatim)

Canonical per-file table: `evidence/desktop-review-per-file.md`. Scores are provisional, Obscura, not confirmed bugs.

| Capture | Score | Differences | Suggestions | Status |
|---|---|---|---|---|
| `health--1280-light.png` | 82 | unknown data values no confirmed visual defect | do not invent fix; provisional score reviewer supplied | verdict JSON written (revise) |
| `not-found--1280-light.png` | 70 | dashboard action clipped | button padding verify | verdict JSON written (revise) |

## Responsive, dark and recapture findings (integration; verbatim from verdict JSON)

Canonical JSON: `evidence/verdicts/`. Provisional: Obscura, first viewport, internal DESIGN.md consistency; WCAG unmeasured. Source column names the session that produced the value.

| Capture | Score | Verdict | Differences | Suggestions | Source |
|---|---|---|---|---|---|
| `health--375-light.png` | 82 | revise | 'Learn' helper links ~24px text target (-4); Top nav labels clipped (-4) | 44px link target; Nav fallback | IntegrityVerifier |
| `health--1280-dark.png` | 86 | revise | Header 'New sale' button clipped (-4) | Header button padding | Designer dark |
