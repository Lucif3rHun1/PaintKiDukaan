# Reports (`#/reports/sales`, `#/reports/inventory`, `#/reports/customers`) — per-page plan (proposal)

Status: **PROPOSAL, not implementation.** Owner-only routes (`src/shell/routing.ts` report sections). Desktop 1280 light: sales **70**, inventory **52**, customers **70**. Provisional, Obscura, first viewport.

Route query shapes (from `src/shell/routing.ts`; not re-read for this revision):
- Sales: `from`, `to`.
- Inventory: `q`, `stock`, `sort`, `dir`.
- Customers: `q`.

Captures: `reports--sales--1280-light.png`, `reports--inventory--1280-light.png`, `reports--customers--1280-light.png` (scored); `reports--sales--1280-dark.png`, `reports--sales--375-light.png`, `reports--customers--375-light.png` (captured, unscored).

## Observed (parent summary)
- Inventory report overflows its table (stock report overflow). Score 52, the lowest of the three.

## Plan
1. Inventory overflow: measure table width and the long-label column against the container at 1280. Confirm the overflow container (scroll region or truncation) before change.
2. Confirm the query controls (`q`, `stock`, `sort`, `dir`) keep their state after a sort (keyboard and visible state).
3. Sales and customers (70 each): no defect listed. Collect the child report differences before any change.

## Acceptance (later)
- Inventory table: no page-level horizontal overflow at 1280; scroll region keyboard reachable.
- Query state visible after sort and filter.
- Light and dark, 375/768/1280; Designer re-review gives new scores.

## Unverified
- Report numbers and totals (not a visual check); WCAG; full-page.

## Per-file findings (later desktop review, verbatim)

Canonical per-file table: `evidence/desktop-review-per-file.md`. Scores are provisional, Obscura, not confirmed bugs.

| Capture | Score | Differences | Suggestions | Status |
|---|---|---|---|---|
| `reports--sales--1280-light.png` | 70 | headers/credit truncated | table widths | verdict JSON written (revise) |
| `reports--inventory--1280-light.png` | 52 | group panel exceeds 1280; chip gap | responsive stacking; chip gap | verdict JSON written (revise) |
| `reports--customers--1280-light.png` | 70 | empty text style differs | shared empty-state recipe | verdict JSON written (revise) |

## Responsive, dark and recapture findings (integration; verbatim from verdict JSON)

Canonical JSON: `evidence/verdicts/`. Provisional: Obscura, first viewport, internal DESIGN.md consistency; WCAG unmeasured. Source column names the session that produced the value.

| Capture | Score | Verdict | Differences | Suggestions | Source |
|---|---|---|---|---|---|
| `reports--customers--375-light.png` | 68 | revise | Customers-owe table overflows: BALANCE column cut at right edge (-14); 'All clear' empty copy oversized relative to panel (-4); Top nav labels clipped (-4) | Table card-list at 375 or horizontal scroll inside card only; Empty state at body scale; Nav fallback | IntegrityVerifier |
| `reports--sales--375-light.png` | 68 | revise | Table columns off right edge: BILLS, CASH, UPI cut (-14); KPI grid 2-col, §5 asks one column (-6); Download button crowds filter row (-4); Top nav labels clipped (-4) | Stacked KPIs; table card-list or scroll inside card; Nav fallback | IntegrityVerifier |
| `reports--sales--1280-dark.png` | 80 | revise | 'Br…' and 'Credit (unp…' truncated headers and labels (-4); Credit label truncated (-4); Blank row inside daily table (-2) | Column widths; Remove empty row | Designer dark |
| `recapture--reports--sales--1280-light--part-2-of-2.png` | 66 | revise | Day table is populated (27 Nov and 29 Nov rows) with totals; rows render in this engine, unlike the items/sales lists.; 'By brand' and 'By customer type' label cells truncate ('A …', 'R …', 'Br …').; Day table has an empty row gap below the last date before the totals row. | Give the By brand and By customer type tables more column width, or wrap labels.; Remove or collapse the empty row before the total. | Recapture session |

## Runtime notes (General)

- `reports/sales` bottom: valid (67 px scroll; pixels change). Part 2 is canonical 66.
