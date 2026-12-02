# Day close (`#/day-close`, `#/day-close/new`, `#/day-close/:day`) — per-page plan (proposal)

Status: **PROPOSAL, not implementation.** Desktop 1280 light: list **66**, new **78**, closed detail (2026-11-27) **74**, open detail (2026-11-29) **60**. Provisional, Obscura, first viewport. Routes: `src/lib/routes.ts:18–20` (`dayClose`, `newDayClose(date?)` gives `#/day-close/new?date=`, `dayCloseDay(day)` gives `#/day-close/<day>`). Detail is keyed by day, not by a numeric id. VISUAL_QA_MATRIX lists `#/day-close` only.

Captures: `day-close--list--1280-light.png`, `day-close--new--1280-light.png`, `day-close--detail-2026-11-27--1280-light.png`, `day-close--detail-2026-11-29-open--1280-light.png` (scored); `day-close--detail-2026-11-27--375-light.png`, `day-close--list-probe.png`, `day-close--list-rows-probe--1280-light.png` (captured; list rows probe may be an engine suspect).

## Plan
1. Open detail (60) versus closed detail (74): the difference is state. Confirm the open state's controls and discrepancy text are distinct without color alone.
2. Denomination and totals: any value mismatch is a **money verification** item, not a visual fix. Verify stored totals with a data check before any UI change.
3. List rows probe: confirm rendering with an allowed instrument before judging rows (virtualizer suspect; not confirmed).
4. New (78): keep structure; confirm validation and confirm/loading states from VISUAL_QA_MATRIX.

## Acceptance (later)
- Open and closed detail states visually distinct, with text, at 1280 and 375.
- Totals verified by data check (separate from the visual review).
- Light and dark; Designer re-review gives new scores.

## Unverified
- Totals and denomination correctness (data); virtualizer rows (engine suspect); WCAG.

## Per-file findings (later desktop review, verbatim)

Canonical per-file table: `evidence/desktop-review-per-file.md`. Scores are provisional, Obscura, not confirmed bugs.

| Capture | Score | Differences | Suggestions | Status |
|---|---|---|---|---|
| `day-close--list--1280-light.png` | 66 | rows absent | verify rows | verdict JSON written (revise) |
| `day-close--new--1280-light.png` | 78 | mono note; muted placeholder unmeasured | verify input recipe | verdict JSON written (revise) |
| `day-close--detail-2026-11-27--1280-light.png` | 74 | table below viewport; name truncated | lower capture; column width | verdict JSON written (revise) |
| `day-close--detail-2026-11-29-open--1280-light.png` | 60 | empty-state/title differs | align intentional detail pattern | verdict JSON written (revise) |

## Responsive, dark and recapture findings (integration; verbatim from verdict JSON)

Canonical JSON: `evidence/verdicts/`. Provisional: Obscura, first viewport, internal DESIGN.md consistency; WCAG unmeasured. Source column names the session that produced the value.

| Capture | Score | Verdict | Differences | Suggestions | Source |
|---|---|---|---|---|---|
| `day-close--detail-2026-11-27--375-light.png` | 78 | revise | Title wraps beside back link (-4); Closed/Matched pills tight (-4); Top nav labels clipped (-4) | Title on own line; Pill spacing | IntegrityVerifier |
