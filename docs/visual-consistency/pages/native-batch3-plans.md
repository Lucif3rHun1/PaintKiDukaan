# Native batch 3 — action plans for under-90 captures (PROPOSAL)

Status: **PROPOSAL, not implementation.** No source change made. Five eligible batch-3 captures score under 90. Visual judgments from the Designer; source pointers are from this pass unless marked UNVERIFIED. Shared-kit rule: change through the existing local kit in `src/components/ui/`; no new palette, no framework rewrite, no global Button/DataTable/Select change.

Index: `../evidence/native-batch3-verdicts/index.md`. Review: `../evidence/native-batch3-review.md`.

## 1. `native-batch3-stock-report-1280-dark.png` — 86 revise

- **Observed:** the group side panel's retail value text is clipped at 1280 width. Values 24 pcs (before a later return).
- **Source:** `src/pos/salesReport/StockReport.tsx` (located this pass by the visible heading "By group"). Outer grid line 88: `grid gap-4 lg:grid-cols-[1fr_22rem]`. `DataList` lines 89–140. The side card is the existing `TopItemsCard` (lines 141–166): title "By group" (line 142), subtitle "Retail value as of now" (line 143), columns Group, Qty and Retail value `w-28` (line 145).
- **Hypothesis (NOT measured):** the `1fr` track's min-content width may push the `22rem` side panel off the 1280 viewport. Element bounds and CSS constraints are not yet measured. This is a cause hypothesis, not a verified root cause, and no one-line fix is guaranteed.
- **Plan:** investigate a caller-local constraint first: `minmax(0,1fr)` or `min-w-0` on the grid track in `StockReport.tsx`, or a later stack breakpoint for that grid. Reuse the existing `TopItemsCard`. Do not change the shared component, do not add a new widget, and do not add a global `DataTable` min-width. Measure element bounds before and after any change.
- **Acceptance:** at 1280 dark, the "Retail value as of now" subtitle and the retail value column are fully inside the viewport, confirmed by measured element bounds (not by eye). Other captures' table columns unchanged.

## 2. `native-batch3-customers-light-1280.png` — 86 revise

- **Observed:** the lock icon in the top-right header measures **1.05** contrast against white in raw PNG pixels (crop x 1225–1270, y 40–80; darkest RGB 248,250,252; background 255,255,255). This is a non-text comparison against 3:1. Live computed colour is not measured.
- **Source:** `src/shell/AppShell.tsx` lines 253 and 275 (both `aria-label="Lock app"`, ghost icon button). The second site is not analysed.
- **Plan:** inspect the icon's SVG class inheritance first. Set its foreground through an existing token in the shared header. No new palette and no global `Button` change. The bell icon is **not** in scope (withdrawn; measured ratio 20.34).
- **Acceptance:** the raw-pixel contrast of the lock icon, re-measured with the same method, is at least 3:1 against the header background; the same header in dark theme is unchanged. Same plan as `../pages/native-plans.md` G-shared-header-icons (planned once there).

## 3. `native-batch3-reports-top-1280-dark.png` — 82 revise

- **Observed:** brand and customer-type headers and their values are truncated (for example `B...T...U...R...`) in the Sales report top table.
- **Source:** `src/pos/salesReport/SalesReport.tsx` (candidate table). Exact table mapping UNVERIFIED for these columns.
- **Plan:** inspect the existing table column layout. Use the kit's minimal name width or a responsive reflow inside the existing table component. No new `DataTable` and no all-tables style.
- **Acceptance:** at 1280 dark, the brand and customer-type columns show full names or a deliberate, reachable overflow; other report columns unchanged.

## 4. `native-batch3-customer-detail-1280-dark.png` — 88 revise

- **Observed:** the "Received" KPI sub-line `At counter ₹0.00 · Payments` wraps `₹0.00` onto a second line. Two-point deduction. The REF glyph overlap is **not verified and not deducted**.
- **Source:** `src/domain/customers/CustomerDetailPage.tsx` line 207 (`footer` with `At counter` and `Payments` `Money` values).
- **Plan:** keep the sub-line on one line, or lay out the KPIs in the existing grid. Same finding as batch-1 `audit-customer-detail-dark-1280` (88); planned once in `../pages/native-plans.md` G-customer-detail.
- **Acceptance:** at 1280 dark, the Received sub-line stays on one line.
- **Not a plan item:** balance ₹2,450.00 vs list is a temporal capture mismatch, not a confirmed monetary bug.

## 5. `native-batch3-sales-new-1280-dark.png` — 86 revise

- **Observed:** an empty cart shows a green `Fully paid ₹0.00` status. That status is misleading.
- **Source:** `src/pos/sales/PaymentStrip.tsx` line 38 (`balance > 0 ? "Balance due" : "Fully paid"`). Empty-cart state handling is in the same component (not re-read in this pass).
- **Plan:** show a neutral state, or hide the status, while the cart is empty. Keep a zero total valid for non-empty sales, and preserve the paise fields.
- **Acceptance:** empty cart shows no "Fully paid" status at 1280 dark; a non-empty sale with a zero balance still shows "Fully paid".

## Not plans (recorded for completeness)

- Batch-3B has no under-90 items; no visual plan needed. Functional follow-ups F-B1–F-B5 are in `../evidence/native-batch3b-review.md`.
- Returns-list (batch 3) corrected to 90 pass; no min-width fix. See batch-3 review.

## Merge dependencies

- Items 2 (customers-light lock icon) and the batch-1 G-shared-header-icons plan share the same header; plan once.
- Item 4 is the same surface as batch-1 G-customer-detail; plan once.
- Item 1 and item 3 are independent of the shared kit (candidate table/panel only).
