# Native (Tauri WebView) first batch — verdicts index

Status: **PROVISIONAL native visual review; ACCEPTED as an artifact package only (bounded scope). Not product approval; not a full native review.** Producer: Designer `ses_dd534ec72ffeGgleTTVgNzB8iT` (original report, corrections, and the cross-batch errata). Verifier acceptance: `ses_dd6e51994ffedY3UkCiRxPX3pO`. Baseline 90; visual judgments; **not WCAG measurements**. Raw reports: `../reports/`.

**Current first-batch counts: 9 pass, 11 revise, 0 fail** (20 files). History: 4 pass / 16 revise (original), then 6 pass / 14 revise (corrections of 2026-11-30), then 9 / 11 (cross-batch errata). Each step is in `SCORING-CORRECTIONS.md`.

Metadata rule: theme is from the filename (`-light-` / `-dark-`). Viewport is from each PNG header: **2 at 1024×800** (`audit-items-list-dark-1024`, `audit-settings-appearance-dark-1024`), **18 at 1280×800**. Score and verdict are from the JSON. This index is regenerated from those sources.

Window bounds: desktop native minimum 1024 px. 375 native acceptance is N/A. Screenshots are referenced under `evidence/native-tauri/`; none copied or rewritten.

Separate from this set: batch 2 (`../native-batch2-verdicts/`, 28 eligible scored), the 106 canonical Obscura capture verdicts, and the 24 security-fixture verdicts. Photos are not unique pages or routes; the combined total is in `../native-review.md`.

| JSON (this folder) | Screenshot (reference) | Route / state | Theme | Viewport | Score | Verdict | Plan status |
|---|---|---|---|---|---|---|---|
| `audit-catalog-brands-bottom-dark-1280.json` | `evidence/native-tauri/audit-catalog-brands-bottom-dark-1280.png` | Settings > Catalog lists > Brands, scrolled bottom | dark | 1280x800 | 90 | pass | resolved (no active plan; history G-catalog-brands) |
| `audit-catalog-brands-top-dark-1280.json` | `evidence/native-tauri/audit-catalog-brands-top-dark-1280.png` | Settings > Catalog lists > Brands, top | dark | 1280x800 | 90 | pass | resolved (no active plan; history G-catalog-brands) |
| `audit-items-list-dark-1024.json` | `evidence/native-tauri/audit-items-list-dark-1024.png` | Items list | dark | 1024x800 | 90 | pass | resolved (no active plan; history G-items-list) |
| `audit-focus-ring-tab-vendor-dark-1280.json` | `evidence/native-tauri/audit-focus-ring-tab-vendor-dark-1280.png` | Vendors > New vendor modal, Tab focus on Phone | dark | 1280x800 | 89 | revise | G-vendor-form-dialog |
| `audit-settings-appearance-dark-1280.json` | `evidence/native-tauri/audit-settings-appearance-dark-1280.png` | Settings > Appearance | dark | 1280x800 | 87 | revise | G-settings-appearance |
| `audit-sales-cart-dark-1280.json` | `evidence/native-tauri/audit-sales-cart-dark-1280.png` | Sales > New Bill, 1 cart line | dark | 1280x800 | 78 | revise | G-sales-cart |
| `audit-vendor-detail-dark-1280.json` | `evidence/native-tauri/audit-vendor-detail-dark-1280.png` | Vendor detail | dark | 1280x800 | 90 | pass | pass (no plan) |
| `audit-item-form-scrolled-bottomsave-dark-1280.json` | `evidence/native-tauri/audit-item-form-scrolled-bottomsave-dark-1280.png` | Items > New item, scrolled | dark | 1280x800 | 80 | revise | G-item-form |
| `audit-settings-appearance-dark-1024.json` | `evidence/native-tauri/audit-settings-appearance-dark-1024.png` | Settings > Appearance | dark | 1024x800 | 88 | revise | G-settings-appearance |
| `audit-sales-search-dark-1280.json` | `evidence/native-tauri/audit-sales-search-dark-1280.png` | Sales > search "Test Emul" | dark | 1280x800 | 86 | revise | G-sales-cart |
| `audit-settings-shopinfo-dark-1280.json` | `evidence/native-tauri/audit-settings-shopinfo-dark-1280.png` | Settings > Shop info | dark | 1280x800 | 90 | pass | pass (no plan) |
| `audit-customers-list-populated-dark-1280.json` | `evidence/native-tauri/audit-customers-list-populated-dark-1280.png` | Customers, 1 row | dark | 1280x800 | 90 | pass | pass (no plan) |
| `audit-sales-list-populated-dark-1280.json` | `evidence/native-tauri/audit-sales-list-populated-dark-1280.png` | Sales list, 1 row | dark | 1280x800 | 88 | revise | G-sales-list (same surface as batch-2 sales-list; planned once) |
| `audit-items-list-light-1280.json` | `evidence/native-tauri/audit-items-list-light-1280.png` | Items list | light | 1280x800 | 86 | revise | G-shared-header-icons |
| `audit-item-form-filled-dark-1280.json` | `evidence/native-tauri/audit-item-form-filled-dark-1280.png` | Items > New item, filled | dark | 1280x800 | 80 | revise | G-item-form |
| `audit-dashboard-light-1280.json` | `evidence/native-tauri/audit-dashboard-light-1280.png` | Dashboard | light | 1280x800 | 86 | revise | G-shared-header-icons |
| `audit-unlock-customers-dark-1280.json` | `evidence/native-tauri/audit-unlock-customers-dark-1280.png` | Customers, empty state | dark | 1280x800 | 90 | pass | pass (no plan) |
| `audit-item-saved-detail-dark-1280.json` | `evidence/native-tauri/audit-item-saved-detail-dark-1280.png` | Item detail | dark | 1280x800 | 90 | pass | pass (no plan) |
| `audit-customer-detail-dark-1280.json` | `evidence/native-tauri/audit-customer-detail-dark-1280.png` | Customer detail | dark | 1280x800 | 88 | revise | G-customer-detail |
| `audit-customer-payment-dialog-dark-1280.json` | `evidence/native-tauri/audit-customer-payment-dialog-dark-1280.png` | Customer > Record payment modal | dark | 1280x800 | 90 | pass | pass (no plan) |
