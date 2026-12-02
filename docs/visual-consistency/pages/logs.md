# Admin logs (`#/logs`) — per-page plan (proposal)

Status: **PROPOSAL, not implementation.** Desktop 1280 light scored **40 (fail)**, Obscura, first viewport, provisional. Route: `#/logs` (`src/lib/routes.ts:36`). Captures: `evidence/captures/logs--1280-light.png` (scored), `logs--1280-dark.png` and `logs--375-light.png` (captured, unscored).

## Observed (parent summary)
- Long and unbroken messages overflow the row. The priority is bounded text.
- Score 40 is a fail. Do not treat the score as acceptance of the other content.

## Plan
1. Read the child report differences for `logs--1280-light` (not retrieved; see `evidence/desktop-review-summary.md` section 1). Use them to confirm the overflow cell.
2. Confirm the log message source (sanitized long strings, per VISUAL_QA_MATRIX "Admin logs"). Do not change sanitization.
3. Propose a bounded message cell: fixed max width, wrap or clamp with an expand control that is keyboard reachable, and a full-text title or detail view.
4. Measure row height and horizontal overflow at 1280 and 375 with a long unbroken fixture.

## Acceptance (later)
- No horizontal overflow at 375, 768, 1280 with the long/unbroken fixture.
- Expand control reachable by keyboard; focus visible.
- Light and dark re-captured; Designer re-review gives a new score.

## Unverified
- Overflow cause (layout versus engine); WCAG; dark and 375 scores (not viewed by the desktop review).

## Per-file findings (later desktop review, verbatim)

Canonical per-file table: `evidence/desktop-review-per-file.md`. Scores are provisional, Obscura, not confirmed bugs.

| Capture | Score | Differences | Suggestions | Status |
|---|---|---|---|---|
| `logs--1280-light.png` | 40 | unbounded encoded message unreadable | clamp/wrap with fulltext expansion and keyboard access | verdict JSON written (fail) |

## Responsive, dark and recapture findings (integration; verbatim from verdict JSON)

Canonical JSON: `evidence/verdicts/`. Provisional: Obscura, first viewport, internal DESIGN.md consistency; WCAG unmeasured. Source column names the session that produced the value.

| Capture | Score | Verdict | Differences | Suggestions | Source |
|---|---|---|---|---|---|
| `logs--375-light.png` | 38 | fail | Message column overflows viewport; Level pill takes ~1/5 width; text cut ('[DB] COMM', 'tables=47') (-30); Horizontal overflow violates §5 'no viewport horizontal scroll' (-12); Top nav labels clipped (-4); Entries wrap mid-token ('checking for…', 'iDukaan/rele…') (-6) | Mobile log row layout: time and level on one line, message full width, wrapped and clamped to 2 lines, full text on tap; No horizontal overflow; Nav label fallback | IntegrityVerifier |
| `logs--1280-dark.png` | 82 | revise | Connection IDs ('cid=…') wrap mid-token onto second line (-4); Header 'New sale' button clipped (-4) | Monospace ID without wrap; allow only at whitespace; Header button padding | Designer dark |
