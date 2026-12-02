# Exported report: session ses_dd77456edffe6UFK8CbklXELTM (security fixture review, RAW)

Source: `opencode session export ses_dd77456edffe6UFK8CbklXELTM` (approved temp folder; export sha256 8859c0f5debffe265b21696aa540f238bd29d5fa908b88bec322af822eb0859e). Raw assistant text parts, unedited, kept for history. Part 1 of the export is the earlier supplemental report (summarised in `designer-supplemental-session.md`). The LATEST report is part 2, from `Status: DONE` onward. Raw Designer scores use a baseline of 100 and are NOT canonical; canonical values are normalized (raw minus 10, baseline 90) in `../security-fixture-verdicts/`.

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

Status: DONE
Result: 24 of 24 meaningful TOP/BOTTOM fixture captures viewed natively. 16 pass, 8 revise, 0 fail. Scores are fixture-only, not live-flow acceptance.
Evidence: Viewed 24/24 (12 TOP, 12 BOTTOM). Excluded 17 diagnostic files: 8 `CONTRAST-SAMPLE`, 8 `FOCUS-PIN-*`, 1 `EMPTY-UNLOCK-CLICK`. Those are byte-identical to `locked--1280-light.png` or `locked--1280-dark.png` (SHA-256 `a4da0214…`, `e0780422…`), so no empty-click or focus state is captured. Coverage union holds: 1280 TOP 0–800 plus BOTTOM 143–943 covers the 943px document; 375 TOP 0–812 plus BOTTOM 245–1057 covers the 1057px document. Source not inspected; CodeGraph not called. `src/lib/security/AGENTS.md` read: shared `Button`/`Card` rule, phase-gate rule.
Remaining:
- Live flows unverified. Fixtures are inert (no Tauri IPC); first-launch submit, unlock, recovery and keystore callbacks not exercised.
- Native Tauri WebView capability missing. Known essential blocker.
- Focus ring unmeasured: `:focus-visible` unsupported in Obscura.
- Dark-theme contrast unmeasured. Dark `Next` and `Unlock` labels look low-contrast; not measured, not deducted.
- Measured contrast viewport not stated. The four chip/reason figures are applied to the light captures only.
- Button heights estimated from image pixel coordinates (1:1 at both widths), not DOM-measured.
- Label-alignment cause on `Unlock` and keystore buttons unknown; needs DOM check.
- Final Verifier after Docs persist. This report is inline only; I did not write it to file.
Reason: none. Scope complete. Skill denial not retried; parent-supplied rubric used as data.

Rubric applied: start 100, deduct per reproducible visible defect, pass ≥90. Verdict is `revise` on any measured AA failure. Measured contrast: locked light chip `owner` 4.132 and `Cashier` 4.344 (−6 each); keystore light reason 4.321 (−6). Destructive `Erase & Start Fresh` PASS, no deduction. Focus ring and dark contrast unmeasured, no deduction. Fixture banner (4.087) excluded as DEV-only. Engine-glyph suspects not deducted.

| Filename | Route | Viewport / theme | Kind | Score | Verdict | Deductions |
|---|---|---|---|---|---|---|
| `first-launch--1280-light.png` | `#/__security/first-launch` | 1280 light | TOP | 100 | pass | none |
| `first-launch--1280-light--BOTTOM.png` | same | 1280 light | BOTTOM | 100 | pass | none |
| `first-launch--375-light.png` | same | 375 light | TOP | 96 | pass | step labels crowd/truncate (−4) |
| `first-launch--375-light--BOTTOM.png` | same | 375 light | BOTTOM | 96 | pass | step labels crowd/truncate (−4) |
| `first-launch--1280-dark.png` | same | 1280 dark | TOP | 100 | pass | none (contrast unmeasured) |
| `first-launch--1280-dark--BOTTOM.png` | same | 1280 dark | BOTTOM | 100 | pass | none (contrast unmeasured) |
| `locked--1280-light.png` | `#/__security/locked` | 1280 light | TOP | 84 | revise | chips 4.132/4.344 (−12); `Unlock` label not centered (−4) |
| `locked--1280-light--BOTTOM.png` | same | 1280 light | BOTTOM | 84 | revise | same |
| `locked--375-light.png` | same | 375 light | TOP | 84 | revise | same |
| `locked--375-light--BOTTOM.png` | same | 375 light | BOTTOM | 84 | revise | same |
| `locked--1280-dark.png` | same | 1280 dark | TOP | 96 | pass | `Unlock` label not centered (−4); contrast unmeasured |
| `locked--1280-dark--BOTTOM.png` | same | 1280 dark | BOTTOM | 96 | pass | same |
| `restore-recovery--1280-light.png` | `#/__security/restore-recovery` | 1280 light | TOP | 100 | pass | none |
| `restore-recovery--1280-light--BOTTOM.png` | same | 1280 light | BOTTOM | 100 | pass | none |
| `restore-recovery--375-light.png` | same | 375 light | TOP | 96 | pass | `Next` 42px (<44 primary mobile) (−4) |
| `restore-recovery--375-light--BOTTOM.png` | same | 375 light | BOTTOM | 96 | pass | same |
| `restore-recovery--1280-dark.png` | same | 1280 dark | TOP | 100 | pass | none (dark `Next` label contrast unmeasured) |
| `restore-recovery--1280-dark--BOTTOM.png` | same | 1280 dark | BOTTOM | 100 | pass | none |
| `keystore-error--1280-light.png` | `#/__security/keystore-error` | 1280 light | TOP | 88 | revise | reason 4.321 (−6); buttons ~38px vs 40px standard (−2); labels not centered (−4) |
| `keystore-error--1280-light--BOTTOM.png` | same | 1280 light | BOTTOM | 88 | revise | same |
| `keystore-error--375-light.png` | same | 375 light | TOP | 84 | revise | reason 4.321 (−6); `Try PIN Unlock` ~38px <44 (−6); labels not centered (−4) |
| `keystore-error--375-light--BOTTOM.png` | same | 375 light | BOTTOM | 84 | revise | same |
| `keystore-error--1280-dark.png` | same | 1280 dark | TOP | 94 | pass | buttons ~38px (−2); labels not centered (−4) |
| `keystore-error--1280-dark--BOTTOM.png` | same | 1280 dark | BOTTOM | 94 | pass | same |

JSON, in table order per phase (filename order = table order; filename is outside the verdict):

First-launch (1280 light TOP, BOTTOM; 375 light TOP, BOTTOM; 1280 dark TOP, BOTTOM):
```json
[
  {"score":100,"verdict":"pass","category_match":true,"differences":[],"suggestions":[],"reasoning":"Real FirstLaunch split layout; step rail and option cards match setup-wizard category. No defects visible. Fixture banner is DEV-only."},
  {"score":100,"verdict":"pass","category_match":true,"differences":[],"suggestions":[],"reasoning":"Bottom scroll shows the same setup card and brand panel completely. No defects visible."},
  {"score":96,"verdict":"pass","category_match":true,"differences":["Step labels 'Inventory' and 'Emergency' crowd and truncate ('Emerge …') at 375 (-4)."],"suggestions":["Confirm in WebView; if reproduced, shorten or wrap step labels at 375 (DESIGN §5, no UI text below 12px)."],"reasoning":"Mobile layout otherwise follows single-column rule. Step-label truncation is visible text, deducted; engine font metrics not ruled out."},
  {"score":96,"verdict":"pass","category_match":true,"differences":["Same step-label crowding/truncation at 375 (-4)."],"suggestions":["As TOP."],"reasoning":"Bottom shows both option cards fully; deduction same as TOP."},
  {"score":100,"verdict":"pass","category_match":true,"differences":[],"suggestions":[],"reasoning":"Dark split layout and step rail consistent with light. Dark contrast unmeasured, not deducted."},
  {"score":100,"verdict":"pass","category_match":true,"differences":[],"suggestions":[],"reasoning":"Dark bottom scroll complete. Contrast unmeasured, not deducted."}
]
```

Locked (1280 light TOP, BOTTOM; 375 light TOP, BOTTOM; 1280 dark TOP, BOTTOM):
```json
[
  {"score":84,"verdict":"revise","category_match":true,"differences":["Owner chip 'owner' text measured 4.132:1, below 4.5 (-6).","Cashier chip text measured 4.344:1, below 4.5 (-6).","'Unlock' label sits high, not vertically centered in the button (-4)."],"suggestions":["Raise chip text contrast to ≥4.5:1 using existing semantic tokens.","Center the Unlock label; check button flex/line-height for a hidden second line."],"reasoning":"Lock card, account chips and PIN field follow the shared Card/Button rule. Measured AA fails are the deduction; label alignment unexplained."},
  {"score":84,"verdict":"revise","category_match":true,"differences":["Same measured chip contrast failures (-12).","'Unlock' label not centered (-4)."],"suggestions":["As TOP."],"reasoning":"Bottom shows full card. Same deductions as TOP."},
  {"score":84,"verdict":"revise","category_match":true,"differences":["Same measured chip contrast failures (-12).","'Unlock' label not centered (-4)."],"suggestions":["As 1280 light TOP."],"reasoning":"Mobile PIN field and Unlock at 46px meet the 44px primary target. Deductions are contrast and label alignment only."},
  {"score":84,"verdict":"revise","category_match":true,"differences":["Same measured chip contrast failures (-12).","'Unlock' label not centered (-4)."],"suggestions":["As 1280 light TOP."],"reasoning":"Bottom shows full mobile card. Same deductions as TOP."},
  {"score":96,"verdict":"pass","category_match":true,"differences":["'Unlock' label not centered (-4)."],"suggestions":["Center the Unlock label; confirm cause in DOM."],"reasoning":"Dark card layout follows the lock-card category. Dark chip contrast unmeasured, not deducted; the dark Unlock label is low-contrast visually, unmeasured."},
  {"score":96,"verdict":"pass","category_match":true,"differences":["'Unlock' label not centered (-4)."],"suggestions":["As dark TOP."],"reasoning":"Dark bottom shows full card. Same deduction as TOP."}
]
```

Restore-recovery (1280 light TOP, BOTTOM; 375 light TOP, BOTTOM; 1280 dark TOP, BOTTOM):
```json
[
  {"score":100,"verdict":"pass","category_match":true,"differences":[],"suggestions":[],"reasoning":"Recovery card, two-step progress bar, labeled input and disabled Next match the recovery category. No defects visible."},
  {"score":100,"verdict":"pass","category_match":true,"differences":[],"suggestions":[],"reasoning":"Bottom shows full recovery card. No defects visible."},
  {"score":96,"verdict":"pass","category_match":true,"differences":["'Next' is ~42px, below the 44px primary mobile target (-4)."],"suggestions":["Set the mobile primary action to ≥44px."],"reasoning":"Single-column mobile layout otherwise follows DESIGN §5."},
  {"score":96,"verdict":"pass","category_match":true,"differences":["'Next' ~42px at 375 (-4)."],"suggestions":["As TOP."],"reasoning":"Bottom shows full mobile card. Same deduction as TOP."},
  {"score":100,"verdict":"pass","category_match":true,"differences":[],"suggestions":["Measure dark 'Next' label contrast; visually low."],"reasoning":"Dark recovery card matches category. Dark contrast unmeasured, not deducted."},
  {"score":100,"verdict":"pass","category_match":true,"differences":[],"suggestions":["As dark TOP."],"reasoning":"Dark bottom shows full card. Contrast unmeasured."}
]
```

Keystore-error (1280 light TOP, BOTTOM; 375 light TOP, BOTTOM; 1280 dark TOP, BOTTOM):
```json
[
  {"score":88,"verdict":"revise","category_match":true,"differences":["Reason text 'Fixture reason: the security store could not be opened.' measured 4.321:1, below 4.5 (-6).","Action buttons ~38px, below 40px standard control (-2).","Button labels not vertically centered (-4)."],"suggestions":["Raise reason text to ≥4.5:1 on the destructive-muted tint.","Set buttons to 40px at 1280.","Center button labels."],"reasoning":"Keystore card uses text+icon for status (not color-only); destructive 'Erase & Start Fresh' PASS, no deduction. Deductions are measured AA fail and sizing/alignment."},
  {"score":88,"verdict":"revise","category_match":true,"differences":["Same reason contrast failure (-6), button size (-2), label alignment (-4)."],"suggestions":["As TOP."],"reasoning":"Bottom shows full card. Same deductions as TOP."},
  {"score":84,"verdict":"revise","category_match":true,"differences":["Reason text measured 4.321:1 (-6).","'Try PIN Unlock' ~38px, below 44px primary mobile target (-6).","Button labels not centered (-4)."],"suggestions":["Raise reason contrast to ≥4.5:1.","Set 'Try PIN Unlock' to ≥44px at 375.","Center labels."],"reasoning":"Mobile card wraps correctly. Deductions are measured contrast, primary target size and alignment."},
  {"score":84,"verdict":"revise","category_match":true,"differences":["Same contrast (-6), primary target size (-6), label alignment (-4)."],"suggestions":["As 375 TOP."],"reasoning":"Bottom shows full mobile card. Same deductions as TOP."},
  {"score":94,"verdict":"pass","category_match":true,"differences":["Action buttons ~38px (-2).","Button labels not centered (-4)."],"suggestions":["Set buttons to 40px; center labels."],"reasoning":"Dark keystore card matches category. Dark reason contrast unmeasured, not deducted."},
  {"score":94,"verdict":"pass","category_match":true,"differences":["Same button size (-2) and label alignment (-4)."],"suggestions":["As dark TOP."],"reasoning":"Dark bottom shows full card. Same deductions as TOP."}
]
```

Under-90 plans (8 captures: locked light 84 ×4, keystore 375 light 84 ×2, keystore 1280 light 88 ×2). Keystore 1280 light is 88, so its revise verdict stays because of the measured AA fail. Dark captures and restore captures are not in scope.
- Locked light: raise owner and Cashier chip text to ≥4.5:1 on existing semantic tokens. Center `Unlock` label. Frontend owns. Acceptance: chip contrast measured ≥4.5 in light; label centered at 1280 and 375.
- Keystore light: raise reason text to ≥4.5:1 on destructive-muted tint. Set action buttons to 40px at 1280 and ≥44px for primary `Try PIN Unlock` at 375. Center button labels. Keep the shared `Button` component. Acceptance: reason contrast ≥4.5 measured; primary button ≥44px at 375; labels centered at both widths.

No plan for first-launch or restore: their deductions are −4 layout nits (step-label truncation, `Next` at 42px) that do not affect the score below 90.
