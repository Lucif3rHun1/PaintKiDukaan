# Exported report: session ses_dd7aa20dcffe52SemQxSkZIdpE

Source: `opencode session export ses_dd7aa20dcffe52SemQxSkZIdpE` (approved temp folder; export sha256 e581b8db9bbf61910fb10b75a8fd343718bf2d0dbb491c94d07b2fe1783d0575). Raw assistant text parts, unedited; tool-call parts omitted. Prose evidence, not a verdict. The adjudicated values are in `../verdicts/` and `../scoring-corrections.md` §9.

---

Status: DONE
Verdict: REJECTED (Designer claim as submitted). Final acceptance: UNVERIFIED until Docs applies corrections and recaptures are viewed.
Result: Designer's 375 mapping and count are wrong. Four named captures re-scored from images. Provisional, Obscura only, no Tauri, no WCAG measured.

**Criteria**

| Criterion | Result | Evidence |
|---|---|---|
| items--list--375 score 72 | FAIL. 72 belongs to sales list. Items 375 has no JSON entry. My score 62 (provisional) | Image read. JSON slot 13 text cites Unpaid/Quotation chips, which exist only on sales. |
| sales--list--375 | 56 provisional (Designer 72 unsupported) | Image: Unpaid alone on second row, Quotation tight to segment edge (not clipped), list body empty though header says 2 bills. |
| dashboard--business--1280-dark | 78 provisional. Prior 76 superseded. Designer reasons partly wrong | Image: header "New sale" label gap and Ctrl+N crowding; quick-action icon cut at left edge; weak card/background separation. "Four identical metric cards" false (distinct colours). "Chart cut" is fold cropping, not a defect. |
| customers--detail-1-payment-dialog--1280-light category_match | false as rendered. Earlier true not supported by capture. Cause UNVERIFIED | Image: no scrim, dialog top-left not centred, close X in body row, background text behind. Source `src/components/ui/InlineDialog.tsx` L60 calls `showModal()`, L124 sets `backdrop:bg-foreground/60`; DESIGN §1 overlay needs scrim. Likely Obscura missing dialog top-layer/UA positioning (suspect, not confirmed). |
| customers--detail-1-payment-dialog score | 64 provisional (Designer and earlier 58, no point breakdown) | See JSON below. |
| Mobile 375 mapping (19 metadata, 18 JSON) | FAIL. Ordinal JSON, one file missing | See mapping. |
| Count 92 scored / 108 files / 14 probes | FAIL. Corrected below | See counts. |
| Cash 1,350 vs Paid 900 | Not verified. Separate data question | Not a visual finding. Designer's -8 in dark sales-detail (58) is non-visual; Docs should remove it from visual score or track separately. I did not inspect that image. |

**Exact JSON for Docs (six keys; filename outside verdict)**

`items--list--375-light.png` (#/items, 375x812, light)
```json
{"score":62,"verdict":"revise","category_match":true,"differences":["Top nav labels fragmented ('ashb…','i…','tet…') (-4)","Filter chips about 22px high, under 44px primary target (-4, estimated from image)","List body empty though 1 item exists (provisional engine suspect, not confirmed) (-20)"],"suggestions":["Re-capture after nav label fallback; check Obscura font metrics","Measure chip height at 375; 44px for primary mobile actions","Verify rows in Tauri WebView with the 1-item fixture before judging body"],"reasoning":"Baseline 90 (DESIGN §5, 375). Deductions -28; -20 is provisional, so score is provisional. Prior 50 has no reproducible breakdown and is superseded."}
```

`sales--list--375-light.png` (#/sales, 375x812, light)
```json
{"score":56,"verdict":"revise","category_match":true,"differences":["Top nav labels fragmented (-4)","Unpaid chip wraps alone onto second row (-6)","Segmented 'Quotation' label tight to segment edge, not clipped (-4)","List body empty though header says 2 bills (provisional engine suspect) (-20)"],"suggestions":["Single-row chip group or fit-content segmented control at 375","Verify rows in Tauri WebView before judging body","Nav label fallback"],"reasoning":"Baseline 90. Deductions -34, same -20 empty-body rule as items 375 and 1280 sales list (55). Designer's 72 is not supported."}
```

`dashboard--business--1280-dark.png` (#/dashboard Business, 1280x800, dark)
```json
{"score":78,"verdict":"revise","category_match":true,"differences":["Header 'New sale' label shows glyph gap; Ctrl+N badge crowds button edge (-4, provisional)","Quick-action 'New Sale' icon cut at left edge of button (-4, provisional)","Card-to-background separation weak in dark theme; not measured (-4)"],"suggestions":["Measure card vs canvas contrast; compare surface-raised token in DESIGN §2","Check header and quick-action padding in Tauri WebView","Do not penalise fold cropping of chart in first viewport"],"reasoning":"Baseline 90. Deductions -12. Cards are colour-differentiated, so 'identical metric walls' is not supported. Earlier 76 superseded."}
```

`customers--detail-1-payment-dialog--1280-light.png` (#/customers/:id, record payment, 1280x800, light)
```json
{"score":64,"verdict":"revise","category_match":false,"differences":["No scrim; page content visible around dialog (provisional, -8)","Dialog top-left at x≈264, not centred (provisional, included in -8)","Close X sits beside 'Balance due now', not at dialog top-right (provisional, -6)","'Record payment' label starts left of button edge; F9 badge crowds (-4)","Action row at 800px viewport bottom; dialog cut at fold (-4)","'Ledger'/'Notes' page text overlaps behind dialog top-left (provisional, -4)"],"suggestions":["Confirm native dialog top-layer/backdrop in Tauri WebView before code change","Measure close button and label boxes; fix button overflow regardless of engine","Keep dialog internal scroll and actions visible (DESIGN §5)"],"reasoning":"Baseline 90. Deductions -26. Category false as rendered; source is overlay (showModal + backdrop), so cause is engine-suspect, not confirmed bug. Earlier 58 has no breakdown."}
```

**375 mapping (JSON ordinal to filename, validated by route terms in JSON text; only items/sales/dashboard/customer checked by image)**

| JSON slot | Filename (metadata #) | Designer score |
|---|---|---|
| 1–12 | dashboard, not-found, returns-list, logs, customers-detail-1, vendors-list, reports-customers, inward-detail-1, sales-new, settings-shop-info, settings-theme, reports-sales | 66, 82, 80, 38, 76, 62, 68, 56, 72, 84, 84, 68 |
| — | **items--list--375 (#13): no entry** | — |
| 13 | sales--list--375 (#14) | 72 (mis-slot) |
| 14 | formulas--detail-1--375 (#15) | 64 |
| 15 | day-close--detail-2026-11-27--375 (#16) | 78 |
| 16 | sales--detail-1--375 (#17) (by content, not image-checked) | 62 |
| 17 | health--375 (#18) | 82 |
| 18 | items--detail-1--375 (#19) | 58 |

Corrected: items--list--375 = 62, sales--list--375 = 56 (not 72). Remaining 375 scores are unverified by me.

**Counts (corrected)**
- Normal captures 94 = 64 (1280 light) + 19 (375) + 3 (768) + 8 (dark).
- Probes/redirects 14 = 4 viewed + 10 excluded. Matches 108 original count.
- Scored JSON entries 91 = 62 + 18 + 3 + 8. Designer's "92" wrong. Plus 3 unscored normal: vendors edit (blank), formulas-new (wrong route), items 375 (no entry).
- Disk now 123 PNG = 108 original + 15 `recapture--*`. `manifest.md` says 113/5 and is stale.
- Unviewed by Designer: 15 recaptures. Recaptures now exist for vendors edit, formulas new, customers more-actions, sales actions menu; these need viewing before scoring.
- 1280 light 64-entry JSON is filename-keyed (`f`), all 64 match disk, no duplicates. Safe to use.

**Remaining**
- Designer 375/768/dark JSON still ordinal. Docs must replace with filename keys from the mapping.
- Not inspected by me: other 27 captures and 15 recaptures.
- Tauri and WCAG: not verified. Engine artifacts remain provisional.
- Cash 1,350 vs paid 900: separate data verification. No visual claim.
- Final Verifier acceptance after Docs edits and recaptures.

**Reason**
Designer claim fails on items/sales 375 mapping, count, and dashboard-dark reasoning. Prior 50 and 76 have no reproducible breakdown. Evidence: `docs/visual-consistency/evidence/captures/*` (4 images read), `src/components/ui/InlineDialog.tsx` L60/L124, `DESIGN.md` §1/§5. Report recovered via `opencode session export ses_dd7b0093bffeVsq0pUKxZUlgWX` to `/private/var/folders/0z/w045n5q55416kc7_zpn172yw0000gn/T/opencode/` (outside checkout). No source writes, no commits, no browser, no broad suite (no source changed).

Status: DONE. This final validation pass is complete. Overall per-page coverage is **not** done, so it must not be reported as complete.

Verdict: REJECTED. Two blockers: the artifact set has stale surfaces that contradict the corrected values, and the project typecheck is red. Docs fixes and the typecheck fix are needed before acceptance. Overall coverage is INCOMPLETE and carries the gaps listed under Remaining.

Result:
- **Corrections confirmed in JSON and images:** `items--list--375-light` 62 `revise` `category_match` true; `sales--list--375-light` 56 true; `dashboard--business--1280-dark` 78 true; `customers--detail-1-payment-dialog--1280-light` 64 **false**. The earlier 50/72/76/58(true) remain only as superseded history.
- **Dark sales detail:** no JSON on disk. Visual-only re-score from the screenshot is 56 (provisional, revise). Cash-vs-paid is excluded from the score because it is a non-visual money line.
- **Counts reconcile:** 103 verdict JSON (all six keys, valid types, no `pass`, all `score` < 90) = 91 normal + 7 recapture + 1 probe + 4 earlier. 123 PNGs = 94 normal + 15 recapture + 14 probe/redirect. Normal 94 = 91 scored + 1 UNVERIFIED (dark sales detail) + 2 superseded (vendor edit, formulas new).
- **Recaptures:** 7 scored (vendor edit 60, customer more-actions 70, sale actions menu 68, formulas new 72, locked 70, reports-sales part 2 66, brands part 2 64). 8 unscored. `recapture--logs--1280-light--part-1-of-1.png` is blank: its SHA-256 equals the blank `vendors--detail-1-edit-dialog` original. Recorded as blank, not coverage.
- **Plan links:** all 103 below-90 verdicts are named in `pages/*.md` except 3 showcase captures, which the showcase plan covers via S-codes and `evidence/index.md`. No all-pages or full-matrix pass claim found. "Status: DONE" appears only in raw Designer/integrity exports, not in integrated docs.
- **Source checks run now (tree unchanged by me):**
  - Vitest: 64 files, 562 tests passed.
  - Lint (`eslint src`): clean.
  - `check:sql`: all SQL schemas valid.
  - `cargo check`: passed.
  - `cargo test`: 389 + 15 + 180 + 5 + 1 + 2 passed, 0 failed, 1 ignored.
  - `tsc -b`: **5 errors**, all in untracked `src/barcodes/useLabelBatch.ts`: `useLabelBatchSeed` not exported by `./seed`; `buildFreeTextRows`, `buildItemRows`, `buildSequenceRows`, `GeneratedRow` not exported by `./labelJobs`. Not in the docs folder.
- **Financial snapshot** `pkb-runtime/sale1-semantics.json` read: total/paid/effective 90000, cash 135000, subtotal 135000, 3 × 45000 with 1 returned. Net 2 × 45000 = 90000 checks arithmetically. I did not verify the live bridge itself. No money bug.

Evidence:
- Images read: `sales--detail-1--1280-dark.png` (items table collapsed to ~260px, Print icon cut, header label gap, Cash ₹1,350.00 sub-line under Paid ₹900.00); `recapture--logs--1280-light--part-1-of-1.png` (blank white); plus the four named captures in the prior pass.
- Dark sales detail re-score JSON (for Docs, not written):
```json
{"score":56,"verdict":"revise","category_match":true,"differences":["Items table collapsed to ~260px; item name wraps 5 lines with empty card space right (-20, layout; cause provisional Obscura table sizing)","Header 'New sale' label gap; Ctrl+N badge crowds button edge (-4, provisional engine)","'Print' icon cut at left edge of button (-4, provisional)","'Return items' label tight to right button edge (-2)","Card-to-canvas separation weak in dark theme; not measured (-4)"],"suggestions":["Full-width items table with min Item column (DESIGN §5: secondary data to row detail)","Measure header and action padding in Tauri WebView","Measure card vs canvas contrast; WCAG not measured"],"reasoning":"Baseline 90. Deductions -34. Visual-only. Cash-vs-paid line not scored. Same visual defects as light sales detail."}
```
- Stale-surface defects (Docs fixes, no source change):
  - `pages/unscored-routes.md` header still says 108 PNGs, items 375 = 50, dashboard dark = 76, "eight capture reviews" (wrong, unmarked as superseded).
  - `pages/customers.md` L9 and L61 still show 58 for the payment dialog (L44 correctly says 64).
  - `evidence/desktop-review-per-file.md` L32/L87/L91 and `desktop-review-summary.md` L56 still say earlier `true` kept.
  - `evidence/manifest.md` says 0 superseded menu-state originals; `scoring-corrections.md` §6 lists 2.
  - `README.md` and `recapture-review.md` say the logs recapture "may be blank": it is confirmed blank by SHA match.
  - `recapture-review.md` cites a `verdicts/recapture--<stem>.json` placeholder path, which is not a real file.
- Not run: no Tauri WebView, no alternate browser, no source or docs writes, no commits.

Remaining:
1. Docs: apply the stale-surface fixes above, including marking superseded values. Record dark sales detail as UNVERIFIED with the 56 proposal, or accept it.
2. Source owner: fix the 5 `tsc -b` errors in `src/barcodes/useLabelBatch.ts`, then rerun `tsc -b`, lint, and vitest.
3. Light sales detail-1 (58): its breakdown is not reproducible and it cites the withdrawn cash line. Needs the same visual-only recompute before acceptance.
4. Coverage gaps (must stay prominent):
   - Populated list rows absent in Obscura (sales, items, vendors, returns, day-close, formulas, inward, customer ledger). Suspect virtualization; WebView needed.
   - Native dialog placement and missing scrim (customer/vendor payment and edit dialogs). Suspect Obscura `showModal` rendering; source calls `showModal()`.
   - Font/icon clipping (top-nav at 375, key badges). Suspect engine.
   - WCAG contrast unmeasured everywhere.
   - 3 recovery states deferred: `first-launch`, `keystore-error`, `restore-recovery`.
   - 8 recaptures unscored; 1 is blank.
   - First viewport only; 3 stitched lower pairs (reports-sales, catalog-brands, backup) partially covered.
   - Role states, dialog-level archive/stock-adjust, and 375/768/dark breadth are subsets.
   - No Tauri WebView evidence for any finding.
5. Final Verifier acceptance: only after Docs fixes, typecheck green, and recaptures viewed or formally scoped out.

Reason: Artifact coverage is honest only where gaps are marked. Stale surfaces still contradict corrected values, so artifact acceptance fails. The typecheck gate is red on an untracked source file, so the broad suite is not green. Tests, lint, SQL and cargo pass on the current tree.

Status: DONE. Bounded re-review finished. Coverage is not complete, and nothing here claims it.

Verdict:
- Artifact/cleanup: ACCEPTED. Docs stale surfaces are corrected, the obsolete untracked file is archived and has no importers, and tsc, lint and tests are green on the current tree.
- Overall user coverage: INCOMPLETE. Not DONE.

Result:
- **Typecheck:** `pnpm exec tsc -b` run independently, rc=0, 0 errors. The earlier 5 errors were in the untracked `src/barcodes/useLabelBatch.ts`, now absent.
- **Lint:** `pnpm lint` run independently, rc=0, no reports.
- **Tests:** `pnpm test` run independently, 64 files passed, 562 tests passed, 0 failed.
- **Archive:** `.slim/cleanup-archive/useLabelBatch.ts.bak` exists. SHA-256 `e7531aa2…73cd73d5e` matches the value you supplied. `.gitignore` has the `.slim/cleanup-archive/` entry.
- **Callers of the moved file:** none. A grep for imports of `useLabelBatch` from the barcodes path returns nothing. `usePrintBatch.ts` imports `useLabelBatch` from `./seed`, which is a separate store and was already present.
- **Git state:** `src/barcodes/useLabelBatch.ts` is no longer in `git status`. Other WIP is unchanged: deleted files, `.ignore`, `docs/visual-consistency/`, `src/domain/vendors/VendorPaymentForm.tsx`.
- **Stale surfaces (all previously rejected):**
  - `pages/unscored-routes.md` now reads 123 PNGs and 99 capture verdicts, with items 375 = 62 and dashboard dark = 78 marked canonical. Historical values are labelled.
  - No stale `108 PNG`, items-375 `50`, or payment-dialog `58` rows remain in `pages/` or the evidence `.md` files.
  - `sales--detail-1--1280-light` is now UNVERIFIED with no verdict JSON. The 58 is labelled historical.
  - `README.md` and `recapture-review.md` mark `recapture--logs--1280-light--part-1-of-1.png` a confirmed blank. Its SHA-256 `4cae832e…` equals the blank vendor-edit original.
- **Counts:** 103 verdict JSON and 123 PNGs, unchanged.
- **Cargo, SQL and Rust tests:** not rerun. Reused from the prior pass. Backend unchanged, as stated in the handoff.

Evidence:
- Commands run this pass: `pnpm exec tsc -b`, `pnpm lint`, `pnpm test`, grep for `useLabelBatch` importers, grep for stale strings, `shasum -a 256` on the archive and the logs recapture.
- No source or docs writes. No commits. No runtime processes touched.

Remaining:
- Engine: Obscura-only evidence. Populated list rows, native dialog scrim/placement, and font/icon clipping are suspected engine artifacts, not confirmed. No Tauri WebView evidence.
- Recovery: 3 states deferred (`first-launch`, `keystore-error`, `restore-recovery`), not captured.
- Contrast: WCAG unmeasured everywhere.
- Page bottoms: 3 stitched lower pairs (reports-sales, catalog-brands, backup) only partially covered. First viewport otherwise.
- Subsets: role states, 375/768/dark breadth, and dialog-level archive and stock-adjust are not full matrices.
- Unscored supplemental: 8 recaptures. Lightly tracked, not essential duplicates, except the blank logs recapture, which is recorded as blank.
- Light sales detail-1: UNVERIFIED, withdrawn cash breakdown. Accepted as explicitly unscored.
- Tracked-key rotation: separate security item, not in this review.

Reason: The writer's stale-surface fixes and the archive move hold up against the current tree. Typecheck, lint and tests are green on the state I ran. Overall coverage stays INCOMPLETE because of the engine, recovery, contrast, page-bottom, subset and recapture gaps listed above.

@48@

Status: DONE. Proposed-verdict review finished. Write scope NONE; no browser, source, or docs writes.

Verdict: REJECTED as submitted. Three of the four proposals used the wrong baseline or double-counted, and the catalog part-2 verdict is invalid. The corrected set below is the recommended canonical set, pending Docs persistence and the final integrated check. Overall user coverage: INCOMPLETE.

Result:
- **Common rubric:** baseline 90 (canonical target and the DESIGN.md baseline used by every canonical verdict). `pass` only at 90 with no deduction. The proposals used baseline 100, so their 94 and 88 figures are not comparable.
- **Backup part-2 (page bottom):** 94/pass rejected. Page-bottom state is genuine: the Available targets card is fully visible. One deduction, path mid-token wrap (-6). Result 84, revise.
- **Catalog brands part-1 and part-2:** byte-identical (SHA-256 `5585d903…f70`). Part-2 is the top viewport again, not a bottom capture, so the part-2 verdict (64) is invalid as bottom coverage. Scored once as 72, revise. The 78 proposal and 64 verdict conflict with each other for the same pixels.
- **Unlocked customers:** 88 rejected as double-counted. The count pill reads 1 with no populated row in the capture. Rows exist in the DOM (runtime, per your report). The pixel gap is an Obscura render gap, not an app penalty. Deduction -6 for the unproven populated state. Result 84, revise.
- **Light sales detail (visual only):** 74 rejected as lenient. Same layout as the dark capture (56), so the same rubric applies. Result 60, revise. The cash line is not scored.
- **Canonical final JSON, by filename:**

`recapture--settings--backup--1280-light--part-2-of-2.json`
```json
{"score":84,"verdict":"revise","category_match":true,"differences":["Automatic (scheduled) target path breaks mid-token ('backu' / 'ps') in monospace value column (-6)"],"suggestions":["Break the path at separators or truncate with the full path in title; keep the full path reachable"],"reasoning":"Baseline 90 (DESIGN.md rubric). Page-bottom state genuine: Available targets card fully visible, no end clipping. One deduction (-6). Obscura render; WCAG unmeasured. Supersedes 94/pass proposal (baseline-100 rubric)."}
```

`recapture--settings--catalog--brands--1280-light--part-1-of-2.json`
```json
{"score":72,"verdict":"revise","category_match":true,"differences":["Count pill '2' on Locations overlaps 'Customer types' label (-6, provisional Obscura engine suspect)","Long brand names show mid-word gaps ('Birla Op…', 'Indi …Paints', 'Jens … Nicholson') (-4, provisional engine suspect)","Brands table ends near x≈1108 of ~1256 content width (-4, layout; unmeasured)","No visible active-tab indicator on 'Brands' (-4)"],"suggestions":["Give the count pill its own gap or min-width","Fix name column min-width or wrap; keep full name reachable","Set the Brands table to full content width","Add a clear active-tab indicator (DESIGN.md §6 states)"],"reasoning":"Baseline 90. This image is also the part-2 file (byte-identical); this is the top viewport only, not a bottom capture. Glyph spacing in Edit prefix/Deactivate not counted (engine). Supersedes 78 proposal and the invalid part-2 64."}
```

`recapture--unlocked-after-pin--customers--1280-light.json`
```json
{"score":84,"verdict":"revise","category_match":true,"differences":["Count pill reads 1 with 'Customers 1' summary, but no populated row visible below the search (-6; Obscura render gap, no app-bug penalty)"],"suggestions":["Confirm populated row in WebView capture","Confirm count-0 path uses shared EmptyState"],"reasoning":"Baseline 90. Post-unlock shell valid. F6 badge clipping and placeholder alignment attributed to Obscura, not deducted. Supersedes 88 proposal (double-counted -12)."}
```

`sales--detail-1--1280-light.json`
```json
{"score":60,"verdict":"revise","category_match":true,"differences":["Item name wraps across five lines; items table spans ~257px of ~540px card (-20; layout, cause provisional Obscura table sizing)","Print icon clipped at left edge of its button (-4, provisional)","Header 'New sale' label gap and Ctrl+N badge crowding (-4, provisional engine)","'Return items' label tight to right button edge (-2)"],"suggestions":["Give Item column min-width; let the items table span the card width","Measure header and action padding in WebView"],"reasoning":"Baseline 90, same rubric as sales--detail-1--1280-dark (56) minus its card-separation term (light theme). Visual only; cash-vs-paid line not scored. Supersedes 74 proposal and withdrawn UNVERIFIED state."}
```

- **Duplicate:** `recapture--settings--catalog--brands--1280-light--part-2-of-2.json` (64): remove, or keep only as a pointer to part-1.

Evidence:
- Four images read: backup part-2 (page bottom, path wrap); catalog brands part-1 (count pill overlap, name gaps, table width); unlocked customers (empty list under count 1); sales detail light (items collapse, Print icon clip, header label).
- SHA-256 checks: catalog brands part-1 and part-2 both `5585d903…f70`; backup part-2 `5226b6e3…`; unlocked `78a4fb3b…`; sales detail light `398224afc…`.
- Canonical files checked: `verdicts/` has 103 JSON. Current dark sales detail canonical is 56 valid. `sales--detail-1--1280-light` has no JSON (UNVERIFIED).
- Contrast: `evidence/contrast-audit.md` reports a static audit with 6 light and 3 dark FAILs (token-level, runtime unverified). I did not rerun the calculator.
- Runtime DOM and modal facts were supplied by General. I did not re-run them.

Count impact (if all changes are persisted):
- Verdict JSON: 103 → 106 (+4 new: sales light, backup p2, brands p1, unlocked; −1: brands p2 duplicate).
- Normal originals: 94 = 92 scored (62 + 19 + 3 + 8) + 2 superseded (vendor edit, formulas new) + 0 UNVERIFIED.
- Recaptures: 15 = 9 scored valid + 1 duplicate (brands p2) + 5 unscored (logs p1 blank, reports-sales p1, cart-line, more-menu, backup p1).
- Pass count: 0. No new pass anywhere.
- PNG count: 123, unchanged.

Remaining:
- Engine: populated list rows (Obscura render gap, confirmed by runtime DOM, app not validated natively); native modal visual (Obscura static backdrop vs `showModal()` source). No engine penalty counted as an app bug.
- Contrast: static token audit only; runtime WCAG unmeasured.
- Recovery: 3 states deferred (`first-launch`, `keystore-error`, `restore-recovery`).
- Page bottoms: backup now genuine; reports-sales part-2 canonical; catalog brands bottom not captured (part-2 is a duplicate).
- Subsets: role states, 375/768/dark breadth, dialog-level archive and stock-adjust.
- Unscored supplemental: 5 recaptures (one blank).
- Tracked-key rotation: separate security item, not in this review.
- Final integrated verification: after Frontend dev fixtures and Docs persistence.

Reason: The proposals applied an unshared baseline and double-counted deductions. The brands part-2 verdict was scored from a duplicate of the top viewport. Scoring each image once on baseline 90 gives a consistent, auditable set. No pass result is supported. Overall coverage stays INCOMPLETE.

@55@
