# Exported report: session ses_dd77456edffe6UFK8CbklXELTM

Source: `opencode session export ses_dd77456edffe6UFK8CbklXELTM` (approved temp folder; export sha256 f9e74a79942616e78fcc47dc558e7db26f06c238e22987b63f989b3a7b333813). Raw assistant text parts, unedited; tool-call parts omitted. Prose evidence, not a verdict. The adjudicated values are in `../verdicts/` and `../scoring-corrections.md` §9.

---

Status: INCOMPLETE
Result: All 9 supplied images viewed (8 supplemental recaptures plus light sales detail-1). 4 scored: 1 pass, 3 revise. 5 unscored: 4 duplicates or no-new-state, 1 confirmed blank. Required `visual-verdict` skill denied, so I used the DESIGN.md rubric and README manifest. Scores are provisional Obscura, first viewport, DESIGN.md consistency only. WCAG unmeasured.
Evidence: All paths under `docs/visual-consistency/evidence/captures/`. Image reads done natively. Hashes via `shasum -a 256`. Rubric: start 100, deduct per visible layout/token defect. Engine-suspect items (clipped key badges, "New sa e" glyph loss, top-aligned input placeholders, Obscura metrics) not deducted.
Remaining: see below.
Reason: `visual-verdict` skill permission denied (no skill read). Catalog brands bottom-of-page evidence missing (see finding 1).

**Key finding 1 — `recapture--settings--catalog--brands--1280-light--part-2-of-2.png` is not a bottom capture.** Its SHA-256 (`5585d903…f70`) equals `part-1-of-2`. Manifest lists the same hash for both. Previous score 64 describes content visible in the top image. Treat part-2's 64 as invalid bottom evidence until recaptured. Recapture is outside this lane.

**Key finding 2 — `sales--detail-1--1280-light.png` is no longer UNVERIFIED after this visual-only pass (74).** No money deduction taken. Cash ₹1,350.00 line is the original cash amount (README §4), not a visual finding.

### Scored captures

`recapture--settings--backup--1280-light--part-2-of-2.png`
```json
{
  "score": 94,
  "verdict": "pass",
  "category_match": true,
  "differences": [
    "Page-bottom scroll state: Available targets card fully visible, no clipping at page end.",
    "Automatic (scheduled) target path breaks mid-token ('backu' / 'ps') in the monospace value column (-6)."
  ],
  "suggestions": [
    "Let path values wrap at separators or truncate with full path in title/tooltip; keep the full path reachable."
  ],
  "reasoning": "PROVISIONAL, Obscura, not Tauri WebView; DESIGN.md consistency only; WCAG unmeasured. Only deduction is the path wrap. Warning band, metric row and recovery panel use tokens consistently. Adds page-bottom state only; first viewport duplicates settings--backup--1280-light.png."
}
```

`recapture--settings--catalog--brands--1280-light--part-1-of-2.png` (same bytes as part-2; score applies to this image only)
```json
{
  "score": 78,
  "verdict": "revise",
  "category_match": true,
  "differences": [
    "Count badge '2' on Locations tab overlaps 'Customer types' label (-8).",
    "Long brand names truncate: 'Birla Op…', 'Indi …Paints', 'Jens … Nicholson' (-6).",
    "Brands table ends near x≈1108 of 1256px content width; does not fill the content width (-4).",
    "Edit prefix and Deactivate buttons cramped in a narrow action column (-4)."
  ],
  "suggestions": [
    "Give the tab count pill its own gap/min-width so it does not overlap the label.",
    "Give the name column a min width or wrap; keep full name reachable.",
    "Set the brands DataTable to full content width.",
    "Give the action column room for both buttons with a clear gap."
  ],
  "reasoning": "PROVISIONAL, Obscura; DESIGN.md consistency only. Table rows, sidebar rail and typography are consistent. Score covers the top image only; bottom-of-page state is not captured (see Key finding 1)."
}
```

`recapture--unlocked-after-pin--customers--1280-light.png`
```json
{
  "score": 88,
  "verdict": "revise",
  "category_match": true,
  "differences": [
    "Header 'Customers' with count pill 1, 'New customer F6' action, summary line and filter chips render with consistent spacing.",
    "Summary reads 'Customers 1' but the list area is empty below the search field (-12: DESIGN §6 requires data surfaces to prove populated state; not evidenced here).",
    "Count-versus-empty-list mismatch is an Obscura engine gap (README §4 virtualized rows), not a confirmed app bug; no deduction taken."
  ],
  "suggestions": [
    "Recapture in WebView with a populated customer row and confirm the list renders.",
    "Confirm count-0 path uses the shared EmptyState; do not change source on this evidence alone."
  ],
  "reasoning": "PROVISIONAL, Obscura; first viewport. Post-unlock landing shell is valid. F6 badge clipping and top-aligned search placeholder attributed to Obscura metrics, not deducted."
}
```

`sales--detail-1--1280-light.png` (visual-only rescore; previously UNVERIFIED)
```json
{
  "score": 74,
  "verdict": "revise",
  "category_match": true,
  "differences": [
    "Items table: item name 'Asian Paints · Visual Qa Emulsion 1 L' wraps across five lines in the narrow Item column (-12); same defect as recapture--sales--detail-1-actions-menu--1280-light.png (68).",
    "Items table spans about 257px of a 540px card; about 280px of the card is empty on the right (-8).",
    "Total ₹900.00 is set at body scale, not the 24/28 bold tabular metric/total scale in DESIGN.md §3 (-6)."
  ],
  "suggestions": [
    "Give the Item column a min width so the name takes two lines at most; let the items table span the card width.",
    "Set the Total value to the 24/28 bold tabular-nums metric scale.",
    "Label clarity for the 'Cash ₹1,350.00' line is a proposal only; not a visual deduction and not a money finding."
  ],
  "reasoning": "PROVISIONAL, Obscura; DESIGN.md consistency only. Layout, header, status badge 'Paid' (text plus color) and returns/later-payments cards are consistent. No money arithmetic judged. Dark counterpart (56) not compared."
}
```

### Unscored: duplicate or no new state

- `recapture--sales--new--cart-line--1280-light.png`: duplicate of `sales--new--search-result-probe--1280-light.png` (scored 82). Same search-results-open, empty-cart state; only clock differs (06:23 vs 07:31). Name is misleading: no cart line exists. Not scored.
- `recapture--sales--new--more-menu-probe--1280-light.png`: probe failed. Empty New Bill, no search dropdown, no more-menu open. Not scored.
- `recapture--reports--sales--1280-light--part-1-of-2.png`: top viewport, visually identical to `reports--sales--1280-light.png` (not pixel-compared). Not scored as new. Part-2 (scored 66) is genuine bottom and matches its verdict, so no conflict.
- `recapture--settings--backup--1280-light--part-1-of-2.png`: first viewport, visually identical to `settings--backup--1280-light.png`. Not scored as new.
- `recapture--logs--1280-light--part-1-of-1.png`: confirmed blank white 1280×800. SHA-256 `4cae832e…190` equals blank `vendors--detail-1-edit-dialog--1280-light.png`. Not scored, not coverage.

### Plan for each score under 90

- **Catalog brands (78):** tab count pill gets its own gap/min-width. Name column min width or wrap. DataTable to full content width. Action column fits two buttons with gap. Reuse `DataTable`, `Button`; no new primitives. Acceptance: no tab overlap at 1280; full names reachable; table spans content width.
- **Customers unlocked (88):** no source change from this capture. Recapture in WebView with a populated row. Verify populated row layout (36px row at ≥768 per DESIGN §10) and count-0 path via `EmptyState`.
- **Sales detail-1 light (74):** widen the Item column or let the table span the card. Totals to 24/28 bold tabular scale. No money or label change without a separate decision.

### Engine suspects: do not change source until WebView check

Top-aligned placeholder text in inputs (customers search, backup recovery password, brand search). Clipped key badges (F6, Ctrl+N, F9, Ctrl+P). "New sa e" and "Download" glyph loss. Top-nav labels clipped at 375.

### Remaining

- Verifier pass on the 4 scored and 5 unscored items. Needs the skill or an authorized owner.
- Recapture needed (other lane): catalog brands bottom, logs (blank), populated customers list.
- WCAG contrast unmeasured everywhere.
- Scores are not product acceptance. Final Verifier has not run.

Caveat: scoring deductions are my rubric, not the `visual-verdict` skill's. Do not compare them to earlier scores without a shared rubric.
