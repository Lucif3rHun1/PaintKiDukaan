# Native plans — first batch: 11 active under-90 captures, grouped by source component (PROPOSAL; no UI writes)

Status: **PROPOSAL.** Source: first-batch native verdicts in `../evidence/native-verdicts/` (**9 pass, 11 revise, 0 fail**, after the cross-batch errata; receipt `../evidence/native-verdicts/SCORING-CORRECTIONS.md`). Baseline 90. Visual judgments; not WCAG; not product acceptance. Screenshots are referenced in `evidence/native-tauri/`, not copied. Batch-2 plans (7 active): `native-batch2-plans.md`.

Reuse rule: existing shared components only (`DataTable`, `Select`, `Field`, `InlineDialog`, `MetricCard`, `Button`, `Card`, `EmptyState`). No new kit, component or palette. Source design and actual style context are allowed: a shared `DataTable` horizontal-scroll container is intended behaviour (`src/components/ui/DataTable.tsx:72`, `overflow-x-auto`).

Scroll vs clip. Contained horizontal scroll is acceptable if every column is reachable and focusable. A deduction is taken only for a needed value or label that is visibly clipped or truncated.

Zero and missing values. The shared convention shows a zero balance as "—" (`src/components/ui/Money.tsx` lines 9 and 17). Missing values are never converted to zero.

## Resolved in the errata (no active plan; history kept)

| Capture | Prior | Now | Resolution |
|---|---|---|---|
| `audit-catalog-brands-bottom-dark-1280` (G-catalog-brands) | 88 revise | 90 pass | Chevron withdrawn (hover or group state, not proven stray). |
| `audit-catalog-brands-top-dark-1280` (G-catalog-brands) | 87 revise | 90 pass | "Asian Paints"/"AP" are placeholders (`BrandAdmin.tsx:249,266`), not stored values. The double vertical scroll is the contained table pane. |
| `audit-items-list-dark-1024` (G-items-list) | 84 revise | 90 pass | STOCK column reachable through the contained scroll; value (19 pcs) visible; no accidental clip. The "scroll alone" fix is withdrawn. |
| `audit-vendor-detail-dark-1280` | 88 revise (earlier) | 90 pass | Dash convention (earlier correction). |
| `audit-customer-payment-dialog-dark-1280` | 89 revise (earlier) | 90 pass | Default 0.00 intentional; caret unverified. |

Withdrawn first-batch fixes (not plans): placeholder-as-value, nested-scroll, chevron-stray, items horizontal-scroll-alone, and a "no horizontal scroll" mandate.

## Active groups (11 captures)

### G-vendor-form-dialog — `audit-focus-ring-tab-vendor-dark-1280.png` (89)
- Source: `src/domain/vendors/VendorForm.tsx` (modal); shared `src/components/ui/InlineDialog.tsx`.
- Observed: an inner bordered panel nested in the dialog surface duplicates the container (minor). The Phone focus ring is visible (blue, about 2 px). Visual only; AX focused state not read.
- Plan: flatten to one dialog surface through `InlineDialog`. Keep the focus ring. Read the AX focused state before any accessible-focus claim.
- Acceptance: one dialog surface; focus ring visible; AX focus confirmed by a read.

### G-settings-appearance — `audit-settings-appearance-dark-1280.png` (87), `audit-settings-appearance-dark-1024.png` (88)
- Source: `src/shell/routes/settings/ThemeSettings.tsx`; page header `src/shell/routes/Settings.tsx`.
- Observed: H1 "Appearance" and the card title "Appearance" repeat (minor, design only).
- Plan: remove the card title or rename it to a section label. Keep the option cards (`Card`).
- Acceptance: one "Appearance" heading at 1280 and 1024.

### G-sales-cart — `audit-sales-cart-dark-1280.png` (78), `audit-sales-search-dark-1280.png` (86)
- Source: `src/pos/sales/Cart.tsx`; `src/pos/sales/PaymentStrip.tsx` (empty-state balance line); `src/pos/sales/SalesPage.tsx`.
- Cart (78), observed: the cart table is wider than its card; the Rate column is clipped at the card edge; **the Amount column is not visible** (a real clipping defect); Save bill (F9) is below the fold at 1280×800.
- Search (86), observed: on an empty cart the balance line reads "Fully paid ₹0.00" in green.
- Plan (cart): fit the table to its card, or keep the contained scroll with the Amount column always visible. Pin Save bill and the summary so actions are reachable at 800 px height. Plan (search): neutral copy, or hide the balance line when the cart is empty. No payment value change.
- Acceptance: Amount visible at 1280 and 1024; no clipped Rate; Save bill reachable at 800 px; no green "Fully paid" on an empty cart.

### G-sales-list — `audit-sales-list-populated-dark-1280.png` (88)
- Source: `src/pos/sales/SalesListPage.tsx` (shared `DataTable`).
- Observed: Customer column truncated ("Test Custome…") with the contained scroll; financial columns visible. Rows render natively.
- Same surface as the batch-2 sales list (`native-batch2-sales-list-1280-dark.png`, 88). **One plan for one surface**: two photos, one page, planned once.
- Plan: a flexible min width on the Customer column; reduce Date spacing. Contained scroll allowed.
- Acceptance: customer name readable or fully reachable at 1280 dark, for both photos.

### G-item-form — `audit-item-form-scrolled-bottomsave-dark-1280.png` (80), `audit-item-form-filled-dark-1280.png` (80)
- Source: `src/domain/items/ItemForm.tsx`. Grid `grid grid-cols-3 gap-4` (line 386). Sale Unit `Select` (line 388) with no `className`. "Units per pack" input (lines 409–417) uses `.input` (`src/index.css` lines 209–211).
- Source facts: `src/components/ui/Select.tsx` line 21 is the wrapper `relative inline-flex` (no width). Line 25 is the inner `<select>` that receives `className`. The chevron is `absolute right-2` (line 43). `Field.tsx` line 35 label is `block`.
- Observed: the Sale Unit chevron sits at the left edge of the next field (about x 930–953), overlapping "Units per pack". Reported as a native defect. **Cause UNVERIFIED**; geometry not measured.
- Candidate only: a `className` on the inner `<select>` at `ItemForm.tsx:388`. Verify that it reaches the element that causes the overlap before planning. No global `Select` width change.
- Acceptance: native geometry at 1280 dark shows a visible gap between Sale Unit and Units per pack; the sticky bottom bar (Cancel, Save & print, Save F9) unchanged. Do not change the unit model (`sell_unit_id`, `AGENTS.md`).

### G-shared-header-icons — `audit-items-list-light-1280.png` (86), `audit-dashboard-light-1280.png` (86), `native-batch3-customers-light-1280.png` (86)
- Source to confirm: `src/shell/AppShell.tsx` lines 247–254 (lock: `Button variant="ghost"`, icon only, no colour class); `src/components/ui/Button.tsx` lines 9–10; page root `hsl(var(--foreground))` (`src/index.css` line 179; light `--foreground` 222.2 84% 4.9% at line 10, dark navy).
- Observed: the lock icon in the top-right header measures **1.05** contrast vs white in raw PNG pixels (crop x 1225–1270, y 40–80; darkest RGB 248,250,252; background 255,255,255; non-text comparison vs 3:1). Live computed CSS colour is **not measured**. The bell icon is **withdrawn** (measured ratio 20.34, not faint).
- Plan: inspect the lock icon's SVG class inheritance (`src/shell/AppShell.tsx` lines 253 and 275, both `aria-label="Lock app"`). Set its foreground through an existing token. Re-measure raw pixels with the same method. No palette change; no global `Button` change.
- Acceptance: lock icon raw-pixel contrast at least 3:1 (non-text) at 1280 light, re-measured with the same method; live computed colour still to be measured.
- Note: the dashboard chart cut at the viewport bottom is expected (fold).

### G-customer-detail — `audit-customer-detail-dark-1280.png` (88)
- Source: `src/domain/customers/CustomerDetailPage.tsx` (KPI cards).
- Observed (minor, 2 points): the "Received" KPI sub-line wraps ("At counter ₹0.00 · Payments" with "₹0.00" on a second line).
- Plan: keep the Received sub-line on one line, or lay the KPIs out in a grid with `MetricCard`.
- Acceptance: Received sub-line on one line at 1280 dark.
- Unverified (data, not design): the list shows ₹2,450.00 for the same customer while this detail shows a dash and an empty ledger. Captures were batch-copied (mtimes prove no chronology). **No monetary bug is opened.** A same-ID, same-time recapture is needed.

## Data finding (not design; excluded from scores)

- **F1, literal quotes in header and fields** (`" PKB Local Test Shop"`, Shop name, Phone, Address). Verifier: source, component and IPC bug confirmed by pins in `tests/frontend/shop-name-json-setting.test.tsx` (five tests; two are `KNOWN BUG` assertions). Reference: `../../security-audit/REMEDIATION-PLAN.md#15-evidence-addendum-2026-11-30-shop-name-quote-display`. Stored contents and leading whitespace remain UNKNOWN; no user-typing fault has been proven. **No source fix has been implemented.**

## Unverified and limitations

- AX focused state (Phone field): not read.
- Header icon contrast (F2): visual only; raw pixels not measured.
- Sale Unit overlap cause: unverified (native geometry needed).
- Customer list vs detail temporal mismatch: unverified.
- Stored F1 contents: unverified.
- Final Verifier acceptance of these plans: pending.
