# Sales — per-page improvement plan (proposal)

Status: **PROPOSAL, not implementation.** Four provisional reviews (below 90, and the new-sale reviews are the strongest). Not a verified or accepted page. Route families: `#/sales` (list; kind is a query filter), `#/sales/new`, `#/sales/edit/:id`, `#/sales/:id`, returns (`unscored-routes.md`).

Scores (provisional, internal DESIGN.md consistency, first viewport only):

| Capture | Score | Verdict | Verdict file |
|---|---|---|---|
| `sales--new--1280-light.png` | 80 | revise | `evidence/verdicts/sales--new--1280-light.json` |
| `sales--new--search-result-probe--1280-light.png` | 82 | revise | `evidence/verdicts/sales--new--search-result-probe--1280-light.json` |
| `sales--list--1280-light.png` | 55 | revise | `evidence/verdicts/sales--list--1280-light.json` |

Other sales captures in `evidence/captures/` (`sales--list--375-light`, `sales--list--768-light`, `sales--new--375-light`, `sales--detail-*`, `sales--edit-*`, kind probes) are **captured and unscored**.

## Observed (from Designer review of viewed images)

New sale (`sales--new--1280-light.png`, score 80):
1. Scan input text sits high and is inset from the box edge (same family as the showcase input issue).
2. Otherwise a strong POS hierarchy. Keep it.

New sale search probe (`sales--new--search-result-probe--1280-light.png`, score 82):
1. Same input alignment issue.
2. Search dropdown is clear. Keyboard behavior not verified.

Sales list (`sales--list--1280-light.png`, score 55):
1. Empty list body although 2 bills exist. **ENGINE-ARTIFACT SUSPECT** (virtualized rows may not render in this engine). Not a confirmed app bug.
2. Segmented filter labels are crowded.

## Plan (ordered)

1. **List rendering first.** Verify that the two bills render with an allowed instrument (Tauri WebView, or the allowed second engine) before any list change. If they render, the empty body is an engine artifact and is removed from the defect list.
2. **Segmented labels.** Measure label width and padding in the list filter. Adjust padding through the existing segmented-control pattern, not a new component.
3. **Input alignment (new sale).** Measure the scan and search input text box. Fix through the shared `.input` recipe in `src/index.css` if the same defect appears in the showcase (reuse before adding a new Input primitive).
4. **Dropdown.** Confirm open, keyboard selection, and Escape dismissal in the Tauri WebView. Do not restyle the cart.

## Acceptance (for later implementation)

- Sales list shows the seeded bills in the Tauri WebView (or the allowed second engine); the list screenshot is re-captured.
- Segmented labels: measured padding inside the segment at 375, 768, 1280.
- Scan and search input: measured text box at 1280 light and dark; matches the shared `.input` recipe.
- Dropdown: keyboard open, arrow selection, Escape close verified.
- Light and dark, 375/768/1280 per VISUAL_QA_MATRIX sales rows.
- Designer re-review produces new scores; this file does not set them.

## Unverified

- Engine behavior of the list (virtualization); whether bills render in the Tauri WebView.
- WCAG contrast; full-page layout; kind filter behavior beyond the first viewport.

## Latest desktop review (1280 light, parent-supplied, provisional)

| Capture | Score |
|---|---|
| `sales--list--1280-light.png` | 55 (earlier verdict kept) |
| `sales--list--kind-bill--1280-light.png` | 55 |
| `sales--list--kind-unpaid--1280-light.png` | 50 |
| `sales--list--kind-quotation--1280-light.png` | 50 |
| `sales--list--kind-fbill--1280-light.png` | 50 |
| `sales--new--1280-light.png` | 80 (earlier verdict kept) |
| `sales--edit-1--1280-light.png` | 50 |
| `sales--edit-2-past--1280-light.png` | 50 |
| `sales--detail-1--1280-light.png` | canonical 60 (Final Verifier, visual only) |
| `sales--detail-1-actions--1280-light.png` | 58 |
| `sales--detail-2--1280-light.png` | 60 |

Recaptures by another lane, captured and unscored, not reviewed: `recapture--sales--detail-1-actions-menu--1280-light.png`, `recapture--sales--new--cart-line--1280-light.png`, `recapture--sales--new--more-menu-probe--1280-light.png`.

Kind tabs are a query filter on `#/sales`, not separate routes. Priorities added: cart and detail overflow; tight actions in the detail action cluster (measure 44px targets).

**Money (resolved, not visual):** sale 1 source/runtime shows no mismatch: original 135000, refund 45000, net total 90000, paid 90000, zero balance (paise, i.e. Rs 1,350 / Rs 450 / Rs 900). The Cash 1,350 line is the original cash amount. Label clarity is a proposal only.

## Per-file findings (later desktop review, verbatim)

Canonical per-file table: `evidence/desktop-review-per-file.md`. Scores are provisional, Obscura, not confirmed bugs.

| Capture | Score | Differences | Suggestions | Status |
|---|---|---|---|---|
| `sales--list--1280-light.png` | 55 | rows absent despite 2 bills; Quotation label clipped | verify virtualized rows with supported runtime; fit segmented label | earlier verdict kept (not overwritten); later row recorded in desktop-review-per-file.md |
| `sales--list--kind-bill--1280-light.png` | 55 | rows absent; Bill clipped | verify rows; fit chip | verdict JSON written (revise) |
| `sales--list--kind-unpaid--1280-light.png` | 50 | no zero-result copy | verify empty state rendering then shared EmptyState | verdict JSON written (revise) |
| `sales--list--kind-quotation--1280-light.png` | 50 | no empty copy; Quotation clipped | verify empty state; fit chip | verdict JSON written (revise) |
| `sales--list--kind-fbill--1280-light.png` | 50 | no empty copy; FBill tight | verify empty state; fit chip | verdict JSON written (revise) |
| `sales--new--1280-light.png` | 80 | kbd badges tight; disabled contrast unmeasured | verify badge fit, retain hierarchy | earlier verdict kept (not overwritten); later row recorded in desktop-review-per-file.md |
| `sales--edit-1--1280-light.png` | 50 | cart overflows; Disc clipped; back label clipped | contain table horizontal scroll; back label minwidth | verdict JSON written (revise) |
| `sales--edit-2-past--1280-light.png` | 50 | same cart Disc clipping | contain cart overflow | verdict JSON written (revise) |
| `sales--detail-1--1280-light.png` | canonical 60 (Final Verifier, visual only; historical 58 superseded) | table collapsed; wrapped item; Print clipped (cash line withdrawn) | table minwidth; label clarity proposal only | canonical JSON |
| `sales--detail-1-actions--1280-light.png` | 58 | menu not actually open | mark ACTION STATE NOT VERIFIED; recapture | verdict JSON written (revise) |
| `sales--detail-2--1280-light.png` | 60 | table collapsed; wrapped text | table fullwidth verify engine first | verdict JSON written (revise) |

## Responsive, dark and recapture findings (integration; verbatim from verdict JSON)

Canonical JSON: `evidence/verdicts/`. Provisional: Obscura, first viewport, internal DESIGN.md consistency; WCAG unmeasured. Source column names the session that produced the value.

| Capture | Score | Verdict | Differences | Suggestions | Source |
|---|---|---|---|---|---|
| `sales--new--375-light.png` | 72 | revise | Placeholder text overlaps Scan control (-8); Segmented labels 'Bill/FBill/Quotation' crowded (-6); Top nav labels clipped (-4) | Scan button outside input padding; Segmented control wraps to 2 rows at 375 or uses shorter labels; Nav fallback | IntegrityVerifier |
| `sales--list--375-light.png` | 56 | revise | Top nav labels fragmented (-4); Unpaid chip wraps alone onto second row (-6); Segmented 'Quotation' label tight to segment edge, not clipped (-4); List body empty though header says 2 bills (provisional engine suspect) (-20) | Single-row chip group or fit-content segmented control at 375; Verify rows in Tauri WebView before judging body; Nav label fallback | IntegrityVerifier |
| `sales--list--768-light.png` | 72 | revise | Segmented 'Quotation' label clipped; chip row cramped (-8); Sales rows not rendered (provisional, verify) (-6); Top-bar 'New sale' button icon clipped (-4) | Segmented fit-content width; Verify rows in Tauri | Designer 768 |
| `sales--detail-1--375-light.png` | 62 | revise | Items table crushed: Qty Ret and Rate Disc columns wrap (-20); Print and Return items buttons ~32px, under 44px (-4); Top nav labels clipped (-4) | Item card at 375; 44px action buttons | IntegrityVerifier |
| `recapture--sales--detail-1-actions-menu--1280-light.png` | 68 | revise | Action menu opens with Download PDF, Share and Convert to FBill; alignment is correct.; Items table: the item name column is too narrow, so 'Asian Paints · Visual Qa Emulsion 1 L' wraps across five lines while the Amount column has spare width.; Print and Return items sit next to the menu trigger with no separator. | Give the item column a min width or let the name span the row; the right columns need less width.; Add a separator or spacing between Print and Return items. | Recapture session |

## Dark sales detail-1 (canonical, visual-only)

| Capture | Score | Verdict | Differences | Suggestions | Source |
|---|---|---|---|---|---|
| `sales--detail-1--1280-dark.png` | 56 | revise | Items table collapsed to ~260px; item name wraps 5 lines (-20); header 'New sale' label gap (-4); 'Print' icon cut (-4); 'Return items' tight (-2); card-to-canvas separation weak, unmeasured (-4) | Full-width items table with min Item column; measure header/action padding in WebView; measure card vs canvas contrast | FinalVerifier visual-only re-score (IntegrityVerifier session re-export). Cash-vs-paid excluded (non-visual). |

## Adjudicated actions (canonical; Final Verifier; no UI writes)

- `sales--detail-1--1280-light.png`: canonical **60 revise** (visual only; cash line not scored). Actions: give the Item column a min-width so the name wraps to two lines at most, letting the items table span the card (existing `DataTable`); measure header and action padding in a WebView. Superseded: historical 58 (cash-based breakdown, not reproducible) and proposal 74 (lenient).

## Evidence-backed contrast proposals (PROPOSAL ONLY; see `components-framework-plan.md` §12)

- Kind tabs: muted badge text on `bg-muted` measured **4.344 FAIL** (light; C1). Dark passes at 5.705.
- Search input border: measured 1.18 light / 1.368 dark. Applicability **not decided** (C5); the search field carries placeholder text.
- Scroll: no overflow change proposed; the list rows are present in the DOM, pixels unverified (scroller 2 px in Obscura).

## Native (Tauri) evidence — preferred where it applies (proposal; see `native-plans.md`)

- `audit-sales-cart-dark-1280` 78 revise: G-sales-cart (`Cart.tsx`). Amount hidden behind the horizontal scrollbar and Rate clipped. Save bill below the fold at 800 px height. Contained scroll is acceptable only if Amount stays visible.
- `audit-sales-search-dark-1280` 86 revise: G-sales-cart (`PaymentStrip.tsx`): green "Fully paid ₹0.00" on an empty cart. Neutral copy only; no payment value change.
- `audit-sales-list-populated-dark-1280`: **88 revise** (errata; prior 84 is history). Same surface as the batch-2 sales list (88): one plan, planned once (`native-plans.md` G-sales-list).
