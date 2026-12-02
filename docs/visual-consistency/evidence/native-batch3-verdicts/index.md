# Native batch 3 — eligible and excluded index

Status: **Designer review of batch 3 (23 PNG).** Reviewer: Designer `ses_dd534ec72ffeGgleTTVgNzB8iT` (user-supplied provenance). Raw export not copied (sensitive history); sanitized JSON and metadata are the record.

Baseline 90. Scores are visual judgments; the PNG-pixel lock-icon ratio is the only measured value (see `../../pages/native-batch3-plans.md`).

## Counts (computed from this index and the 18 JSON files)

| Class | Count |
|---|---|
| Manifest rows (`native-tauri/NATIVE-BATCH3-MANIFEST.md`) | 25 |
| PNG on disk (`native-batch3-*.png`) | 23 |
| Manifest rows with no PNG (not scored) | 2: `native-batch3-sales-list-1280-dark` (temporary, absent); `native-batch3-settings-shopinfo` (never written) |
| Eligible (scored) | **18** |
| Excluded (wrong target or redundant surface) | 5 |
| Eligible verdicts: pass / revise / fail | **13 / 5 / 0** |

Batch-3 PNG are 1280x800 (header). Window position is not measured from PNG headers.

The returns capture was corrected from 88 revise to 90 pass (contained scroll reaches REFUNDED; no trapped overflow). Verified by reading the PNG.

## Eligible and excluded rows

| # | Screenshot (native-tauri) | Class | Actual route / state | Theme | Dimensions (PNG header) | SHA-256 | Verdict JSON | Reason |
|---|---|---|---|---|---|---|---|---|
| 1 | `native-batch3-dayclose-list-1280-dark.png` | ELIGIBLE: 90 pass | Day Close list, empty banner and CTA | dark | 1280x800 | `33344c4a051b622fa81092d5e11b5c0cca660dfa772d7c395037b3f550328619` | `native-batch3-dayclose-list-1280-dark.json` | Day Close detail not reached; UNVERIFIED. |
| 2 | `native-batch3-formula-new-2-1280-dark.png` | ELIGIBLE: 90 pass | New formula form (required id/name/retail price) | dark | 1280x800 | `cf5effe97d867753f43b28309671575d421a8d1f4cf79727e3efbdca2ac3757b` | `native-batch3-formula-new-2-1280-dark.json` | Price value save mismatch (F-B1) is a functional finding, not scored here. |
| 3 | `native-batch3-stock-report-1280-dark.png` | ELIGIBLE: 86 revise | Stock report, group side panel | dark | 1280x800 | `86688a16c2e3fe83a48e2d1b9e482b2d99aab9898a9b9bdf8f4b0b934d7bf794` | `native-batch3-stock-report-1280-dark.json` | Values 24 pcs before later return. |
| 4 | `native-batch3-customers-light-1280.png` | ELIGIBLE: 86 revise | Customers list, light theme | dark | 1280x800 | `82700b05c2318ec049d6f0b6f52759cb2d52d3cc357f95fc3854df65b493bc5b` | `native-batch3-customers-light-1280.json` | Light theme file; not a dark-theme capture. |
| 5 | `native-batch3-logs-1280-dark.png` | ELIGIBLE: 90 pass | Logs, 303 entries, 0 errors | dark | 1280x800 | `59b63067c8935f79713893465c32472219bfc83b34e8790f5908ab63a06bd312` | `native-batch3-logs-1280-dark.json` | Redaction not assessed. |
| 6 | `native-batch3-reports-top-1280-dark.png` | ELIGIBLE: 82 revise | Sales report, top of page | dark | 1280x800 | `048fb7406c43ae3cd652b6fee089b246b53ace8e03537b617030c92a53946d70` | `native-batch3-reports-top-1280-dark.json` | Report is Sales report top, not bottom. |
| 7 | `native-batch3-customer-detail-1280-dark.png` | ELIGIBLE: 88 revise | Customer detail, KPI cards | dark | 1280x800 | `f855a65e347123dd0f24d5c9dd4fb2ec5f9f3a7c0b75475bf5239877ff2b6b32` | `native-batch3-customer-detail-1280-dark.json` | Same finding as batch-1 customer-detail; plan once in native-plans G-customer-detail. |
| 8 | `native-batch3-sales-detail-1280-dark.png` | ELIGIBLE: 90 pass | Sale detail INV001, before return | dark | 1280x800 | `a1ea166f79a986fad708d0ba13761c20a742eaefec4cbed510b1e7a4d19c162b` | `native-batch3-sales-detail-1280-dark.json` | Pre-return state. |
| 9 | `native-batch3-formulas-list-1280-dark.png` | ELIGIBLE: 90 pass | Formulas list, empty | dark | 1280x800 | `ff1d11a554bdb388e47fc2ce8ab461cb81e90d22f9cedc49bc0802810adb43a4` | `native-batch3-formulas-list-1280-dark.json` | Empty-state icon and copy CTA coherent. |
| 10 | `native-batch3-appearance-restored-system-1280-dark.png` | ELIGIBLE: 90 pass | Settings > Appearance, System selected | dark | 1280x800 | `d16c88d6a862bace13d6043280b5fb5cf8972b26c59e19aa7dc2d3de5e0ed274` | `native-batch3-appearance-restored-system-1280-dark.json` | Appearance System option selected; duplicate heading is legitimate. |
| 11 | `native-batch3-outstanding-report-1280-dark.png` | ELIGIBLE: 90 pass | Reports > Outstanding | dark | 1280x800 | `ce55a3addc415cc811ca97e85d8da21b8026d05969b94fafeb14e2e453619c88` | `native-batch3-outstanding-report-1280-dark.json` | Canonical third Reports tab; no fourth tab claimed. |
| 12 | `native-batch3-customer-edit-1280-dark.png` | ELIGIBLE: 90 pass | Customer edit modal | dark | 1280x800 | `952d6b74394a504ad7806173c05671f517da4efb5ea264bf6a30d2a3835c289f` | `native-batch3-customer-edit-1280-dark.json` | Save not performed. |
| 13 | `native-batch3-barcodes-1280-dark.png` | ELIGIBLE: 90 pass | Barcode labels, empty compose | dark | 1280x800 | `b05e88906f86579bf4d9f98865a9cdd24b16bd830fa42a8185a08af16a47558a` | `native-batch3-barcodes-1280-dark.json` | No print run. |
| 14 | `native-batch3-vendors-list-1280-dark.png` | ELIGIBLE: 90 pass | Vendors list, payable ₹6,000.00 | dark | 1280x800 | `4da56cabeba35870a529a6c672cb5b8ddf82c58a047918af98ef12863372ec75` | `native-batch3-vendors-list-1280-dark.json` | Payable ₹6,000.00 shown coherently. |
| 15 | `native-batch3-vendor-detail-1280-dark.png` | ELIGIBLE: 90 pass | Vendor detail, PINV0001 | dark | 1280x800 | `490ddaeb9f21df7814e18e907c26f8b8213063499375ed6dfd3a6f4b73691490` | `native-batch3-vendor-detail-1280-dark.json` | Supplier PINV0001 due ₹6,000.00 in warning tone is intentional. |
| 16 | `native-batch3-sales-new-1280-dark.png` | ELIGIBLE: 86 revise | New sale, empty cart | dark | 1280x800 | `13f51ee52f43bf100e40c6b54858c12d5a08138ec4c474d2a58bcb1a93f69e49` | `native-batch3-sales-new-1280-dark.json` | Source: src/pos/sales/PaymentStrip.tsx:38 ("Fully paid" when balance is 0). |
| 17 | `native-batch3-health-1280-dark.png` | ELIGIBLE: 90 pass | Health, layout only | dark | 1280x800 | `9d596e0dc2a344df53e5e6db52a81cf53527d1cc79118e9e7e1080ee4a72373d` | `native-batch3-health-1280-dark.json` | F-34 is a data/operational finding; not a visual score input. |
| 18 | `native-batch3-returns-list-1280-dark.png` | ELIGIBLE: 90 pass | Returns list, empty | dark | 1280x800 | `cdf25102d587b4f97ae22773cd1cf68d378b0d6b5188645bce08c3ed10fb9083` | `native-batch3-returns-list-1280-dark.json` | Empty list and contained scroll coherent. Replaces earlier 88 revise. |
| 19 | `native-batch3-returns-new-1280-dark.png` | EXCLUDED: wrong target / redundant | not scored | dark | 1280x800 | `dfc48b866a9cdc36ed8c8bca0372d88485c3a6fd10ec46b2241b4793631571a0` | not scored | actual Returns LIST with sidebar; not the New form |
| 20 | `native-batch3-reports-bottom-1280-dark.png` | EXCLUDED: wrong target / redundant | not scored | dark | 1280x800 | `048fb7406c43ae3cd652b6fee089b246b53ace8e03537b617030c92a53946d70` | not scored | actual Sales Report TOP; not bottom |
| 21 | `native-batch3-formula-new-1280-dark.png` | EXCLUDED: wrong target / redundant | not scored | dark | 1280x800 | `138bf11fe3131cffe4277cb96599192c5adc35c46816d0ae0fd8439cf0cbb880` | not scored | actual Formulas LIST; not New form |
| 22 | `native-batch3-sales-detail-menu-1280-dark.png` | EXCLUDED: wrong target / redundant | not scored | dark | 1280x800 | `6f91be7116b4c313a60f8f24b22d59b096dff0c64b3a512c2751b67deb3ffe89` | not scored | actual sale detail with ⋯ focused; menu NOT open |
| 23 | `native-batch3-sidebar-scrolled-1280-dark.png` | EXCLUDED: wrong target / redundant | not scored | dark | 1280x800 | `3e5f175f90ef3ecbdd317cd1c905631703b99e867ec742dade92edfafcc02621` | not scored | same Day Close LIST sidebar-scrolled; redundant surface |

SHA-256 values are full digests from PNG bytes. Same-bytes claims are not made unless the hash matches.

## Not in batch 3

- Day Close detail / prior-day close: not captured (UNVERIFIED).
- Sale EDIT: not captured.
- Light-theme repeats beyond the listed light captures: not captured.
