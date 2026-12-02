# Exported report: session ses_dd534ec72ffeGgleTTVgNzB8iT (native batch 2, RAW TEXT ONLY)

Source: `opencode session export ses_dd534ec72ffeGgleTTVgNzB8iT` (approved temp folder; export sha256 e1857a996771e71fbb2c3fb504234c47a800de334f14e9dbd83d835049e1d1a3). Assistant text parts only, unedited, kept for history. The FINAL batch-2 review is part 10 (the last text part). Earlier batch-2 scores are superseded. No raw session file is stored in the repository.

---

## part 0

Status: DONE

Result: All 20 `audit-*.png` viewed. Overall verdict: REVISE. 4 pass, 16 revise, 0 fail. Scores are visual judgments against the 90 baseline, not WCAG measurements. Filenames are listed outside the JSON, in the same order as the JSON array.

| # | File | Route | Theme | Viewport | Ref |
|---|---|---|---|---|---|
| 1 | audit-catalog-brands-bottom-dark-1280.png | Settings > Catalog lists > Brands, scrolled bottom | dark | 1280 | baseline 90 |
| 2 | audit-catalog-brands-top-dark-1280.png | Settings > Catalog lists > Brands, top | dark | 1280 | baseline 90 |
| 3 | audit-items-list-dark-1024.png | Items list | dark | 1024 | baseline 90 |
| 4 | audit-focus-ring-tab-vendor-dark-1280.png | Vendors > New vendor modal, Tab focus on Phone | dark | 1280 | baseline 90 |
| 5 | audit-settings-appearance-dark-1280.png | Settings > Appearance | dark | 1280 | baseline 90 |
| 6 | audit-sales-cart-dark-1280.png | Sales > New Bill, 1 cart line | dark | 1280 | baseline 90 |
| 7 | audit-vendor-detail-dark-1280.png | Vendor detail | dark | 1280 | baseline 90 |
| 8 | audit-item-form-scrolled-bottomsave-dark-1280.png | Items > New item, scrolled | dark | 1280 | baseline 90 |
| 9 | audit-settings-appearance-dark-1024.png | Settings > Appearance | dark | 1024 | baseline 90 |
| 10 | audit-sales-search-dark-1280.png | Sales > search "Test Emul" | dark | 1280 | baseline 90 |
| 11 | audit-settings-shopinfo-dark-1280.png | Settings > Shop info | dark | 1280 | baseline 90 |
| 12 | audit-customers-list-populated-dark-1280.png | Customers, 1 row | dark | 1280 | baseline 90 |
| 13 | audit-sales-list-populated-dark-1280.png | Sales list, 1 row | dark | 1280 | baseline 90 |
| 14 | audit-items-list-light-1280.png | Items list | light | 1280 | baseline 90 |
| 15 | audit-item-form-filled-dark-1280.png | Items > New item, filled | dark | 1280 | baseline 90 |
| 16 | audit-dashboard-light-1280.png | Dashboard | light | 1280 | baseline 90 |
| 17 | audit-unlock-customers-dark-1280.png | Customers, empty state | dark | 1280 | baseline 90 |
| 18 | audit-item-saved-detail-dark-1280.png | Item detail | dark | 1280 | baseline 90 |
| 19 | audit-customer-detail-dark-1280.png | Customer detail | dark | 1280 | baseline 90 |
| 20 | audit-customer-payment-dialog-dark-1280.png | Customer > Record payment modal | dark | 1280 | baseline 90 |

Verdict JSON, same order as the table:

```json
[
  {"score": 88, "verdict": "revise", "category_match": true, "differences": ["Settings secondary-nav chevron floats beside Catalog lists row with no clear owner", "Bottom scroll shows real content (last row Snowcem, helper text); not a duplicate of top"], "suggestions": ["Attach group chevron to its group row, or remove it if no group is collapsible"], "reasoning": "Coherent dark shell; table header stays visible while scrolled; copy readable. Only nav chevron placement is off."},
  {"score": 87, "verdict": "revise", "category_match": true, "differences": ["Two vertical scrollbars visible (page and table pane)", "Empty-looking add-brand inputs show 'Asian Paints' / 'AP' in value-like styling; value vs placeholder unclear", "Stray chevron at right edge of settings nav (about y=648)"], "suggestions": ["Use placeholder styling for empty add-brand fields", "Use one scroll container per page"], "reasoning": "Tab strip with count badges and heading hierarchy are clear and consistent with shell."},
  {"score": 84, "verdict": "revise", "category_match": true, "differences": ["Table wider than container at 1024: horizontal scrollbar, STOCK sort icon clipped at right edge", "Sidebar rail collapse is intended and has no clipped labels"], "suggestions": ["Hide or wrap low-priority columns (COST, MIN) below about 1100px, or let Location shrink", "Keep rail collapse"], "reasoning": "Row content and KPI strip are legible; overflow is the only defect."},
  {"score": 89, "verdict": "revise", "category_match": true, "differences": ["Inner bordered panel nested inside dialog surface duplicates the container", "Phone focus ring is visible (blue, about 2px); AX focused state not read, so visual only"], "suggestions": ["Flatten to one dialog surface (remove inner border)"], "reasoning": "Dim backdrop is real native dimming, primary action clear, required-field marker present."},
  {"score": 87, "verdict": "revise", "category_match": true, "differences": ["Page H1 'Appearance' and card title 'Appearance' repeat", "Selected System card border and tint are clear"], "suggestions": ["Remove card title or rename it to a section label"], "reasoning": "Option cards are clear; heading duplication is the only issue."},
  {"score": 78, "verdict": "revise", "category_match": true, "differences": ["Cart table wider than its card: Rate column cut at card edge, Amount column hidden behind horizontal scrollbar", "Save bill (F9) visible, second action below fold at 1280x800", "Stock chip 20, qty stepper and totals hierarchy are clear"], "suggestions": ["Fit cart table to card width (shrink Item column or hide Stock below a width threshold), or keep horizontal scroll with Amount visible", "Pin Save bill and summary so actions are reachable at 800px height"], "reasoning": "POS hierarchy is right; cart overflow is the main defect."},
  {"score": 88, "verdict": "revise", "category_match": true, "differences": ["KPI cards 'Payable' and 'Opening' show bare '—' with no zero or empty copy", "Ledger shows only opening and closing rows, footer explains empty period"], "suggestions": ["Show ₹0.00 or short empty copy under dash KPIs"], "reasoning": "Header, Pay vendor primary (F7) and KPI row match customer detail pattern."},
  {"score": 80, "verdict": "revise", "category_match": true, "differences": ["Sale Unit select overlaps Units per pack input: select chevron sits at the left edge of the next field (about x 930 to 953)", "Sticky bottom bar hierarchy is correct: Cancel, Save & print 20 labels, Save (F9)"], "suggestions": ["Fix grid gap so Sale Unit select ends before Units per pack starts"], "reasoning": "Form sections and helper text are clear; field overlap is a layout defect."},
  {"score": 88, "verdict": "revise", "category_match": true, "differences": ["Icon rail collapses correctly; no clipping", "Duplicate 'Appearance' heading as in capture 5"], "suggestions": ["Same as capture 5"], "reasoning": "Responsive collapse at 1024 works; heading duplication carries over."},
  {"score": 86, "verdict": "revise", "category_match": true, "differences": ["Empty cart shows 'Fully paid ₹0.00' in green: misleading for a zero total", "Search dropdown single result, price right-aligned, clear"], "suggestions": ["Show neutral '—' or hide balance line when cart is empty and total is 0"], "reasoning": "Search dropdown and empty state are clear; balance status copy is wrong."},
  {"score": 90, "verdict": "pass", "category_match": true, "differences": ["No design-side deduction. Literal quotes in Shop name, Phone, Address and header are data finding F1 (cause unestablished), excluded from this score"], "suggestions": ["Resolve F1 by data check, not layout change"], "reasoning": "Label, field, helper and Save hierarchy are clean; Ctrl+S hint and right-aligned Save are consistent."},
  {"score": 90, "verdict": "pass", "category_match": true, "differences": ["No material design deduction. Filter chips (Has balance, Flagged, Show archived) show no visibly selected state in this capture"], "suggestions": ["Optional: confirm selected chip style in an active-filter capture"], "reasoning": "Summary line, search, table, balance in red and Pay action are clear."},
  {"score": 84, "verdict": "revise", "category_match": true, "differences": ["Table wider than card: horizontal scrollbar at bottom", "Customer column truncated 'Test Custome...' while Date and Invoice have slack"], "suggestions": ["Give Customer column flexible min-width; reduce Date spacing"], "reasoning": "Status chip and summary line work; column sizing is off."},
  {"score": 86, "verdict": "revise", "category_match": true, "differences": ["Bell and lock icons in top-right header are faint on white (F2 visual; contrast unmeasured)", "Light table, badges and buttons coherent"], "suggestions": ["Raise header icon color in light theme to match nav text; measure raw pixels before any WCAG claim"], "reasoning": "Light theme structure is sound; header icon visibility is the issue."},
  {"score": 80, "verdict": "revise", "category_match": true, "differences": ["Same Sale Unit / Units per pack overlap as capture 8", "Orange 'No categories configured' helper and auto-barcode preview are clear"], "suggestions": ["Same as capture 8"], "reasoning": "Same form defect as capture 8; state and preview are good."},
  {"score": 86, "verdict": "revise", "category_match": true, "differences": ["Lock icon faint on white header (F2)", "Chart cut at viewport bottom (scroll needed; expected)", "KPI card hierarchy and semantic color (blue sales, green collected, red receivable) are clear"], "suggestions": ["Same header icon fix as capture 14"], "reasoning": "Dashboard hierarchy is strong; header icon visibility is the defect."},
  {"score": 90, "verdict": "pass", "category_match": true, "differences": ["None material. Empty-state icon, copy and CTA are clear", "Repeated 'New customer' CTA in header and empty state is acceptable"], "suggestions": ["None required"], "reasoning": "Empty state matches shell pattern and uses EmptyState-style copy."},
  {"score": 90, "verdict": "pass", "category_match": true, "differences": ["None material"], "suggestions": ["None required"], "reasoning": "KPI row, barcode and metadata block, and stock ledger are clear; hierarchy correct."},
  {"score": 87, "verdict": "revise", "category_match": true, "differences": ["'Balance due' KPI shows bare '—' instead of zero amount", "'Received' sub-line wraps: 'Payments ₹0.00' onto second line"], "suggestions": ["Show ₹0.00 for zero balance", "Put Received sub-line on one line or in grid"], "reasoning": "Hierarchy and action set are consistent with vendor detail; KPI copy needs fixing."},
  {"score": 89, "verdict": "revise", "category_match": true, "differences": ["Caret glyph overlaps digits of Amount (0.00) and balance (₹2,450.00); may be capture-only", "Amount defaults to 0.00, not balance; Full balance (Alt+F) present"], "suggestions": ["Confirm caret overlap in live view; keep default unless product says otherwise"], "reasoning": "Real native dim backdrop (not an Obscura artifact); modal structure, mode radios and primary/cancel actions are correct."}
]
```

Cross-screen findings:
- Horizontal overflow in tables and cart at 1024 and 1280: captures 3, 6, 13 (cart clipping, sales list truncation, items overflow).
- Sale Unit select overlaps Units per pack: captures 8 and 15. Layout defect in the item form grid.
- Light-theme header icons (bell, lock) faint: captures 14 and 16 (F2, unmeasured).
- Header shows literal quotes `" PKB Local Test Shop"` on all unlocked shots: F1 data finding, not scored as design.
- Dash placeholders (`—`) in zero-value KPIs: captures 7, 19 and 20-adjacent fields.
- Reuse existing shared components per AGENTS inventory: DataTable (overflow fix), Select and Field (Sale Unit / Units per pack gap), MetricCard (dash-to-zero copy), EmptyState, InlineDialog (nested panel removal), Card, Button. No new component needed.
- Preserve dark zinc shell and existing color semantics (blue primary, green positive, red due). Do not change palette.

Acceptance checks for re-capture:
1. No horizontal scrollbar on Items, Sales list and Sales cart at 1280 and 1024. Cart Amount column visible.
2. Sale Unit select and Units per pack input have a visible gap at 1280.
3. Settings Appearance shows one "Appearance" heading.
4. Empty cart shows no "Fully paid" green line.
5. KPI dash placeholders replaced with ₹0.00 or copy.
6. Light header icons measured on raw pixels before any contrast claim.
7. 375 width: N/A (min 1024).

Remaining:
- Not captured (outside this batch): sales detail/edit, returns, inward, day close, formulas, reports, barcode labels, logs, health, second sale, payment recording.
- AX focus state not read; focus ring judged visually only.
- F1 quoted-value cause not established: data check needed, not design.
- F2 header contrast unmeasured: no WCAG claim made.
- Scores are visual judgments; no pixel color measurement taken.

Reason: none; all 20 viewed. Docs should persist the verdict block and the cross-screen findings above. Write scope: NONE, no sources or screens edited, no browser/native control used.

=====PART=====

## part 1

Continuing the bounded closure. Next: the `.input` class, the cart and header sources, and MoneyStatic.

=====PART=====

## part 2

Button base has no text color, so the ghost lock icon inherits. Checking the customer and vendor detail balance sources next. The customer-detail capture shows `—` while the list shows ₹2,450.00.

=====PART=====

## part 3

The customer detail and list read different outstanding fields. Tracing the detail source.

=====PART=====

## part 4

Status: DONE

Result:
Closure of 3 findings. No source edits, no native/browser control, no writes. Two proposals downgraded or withdrawn, one left unverified.

1. Sale Unit / Units per pack overlap (screenshots 8, 15): UNVERIFIED cause, not confirmed.
   - Source facts: `ItemForm.tsx:386` is `grid grid-cols-3 gap-4`. Sale Unit `Select` at `:388` passes no `className`. `Units per pack` `input` at `:409-417` uses `.input`, which is `w-full h-10` (`index.css:209-211`).
   - `Select.tsx:21` wrapper is `relative inline-flex` with no width. `Select.tsx:25` select classes have no `w-full`. Its chevron is `absolute right-2` in that wrapper (`:43`).
   - `Field.tsx:35` label is `block`. Field root `<div>` (`:34`) has no `min-w-0`.
   - Likely mechanism: the select is intrinsic-width while the Units per pack input is `w-full`, so the cells mismatch. Not proven; geometry not measured.
   - Minimal fix plan (local, not global): `ItemForm.tsx:388` add `className="w-full min-w-0"` to `Select` so the select fills its cell. Do not change global `Select.tsx`. Verify with native geometry before claiming root cause.
   - Next step: native measure of select vs input bounds at 1280; if overlap persists, check grid column min-content.

2. `—` in MetricCard / detail balances (screenshots 7, 19): dash is by design, proposal withdrawn.
   - `Money.tsx:9` doc: "0 is '—'" for `balance` props. `Money.tsx:17`: settled and `paise === 0` renders `—`.
   - Vendor Payable (`VendorDetailPage.tsx:182-183`) and Opening (`:191-192`), customer Balance due (`CustomerDetailPage.tsx:190-191`), Opening (`:212-213`) all use `balance=` props. Zero renders `—` by convention, not undefined.
   - Vendor fixture: opening 0, no inward. `—` correct.
   - Withdrawn: "show ₹0.00 under dash KPIs". Would break the shared convention.
   - Real discrepancy (separate from dash semantics): customer detail capture shows Balance due `—`, Billed ₹0.00, empty ledger, while list (screenshot 12) shows Test Customer A ₹2,450.00.
   - Backend formulas agree: list `OUTSTANDING_SQL` (`customers.rs:809-811`) and detail `customer_outstanding_impl` (`customer_ledger.rs:235-256`) both give opening + billed − counter − khata. So formula is not the cause.
   - Cause not established. Candidates: stale `["customer-outstanding", id]` cache (`CustomerDetailPage.tsx:55-57`), detail opened before sale, or wrong id. Ledger empty suggests detail read zero bills.
   - Next step: reload detail and re-check `customer_outstanding` for that customer id in the synthetic DB; compare ledger period `This FY`.

3. Faint light-theme header icons (screenshots 14, 16): source does not reproduce faint icon; finding downgraded to visual-only.
   - Lock: `AppShell.tsx:247-254` `Button variant="ghost"`, icon-only, no color class. `Button.tsx:9-10` base has no text color, no opacity. Ghost (`:19-20`) only adds hover states.
   - Icon inherits color from header (`:230`, `bg-surface-panel`, no text color). Body/root color is `hsl(var(--foreground))` (`index.css:179`), light `--foreground: 222.2 84% 4.9%` (`:10`), a dark navy. Source implies high contrast, not faint.
   - Static check only: `--muted-foreground` light `215.4 16.3% 46.9%` on `--surface-panel` white (`:20`, `:50`) computes to about 4.76:1 by my calculation. Applies only if the icon used muted; it does not per source.
   - Cause of visual faintness unexplained. Not WCAG-measured. Keep as visual observation only; no contrast claim.

Quote issue (F1): not re-audited here; per parent it is owned by the 5 audit pins.

Evidence:
- Files read: `ItemForm.tsx:53,67,384-443` (grep + read), `Select.tsx:18-48`, `Field.tsx:1-50`, `index.css:180-239` (`.input`, `select.input`), `Button.tsx:9-41`, `AppShell.tsx:228-256`, `Money.tsx:1-61`, `CustomerDetailPage.tsx:54-57,136-137,190-213`, `VendorDetailPage.tsx:182-192`, `customers.rs:809-811`, `customer_ledger.rs:235-258`, `CustomerList.tsx:110`.
- CodeGraph: `ItemForm` blast radius (6 callers); `listSaleUnits` (8 callers).
- `reference/audit.md` read (lines 1-136). Dimensions not scored; no WCAG claim.
- Checks run: none. No tests or native measurement.

Remaining:
- Native geometry for overlap root cause (unmeasured).
- Customer detail `—` vs ₹2,450 discrepancy (cause unknown).
- Header icon faintness (not reproduced in source).
- Recommended Docs plan: keep finding 1 as "unverified, candidate local fix at `ItemForm.tsx:388`". Withdraw dash proposal. Downgrade header finding to visual-only. Open finding 2b as data discrepancy with test step.

Reason:
Source proves the `—` dash is an intentional convention. Overlap and header-faint causes need native geometry or pixel measurement that this role may not perform; those stay unverified.

@21@

=====PART=====

## part 5

Status: DONE

Result: Corrected verdicts for 3 captures. Counts after correction: 6 pass, 14 revise, 0 fail. Earlier totals were 4 pass, 16 revise. Expected 5/15 was not reached because the payment dialog also moves to pass. Its two deductions (default `0.00`, caret) were not defects.

Changed entries (filename outside JSON):

Vendor detail, `audit-vendor-detail-dark-1280.png`: 88 revise → 90 pass. Dash-to-zero deduction removed. Shared convention per `Money.tsx:9,17`.

Customer detail, `audit-customer-detail-dark-1280.png`: 87 revise → 88 revise. Dash deduction withdrawn. Received-card sub-line wrap retained; visible in captured image ("At counter ₹0.00 · Payments" wraps to a second line). Remaining 2 points: minor style.

Payment dialog, `audit-customer-payment-dialog-dark-1280.png`: 89 revise → 90 pass. Default `0.00` not a defect (kept). Caret overlap unverified, so not deducted.

```json
[
  {"score": 90, "verdict": "pass", "category_match": true, "differences": ["None material. Dash shown for zero per shared Money convention (Money.tsx:9,17), not a defect"], "suggestions": ["None required"], "reasoning": "Vendor header, action hierarchy (Pay vendor F7), KPI row and ledger match the customer detail pattern. Zero-value dashes are the intended shared convention."},
  {"score": 88, "verdict": "revise", "category_match": true, "differences": ["Received KPI sub-line wraps: 'At counter ₹0.00 · Payments' then '₹0.00' on second line"], "suggestions": ["Put the Received sub-line on one line or lay it out in a grid (minor style)"], "reasoning": "Balance-due dash is the intended zero convention, withdrawn as a deduction. Remaining gap is the wrapped sub-line only."},
  {"score": 90, "verdict": "pass", "category_match": true, "differences": ["None confirmed. Amount default 0.00 is intended (kept). Text caret over digits is unverified and not deducted"], "suggestions": ["None required. Re-check caret only in a same-time native capture"], "reasoning": "Real native dim backdrop, balance shown, Full balance (Alt+F), mode radios, Cancel/Record payment hierarchy correct."}
]
```

Scores/verdicts unchanged (17 of 20): every other entry keeps its earlier score and verdict.

Withdrawn or superseded:
- Withdrawn: vendor "show ₹0.00 under dash KPIs" suggestion.
- Withdrawn: customer detail "show ₹0.00 for zero balance" suggestion and its dash deduction.
- Withdrawn: payment dialog default-amount and caret deductions, and "keep default unless product says otherwise" note.
- Superseded: header icon item (F2, captures 14 and 16) stays visual-only, score 86 unchanged. Source does not reproduce faint icons (`Button.tsx:9-10`, `AppShell.tsx:247-254`, `--foreground` `index.css:10`). The earlier static 4.76:1 is for `--muted-foreground` and does not apply to the real icon. No color change until measured on raw pixels.
- Superseded: ItemForm overlap (captures 8, 15, still 80 revise). Candidate fix is `className` on the inner `<select>` at `ItemForm.tsx:388`, not on Select's wrapper. Must verify the wrapper receives the class first. No forced global `Select.tsx` change.

Evidence:
- Re-read existing screenshot content in context. No new image read.
- Source: `Money.tsx:9,17` (dash convention), `VendorDetailPage.tsx:182-192`, `CustomerDetailPage.tsx:190-213`, `customers.rs:809-811`, `customer_ledger.rs:235-258` (formulas agree).
- Mtimes: all 10 batch-copied files share 10:18:42, so mtimes cannot prove chronology.

Remaining:
- Customer list (capture 12, ₹2,450.00 due) vs customer detail (capture 19, `—`, Billed ₹0.00, empty ledger): UNVERIFIED temporal mismatch. Captures may be from different states. Opening 0 and cart stock 20 belong to pre-sale state; post-sale stock 19 belongs to later state. Zero ledger may be expected pre-sale; recorded as a clue only, not fact. No new monetary bug opened.
- Needs same-ID, same-time recapture of list and detail by Native General (batch2 owner).
- Overlap cause (ItemForm) and header faintness: need native geometry and raw pixel measurement.
- No WCAG claim anywhere.

Reason: Correction limited to the specified source clarifications. Observed structure retained. Deductions removed only where cause is shared convention or unverified.

@23@

=====PART=====

## part 6

The glob returns 46 `native-batch2-*.png` files, not 33. I'll view all 46 and report the count mismatch rather than trim to 33.

=====PART=====

## part 7

Viewed the first 19 of 46. Several filenames do not match the rendered route, so the names cannot be trusted as route claims. Reading the remaining 27.

=====PART=====

## part 8

Read 34 of 46. Final 12 next.

@28@

=====PART=====

## part 9

Status: DONE

Result: All 46 `native-batch2-*.png` viewed, not 33. The manifest and parent count do not match the glob. 28 eligible, 18 excluded. Scores: 12 pass, 16 revise, 0 fail. The prior owner's route drift is confirmed: 9 captures show a different route from the filename's target.

Recurring issues, grouped for minimal reuse (no global component replacement):
- G1 Table overflow and clipped columns: `Returns` list, `Sales` list, Reports Sales (truncated headers), Reports Stock (right panel clipped), Day Close (empty table scrollbar), Printers. Reuse `DataTable` column min-widths.
- G2 Empty-state pattern drift: Categories and Outstanding supplier panel use plain text. Other empty states use icon, heading, copy, CTA. Reuse `EmptyState`.
- G3 Duplicated title: Owner PIN ("Owner Security" card under page H1) and Backup ("Backup" card under H1). Reuse `Section`/`Card` with one title.
- G4 Stray chevron in settings secondary nav (Locations, Backup). Fix once in settings nav component.
- G5 Truncated placeholder or wrapped summary: Inward vendor placeholder, Barcode printer summary. Reuse `Field`/`Select` widths.
- G6 Security timeout: "0 min" value shown between "1 min" min and "30 min" max. Visual label mismatch only. Binding not verified; not treated as a security defect.

Evidence (filename → actual route/state; theme dark; 1280x800 inferred from image; eligible; reason):

Eligible:
- settings-security → Settings > Security; eligible yes
- settings-users → Settings > Users; yes
- catalog-locations-tab → Catalog lists > Locations; yes
- settings-printers → Settings > Printers; yes
- catalog-customertypes-tab → Catalog lists > Customer types; yes
- inward-list → Inward, empty; yes
- catalog-units-tab → Catalog lists > Units; yes
- catalog-categories-tab → Catalog lists > Categories, empty, "Interior Paints" text in input; yes
- reports-outstanding-tab → Reports > Outstanding, supplier ₹6,000 (post-inward state); yes
- dayclose-list → Day Close, empty, backup overdue banner; yes
- settings-shopinfo → Shop info; yes (F1 quotes are data, not scored)
- dash-business → Dashboard Business, Today, purchases ₹0; yes
- settings-ownerpin → Settings > Owner PIN; yes
- returns-list → Returns, empty; yes
- sales-list → Sales list, 1 row; yes
- inward-new-1280-dark-form → New inward form, 0 lines; yes
- reports-sales-tab → Reports > Sales (tab active); yes
- barcodes-1280-dark-v2 → Barcode labels, empty batch; yes
- settings-scanner → Settings > Scanner; yes
- customers-1280-dark-v2 → Customers, 1 row; yes
- settings-devices → Settings > Devices, 0 devices; yes
- formulas-list-1280-dark-v2 → Shade formulas, empty; yes
- reports-stock-tab → Reports > Stock, 24 pcs, as of 30 Nov 13:29; yes
- reports-outstanding (name "outstanding") → Reports > Outstanding, no supplier dues, as of now; yes
- stock → Reports > Stock, 19 pcs, as of 30 Nov 10:26 (earlier state); yes
- settings-backup → Settings > Backup & restore; yes
- settings-updates → Settings > Updates; yes
- sales-detail → Sale INV/30-11-2026/001 detail; yes

Excluded:
- reports-customers → actual Reports > Sales; drift
- returns-back → actual Barcode labels; drift
- health-logs-sidebar-scrolled → actual Customers list; drift
- lockcheck-before-inward → actual Inward empty; duplicate of inward-list; no lock screen captured
- health-1280-dark-view → actual Catalog > Customer types; drift
- sales-new → actual Dashboard Business, purchases ₹6,000; drift
- dayclose-new → actual Barcode labels; drift
- barcodes-list → actual Barcode labels; duplicate of barcodes-v2
- reports-sales → actual Reports > Sales, untabbed; duplicate of reports-sales-tab
- health-1280-dark → actual Catalog > Customer types; drift
- dash-stock → actual Dashboard Business, purchases ₹6,000 (Stock tab not reached); drift
- logs-1280-dark → actual Shop info; drift
- dayclose-back → actual Barcode labels; drift
- formulas-list-1280-dark → actual Shade formulas empty; duplicate of v2
- inward-new-1280-dark → actual Inward list, empty; drift (form not reached)
- sales-detail-menu → actual Reports > Outstanding; drift, duplicate of outstanding
- returns-new → actual Barcode labels; drift
- catalog-categories-1280-dark → actual Catalog > Brands; drift (Brands already reviewed in first batch)

Captures on Health and Logs routes: none. Expected Health, Logs, Returns new, Day Close new or back, Sales new bill, Dashboard Stock tab: not captured.

JSON (eligible only; order matches Evidence list above):

```json
[
  {"score": 85, "verdict": "revise", "category_match": true, "differences": ["Timeout slider shows '0 min' value between 'Min 1 min' and '30 min' (label/min mismatch, cause unverified)", "Set up PDE primary CTA on a Disabled feature"], "suggestions": ["Verify slider binding before any visual change", "Demote Set up PDE to secondary when disabled"], "reasoning": "Card structure and Save placement are clear. Slider label mismatch is a visible contradiction, not a security claim."},
  {"score": 90, "verdict": "pass", "category_match": true, "differences": ["None material"], "suggestions": ["None required"], "reasoning": "Users table, role warning and add-user row follow shell pattern."},
  {"score": 88, "verdict": "revise", "category_match": true, "differences": ["Stray chevron at right edge of settings nav (G4)"], "suggestions": ["Fix chevron in settings nav component, not per page"], "reasoning": "Locations card, add row and removable rows are clean."},
  {"score": 87, "verdict": "revise", "category_match": true, "differences": ["Empty table shows horizontal scrollbar track (G1)", "Banner and empty state are clear"], "suggestions": ["Hide horizontal track when no rows (DataTable)"], "reasoning": "Discover and Add printer hierarchy is correct; banner copy clear."},
  {"score": 90, "verdict": "pass", "category_match": true, "differences": ["None material"], "suggestions": ["None required"], "reasoning": "Customer types list and add row consistent with catalog tabs."},
  {"score": 90, "verdict": "pass", "category_match": true, "differences": ["None material. Empty inward state uses EmptyState pattern"], "suggestions": ["None required"], "reasoning": "Header, KPI line, filter and empty state consistent."},
  {"score": 90, "verdict": "pass", "category_match": true, "differences": ["None material"], "suggestions": ["None required"], "reasoning": "Sale units table, toggles and badges clear; purchase units below fold as expected."},
  {"score": 84, "verdict": "revise", "category_match": true, "differences": ["Empty state is plain text, no icon or CTA (G2)", "Category name input still shows 'Interior Paints' (state leftover)"], "suggestions": ["Use EmptyState with Add category CTA", "Clear input on tab entry"], "reasoning": "Tab strip and Add row correct; empty state breaks shell pattern."},
  {"score": 90, "verdict": "pass", "category_match": true, "differences": ["None material. Supplier ₹6,000 shown neutral, customer due red (receivable convention)"], "suggestions": ["None required"], "reasoning": "Two-panel layout and totals hierarchy clear."},
  {"score": 88, "verdict": "revise", "category_match": true, "differences": ["Empty table shows horizontal scrollbar (G1)", "Amber backup-overdue banner is correct warning"], "suggestions": ["Suppress scrollbar when table empty"], "reasoning": "Empty state and CTA match pattern; only overflow track differs."},
  {"score": 90, "verdict": "pass", "category_match": true, "differences": ["F1 quoted values are data finding, excluded from score"], "suggestions": ["Resolve F1 via data check, not layout"], "reasoning": "Labels, fields and Save hierarchy clean."},
  {"score": 90, "verdict": "pass", "category_match": true, "differences": ["None material. Purchases ₹0 is the state at capture"], "suggestions": ["None required"], "reasoning": "KPI cards and semantic colors consistent with the Business tab."},
  {"score": 87, "verdict": "revise", "category_match": true, "differences": ["'Owner Security' card title repeats page purpose under H1 (G3)"], "suggestions": ["Use single heading level"], "reasoning": "Change and Set rows are clear and aligned."},
  {"score": 84, "verdict": "revise", "category_match": true, "differences": ["Table wider than panel: REFUNDED header clipped at edge (G1)", "Empty state uses shared pattern"], "suggestions": ["DataTable min-width or horizontal scroll with visible last column"], "reasoning": "Empty state and New return CTA correct; column overflow is the defect."},
  {"score": 84, "verdict": "revise", "category_match": true, "differences": ["Horizontal scrollbar; Customer truncated 'Test Custome...' (G1)"], "suggestions": ["Flexible min-width on Customer column"], "reasoning": "Row, status and summary line clear."},
  {"score": 87, "verdict": "revise", "category_match": true, "differences": ["Vendor placeholder truncated 'phon' (G5)", "Green rule under header is an unexplained accent"], "suggestions": ["Shorten placeholder or widen Field", "Confirm accent intent"], "reasoning": "Items panel, scan-first hierarchy and Save F9 correct."},
  {"score": 80, "verdict": "revise", "category_match": true, "differences": ["By brand and By customer type headers truncated 'B...', 'T...' and values 'U...', 'R...' (G1)", "Purple tab underline differs from blue primary (intent unverified)"], "suggestions": ["Give name columns min-width", "Confirm tab accent token"], "reasoning": "Summary and payment table clear; truncation is the main defect."},
  {"score": 87, "verdict": "revise", "category_match": true, "differences": ["Printer summary wraps 'no default label printer' (G5)", "Page and panel double scrollbar at right edge"], "suggestions": ["Shorten summary or widen panel"], "reasoning": "Compose and print-preview empty state are clear."},
  {"score": 88, "verdict": "revise", "category_match": true, "differences": ["Save F9 and Fire scan F6 hints differ on same page (intent unclear)"], "suggestions": ["Confirm shortcut set"], "reasoning": "Scanner fields, terminator and manual test clear."},
  {"score": 90, "verdict": "pass", "category_match": true, "differences": ["None material"], "suggestions": ["None required"], "reasoning": "Matches populated customers pattern."},
  {"score": 90, "verdict": "pass", "category_match": true, "differences": ["None material"], "suggestions": ["None required"], "reasoning": "Empty state, banner and add row clear."},
  {"score": 90, "verdict": "pass", "category_match": true, "differences": ["None material"], "suggestions": ["None required"], "reasoning": "Empty state uses icon, heading, copy and CTA."},
  {"score": 82, "verdict": "revise", "category_match": true, "differences": ["Table horizontal scrollbar; By group panel clipped at right edge (G1)"], "suggestions": ["Shrink or wrap side panel on 1280"], "reasoning": "Tab, filter and row status clear; overflow is the defect."},
  {"score": 86, "verdict": "revise", "category_match": true, "differences": ["Supplier panel empty state is plain text (G2)"], "suggestions": ["Use EmptyState"], "reasoning": "Two-panel structure and red receivable clear."},
  {"score": 82, "verdict": "revise", "category_match": true, "differences": ["Same overflow as reports-stock-tab (G1)", "Qty 19 pcs is an earlier state"], "suggestions": ["Same DataTable fix"], "reasoning": "Shows earlier stock state; design issues same as reports-stock-tab."},
  {"score": 88, "verdict": "revise", "category_match": true, "differences": ["Card title 'Backup' repeats page purpose (G3)", "Amber attention alert is correct"], "suggestions": ["Single heading level"], "reasoning": "Status row, recovery password and targets clear."},
  {"score": 90, "verdict": "pass", "category_match": true, "differences": ["None material"], "suggestions": ["None required"], "reasoning": "Up-to-date empty state matches pattern."},
  {"score": 90, "verdict": "pass", "category_match": true, "differences": ["None material. '—' for zero discount follows shared convention"], "suggestions": ["None required"], "reasoning": "Items, totals, balance due and actions hierarchy clear."}
]
```

Remaining:
- Coverage gaps: Health page, Logs page, Returns new form and detail, Day Close new or back, Sales new bill, Dashboard Stock tab, customer ledger, Owner PIN change, lock screen. None captured.
- Count discrepancy: 46 files on disk, manifest and parent say 33. Manifest list is also incomplete (no mention of 13 captures). Owner should reconcile.
- Light theme not captured.
- 375 N/A (min 1024). Window bounds not in image; 1280x800 is inferred from pixel width.
- Security slider binding unverified.
- Purple Reports tab accent intent unverified.
- Scroll-to-bottom states not captured in batch 2.

Reason: Eligibility follows actual route versus filename target. Drifted, duplicate and state-mismatched shots were excluded without scoring. Scores are visual judgments against the 90 baseline. No WCAG claim. No source or browser writes. Docs next.

@29@

=====PART=====

## part 10

Status: DONE

Result: Batch-2 review finalized before Docs. 46 files, 28 eligible, 18 excluded. Final scores: 21 pass, 7 revise, 0 fail. Prior batch-2 totals were 12 pass / 16 revise. Correction fixes my earlier "9 wrong routes" claim. Route drift is 14, including `sales-detail-menu`. Duplicates are 4. Total excluded 18.

Source checks (targeted, read-only):
- Scanner: `HardwareSettings.tsx:313-314` binds F9 = save and F6 = fire test scan. Different actions. Deduction withdrawn.
- Reports tab purple: `ReportsPage.tsx:25` passes `accent="purple"` explicitly. Domain intent. Deduction withdrawn.
- Inward green rule: `InwardPage.tsx:236` passes `accent="green"` explicitly. Withdrawn.
- Categories input: `CategoryAdmin.tsx:138` sets `placeholder="Interior Paints"`. Not a saved value. Leftover-state proposal withdrawn. Placeholder contrast unmeasured.
- Plain-text empty states: withdrawn as deductions. Zero-balance and inline-add contexts are contextual; no mandatory EmptyState enforcement applied.
- Settings nav chevron: withdrawn. It appears on hover/group state; not proven stray.
- Duplicate headings (Owner PIN card title, Backup card title): withdrawn as hierarchy-useful.
- Empty-table scroll track: withdrawn as polish. Contained horizontal scroll is legitimate. Deductions kept only where a financial or label value is clipped.
- PDE primary CTA: withdrawn. Setup CTA is normal when feature is off.
- Security "0 min" label mismatch: kept as conditional visual contradiction (-3). Not a security finding. Source handled by SecuritySettings ses_dd6fa... (not duplicated here).
- F1 quoted values and −145% cash margin: data and financial semantics. No deduction.
- Dash `—` for zero: shared Money convention. No deduction.

PNG dimensions: read from file headers via `file -b`. All 46 are 1280x800. Window bounds are not in PNG headers, so none stated.

Evidence (46 files; theme dark for all; `E`=eligible, `X`=excluded; drift = actual route differs from filename target; dup = identical content to another eligible capture):

1. native-batch2-reports-customers-1280-dark.png | X | actual Reports > Sales | 1280x800 | drift
2. native-batch2-settings-security-1280-dark.png | E | Settings > Security | 1280x800
3. native-batch2-settings-users-1280-dark.png | E | Settings > Users | 1280x800
4. native-batch2-settings-catalog-locations-1280-dark-tab.png | E | Catalog lists > Locations | 1280x800
5. native-batch2-settings-printers-1280-dark.png | E | Settings > Printers | 1280x800
6. native-batch2-returns-back-1280-dark.png | X | actual Barcode labels | 1280x800 | drift
7. native-batch2-settings-catalog-customertypes-1280-dark-tab.png | E | Catalog lists > Customer types | 1280x800
8. native-batch2-inward-list-1280-dark.png | E | Inward list, empty | 1280x800
9. native-batch2-settings-catalog-units-1280-dark-tab.png | E | Catalog lists > Units | 1280x800
10. native-batch2-health-logs-sidebar-scrolled-1280-dark.png | X | actual Customers list | 1280x800 | drift
11. native-batch2-settings-catalog-categories-1280-dark-tab.png | E | Catalog lists > Categories, empty | 1280x800
12. native-batch2-lockcheck-before-inward-1280-dark.png | X | actual Inward list, empty | 1280x800 | dup of #8
13. native-batch2-health-1280-dark-view.png | X | actual Catalog lists > Customer types | 1280x800 | drift
14. native-batch2-reports-outstanding-1280-dark-tab.png | E | Reports > Outstanding, supplier ₹6,000 | 1280x800
15. native-batch2-dayclose-list-1280-dark.png | E | Day Close, empty | 1280x800
16. native-batch2-sales-new-1280-dark.png | X | actual Dashboard Business, purchases ₹6,000 | 1280x800 | drift
17. native-batch2-settings-shopinfo-1280-dark.png | E | Settings > Shop info | 1280x800
18. native-batch2-dayclose-new-1280-dark.png | X | actual Barcode labels | 1280x800 | drift
19. native-batch2-dash-business-1280-dark.png | E | Dashboard Business, Today, purchases ₹0 | 1280x800
20. native-batch2-barcodes-list-1280-dark.png | X | actual Barcode labels | 1280x800 | dup of #29 (barcodes-v2)
21. native-batch2-settings-ownerpin-1280-dark.png | E | Settings > Owner PIN | 1280x800
22. native-batch2-returns-list-1280-dark.png | E | Returns, empty | 1280x800
23. native-batch2-sales-list-1280-dark.png | E | Sales list, 1 row | 1280x800
24. native-batch2-inward-new-1280-dark-form.png | E | New inward form, 0 lines | 1280x800
25. native-batch2-reports-sales-1280-dark.png | X | actual Reports > Sales, no tab active | 1280x800 | dup of #27
26. native-batch2-health-1280-dark.png | X | actual Catalog lists > Customer types | 1280x800 | drift
27. native-batch2-reports-sales-1280-dark-tab.png | E | Reports > Sales, tab active | 1280x800
28. native-batch2-dash-stock-1280-dark.png | X | actual Dashboard Business, purchases ₹6,000 (Stock tab not reached) | 1280x800 | drift
29. native-batch2-barcodes-1280-dark-v2.png | E | Barcode labels, empty batch | 1280x800
30. native-batch2-logs-1280-dark.png | X | actual Settings > Shop info | 1280x800 | drift
31. native-batch2-settings-scanner-1280-dark.png | E | Settings > Scanner | 1280x800
32. native-batch2-customers-1280-dark-v2.png | E | Customers, 1 row | 1280x800
33. native-batch2-dayclose-back-1280-dark.png | X | actual Barcode labels | 1280x800 | drift
34. native-batch2-settings-devices-1280-dark.png | E | Settings > Devices, 0 | 1280x800
35. native-batch2-formulas-list-1280-dark-v2.png | E | Shade formulas, empty | 1280x800
36. native-batch2-formulas-list-1280-dark.png | X | actual Shade formulas, empty | 1280x800 | dup of #35
37. native-batch2-inward-new-1280-dark.png | X | actual Inward list, empty (form not reached) | 1280x800 | drift
38. native-batch2-reports-stock-1280-dark-tab.png | E | Reports > Stock, 24 pcs, 30 Nov 13:29 | 1280x800
39. native-batch2-outstanding-1280-dark.png | E | Reports > Outstanding, no supplier dues | 1280x800
40. native-batch2-stock-1280-dark.png | E | Reports > Stock, 19 pcs, 30 Nov 10:26 | 1280x800
41. native-batch2-sales-detail-menu-1280-dark.png | X | actual Reports > Outstanding (no supplier dues) | 1280x800 | drift (also duplicates #39; counted once)
42. native-batch2-settings-backup-1280-dark.png | E | Settings > Backup & restore | 1280x800
43. native-batch2-settings-updates-1280-dark.png | E | Settings > Updates | 1280x800
44. native-batch2-sales-detail-1280-dark.png | E | Sale INV/30-11-2026/001 detail | 1280x800
45. native-batch2-returns-new-1280-dark.png | X | actual Barcode labels | 1280x800 | drift
46. native-batch2-settings-catalog-categories-1280-dark.png | X | actual Catalog lists > Brands | 1280x800 | drift

Totals: 46 files. Eligible 28. Excluded 18 = drift 14 (#1, 6, 10, 13, 16, 18, 26, 28, 30, 33, 37, 41, 45, 46) + duplicate 4 (#12, 20, 25, 36). Eligible: pass 21, revise 7, fail 0. Route-drift check: none of 14 drift captures is scored.

Changed from prior batch-2 scores (15 changed; 9 moved to pass):
- #2 security 85→87
- #4 locations 88→90 (chevron withdrawn)
- #5 printers 87→90 (empty track withdrawn)
- #11 categories 84→90 (placeholder and CTA contexts)
- #13 owner PIN 87→90 (heading withdrawn)
- #15 day close 88→90 (empty track withdrawn)
- #22 returns 84→88 (clipped refund header is polish; scrollable)
- #23 sales list 84→88 (truncation polish; contained scroll)
- #27 reports sales tab 80→82 (purple withdrawn; B/T clipping kept)
- #29 barcodes 87→90 (wrap and panel scroll withdrawn)
- #31 scanner 88→90 (F9/F6 distinct)
- #38 reports stock tab 82→86 (clipped retail panel kept -4; empty-track withdrawn)
- #39 outstanding 86→90 (plain text zero-state withdrawn)
- #40 stock 82→86 (same as #38)
- #42 backup 88→90 (heading withdrawn)

Corrected 28-entry JSON (in eligible order #2,#3,#4,... matching list above; filenames outside JSON):

```json
[
  {"score": 87, "verdict": "revise", "category_match": true, "differences": ["Timeout slider shows '0 min' between 'Min 1 min' and '30 min' (visible label contradiction, binding not verified here)"], "suggestions": ["Verify slider binding in source before visual change"], "reasoning": "Card structure and Save placement clear. Setup PDE CTA is normal for inactive feature. Label contradiction is visual only, not a security claim."},
  {"score": 90, "verdict": "pass", "category_match": true, "differences": ["None material"], "suggestions": ["None required"], "reasoning": "Users list, role banner and add row follow shell pattern."},
  {"score": 90, "verdict": "pass", "category_match": true, "differences": ["None material. Chevron beside Users is group/hover state, not proven stray"], "suggestions": ["None required"], "reasoning": "Locations card, add row and removable rows clear."},
  {"score": 90, "verdict": "pass", "category_match": true, "differences": ["None material"], "suggestions": ["None required"], "reasoning": "Discover, Add printer and no-default banner hierarchy clear."},
  {"score": 90, "verdict": "pass", "category_match": true, "differences": ["None material"], "suggestions": ["None required"], "reasoning": "Customer types list and add row consistent with catalog tabs."},
  {"score": 90, "verdict": "pass", "category_match": true, "differences": ["None material"], "suggestions": ["None required"], "reasoning": "Header, KPI line, filter and empty state consistent."},
  {"score": 90, "verdict": "pass", "category_match": true, "differences": ["None material"], "suggestions": ["None required"], "reasoning": "Units table, toggles and badges clear."},
  {"score": 90, "verdict": "pass", "category_match": true, "differences": ["None material. 'Interior Paints' is placeholder (CategoryAdmin.tsx:138), not saved value"], "suggestions": ["None required"], "reasoning": "Add row sits directly above contextual empty text; no extra CTA needed."},
  {"score": 90, "verdict": "pass", "category_match": true, "differences": ["None material. Supplier ₹6,000 neutral, customer due red"], "suggestions": ["None required"], "reasoning": "Two-panel layout and totals hierarchy clear."},
  {"score": 90, "verdict": "pass", "category_match": true, "differences": ["None material. Backup-overdue banner is correct warning"], "suggestions": ["None required"], "reasoning": "Empty state and CTA match shell pattern."},
  {"score": 90, "verdict": "pass", "category_match": true, "differences": ["F1 quoted values: data finding, excluded from score"], "suggestions": ["Resolve F1 via data check"], "reasoning": "Labels, fields, Save hierarchy clean."},
  {"score": 90, "verdict": "pass", "category_match": true, "differences": ["None material. Purchases ₹0 is capture state"], "suggestions": ["None required"], "reasoning": "KPI cards and semantic colors consistent."},
  {"score": 90, "verdict": "pass", "category_match": true, "differences": ["None material"], "suggestions": ["None required"], "reasoning": "Change and Set rows clear; section heading is useful hierarchy."},
  {"score": 88, "verdict": "revise", "category_match": true, "differences": ["REFUNDED header clipped at right edge (scrollable, polish)"], "suggestions": ["Give last column visible min-width in DataTable"], "reasoning": "Empty state and New return CTA correct."},
  {"score": 88, "verdict": "revise", "category_match": true, "differences": ["Customer name truncated 'Test Custome...' (polish, contained scroll)"], "suggestions": ["Flexible min-width on Customer column"], "reasoning": "Financial columns Total, Paid, Balance visible."},
  {"score": 87, "verdict": "revise", "category_match": true, "differences": ["Vendor placeholder truncated 'phon'"], "suggestions": ["Shorten placeholder or widen Field"], "reasoning": "Green accent is explicit domain intent (InwardPage.tsx:236), not deducted. Items panel and Save F9 correct."},
  {"score": 82, "verdict": "revise", "category_match": true, "differences": ["By brand and By customer type: headers and values truncated 'B...', 'T...', 'U...', 'R...'"], "suggestions": ["Min-width for name columns in DataTable"], "reasoning": "Purple accent is explicit (ReportsPage.tsx:25), not deducted. Summary and payment table clear."},
  {"score": 90, "verdict": "pass", "category_match": true, "differences": ["None material. Summary wrap and panel scroll are legitimate"], "suggestions": ["None required"], "reasoning": "Compose and empty print preview clear."},
  {"score": 90, "verdict": "pass", "category_match": true, "differences": ["None material. F9 save and F6 fire scan are distinct actions (HardwareSettings.tsx:313-314)"], "suggestions": ["None required"], "reasoning": "Scanner fields, terminator and manual test clear."},
  {"score": 90, "verdict": "pass", "category_match": true, "differences": ["None material"], "suggestions": ["None required"], "reasoning": "Matches populated customers pattern."},
  {"score": 90, "verdict": "pass", "category_match": true, "differences": ["None material"], "suggestions": ["None required"], "reasoning": "Empty state, banner and add row clear."},
  {"score": 90, "verdict": "pass", "category_match": true, "differences": ["None material"], "suggestions": ["None required"], "reasoning": "Empty state uses icon, heading, copy and CTA."},
  {"score": 86, "verdict": "revise", "category_match": true, "differences": ["By-group side panel clipped at right edge: 'Retail value as of no...' (financial text partly cut, scroll exists)"], "suggestions": ["Reflow side panel at 1280"], "reasoning": "Tabs, filter and row status clear."},
  {"score": 90, "verdict": "pass", "category_match": true, "differences": ["None material. Zero dues shown as plain text"], "suggestions": ["None required"], "reasoning": "Two-panel layout clear; zero state is a value, not missing data."},
  {"score": 86, "verdict": "revise", "category_match": true, "differences": ["Same clipped retail side panel as reports-stock-tab"], "suggestions": ["Same fix"], "reasoning": "Earlier state (19 pcs). Row and status clear."},
  {"score": 90, "verdict": "pass", "category_match": true, "differences": ["None material. Amber attention alert correct"], "suggestions": ["None required"], "reasoning": "Status row, recovery password and targets clear."},
  {"score": 90, "verdict": "pass", "category_match": true, "differences": ["None material"], "suggestions": ["None required"], "reasoning": "Up-to-date state matches pattern."},
  {"score": 90, "verdict": "pass", "category_match": true, "differences": ["None material. '—' zero discount is shared convention"], "suggestions": ["None required"], "reasoning": "Items, totals, balance due and action hierarchy clear."}
]
```

Remaining:
- Coverage gaps not captured: Health page, Logs page, Returns new form and detail, Day Close new or back, Sales new bill, Dashboard Stock tab, Owner PIN change, lock screen, light theme.
- Window bounds (116,52) appear only in manifest; not verified from PNG headers.
- Security "0 min" binding: not verified in source; visual only.
- No WCAG or contrast claim made.
- Scroll-to-bottom captures absent in batch 2.
- Count reconciliation: manifest and parent cited 33; disk has 46. Native owner should reconcile batch 3 naming.
- Native Verifier owns batch 3.

Reason: Eligibility follows actual route against filename target. Drift and duplicates excluded from scoring. Deductions withdrawn where source shows explicit intent, a placeholder, distinct actions, or contextual empty text. Remaining deductions are visible clipping or truncation with scroll present. Docs can persist this block after the Verifier pass.

@33@
