# Inward (`#/inward`, `#/inward/new`, `#/inward/:id`) — per-page plan (proposal)

Status: **PROPOSAL, not implementation.** Desktop 1280 light: list **60**, new **80**, detail **58** (parent count implies two detail entries; capture stems not confirmed). Provisional, Obscura, first viewport.

Captures: `inward--list--1280-light.png`, `inward--new--1280-light.png`, `inward--detail-1--1280-light.png` (58), `inward--detail-2--1280-light.png` (58), `inward--detail-1--375-light.png` (captured, unscored).

## Plan
1. Detail (58): tables and mixed-unit lines likely overflow at 1280. Confirm from the child report before change. Measure the line-item table width against its container.
2. List (60): no defect listed; collect child report differences first.
3. New (80): strongest of the set; keep the existing hierarchy. Do not restyle for consistency alone.
4. Mapping confirmed by the per-file list: both detail captures are 58.

## Acceptance (later)
- Detail line-item table: no overflow at 1280; mixed unit values legible.
- Light and dark, 375/768/1280.
- Designer re-review gives new scores.

## Unverified
- Stock movement values (not a visual check); WCAG; full-page.

## Per-file findings (later desktop review, verbatim)

Canonical per-file table: `evidence/desktop-review-per-file.md`. Scores are provisional, Obscura, not confirmed bugs.

| Capture | Score | Differences | Suggestions | Status |
|---|---|---|---|---|
| `inward--list--1280-light.png` | 60 | 2 rows absent; header kbd clipped | verify virtualizer; badge spacing | verdict JSON written (revise) |
| `inward--new--1280-light.png` | 80 | scan/newitem tight | verify control spacing | verdict JSON written (revise) |
| `inward--detail-1--1280-light.png` | 58 | collapsed table; Qty subline overlaps Cost | table width; subline under item | verdict JSON written (revise) |
| `inward--detail-2--1280-light.png` | 58 | same Qty Cost overlap | same shared fix | verdict JSON written (revise) |

## Responsive, dark and recapture findings (integration; verbatim from verdict JSON)

Canonical JSON: `evidence/verdicts/`. Provisional: Obscura, first viewport, internal DESIGN.md consistency; WCAG unmeasured. Source column names the session that produced the value.

| Capture | Score | Verdict | Differences | Suggestions | Source |
|---|---|---|---|---|---|
| `inward--detail-1--375-light.png` | 56 | revise | Items table squeezed: Item column wraps 5 lines; Qty and Cost sub-lines crowded (-20); Print labels button under 44px (-4); Sub-lines like 'Visual QA Carton × 12' crushed (-6); Top nav labels clipped (-4) | Item row as stacked card at 375; 44px action buttons; Nav fallback | IntegrityVerifier |
