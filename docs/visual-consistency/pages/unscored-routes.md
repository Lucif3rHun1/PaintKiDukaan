# Routes, tabs, dialogs and states — coverage INVENTORY (scored, historical, pending)

## 0. Current status (read first)

- **Current scored total: native (Tauri WebView) 82 verdicts = 59 pass, 23 revise, 0 fail.** Source: `../evidence/native-review.md`. These are verdict and PNG counts, not unique pages. Several frames show the same surface.
- **Historical, Obscura era:** 123 captures in `../evidence/captures/` plus 4 root-level evidence captures; 106 canonical verdict JSON in `../evidence/verdicts/`. These are provisional, superseded where native evidence overlaps, and are NOT re-scored or re-combined here. Old counts stay in `../evidence/manifest.md` as old scope.
- **Security phase fixtures:** 24 verdicts, 8 pass and 16 revise (`../evidence/security-fixture-verdicts/index.md`). DEV-only inert components at `#/__security/*`. Not live auth or recovery flows and not crypto proof.
- **Wizard step fixtures:** 24 PNG (12 top/bottom pairs) in `../evidence/runtime-measurements/wizard-step-fixtures/`, Designer FINAL review: **16 pass, 8 revise, 0 fail** (`../evidence/security-wizard-verdicts/`). Pure DEV widget coverage, not live flows. Not counted in native 82 or the old 24 security fixtures.
- **Native batch 3D (orphan frames `native-batch3d-*`, 6):** UNREVIEWED and UNSCORED; not counted. Superseded for coverage by Native FINAL.
- **Native FINAL (14 frames):** scored 7 pass, 7 revise (Designer FINAL; `../evidence/native-final-verdicts/`). Plans: `native-final-plans.md`. Read-only views and guards; live flows still UNVERIFIED.
- The earlier Keychain stall is historical and resolved. Native unlocked captures show it is not a current block.
- Live security flows (unlock, recovery, PDE activation, first-launch transition) remain **UNVERIFIED**. No destructive test has been run by request.
- Under-90 plans: 23 native entries, each planned in `pages/native-*.md`.

## 1. Route shape (hash routes, canonical)

| Family | Routes | Notes |
|---|---|---|
| Dashboard | `#/` | Business and Inventory are local state tabs on this route, not routes. |
| Sales | `#/sales` (list), `#/sales/new`, `#/sales/edit/:id`, `#/sales/:id` (detail) | Kind filter is a query parameter, not separate tabs. Edit is for FBill (status `fbill`) only. |
| Sales returns | `#/sales/return` (list, query `from`, `to`, `q`), `#/sales/return/new`, `#/sales/return/:id` (numeric id) | |
| Inward | `#/inward` (list, query `from`, `to`, `q`), `#/inward/new`, `#/inward/:id` (numeric id) | |
| Items | `#/items` (list), `#/items/new`, `#/items/:id`, `#/items/:id/edit` | Role behavior in section 4. |
| Customers | `#/customers` (list), `#/customers/:id` (detail) | Create, edit, payment are in-page dialogs (section 3). |
| Vendors | `#/vendors` (list), `#/vendors/:id` (detail) | Create, edit, payment are in-page dialogs (section 3). |
| Formulas | `#/formulas`, `#/formulas/new`, `#/formulas/:id` | |
| Reports | `#/reports/sales` (query `from`, `to`), `#/reports/inventory` (query `q`, `stock`, `sort`, `dir`), `#/reports/customers` (query `q`) | Owner only. The Customers tab label is "Outstanding". |
| Day close | `#/day-close` (list); `#/day-close/new` (optional `?date=YYYY-MM-DD`); `#/day-close/<day>` (detail keyed by day) | Canonical per `src/lib/routes.ts:18–20`. |
| Barcodes | `#/barcodes` | |
| Health | `#/health` | `#/settings/system/master-health` redirects here. |
| Logs | `#/logs` | |
| Settings | 11 pages (section 2) | |
| Legacy redirects | `#/pos/inward` → `#/inward`; `#/pos/reports` and `#/sales-report` → `#/reports/sales`; `#/pos/dayclose` and `#/pos/day-close` → `#/day-close`; `#/items/barcodes` → `#/barcodes` (`src/shell/routing.ts`) | Redirect targets only. Capture the target. |

Held bills: **unsupported in this build** (no Hold action in `src/pos/sales`; no `src/pos/heldBills/`). Not a missing route.

## 1a. Coverage status by family (current)

| Family | Native scored (current) | Gap now |
|---|---|---|
| Dashboard | Business tab: `native-batch2-dash-business-1280-dark`; light `audit-dashboard-light-1280` (86) | Inventory tab: Obscura-only (historical, valid score, not native). |
| Sales list / new / detail | list `audit-sales-list-populated-dark-1280` (88), new `native-batch3-sales-new-1280-dark` (86), detail `native-batch3-sales-detail-1280-dark` (90), returned state and ⋯ menu `native-batch3c-*` (90) | FBill edit: Native FINAL frames 04 (88) and 05 (80), persisted. Normal Sale EDIT is absent by design (fbill only; source `SaleDetailPage.tsx` 134–139; `edit.rs` 87–93). Not a returned-bill bug. |
| Sales returns | list `native-batch3-returns-list-1280-dark` (90); new/bill/qty/saved states `native-batch3b-*` (90) | — |
| Inward | list `native-batch2-inward-list-1280-dark`; new form `native-batch2-inward-new-1280-dark-form` (87) | Inward detail: Obscura-only (historical). |
| Items | list `audit-items-list-dark-1024` (90), light 1280 (86); form `audit-item-form-*` (80); saved detail `audit-item-saved-detail-dark-1280` (90) | Item edit: Obscura-only. Archive and stock-adjust dialogs: pending (read-only native view, no submit). |
| Customers | list `audit-customers-list-populated-dark-1280` (90); detail `audit-customer-detail-dark-1280` (88); payment dialog `audit-customer-payment-dialog-dark-1280` (90); edit dialog `native-batch3-customer-edit-1280-dark` (90) | Customer create / more-actions: Obscura-only (historical). |
| Vendors | list `native-batch3-vendors-list-1280-dark` (90); detail `native-batch3-vendor-detail-1280-dark` (90); focus-ring `audit-focus-ring-tab-vendor-dark-1280` (89) | Vendor CREATE: native 89 (same NewVendorDialog as focus-ring frame). Vendor EDIT and PAY: historical Obscura-only, NOT native. |
| Formulas | list `native-batch3-formulas-list-1280-dark` (90); new `native-batch3-formula-new-2-1280-dark` (90); detail `native-batch3b-formula-detail-saved-1280-dark` (90) | Price value saved ₹0.00 vs ₹2500 (data finding F-B1, unscored; see `evidence/native-batch3b-review.md`). |
| Reports | Sales tab `native-batch2-reports-sales-1280-dark-tab` (82); Stock tab `native-batch2-reports-stock-1280-dark-tab` (86); Outstanding `native-batch3-outstanding-report-1280-dark` (90) | Route `#/reports/customers` is the "Outstanding" tab. Cross-product role matrix is optional, not mandatory, UNVERIFIED. |
| Day close | list `native-batch3-dayclose-list-1280-dark` (90); form `native-batch3c-dayclose-form-1280-dark` (90); confirm gate `native-batch3c-dayclose-confirm-gate-1280-dark` (90); after close `native-batch3c-dayclose-after-close-1280-dark` (88) | Prior-day detail beyond these frames: not claimed. |
| Barcodes | `native-batch3-barcodes-1280-dark` (90); `native-batch3b-barcode-*` (90) | — |
| Health | `native-batch3-health-1280-dark` (90), layout only | Health "overall healthy" is hardcoded in source (F-34); not a health proof. |
| Logs | `native-batch3-logs-1280-dark` (90) | Redaction not assessed. |
| Settings | all 11 pages have at least one native scored capture (section 2) | Scored is not functional; live flows listed in section 5. |

## 2. Settings pages (11)

1. `#/settings/shop/shop-info` — native `native-batch2-settings-shopinfo-1280-dark`
2. `#/settings/catalog/catalog` (tabs `?tab=`: `brands`, `categories`, `units`, `locations`, `customer-types`) — native batch 2 tabs and `audit-catalog-brands-*`
3. `#/settings/printing/printers` — native `native-batch2-settings-printers-1280-dark`
4. `#/settings/printing/scanner` — native `native-batch2-settings-scanner-1280-dark`
5. `#/settings/team/users` — native `native-batch2-settings-users-1280-dark`
6. `#/settings/team/devices` — native `native-batch2-settings-devices-1280-dark`
7. `#/settings/system/backup` — native `native-batch2-settings-backup-1280-dark`
8. `#/settings/system/security` — native `native-batch2-settings-security-1280-dark` (visual 87; F-33 is a security finding, not this score)
9. `#/settings/system/owner-security` — native `native-batch2-settings-ownerpin-1280-dark` (valid; source and styles unchanged since)
10. `#/settings/system/theme` — native `audit-settings-appearance-dark-*` and `native-batch3-appearance-restored-system-1280-dark`
11. `#/settings/system/updates` — native `native-batch2-settings-updates-1280-dark`

Redirects (capture the target only): `currency` → `shop/shop-info`; `hardware` → `printing/printers`; `customer-types` and `locations` → `catalog?tab=`; `master-health` → `#/health`.

## 3. Dialogs and in-page interactions (not routes)

- Customers: create, edit, payment. Native: payment and edit scored (section 1a). Create/more-actions: Obscura-only.
- Vendors: create, edit, payment. Vendor CREATE: native scored 89 (`audit-focus-ring-tab-vendor-dark-1280`, same NewVendorDialog). Vendor EDIT and PAY: historical Obscura-only, NOT native-scored.
- Items: create, edit, archive, stock adjust. Archive and stock adjust are captured in Native FINAL (read-only, no submit; frames 07 and 08). Scores persisted: frame 07 90, frame 08 84 (`../evidence/native-final-verdicts/index.md`).
- FBill edit and two item dialogs, plus five read-only PDE views: native final set, pending.
- Held bills: unsupported (section 1).

A dialog's page capture does not cover the dialog. Each dialog needs its own frame.

## 4. Role-specific states

- Items: owner (costs, archive, stock adjust); cashier (no create or edit); stocker (no price fields).
- Reports: owner only.
- Sales, returns, inward: role visibility per `docs/VISUAL_QA_MATRIX.md`; confirm in the capture.
- The role × route matrix is optional, not mandatory. Not claimed as complete.

## 5. Security phases and wizard steps

Phase list in `src/App.tsx`: `loading`, `first-launch`, `locked`, `unlocked`, `restore-recovery`, `keystore-error`. No `user-management` phase.

**Security phase fixtures (24 verdicts, DEV-only, 6 per phase):**

| Phase | Fixture verdicts | Result |
|---|---|---|
| first-launch | 6 (step 1 only, per fixture set) | 4 pass, 2 revise |
| locked | 6 | 0 pass, 6 revise |
| restore-recovery | 6 | 4 pass, 2 revise |
| keystore-error | 6 | 0 pass, 6 revise |

Total 8 pass, 16 revise. These are components rendered with inert fixtures, not live flows.

**Wizard step fixtures (scored 16 pass, 8 revise, Designer FINAL;

- First launch: step 2 SHOP, step 3 PIN, step 4 Recovery, step 5 Inventory. Empty and filled states per step, top and bottom.
- Restore from backup: step 1 file, step 2 passphrase, step 3 confirm.
- Reachable through the existing Get Started button, then Restore from Backup, then a manual dummy file path (no Browse). Continue is client-only and stops before Submit.
- Captured by General `ses_dd3649402ffeng03MZj2vClDJi`. Reviewed by Designer `ses_dd534ec72ffeGgleTTVgNzB8iT` (FINAL, scores in `../evidence/security-wizard-verdicts/`). Plans: `security-wizard-plans.md`.

**Phase 6, Emergency (PDE):** the PDE setup wizard is shared with Settings setup. Native read-only views are pending (five). Moving through Next is a pure trigger. The final "Set Up Fake Shop" step calls `provisionDecoyDb` (line 158 as reported, not re-read here). **Never click it.**

**Not covered:** live unlock, recovery, PDE activation, and first-launch transition are **UNVERIFIED**. Not tested, destructive by request. The 15 preliminary native frames (`native-tauri/` lock, first-launch, wizard, modal, empty-state) are UNSCORED history, not live security flows and not a final crypto proof.

## 6. Development showcase

`#/__showcase` is mounted in `src/main.tsx` outside normal routing. DEV only. Its provisional captures (74, 72, 76) are in `../evidence/`.

## 7. Coverage boundaries

This file separates four things. Do not read any one as the others.

- **Scored view coverage:** a captured frame with a verdict. Current native total in section 0.
- **Functional/live coverage:** the app behaves correctly under real data and real flows. Not claimed by any frame here.
- **Tab and query coverage:** Dashboard tabs, Catalog `?tab=`, Reports query filters, Sales kind filter. Partial.
- **State coverage:** loading, empty, error, populated, role-hidden. Partial and listed per family in section 1a.

Exhaustive combinations (route × tab × dialog × role × state × viewport × theme) are **not** claimed and not planned as a full set.

## 8. Requirements before any new score

1. A reproducible capture: native frames in the Tauri window with disposable local data; record the window and the actual route heading.
2. Deterministic fixtures per `docs/VISUAL_QA_MATRIX.md`. Native items to the Tauri owner.
3. Verdict JSON with the six exact keys (`score`, `verdict`, `category_match`, `differences`, `suggestions`, `reasoning`). Native verdicts in `../evidence/native-*-verdicts/`.
4. Record the engine (Obscura or Tauri WebView) for every capture.
5. Source confirmation of the route, tab and dialog list in this file.

## Coverage clarification (route × role × viewport × theme)

- **Full matrix: NOT DONE.** Not planned as a full set.
- **Representative audit only.** Every combination not listed in section 1a or in the evidence indices is **unverified**.
- Wizard and recovery states appear as DEV fixtures (`#/__security/*`) and as unreviewed wizard frames, not as live flows.
