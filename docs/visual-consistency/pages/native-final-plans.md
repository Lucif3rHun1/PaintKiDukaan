# Native FINAL — action plans (7 under-90 frames; all SOURCE-VERIFY first)

Status: **PROPOSAL. No app patch.** Every plan begins with source verification in the native build. No automatic stock hide, no global component change. Visual scores are Designer's; source facts are parent-reported (CodeGraph) unless marked as re-read. Existing security findings are cross-referenced only; Designer scores are visual.

## 01 — `native-final-01-reports-stock-dark-1280.png` (86)

- **Observed:** "By group" side panel clipped at the right viewport edge; horizontal scrollbar at bottom. Same pattern as batch-3 stock-report (86).
- **Source:** `src/pos/salesReport/StockReport.tsx` — outer grid line 88 `grid gap-4 lg:grid-cols-[1fr_22rem]`; side card is the existing `TopItemsCard` (141–166). Clipping cause is a hypothesis (1fr min-content may push the 22rem panel out); bounds not measured.
- **VERIFY FIRST:** measure element bounds of the side panel at 1280 in native.
- **Plan:** caller-local fix only (`minmax(0,1fr)` / `min-w-0` or a later stack breakpoint in StockReport.tsx) using the existing layout; keep contained scroll. No shared `TopItemsCard` or global `DataTable` change.
- **Acceptance:** side panel fully inside the viewport at 1280 dark (measured bounds); other Reports tabs unchanged.

## 02 and 03 — `native-final-02-sales-list-dark-1280.png` (88), `native-final-03-sales-fbill-filter-dark-1280.png` (88)

- **Observed:** Customer column truncated (`Test Custome…`), same pattern as batch-1 sales-list. Frame 03: selected Kind-filter chip not visibly distinct (noted, not deducted).
- **VERIFY FIRST:** locate the Customer column definition in the sales list (shared `DataList`/table) and measure its width. Confirm the chip's selected-state styling in source before any change.
- **Plan:** a local flexible width or min-width for the Customer column only, using the existing component. No global `DataTable` min-width.
- **Acceptance:** Customer name readable or truncation deliberate; Paid and Balance visible; chip selected state visible.

## 04 — `native-final-04-fbill-detail-edit-entry-dark-1280.png` (88)

- **Observed:** "Balance due" label appears on both the customer account balance and the document balance. These are different metrics; their values can legitimately differ (account 0 vs document 2450). Not contradictory arithmetic.
- **Source (parent-reported):** `src/pos/sales/CustomerChip.tsx` 22–25 fetches the customer outstanding account; 44–46 label `Balance due` and read `outstanding.data.outstanding`. `SaleDetailPage.tsx` 272–276 render `CustomerChip`; 305–306 show document `Balance due`.
- **VERIFY FIRST:** confirm both labels in native and source.
- **Plan:** clarify the two labels only (account-versus-document wording) if desired. Preserve existing FBill ledger semantics. Do NOT change dues logic and do NOT add a backend contract.
- **Acceptance:** each label names its metric; values unchanged.

## 05 — `native-final-05-fbill-edit-prefilled-dark-1280.png` (80)

- **Observed:** cart table overflows its card; Stock/Rate/Amount cut at right, inner horizontal scrollbar; Amount not visible inside the cart.
- **Source (parent-reported):** `Cart.tsx` 49 `overflow-x-auto` with table `w-full`; 77 item column `min-w-40`.
- **VERIFY FIRST:** measure cart table and card widths at 1280 in native.
- **Plan:** fit the cart table to the card width inside the existing POS cart component (for example narrower Item column). Stock hide below a threshold is OPTIONAL, not mandated. Keep the Totals panel as the visible money source. A contained scroll alone is not a failure; the defect is the money-amount clipping.
- **Acceptance:** Amount visible in the cart at 1280 dark; Totals unchanged.

## 08 — `native-final-08-archive-dialog-dark-1280.png` (84)

- **Observed:** close (X) control sits over the end of a body text line; text runs under the close button.
- **Source (parent-reported):** `src/domain/items/ArchiveItemDialog.tsx` 15–18 passes body to `ConfirmDialog`; `src/components/ui/ConfirmDialog.tsx` 25–26 pass to `InlineDialog`; `src/components/ui/InlineDialog.tsx` 144 body `relative p-6`; 145–152 absolute Close button (right 4, top 4, h-10 w-10); 154 children. CSS bounds not measured.
- **VERIFY FIRST:** read `ConfirmDialog.tsx` and `InlineDialog.tsx` as used by all callers (about 40); measure the overlap in native.
- **Plan:** add right padding to the title/body row (Designer suggestion) through the shared component only if all callers stay backward-compatible. Do NOT patch `ConfirmDialog` blind.
- **Acceptance:** no body text under the close control at 1280 dark; all `InlineDialog` callers re-checked.

## 14 — `native-final-14-pde-still-disabled-dark-1280.png` (87)

- **Observed:** Delete timeout slider shows `0 min` between `Min 1 min` and `30 min`. Visible label contradiction; binding not verified.
- **Source:** not yet located. Parent did not supply a file path.
- **VERIFY FIRST:** find the slider and its binding in source; confirm the lower bound and label.
- **Plan:** fix the label or the bound only after the binding is verified. Visual change only follows the source fix.
- **Security cross-reference (existing; not a new claim):** destructive-control policy shown in the UI can disagree with the backend is `docs/security-audit/findings.md#f-33-destructive-control-policy-shown-in-the-ui-can-disagree-with-the-backend-high-conditional`. F-18 and F-19 are related but are not substitutes. Designer scored visually only; no security claim is made here.
- **Acceptance:** slider label and binding agree; no security change claimed.

## Pass frames — no plan

06, 07, 09, 10, 11, 12, 13 (90 each).
