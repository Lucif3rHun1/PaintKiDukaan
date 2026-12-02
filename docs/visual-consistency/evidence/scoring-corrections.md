# Scoring corrections and history

Status: **PROVISIONAL.** Scores are Obscura-engine, first-viewport, internal DESIGN.md consistency only. WCAG contrast is unmeasured. No score here is acceptance.

Separation: **canonical** values are the JSON files in `verdicts/`. **Historical** values (superseded or withdrawn) appear only in this file and are labelled HISTORICAL. Any other document that repeats a historical value must label it superseded.

Authority order: (1) FinalVerifier visual-only re-score and IntegrityVerifier corrections; (2) Recapture session for the seven recaptures it viewed; (3) Designer desktop session for other responsive and dark values.

Exports: `reports/designer-desktop-session.md`, `reports/recapture-session.md`, `reports/integrity-session.md` (raw assistant text; sha256 in each header). The FinalVerifier dark sales-detail JSON comes from a re-export of `ses_dd7aa20dcffe52SemQxSkZIdpE` (latest report, two text parts).

## 1. Canonical corrections

| Capture | Canonical now | HISTORICAL value (superseded) | Source of canonical | Why |
|---|---|---|---|---|
| `items--list--375-light.png` | **62**, revise, category_match true | HISTORICAL 50 (earlier Designer review); HISTORICAL 72 (Designer 375 slot 13, mis-mapped to the sales list) | IntegrityVerifier | Image re-score. The 50 had no reproducible breakdown. |
| `sales--list--375-light.png` | **56**, revise, true | HISTORICAL 72 (Designer 375 slot 13) | IntegrityVerifier | 72 not supported by the image. |
| `dashboard--business--1280-dark.png` | **78**, revise, true | HISTORICAL 76 (earlier Designer review) | IntegrityVerifier | Designer's "four identical metric cards" not supported (cards are colour-differentiated). |
| `customers--detail-1-payment-dialog--1280-light.png` | **64**, revise, **category_match false** | HISTORICAL 58 with category_match **true** (earlier Designer review); per-file list gave 58 without a category value | IntegrityVerifier | Rendered as no scrim, top-left placement, background bleed. Source `src/components/ui/InlineDialog.tsx` calls `showModal()` (line 60) and sets a backdrop class (line 124). Cause (app vs engine) is UNVERIFIED. |
| `sales--detail-1--1280-dark.png` | **56**, revise, true (visual-only) | HISTORICAL 58 with a -8 cash-related deduction (Designer dark JSON) | FinalVerifier visual-only re-score (from IntegrityVerifier session re-export) | The -8 was a non-visual money line, removed. Cash-vs-paid is not a visual finding. |
| `sales--detail-1--1280-light.png` | **UNVERIFIED** (no verdict JSON) | HISTORICAL 58 (parent per-file list / Designer 1280 light), whose breakdown cited the cash line | none | The 58 cannot be reproduced from a visual-only breakdown: the earlier deduction list included the cash line, which is withdrawn. No replacement score is claimed. Pending a visual-only review, or a score supplied by FinalVerifier. |

Canonical JSON for the light sales detail was removed from `verdicts/`; its historical content is recorded in this table only.

## 2. Mapping corrections (Designer mobile 375 ordinal JSON)

- Designer 375 JSON had 18 entries for 19 captures (ordinal, no filenames). Items list was missing; slot 13 was the sales list.
- Mapping by filename: slots 1–12 match metadata 1–12; slot 13 = `sales--list` (not items); slot 14 = `formulas--detail-1`; 15 = `day-close--detail-2026-11-27`; 16 = `sales--detail-1` (mapped by content, not image-checked by IntegrityVerifier); 17 = `health`; 18 = `items--detail-1`; `items--list` added from IntegrityVerifier (62).
- While writing, a slot-index off-by-one wrote four files from the next slot. Found by a per-name assertion and rewritten. All 19 mobile-light scores now match this table.

## 3. Money check (sale 1, source/runtime, supplied)

- Original 135000, refund 45000, net total 90000, paid 90000, effective 90000, payment mode original cash 135000, subtotal 135000, zero balance.
- Units: money is stored in paise (AGENTS.md), so Rs 1,350 original, Rs 450 refund, Rs 900 net and paid.
- Conclusion: no money defect. The "Cash 1,350" line is the original cash amount beside the net paid. Not a visual deduction. Label clarity is a proposal only.

## 4. Score-count reconciliation (current, from verdict JSON)

- Normal originals: 94 = 64 (1280 light) + 19 (375 light) + 3 (768 light) + 8 (1280 dark).
- Normal scored: **91** = 61 (1280 light; light sales detail-1 now UNVERIFIED) + 19 (375) + 3 (768) + 8 (1280 dark; dark sales detail-1 now 56).
- Normal UNVERIFIED: 1 (`sales--detail-1--1280-light`).
- Normal superseded (invalid originals with no score; replaced by recapture scores): 2 (`vendors--detail-1-edit-dialog`, `formulas--new`).
- Verdict JSON total: **103** = 91 normal + 7 recapture + 1 probe (`sales--new--search-result-probe--1280-light`, 82) + 4 earlier evidence captures. (+1 dark, -1 light, so the total stays 103.)
- PNG total: **123** = 94 normal + 15 recapture + 14 probe/redirect.
- The earlier Designer "92 scored" counted the search probe and the since-withdrawn light sales score, and was made before the mapping fix. Do not use it.

## 5. Menu-state originals (two classifications, not double-counted)

- Invalid originals, no score (superseded wholesale): `vendors--detail-1-edit-dialog--1280-light` (blank), `formulas--new--1280-light` (wrong route). Counted in the 2 superseded in §4.
- Detail-state originals that were captured with the menu closed, and whose menu state is superseded by a recapture: `customers--detail-1-more-actions--1280-light` (historical 74; menu state now 70 from recapture) and `sales--detail-1-actions--1280-light` (historical 58; menu state now 68 from recapture). Each has a verdict JSON for the detail state, so they are counted in the 103 and are **not** in the superseded count.
- Each of these two originals has a JSON file whose score is the detail-state score. Consult the manifest for the status label.

## 6. Recapture classification (no double counting)

- Scored recaptures (7): vendor edit dialog 60; customer more-actions 70; sale 1 actions menu 68; formulas new 72; locked after supported lock 70; reports sales part 2 of 2 66; catalog brands part 2 of 2 64.
- Unscored recaptures (8): sales new cart-line (search results only; name misleading), sales new more-menu probe, reports sales part 1 of 2, backup part 1 and part 2, catalog brands part 1 of 2, logs part 1 of 1 (**confirmed blank**: SHA-256 equals the blank `vendors--detail-1-edit-dialog--1280-light.png` original), unlocked-after-PIN customers.

## 7. Historical statuses retained (images kept)

- Earlier manifest totals (108, 113, 114, 123 with other splits) were stale when written. The current manifest is regenerated from disk.
- Earlier index statements listing items 375 at 50, dashboard dark at 76, customer payment at 58 (true), and sales 375 at 72 are HISTORICAL.

## 8. Supplemental pass (proposals only; canonical unchanged)

- **Catalog brands part 2 (canonical 64): INVALID AS BOTTOM.** `recapture--settings--catalog--brands--1280-light--part-2-of-2.png` is byte-identical to part 1 (SHA-256 `5585d903…f70`). It is the top viewport, not page-bottom coverage. The canonical 64 is retained until Verifier reconciliation and must not be cited as bottom evidence. The proposed value for the image is part 1, **78** (`proposed-verdicts/`).
- **Real page-bottom pairs: two** (`reports--sales` part 2 = 66 canonical, genuine; `settings--backup` part 2 = 94 proposed, genuine). Catalog brands is not a pair.
- **Customers unlocked: 88 (proposed, revise).** The -12 empty-row deduction conflicts with the claim that no production engine cause is confirmed. Ambiguity flagged, not resolved.
- **Light sales detail-1: 74 (proposed, revise)**, visual-only, previously UNVERIFIED. Excludes the original cash and net returned amounts (expected values, no money defect). Its earlier 58 (historical) remains superseded. Not canonical until Verifier.
- **Duplicate or failed captures, no score:** cart-line recapture (duplicate search-results state; name misleading, cart empty), more-menu recapture (probe failed), reports part 1 and backup part 1 (top viewport, visually identical to their first-viewport originals; bytes differ, not pixel-compared). Logs part 1 is blank (SHA-256 equal to the blank vendor-edit original).

## 9. Final Verifier adjudication (CURRENT canonical; supersedes sections 1–8 where they differ)

Source: `ses_dd7aa20dcffe52SemQxSkZIdpE`, latest report (raw export `reports/`). Rubric: DESIGN.md baseline 90 for all canonical verdicts. The Designer's baseline-100 rubric (visual-verdict skill denied) is not used for canonical values.

| Capture | HISTORICAL / proposal | CANONICAL |
|---|---|---|
| `recapture--settings--backup--1280-light--part-2-of-2.png` | proposal 94 pass (baseline 100) | **84 revise** |
| `recapture--settings--catalog--brands--1280-light--part-1-of-2.png` | proposal 78 revise | **72 revise** |
| `recapture--settings--catalog--brands--1280-light--part-2-of-2.png` | HISTORICAL 64 revise: INVALID AS BOTTOM (byte-identical to part-1) | **removed**; pointer to part-1 (72) |
| `recapture--unlocked-after-pin--customers--1280-light.png` | proposal 88 revise (double-counted -12) | **84 revise** (Obscura render gap; no app penalty) |
| `sales--detail-1--1280-light.png` | HISTORICAL 58 (cash-based, not reproducible); proposal 74 | **60 revise** (visual only) |

Count impact: canonical verdict JSON 103 → **106** (+4 new canonical: backup part-2, brands part-1, unlocked customers, sales detail-1 light; −1 duplicate brands part-2). PNG count unchanged at 123. Normal: 94 = 92 scored + 2 superseded + 0 UNVERIFIED. Recaptures: 15 = 9 scored + 1 duplicate + 5 unscored (one blank).

The four proposal files in `proposed-verdicts/` are archived as superseded.


## 10. Native (Tauri) batch 3 / 3B and FINAL native cumulative (native lane only)

Native verdicts are separate from the Obscura canonical set in §9 (106 verdicts) and from the 24 security-fixture verdicts. They are not merged. Full native receipt: `evidence/native-verdicts/SCORING-CORRECTIONS.md`.

- FINAL native cumulative: **77 scored = 55 pass, 22 revise, 0 fail** (batch 1 20; batch 2 28; batch 3 18; batch 3B 11). Verdicts, not unique pages.
- Corrections: batch-2 and batch-3 `native-batch*-returns-list-1280-dark` 88 revise -> 90 pass (contained scroll reaches REFUNDED).
- Bell claim withdrawn; lock icon raw-pixel contrast 1.05 (non-text; live colour not measured).
