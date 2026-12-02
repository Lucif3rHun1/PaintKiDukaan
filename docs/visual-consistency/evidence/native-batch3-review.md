# Native batch 3 — review

Status: **Designer review persisted (Reviewer Designer `ses_dd534ec72ffeGgleTTVgNzB8iT`, user-supplied provenance); Verifier acceptance pending.**

Scope: visual judgments of 1280x800 dark (and two light) native captures. Not WCAG certification. Not product acceptance. Native package fidelity is not an overall product or security pass.

## Counts

| Item | Value |
|---|---|
| Manifest rows (`native-tauri/NATIVE-BATCH3-MANIFEST.md`) | 25 |
| PNG on disk | 23 (`native-batch3-sales-list-1280-dark` absent; `native-batch3-settings-shopinfo` never written) |
| Eligible scored | 18 |
| Excluded | 5 (wrong target or redundant) |
| Eligible verdicts | 13 pass, 5 revise, 0 fail |

Under-90 (all have action plans in `../pages/native-batch3-plans.md`): stock-report 86, customers-light 86, reports-top 82, customer-detail 88, sales-new 86.

## Corrections in this pass

- **Returns-list corrected 88 revise -> 90 pass** (`native-batch3-returns-list-1280-dark`). Earlier clipping finding withdrawn after reading the PNG: REFUNDED is reached through a deliberate, contained horizontal scroll. No trapped overflow. The same correction applies to batch 2 (`native-batch2-returns-list-1280-dark.json`, now 90 pass). The earlier min-width fix is withdrawn.
- **Bell claim withdrawn.** The bell icon measured at ratio 20.34 (not faint). Removed from `native-verdicts/audit-items-list-light-1280.json`, `pages/native-plans.md` (G-shared-header-icons) and `pages/dashboard.md`. No global bell palette change.
- Lock-icon claim kept and measured (see below).

## Lock-icon measurement (raw PNG pixels)

Method: PIL 12.2.0, read-only. Crop x 1225–1270, y 40–80 of each light PNG. Darkest pixel = RGB 248,250,252. Background sample (1200,20) = RGB 255,255,255. WCAG relative luminance formula, contrast = (L_bg + 0.05) / (L_icon + 0.05) = 1.05. Compared against a 3:1 non-text threshold only. Reproduced on `audit-dashboard-light-1280.png`, `audit-items-list-light-1280.png`, `native-batch3-customers-light-1280.png`. The live computed CSS colour is **not measured**; the raw-pixel contrast is. Source: `src/shell/AppShell.tsx` lines 253 and 275 (both `aria-label="Lock app"`; ghost icon button). The second site is not analysed; treat both as candidates.

## Data findings (not scores)

- **F-34** (MEDIUM, operational): Health layout shows overall healthy and ops 0, hardcoded in source (`docs/security-audit/evidence/master-health-diagnostics.md`, source-confirmed). Layout capture does not prove health.
- **F1** (literal quotes in shop name/phone/address): not assessed by batch 3 captures; see `../pages/native-plans.md` data finding.
- **Health/Logs** claims: Logs shows 303 entries and 0 errors; no claim that entries are redacted.

## Not covered by batch 3

- Day Close detail / prior-day close (only the empty list is covered). Native Verifier `ses_dd4805fa0ffevlRYCwLhizc4l5` (GUI owner, 3C) is targeting Day Close detail and Sale menu/EDIT; 3C is not counted or scored until Reviewer.
- Sale EDIT.
- Full light-theme matrix.
- Lock screen, PIN, duress, PDE: not tested (out of lane).
- Live computed colour of header icons.
- Stock-report source located: `src/pos/salesReport/StockReport.tsx` (TopItemsCard, grid line 88). Clipping cause is a hypothesis; bounds not measured.

## Checks run in this pass

- Verdict JSON: 18 files parsed. Each has exactly the keys `score`, `verdict`, `category_match`, `differences`, `suggestions`, `reasoning`. Score >= 90 iff verdict `pass`. Result: 13 pass, 5 revise, no schema errors.
- Eligible names: all 18 PNG exist; excluded 5 exist.
- Raw SHA-256 and dimensions: computed from PNG bytes; all 1280x800.
- Verifier validation (schema, links, hashes, coverage): **pending** (`ses_dd6e51994ffedY3UkCiRxPX3pO`). Not run by this writer.

## Remaining

- Verifier acceptance of this package.
- Under-90 fixes: none implemented (no source change in this lane).
- Stock-report bounds measurement (hypothesis check); customers-light lock icon SVG inheritance.
