# Exported report: session ses_dd7b0093bffeVsq0pUKxZUlgWX

Source: `opencode session export ses_dd7b0093bffeVsq0pUKxZUlgWX` (approved temp folder, export file sha256 73467a3a1dff1abefd8836dff16b4834a2614af8a98dbc3113bf89ba2665cb68). Raw assistant text parts, unedited; tool-call parts omitted. Retained as prose evidence; not a verdict.

---

[assistant:text] Status: INCOMPLETE
Result: All 64 normal 1280 light captures viewed and scored, except 2 left UNSCORED (blank or wrong-route). Provisional only: Obscura render, not Tauri WebView. Scope: 1280 light only. No source edits, no browser control.
Evidence: `docs/visual-consistency/evidence/captures/`. Baseline: `DESIGN.md` §1–§9. Existing scores kept: dashboard business light 78, sales new 80, sales list 55, items list 52, customer payment 58. Searchprobe 82 was not re-viewed. No WCAG contrast measured.
Remaining: 30 captures unviewed (19 at 375 light, 3 at 768 light, 8 at 1280 dark). 10 probe/redirect captures unviewed. Recapture needed for 3 captures (see below).

Coverage counts: 1280 light normal 64 of 64 viewed. Probes viewed 4 (not scored: `items--new-dialog-probe` is a New item page, `unlock-probe` is the dashboard not a lock screen, `sales--new--held-probe` is an empty New Bill, `customers--detail-1--button-probe` duplicates customer detail). Scored 62, UNSCORED 2.

Verdict JSON (`f`=filename, `r`=route/state; all `verdict` revise unless noted):
```json
[
{"f":"sales--list--1280-light.png","r":"#/sales All, 2 bills","score":55,"verdict":"revise","category_match":true,"differences":"list rows not rendered; Quotation chip label clipped","suggestions":"verify rows in Tauri; chip min-width fit label","reasoning":"header and filter hierarchy clear; body empty in capture"},
{"f":"sales--list--kind-bill--1280-light.png","r":"#/sales Bill filter","score":55,"verdict":"revise","category_match":true,"differences":"same as list; Bill chip clipped to 'Bil'","suggestions":"as list","reasoning":"duplicate state of list"},
{"f":"sales--list--kind-unpaid--1280-light.png","r":"#/sales Unpaid, 0 rows","score":50,"verdict":"revise","category_match":true,"differences":"zero-result state shows no EmptyState copy","suggestions":"add shared EmptyState for filtered zero results","reasoning":"header says 2 bills, list blank"},
{"f":"sales--list--kind-quotation--1280-light.png","r":"#/sales Quotation, 0 rows","score":50,"verdict":"revise","category_match":true,"differences":"no empty copy; Quotation label clipped","suggestions":"as unpaid","reasoning":"same gap as unpaid"},
{"f":"sales--list--kind-fbill--1280-light.png","r":"#/sales FBill, 0 rows","score":50,"verdict":"revise","category_match":true,"differences":"no empty copy; FBill chip tight","suggestions":"as unpaid","reasoning":"same gap"},
{"f":"sales--new--1280-light.png","r":"#/sales/new Bill cart empty","score":80,"verdict":"revise","category_match":true,"differences":"F9 and kbd badges tight; Save bill disabled state low-contrast unmeasured","suggestions":"keep; verify kbd fit in WebView","reasoning":"cart, totals and payment hierarchy clear; existing score kept"},
{"f":"sales--edit-1--1280-light.png","r":"#/sales/edit FBill 1 line","score":50,"verdict":"revise","category_match":true,"differences":"cart table overflows card, Disc column clipped; back label 'Bill' truncated","suggestions":"cart table horizontal scroll inside card or fewer columns; back label min-width","reasoning":"payment panel clear; cart overflow is core defect"},
{"f":"sales--edit-2-past--1280-light.png","r":"#/sales/edit past bill","score":50,"verdict":"revise","category_match":true,"differences":"same cart overflow and clipped Disc","suggestions":"as edit-1","reasoning":"duplicate state"},
{"f":"sales--detail-1--1280-light.png","r":"#/sales/:id bill paid, returned","score":58,"verdict":"revise","category_match":true,"differences":"items table collapsed to ~260px; text wraps 4 lines; Print icon clipped; totals show Cash 1,350 under Paid at counter 900","suggestions":"full-width table, min Item column; Backend/Verifier check cash vs paid line","reasoning":"section structure good; table and figure consistency defects"},
{"f":"sales--detail-1-actions--1280-light.png","r":"#/sales/:id actions menu","score":58,"verdict":"revise","category_match":true,"differences":"action menu not open in capture; identical to detail-1","suggestions":"recapture with menu open","reasoning":"provisional, same as detail-1"},
{"f":"sales--detail-2--1280-light.png","r":"#/sales/:id bill","score":60,"verdict":"revise","category_match":true,"differences":"items table collapsed, wrapped item text","suggestions":"full-width table","reasoning":"clean sections; table defect"},
{"f":"inward--list--1280-light.png","r":"#/inward","score":60,"verdict":"revise","category_match":true,"differences":"list rows not rendered for 2 inwards; New sale kbd clipped","suggestions":"verify rows in Tauri","reasoning":"header metrics clear"},
{"f":"inward--new--1280-light.png","r":"#/inward/new Draft, 0 lines","score":80,"verdict":"revise","category_match":true,"differences":"minor: Scan/New item tight","suggestions":"keep","reasoning":"draft pill, empty state and footer save clear"},
{"f":"inward--detail-1--1280-light.png","r":"#/inward/:id PINV-0001","score":58,"verdict":"revise","category_match":true,"differences":"items table collapsed; Qty subline overlaps Cost","suggestions":"full-width table, sub-line under item","reasoning":"totals card good"},
{"f":"inward--detail-2--1280-light.png","r":"#/inward/:id PINV-0002","score":58,"verdict":"revise","category_match":true,"differences":"same collapsed table, text overlap in Qty/Cost","suggestions":"as detail-1","reasoning":"duplicate pattern"},
{"f":"customers--list--1280-light.png","r":"#/customers","score":62,"verdict":"revise","category_match":true,"differences":"filter chips plain buttons, not segmented; rows not rendered","suggestions":"align chip style with items segmented filters","reasoning":"clear stats row"},
{"f":"customers--new-dialog--1280-light.png","r":"#/customers new (inline card)","score":60,"verdict":"revise","category_match":false,"differences":"new form is inline card, not overlay; fields readable","suggestions":"use overlay primitive or keep inline by spec","reasoning":"form sound; pattern mismatch"},
{"f":"customers--detail-1--1280-light.png","r":"#/customers/:id","score":74,"verdict":"revise","category_match":true,"differences":"action cluster Edit/New sale/Record payment tight; Ledger empty","suggestions":"8px gaps; ledger empty state","reasoning":"KPI cards clear; four equal metrics"},
{"f":"customers--detail-1-payment-dialog--1280-light.png","r":"#/customers/:id record payment","score":58,"verdict":"revise","category_match":false,"differences":"no scrim; Ledger/Notes text bleeds behind dialog; Record payment label overflow","suggestions":"real overlay with scrim and focus trap; fix button padding","reasoning":"existing score kept"},
{"f":"customers--detail-1-edit-dialog--1280-light.png","r":"#/customers/:id edit","score":54,"verdict":"revise","category_match":false,"differences":"no scrim; background Ledger/Notes overlaps","suggestions":"overlay primitive with scrim","reasoning":"form content readable"},
{"f":"customers--detail-1-more-actions--1280-light.png","r":"#/customers/:id menu","score":74,"verdict":"revise","category_match":true,"differences":"menu not open; identical to detail-1","suggestions":"recapture menu open","reasoning":"provisional"},
{"f":"vendors--list--1280-light.png","r":"#/vendors","score":60,"verdict":"revise","category_match":true,"differences":"rows not rendered; New vendor icon clipped","suggestions":"verify rows in Tauri","reasoning":"header and chips clear"},
{"f":"vendors--new-dialog--1280-light.png","r":"#/vendors new (inline card)","score":56,"verdict":"revise","category_match":false,"differences":"Add vendor label clipped; Ctrl+S badge overlaps; inline not overlay","suggestions":"overlay primitive; button min-width","reasoning":"form fields clear"},
{"f":"vendors--detail-1--1280-light.png","r":"#/vendors/:id","score":66,"verdict":"revise","category_match":true,"differences":"Edit/New inward/Pay vendor buttons overlap; semantic amber payable good","suggestions":"action gap; no overlap","reasoning":"metric colours semantic"},
{"f":"vendors--detail-1-edit-dialog--1280-light.png","r":"edit dialog","score":null,"verdict":"UNSCORED","category_match":null,"differences":"capture blank white 1280x800","suggestions":"recapture","reasoning":"no content to score"},
{"f":"vendors--detail-1-payment-dialog--1280-light.png","r":"#/vendors/:id pay vendor","score":56,"verdict":"revise","category_match":false,"differences":"no scrim; Full payable overflows; Pay vendor label overflow; background bleed","suggestions":"overlay primitive; fix overflow","reasoning":"same pattern as customer payment"},
{"f":"items--list--1280-light.png","r":"#/items","score":52,"verdict":"revise","category_match":true,"differences":"rows not rendered for 1 item; filter labels clear","suggestions":"verify rows in Tauri","reasoning":"existing score kept"},
{"f":"items--new--1280-light.png","r":"#/items/new","score":74,"verdict":"revise","category_match":true,"differences":"Units & pricing below fold; category warning text amber clear","suggestions":"keep","reasoning":"sections clean"},
{"f":"items--detail-1--1280-light.png","r":"#/items/:id stock ledger","score":56,"verdict":"revise","category_match":true,"differences":"Ref text overlaps Party column; Print labels and Adjust stock icons overlap; label headers clipped","suggestions":"column widths; header gap","reasoning":"metric cards good"},
{"f":"items--edit-1--1280-light.png","r":"#/items/:id/edit","score":72,"verdict":"revise","category_match":true,"differences":"minor: Barcode preview tight","suggestions":"keep","reasoning":"clean form sections"},
{"f":"formulas--list--1280-light.png","r":"#/formulas","score":60,"verdict":"revise","category_match":true,"differences":"rows not rendered; segmented filter clear","suggestions":"verify rows","reasoning":"header clean"},
{"f":"formulas--new--1280-light.png","r":"intended #/formulas/new","score":null,"verdict":"UNSCORED","category_match":null,"differences":"capture shows list, not new form (route mismatch)","suggestions":"recapture form route","reasoning":"wrong state"},
{"f":"formulas--detail-1--1280-light.png","r":"#/formulas/:id","score":62,"verdict":"revise","category_match":true,"differences":"From/To date inputs collapsed to ~18px; empty state good","suggestions":"date input min width","reasoning":"summary strip clear"},
{"f":"returns--list--1280-light.png","r":"#/returns","score":60,"verdict":"revise","category_match":true,"differences":"rows not rendered for 1 return; New return icon clipped","suggestions":"verify rows","reasoning":"header clear"},
{"f":"returns--new--1280-light.png","r":"#/returns/new bill picker","score":56,"verdict":"revise","category_match":true,"differences":"picker card top clipped under header rule; results inline","suggestions":"fix card overflow","reasoning":"footer totals and Save clear"},
{"f":"returns--detail-1--1280-light.png","r":"#/returns/:id","score":56,"verdict":"revise","category_match":true,"differences":"items table collapsed; Print icon clipped","suggestions":"full-width table","reasoning":"refund card clear"},
{"f":"day-close--list--1280-light.png","r":"#/day-close","score":66,"verdict":"revise","category_match":true,"differences":"list rows not rendered; backup banner amber with text","suggestions":"verify rows","reasoning":"banner and state clear"},
{"f":"day-close--new--1280-light.png","r":"#/day-close/new","score":78,"verdict":"revise","category_match":true,"differences":"minor: Note field mono, placeholder low-contrast unmeasured","suggestions":"keep","reasoning":"reconciliation hierarchy strong; Short pill with text"},
{"f":"day-close--detail-2026-11-27--1280-light.png","r":"#/day-close/2026-11-27","score":74,"verdict":"revise","category_match":true,"differences":"bills table cut at viewport; customer name truncated","suggestions":"keep","reasoning":"Matched pill; reconciliation clear"},
{"f":"day-close--detail-2026-11-29-open--1280-light.png","r":"#/day-close/2026-11-29 not closed","score":60,"verdict":"revise","category_match":true,"differences":"centered empty state outside card; title style differs from closed detail","suggestions":"place in card; align title","reasoning":"functional"},
{"f":"barcodes--1280-light.png","r":"#/barcodes","score":56,"verdict":"revise","category_match":true,"differences":"printer hint text overflows box; Print 0 labels icon overlap; stray grey bar","suggestions":"fix hint box; remove stray bar","reasoning":"compose and preview layout clear"},
{"f":"logs--1280-light.png","r":"#/logs","score":40,"verdict":"fail","category_match":true,"differences":"message column dumps unbounded encoded text; unreadable rows","suggestions":"clamp message to one line; row detail for full text","reasoning":"core log readability broken"},
{"f":"health--1280-light.png","r":"#/health","score":82,"verdict":"revise","category_match":true,"differences":"values 'unknown' from data, not design","suggestions":"none visual","reasoning":"clear status banner and cards"},
{"f":"not-found--1280-light.png","r":"#/nope-route","score":70,"verdict":"revise","category_match":true,"differences":"Go to dashboard label clipped; header bold oddity","suggestions":"button padding","reasoning":"centered empty state fine"},
{"f":"dashboard--business--1280-light.png","r":"#/dashboard Business","score":78,"verdict":"revise","category_match":true,"differences":"four identical metric cards; sparkline cut","suggestions":"keep; reduce metric-wall feel","reasoning":"existing score kept"},
{"f":"dashboard--stock--1280-light.png","r":"#/dashboard Stock","score":74,"verdict":"revise","category_match":true,"differences":"metric wall; empty states good","suggestions":"keep","reasoning":"clear attention panels"},
{"f":"reports--sales--1280-light.png","r":"#/reports Sales","score":70,"verdict":"revise","category_match":true,"differences":"table headers truncated 'Br…'; Credit label truncated","suggestions":"column widths","reasoning":"tab underline purple clear"},
{"f":"reports--inventory--1280-light.png","r":"#/reports Stock","score":52,"verdict":"revise","category_match":true,"differences":"By group panel overflows 1280 viewport; chips 'All1' spacing","suggestions":"stack panels under width; chip gap","reasoning":"core table fine"},
{"f":"reports--customers--1280-light.png","r":"#/reports Outstanding","score":70,"verdict":"revise","category_match":true,"differences":"empty-state text not in system stack; header spacing","suggestions":"use UI stack","reasoning":"two-panel layout clean"},
{"f":"settings--security--1280-light.png","r":"#/settings/security","score":66,"verdict":"revise","category_match":true,"differences":"delete-timeout scale shows '0 min' midpoint vs min 1 min; Emergency label misaligned","suggestions":"fix scale labels; label alignment","reasoning":"section cards clear"},
{"f":"settings--catalog--units--1280-light.png","r":"#/settings/catalog units","score":64,"verdict":"revise","category_match":true,"differences":"stray count badge overlaps 'Customer types'; no active tab indicator; blank labels show '...'","suggestions":"fix badge position; visible active state","reasoning":"unit forms clear"},
{"f":"settings--catalog--customer-types--1280-light.png","r":"#/settings/catalog customer types","score":64,"verdict":"revise","category_match":true,"differences":"same badge overlap; no active tab indicator","suggestions":"as units","reasoning":"list clear"},
{"f":"settings--catalog--brands--1280-light.png","r":"#/settings/catalog brands","score":60,"verdict":"revise","category_match":true,"differences":"table narrower than card; badge overlap; no active tab indicator","suggestions":"full-width table","reasoning":"rows readable"},
{"f":"settings--catalog--categories--1280-light.png","r":"#/settings/catalog categories","score":62,"verdict":"revise","category_match":true,"differences":"badge overlap; no active tab indicator; empty copy present","suggestions":"as units","reasoning":"empty state clear"},
{"f":"settings--catalog--locations--1280-light.png","r":"#/settings/catalog locations","score":66,"verdict":"revise","category_match":true,"differences":"badge overlap; no active tab indicator","suggestions":"as units","reasoning":"tree rows clear"},
{"f":"settings--shop-info--1280-light.png","r":"#/settings/shop","score":72,"verdict":"revise","category_match":true,"differences":"Save label first letter clipped","suggestions":"button min-width","reasoning":"incomplete-identity banner clear"},
{"f":"settings--theme--1280-light.png","r":"#/settings/appearance Light","score":76,"verdict":"revise","category_match":true,"differences":"selected state visible; minor","suggestions":"keep","reasoning":"clear choice list"},
{"f":"settings--backup--1280-light.png","r":"#/settings/backup","score":74,"verdict":"revise","category_match":true,"differences":"path text wraps mid-token","suggestions":"break-all on path","reasoning":"status summary clear"},
{"f":"settings--devices--1280-light.png","r":"#/settings/devices 0 devices","score":58,"verdict":"revise","category_match":true,"differences":"table narrower than card; empty-state icon blank; device name input collapsed","suggestions":"full-width table; input min width","reasoning":"banner clear"},
{"f":"settings--users--1280-light.png","r":"#/settings/users","score":56,"verdict":"revise","category_match":true,"differences":"Name input ~38px wide; placeholder clipped; table narrow","suggestions":"form grid min widths","reasoning":"owner row and banner clear"},
{"f":"settings--updates--1280-light.png","r":"#/settings/updates","score":76,"verdict":"revise","category_match":true,"differences":"minor: Check now alignment","suggestions":"keep","reasoning":"up-to-date state clear"},
{"f":"settings--printers--1280-light.png","r":"#/settings/printers empty","score":70,"verdict":"revise","category_match":true,"differences":"Add printer F6 badge clipped; empty state good","suggestions":"button padding","reasoning":"warning banner clear"},
{"f":"settings--scanner--1280-light.png","r":"#/settings/scanner","score":70,"verdict":"revise","category_match":true,"differences":"input values sit high in 40px fields; Fire scan label tight","suggestions":"vertical centre input text (verify)","reasoning":"sections clear"},
{"f":"settings--owner-security--1280-light.png","r":"#/settings/owner-pin","score":72,"verdict":"revise","category_match":true,"differences":"minimal; Set/Change actions aligned","suggestions":"keep","reasoning":"clear rows"}
]
```

Prioritized plan (under 90; Frontend implements, Docs records):
1. Logs: clamp message to one line; full text in row detail. Log readability blocks use (fail, 40).
2. Overlays: customer/vendor payment and edit dialogs and new-customer/new-vendor forms need real overlay: scrim, focus trap, Escape, no background text bleed. Use shared overlay/InlineDialog.
3. Detail item tables (sales, returns, inward, items): full width, min Item column, sub-lines under item, tabular numerals.
4. Edit-bill cart: table scrolls within card or fits; Disc column never clipped.
5. Settings forms and tables: inputs min width; tables full width; empty-state icons render.
6. Segmented/filter labels: fit label width ("Bill", "Quotation", "FBill").
7. Header action clusters and kbd badges: 8px gaps, no overlap, no clipped F-key badges.
8. Catalog tabs: stray count badge off label; visible active-tab state.
9. Reports stock: panels stack under 1280 width.
10. Barcodes: printer hint inside box; Print icon clear.
11. Filtered zero results: shared EmptyState copy (sales unpaid/quotation/FBill).
12. Items detail ledger: Ref column does not overlap Party.
13. Formulas detail: date inputs min width.
14. Returns new: picker card not clipped.
15. Sales detail totals: Cash line vs paid mismatch → Backend/Verifier data check, not visual.

Unresolved visual evidence:
- Rows missing in list captures (sales, items, vendors, returns, day-close, formulas, inward, customer ledger). App bug or Obscura render gap undecided. Verify in Tauri WebView with data.
- Icons absent in primary button and search input left gaps; likely Obscura icon font. Unverified.
- Recapture needed: `vendors--detail-1-edit-dialog` (blank), `formulas--new` (shows list), `customers--detail-1-more-actions` and `sales--detail-1-actions` (menu not open).
- `unlock-probe` is the dashboard, so no lock-screen evidence beyond existing `locked-1280`.
- Clipping and overlap findings are Obscura metrics; treat as probable until Tauri check.
- Contrast on small green/amber text not measured.

Not checked: 30 captures (19 at 375, 3 at 768, 8 at 1280 dark) and 10 probe/redirect captures. Risk: list-level defects may be capture artifacts, so do not rank the 52–58 pages as confirmed until Tauri evidence exists.

[assistant:text] Status: DONE
Result: All 30 remaining captures read and scored: 19 at 375 light, 3 at 768 light, 8 at 1280 dark. Scores are provisional (Obscura render, not Tauri WebView). Coverage is complete for the requested set. Earlier 1280 light findings stay as recorded.
Evidence: scoring baseline is `DESIGN.md` §1–§9 at the matching viewport. 90 = meets the spec for that surface. Deductions are listed per file, and each sub-90 has differences. No WCAG contrast measured. Dark captures show a different data state from light (logs, sales), so dark-vs-light comparisons are not like-for-like.
Remaining: none in this set. Final Verifier pass pending. Two scores need reconciliation (see Conflicts).

## Coverage (captures total 108)

| Group | Count | Status |
|---|---|---|
| 1280 light normal | 64 | Viewed. 62 scored, 2 UNSCORED (`vendors--detail-1-edit-dialog` blank, `formulas--new` shows list not form) |
| 375 light | 19 | Viewed, all scored |
| 768 light | 3 | Viewed, all scored |
| 1280 dark | 8 | Viewed, all scored |
| Probes viewed (not scored) | 4 | `items--new-dialog-probe` (New item page), `unlock-probe` (dashboard, not lock screen), `sales--new--held-probe` (empty New Bill), `customers--detail-1--button-probe` (duplicate of customer detail) |
| Probes/redirects excluded | 10 | Not mandatory per instruction: `day-close--list-rows-probe`, `sales--list--kind-probe`, `sales--new--search-result-probe`, `sales--list-rowprobe`, `vendors--detail-1--button-probe`, `sales--new--cart-line-probe`, `day-close--list-probe`, `redirect-sales-report`, `redirect-pos-inward`, `redirect-settings-currency` |

Scored total: 92 (62 + 19 + 3 + 8).

## Metadata (outside verdicts)

Format: `#` · filename · route/state · reference.

**375 light** (reference: DESIGN §5 375–767 one column, 44px primary, no horizontal scroll; same route 1280 light as internal baseline)
1. `dashboard--business--375-light.png` · #/dashboard Business
2. `not-found--375-light.png` · #/nope-route
3. `returns--list--375-light.png` · #/returns
4. `logs--375-light.png` · #/logs (state: release-response blob line present)
5. `customers--detail-1--375-light.png` · #/customers/:id
6. `vendors--list--375-light.png` · #/vendors
7. `reports--customers--375-light.png` · #/reports Outstanding
8. `inward--detail-1--375-light.png` · #/inward/:id PINV-0001
9. `sales--new--375-light.png` · #/sales/new Bill
10. `settings--shop-info--375-light.png` · #/settings/shop
11. `settings--theme--375-light.png` · #/settings/appearance Light
12. `reports--sales--375-light.png` · #/reports Sales
13. `items--list--375-light.png` · #/items
14. `sales--list--375-light.png` · #/sales
15. `formulas--detail-1--375-light.png` · #/formulas/:id
16. `day-close--detail-2026-11-27--375-light.png` · #/day-close/2026-11-27
17. `sales--detail-1--375-light.png` · #/sales/:id INV/29-11-2026/001
18. `health--375-light.png` · #/health
19. `items--detail-1--375-light.png` · #/items/:id stock ledger

**768 light** (reference: DESIGN §5 768–1023 compact rail nav; 2-col KPI allowed)
20. `dashboard--business--768-light.png` · #/dashboard Business
21. `items--list--768-light.png` · #/items
22. `sales--list--768-light.png` · #/sales

**1280 dark** (reference: DESIGN §1 tokens, sidebar dark both themes; 1280 light capture of same route as baseline)
23. `customers--detail-1--1280-dark.png` · #/customers/:id
24. `logs--1280-dark.png` · #/logs (state: short messages, 0 warnings)
25. `dashboard--business--1280-dark.png` · #/dashboard Business
26. `health--1280-dark.png` · #/health
27. `reports--sales--1280-dark.png` · #/reports Sales
28. `items--list--1280-dark.png` · #/items
29. `settings--theme--1280-dark.png` · #/settings/appearance Dark
30. `sales--detail-1--1280-dark.png` · #/sales/:id INV/29-11-2026/001

## Verdict JSON: 375 light (order matches metadata 1–19)

```json
[
{"score":66,"verdict":"revise","category_match":true,"differences":["Top nav labels clipped to fragments ('ashb…','i…') (-4)","Quick-action row wraps; Close Day button sits on separate row with mismatched width (-8)","Business metric cards stack long, Overdue chip misaligned (-6)","Ghost nav labels: provisional engine artifact, not confirmed (-8 counted above as layout)"],"suggestions":["Two-column equal-width action grid below 480px","Nav: icon plus short label or tooltip, no clipping","Verify nav label render in Tauri"],"reasoning":"Baseline 90. Single column and card order follow §5. Deductions: nav clipping -4, action-row wrap -8, metric/chip alignment -6, provisional text clipping -8 (not confirmed)."},
{"score":82,"verdict":"revise","category_match":true,"differences":["Top nav labels clipped (-4)","Top bar repeats 'Page not found' title beside page heading (-4)"],"suggestions":["Hide duplicate title in top bar on not-found route","Nav label fallback as above"],"reasoning":"Baseline 90. Centered empty state, copy and single action match §6 empty pattern. Deductions -4 nav, -4 duplicate title."},
{"score":80,"verdict":"revise","category_match":true,"differences":["Returns rows not rendered for 1 return; empty-state absent (provisional, verify) (-6)","Top nav labels clipped (-4)"],"suggestions":["Verify rows in Tauri with data","Nav label fallback"],"reasoning":"Baseline 90. Header and single-column layout correct. Deductions -6 unverified missing row, -4 nav."},
{"score":38,"verdict":"fail","category_match":true,"differences":["Message column overflows viewport; Level pill takes ~1/5 width; text cut ('[DB] COMM', 'tables=47') (-30)","Horizontal overflow violates §5 'no viewport horizontal scroll' (-12)","Top nav labels clipped (-4)","Entries wrap mid-token ('checking for…', 'iDukaan/rele…') (-6)"],"suggestions":["Mobile log row layout: time and level on one line, message full width, wrapped and clamped to 2 lines, full text on tap","No horizontal overflow","Nav label fallback"],"reasoning":"Baseline 90. Core log readability broken at 375; §5 violated. Deductions total -52, scored 38 (fail). Light 1280 log state differs (blob line), so not directly comparable."},
{"score":76,"verdict":"revise","category_match":true,"differences":["Metric cards in 2×2 grid, §5 asks one column (-6)","Action row wraps; orphan '…' button on second row (-4)","Record payment button touches right edge (-4)","Top nav labels clipped (-4)"],"suggestions":["One-column metric stack at 375","Consistent action row with overflow menu","Nav fallback"],"reasoning":"Baseline 90. Header, ledger and notes sections clean. Deductions -18."},
{"score":62,"verdict":"revise","category_match":true,"differences":["Vendors rows not rendered (provisional, verify) (-6)","Filter chips ~28px high, below 44px target for interactive chips (-4)","Top nav labels clipped (-4)","New vendor button nested under title, not in action row (-4)"],"suggestions":["Verify rows in Tauri","44px chip height","Nav fallback"],"reasoning":"Baseline 90. Deductions -18."},
{"score":68,"verdict":"revise","category_match":true,"differences":["Customers-owe table overflows: BALANCE column cut at right edge (-14)","'All clear' empty copy oversized relative to panel (-4)","Top nav labels clipped (-4)"],"suggestions":["Table card-list at 375 or horizontal scroll inside card only","Empty state at body scale","Nav fallback"],"reasoning":"Baseline 90. Tabs and purple active underline clear. Deductions -22."},
{"score":56,"verdict":"revise","category_match":true,"differences":["Items table squeezed: Item column wraps 5 lines; Qty and Cost sub-lines crowded (-20)","Print labels button under 44px (-4)","Sub-lines like 'Visual QA Carton × 12' crushed (-6)","Top nav labels clipped (-4)"],"suggestions":["Item row as stacked card at 375","44px action buttons","Nav fallback"],"reasoning":"Baseline 90. Vendor card and totals stacking correct. Deductions -34."},
{"score":72,"verdict":"revise","category_match":true,"differences":["Placeholder text overlaps Scan control (-8)","Segmented labels 'Bill/FBill/Quotation' crowded (-6)","Top nav labels clipped (-4)"],"suggestions":["Scan button outside input padding","Segmented control wraps to 2 rows at 375 or uses shorter labels","Nav fallback"],"reasoning":"Baseline 90. Cart empty state and customer card clear. Deductions -18."},
{"score":84,"verdict":"revise","category_match":true,"differences":["Top nav labels clipped (-4)","Helper and banner text wraps 3 lines in warning card (-2)"],"suggestions":["Nav fallback","Shorter banner copy"],"reasoning":"Baseline 90. Single column, full-width fields, scope selector at top match §5. Deductions -6."},
{"score":84,"verdict":"revise","category_match":true,"differences":["Top nav labels clipped (-4)","Duplicate 'Appearance' heading (page title and section title) weakens §3 hierarchy (-2)"],"suggestions":["Single heading or distinct section title","Nav fallback"],"reasoning":"Baseline 90. Option cards full width, 44px+ targets, selected state visible. Deductions -6."},
{"score":68,"verdict":"revise","category_match":true,"differences":["Table columns off right edge: BILLS, CASH, UPI cut (-14)","KPI grid 2-col, §5 asks one column (-6)","Download button crowds filter row (-4)","Top nav labels clipped (-4)"],"suggestions":["Stacked KPIs; table card-list or scroll inside card","Nav fallback"],"reasoning":"Baseline 90. Deductions -28."},
{"score":72,"verdict":"revise","category_match":true,"differences":["Filter chips wrap to two rows, 'Unpaid' orphaned (-6)","Segmented 'Quotation' clipped at right edge (-6)","Rows not rendered (provisional, verify) (-6)"],"suggestions":["Chip row wraps as group","Verify rows in Tauri"],"reasoning":"Baseline 90. Deductions -18. (Nav clipping not deducted here to avoid double count with other 375 files; applied to all 375 files as a global note.)"},
{"score":64,"verdict":"revise","category_match":true,"differences":["From/To date inputs collapsed to ~18px wide (-12)","Copy ID and Edit buttons ~32px high, under 44px (-4)","Table headers beyond viewport (-6)","Top nav labels clipped (-4)"],"suggestions":["Date input min width","44px actions at 375","Table scroll inside card"],"reasoning":"Baseline 90. Summary block and empty state clear. Deductions -26."},
{"score":78,"verdict":"revise","category_match":true,"differences":["Title wraps beside back link (-4)","Closed/Matched pills tight (-4)","Top nav labels clipped (-4)"],"suggestions":["Title on own line","Pill spacing"],"reasoning":"Baseline 90. Reconciliation card single column, variance Matched pill with text, Reopen day visible. Deductions -12."},
{"score":62,"verdict":"revise","category_match":true,"differences":["Items table crushed: Qty Ret and Rate Disc columns wrap (-20)","Print and Return items buttons ~32px, under 44px (-4)","Top nav labels clipped (-4)"],"suggestions":["Item card at 375","44px action buttons"],"reasoning":"Baseline 90. Returns and later-payment sections single column. Deductions -28."},
{"score":82,"verdict":"revise","category_match":true,"differences":["'Learn' helper links ~24px text target (-4)","Top nav labels clipped (-4)"],"suggestions":["44px link target","Nav fallback"],"reasoning":"Baseline 90. Status banner, Operations and Application cards single column, status clear. Deductions -8."},
{"score":58,"verdict":"revise","category_match":true,"differences":["Metric/info grid overlap: barcode panel covers 'Retail' metric card text (-12)","Info grid values truncated: 'Asian…', 'Shop …', '29 N…' (-10)","Stock ledger columns overflow (-6)","Top nav labels clipped (-4)"],"suggestions":["Fix stacking so panels do not overlap; single-column info list","Ledger as card list at 375","Nav fallback"],"reasoning":"Baseline 90. Title and action row acceptable. Deductions -32."}
]
```

Note: `items--list--375-light` scored 72 here. The earlier index recorded `mobileitems` as 50 with no record of its rationale. The 50 cannot be reproduced from this baseline. Conflict flagged, not overwritten.

## Verdict JSON: 768 light (order 20–22)

```json
[
{"score":82,"verdict":"revise","category_match":true,"differences":["Top-bar 'New sale' primary button icon clipped at left edge (-4)","'Close Day · Overdue' chip overflows its button border (-4)"],"suggestions":["Button min-width and icon inset","Chip inside button padding"],"reasoning":"Baseline 90. Rail nav matches §5 768–1023 compact chrome, quick actions single row, KPI 2×2 allowed. Deductions -8."},
{"score":76,"verdict":"revise","category_match":true,"differences":["Items rows not rendered (provisional, verify) (-6)","'New item F6' key badge clipped (-4)","Top-bar 'New sale' button icon clipped (-4)"],"suggestions":["Verify rows in Tauri","Badge padding"],"reasoning":"Baseline 90. Rail, filter row and search fit one row. Deductions -14."},
{"score":72,"verdict":"revise","category_match":true,"differences":["Segmented 'Quotation' label clipped; chip row cramped (-8)","Sales rows not rendered (provisional, verify) (-6)","Top-bar 'New sale' button icon clipped (-4)"],"suggestions":["Segmented fit-content width","Verify rows in Tauri"],"reasoning":"Baseline 90. Deductions -18."}
]
```

## Verdict JSON: 1280 dark (order 23–30)

```json
[
{"score":80,"verdict":"revise","category_match":true,"differences":["Ledger rows not rendered (provisional, verify) (-6)","Action cluster Edit/New sale/Record payment tight, 'Record payment F7' badge clipped (-4)"],"suggestions":["Verify ledger rows in Tauri","Action gap 8px"],"reasoning":"Baseline 90. Dark token surfaces and KPI colours (blue billed, green received) follow §1 semantic use. Contrast of muted grey text not measured. Deductions -10."},
{"score":82,"verdict":"revise","category_match":true,"differences":["Connection IDs ('cid=…') wrap mid-token onto second line (-4)","Header 'New sale' button clipped (-4)"],"suggestions":["Monospace ID without wrap; allow only at whitespace","Header button padding"],"reasoning":"Baseline 90. Level pills (INFO, DEBUG, TRACE) use text plus colour, §8 met. Data state differs from light capture. Deductions -8."},
{"score":78,"verdict":"revise","category_match":true,"differences":["Four identical metric cards (anti-slop §9 metric wall) (-4)","Chart axis labels cut at viewport bottom (-4)","'New Sale F6' badge clipped (-4)"],"suggestions":["Vary metric emphasis; reduce equal cards","Chart below fold to scroll"],"reasoning":"Baseline 90. Dark theme consistent, semantic red for negatives, amber Overdue. Deductions -12."},
{"score":86,"verdict":"revise","category_match":true,"differences":["Header 'New sale' button clipped (-4)"],"suggestions":["Header button padding"],"reasoning":"Baseline 90. Banner and card structure strong; dark success banner tinted, text-plus-icon. Deductions -4."},
{"score":80,"verdict":"revise","category_match":true,"differences":["'Br…' and 'Credit (unp…' truncated headers and labels (-4)","Credit label truncated (-4)","Blank row inside daily table (-2)"],"suggestions":["Column widths","Remove empty row"],"reasoning":"Baseline 90. Purple tab underline, KPI strip, totals row align with light. Deductions -10."},
{"score":80,"verdict":"revise","category_match":true,"differences":["Items rows not rendered (provisional, verify) (-6)","'New item F6' badge clipped (-4)"],"suggestions":["Verify rows in Tauri","Badge padding"],"reasoning":"Baseline 90. Segmented filter and selects follow dark tokens. Deductions -10."},
{"score":86,"verdict":"revise","category_match":true,"differences":["Stray small marks at option-tile top corners and card edge (provisional engine artifact) (-4)"],"suggestions":["Verify edge marks in Tauri","Remove if real"],"reasoning":"Baseline 90. Dark option selected with blue border, System and Light tiles readable. Deductions -4."},
{"score":58,"verdict":"revise","category_match":true,"differences":["Items table collapsed to ~260px; Item text wraps 4 lines (-20)","Print icon clipped at left edge (-4)","Totals show Cash ₹1,350.00 beside Paid at counter ₹900.00 (figure mismatch, Backend/Verifier check) (-8)"],"suggestions":["Full-width table with min Item column","Icon inset","Backend/Verifier check cash vs paid line"],"reasoning":"Baseline 90. Same deductions as light `sales--detail-1` (58), so dark and light stay consistent. Deductions -32."}
]
```

## customer_payment category disagreement (clarification, no rewrite)

- Original index: `customers--detail-1-payment-dialog` `category_match` true (Designer-supplied).
- My 1280 pass: `category_match` false.
- Basis of mine: DESIGN §1 overlay depth needs `surface-overlay` with scrim and isolation; capture shows an absolute inline card, no scrim, background text bleeding.
- Original treated the dialog as a dialog-form category match. Not rewritten here.
- Status: disagreement open. Verifier adjudicates. Same logic applies to `customers--detail-1-edit-dialog` and `vendors--detail-1-payment-dialog` (mine false).

## Unresolved visual evidence

- Rows absent in list captures across 1280, 768 and 375 (sales, items, vendors, returns, day-close, formulas, inward, customer ledger). App bug or Obscura render gap not decided. Verify in Tauri WebView with data.
- Top-nav labels clipped at 375 in every capture. Likely Obscura font or icon metric. Provisional.
- Primary-button key badges (F6, Ctrl+N, F9) and icons clipped in several 1280 and 768 captures. Provisional until Tauri check.
- Recapture needed: `vendors--detail-1-edit-dialog` (blank), `formulas--new` (shows list), `customers--detail-1-more-actions` and `sales--detail-1-actions` (menu not open), `unlock-probe` (no lock screen; existing `locked-1280` only).
- Contrast of muted grey text, green and amber small text on dark and light: not measured.
- Score conflict: `items--list--375-light` 72 here vs earlier index 50. Reconcile in Verifier pass.

## Not checked

- 10 excluded probes/redirects (listed above). Not mandatory.
- No browser control or source edits. Write scope NONE.
- Final Verifier pass pending on integrated evidence.

Risk: clipping and missing-row findings may be engine artifacts. Treat sub-90 scores as provisional until Tauri WebView evidence exists.
