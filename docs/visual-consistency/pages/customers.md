# Customers — per-page improvement plan (proposal)

Status: **PROPOSAL, not implementation.** Provisional reviews (all below 90; see tables). Not a verified or accepted page. Route: `#/customers`, `#/customers/:id`. Create, edit, and payment are in-page dialogs, not routes (`unscored-routes.md` section 3).

Score (provisional, internal DESIGN.md consistency, first viewport only):

| Capture | Score | Verdict | Verdict file |
|---|---|---|---|
| `customers--detail-1-payment-dialog--1280-light.png` | 64 (canonical: category_match **false**; the earlier 58 / true is superseded) | revise | `evidence/verdicts/customers--detail-1-payment-dialog--1280-light.json` |

Other customer captures in `evidence/captures/` (`customers--list--1280-light`, `customers--detail-1--1280-light|dark|375-light`, `customers--new-dialog`, `customers--detail-1-edit-dialog`, `customers--detail-1-more-actions`, `customers--detail-1-button-probe`) are **captured and unscored**.

## Observed (from Designer review of viewed image)

1. Payment dialog sits at top-left with no scrim. **ENGINE-ARTIFACT SUSPECT**: native dialog placement may differ in this engine. Not a confirmed app bug.
2. Close button overlaps the balance text.
3. "Full balance" button overflows its container.

## Plan (ordered)

1. **Modal behavior first.** Confirm placement, scrim, focus trap, and Escape close in the Tauri WebView before changing dialog code. The shared dialog is `components/ui/InlineDialog.tsx` or a native dialog; confirm which one this uses.
2. **Close vs balance overlap.** Measure the close button and balance text boxes. Fix only after measurement.
3. **Full balance overflow.** Measure the button width against its container at 1280 and 375. Options to test: shorter label, wrap, or a layout change in the dialog body. Pick the smallest that keeps the action reachable.

## Acceptance (for later implementation)

- Dialog placement and scrim confirmed in the Tauri WebView (and the allowed second engine if used).
- Measured: close button and balance text do not overlap at 1280 and 375.
- Full balance button fits its container at 1280 and 375 with no overflow.
- Keyboard: Escape closes; focus returns to the trigger (DESIGN.md section 8).
- Designer re-review produces new scores; this file does not set them.

## Unverified

- Native dialog placement (engine); scrim behavior; WCAG; other customer dialogs (create, edit) not reviewed.

## Latest desktop review (1280 light, parent-supplied, provisional)

| Capture | Score |
|---|---|
| `customers--list--1280-light.png` | 62 |
| `customers--new-dialog--1280-light.png` | 60 |
| `customers--detail-1--1280-light.png` | 74 |
| `customers--detail-1-payment-dialog--1280-light.png` | 64 (IntegrityVerifier correction; `category_match` **false**; earlier 58 with `true` superseded; see `../evidence/scoring-corrections.md`) |
| `customers--detail-1-edit-dialog--1280-light.png` | 54 |
| `customers--detail-1-more-actions--1280-light.png` | 74 |

Recapture by another lane (captured, unscored, not reviewed): `recapture--customers--detail-1-more-actions--1280-light.png`.

Priorities added: verify shared dialogs in the Tauri WebView first (shared priority 2 in `../evidence/desktop-review-summary.md` section 5); tight actions in the more-actions cluster (measure gaps and 44px targets); the edit dialog (54) needs child report differences before change.

## Per-file findings (later desktop review, verbatim)

Canonical per-file table: `evidence/desktop-review-per-file.md`. Scores are provisional, Obscura, not confirmed bugs.

| Capture | Score | Differences | Suggestions | Status |
|---|---|---|---|---|
| `customers--list--1280-light.png` | 62 | filter style differs; rows absent | compare intended filters; verify rows | verdict JSON written (revise) |
| `customers--new-dialog--1280-light.png` | 60 | inline form not overlay but readable | verify intended inline pattern before deciding overlay | verdict JSON written (revise) |
| `customers--detail-1--1280-light.png` | 74 | actions tight; ledger absent | 8px gaps; verify ledger empty/rendering | verdict JSON written (revise) |
| `customers--detail-1-payment-dialog--1280-light.png` | 64 (SUPERSEDES historical 58/true; canonical 64/false, IntegrityVerifier) | no scrim/background bleed; action overflow | confirm native dialog engine behavior; amount row spacing | superseded value kept only in scoring-corrections.md |
| `customers--detail-1-edit-dialog--1280-light.png` | 54 | no scrim; background bleed | verify native dialog before changes | verdict JSON written (revise) |
| `customers--detail-1-more-actions--1280-light.png` | 74 | menu not open,duplicate detail | recapture menu | verdict JSON written (revise) |

## Responsive, dark and recapture findings (integration; verbatim from verdict JSON)

Canonical JSON: `evidence/verdicts/`. Provisional: Obscura, first viewport, internal DESIGN.md consistency; WCAG unmeasured. Source column names the session that produced the value.

| Capture | Score | Verdict | Differences | Suggestions | Source |
|---|---|---|---|---|---|
| `customers--detail-1--375-light.png` | 76 | revise | Metric cards in 2×2 grid, §5 asks one column (-6); Action row wraps; orphan '…' button on second row (-4); Record payment button touches right edge (-4); Top nav labels clipped (-4) | One-column metric stack at 375; Consistent action row with overflow menu; Nav fallback | IntegrityVerifier |
| `customers--detail-1--1280-dark.png` | 80 | revise | Ledger rows not rendered (provisional, verify) (-6); Action cluster Edit/New sale/Record payment tight, 'Record payment F7' badge clipped (-4) | Verify ledger rows in Tauri; Action gap 8px | Designer dark |
| `recapture--customers--detail-1-more-actions--1280-light.png` | 70 | revise | Flag and Archive menu opens correctly, anchored under the ellipsis trigger.; Archive is shown in destructive red without a separate confirmation cue visible in this state.; Header action row is crowded: Edit, New sale, Record payment and the ellipsis sit close together. | Keep the menu anchored as is; it is the correct reference for overflow menus.; Give header actions more gap or move secondary actions into the menu. | Recapture session |

## Adjudicated actions (canonical; Final Verifier; no UI writes)

- `recapture--unlocked-after-pin--customers--1280-light.png`: canonical **84 revise**. The count reads 1 and the list is empty in this capture. The Final Verifier attributes the pixel gap to the Obscura render (DOM rows exist, per General's runtime measurement; scroller collapsed). It is not an app penalty and is not confirmed as an app bug. Actions: confirm the populated row renders in a WebView capture; confirm the count-0 path uses the shared `EmptyState`. Superseded: proposal 88 (double-counted -12).

## Native (Tauri) evidence — preferred where it applies (proposal; see `native-plans.md`)

- `audit-customers-list-populated-dark-1280` 90 pass and `audit-unlock-customers-dark-1280` (empty state) 90 pass: no plan. Native rows render (supersedes the Obscura empty-list claim for this list).
- `audit-customer-detail-dark-1280` **88 revise** (corrected from 87; the dash deduction is withdrawn; only the Received sub-line wrap remains, 2 points): G-customer-detail (`CustomerDetailPage.tsx`). Dash is the shared zero convention; never convert missing values to zero.
- `audit-customer-payment-dialog-dark-1280` **90 pass** (corrected from 89 revise; default 0.00 is intentional; caret overlap UNVERIFIED and not deducted). No plan. The native dim backdrop is real (supersedes the Obscura no-scrim claim).
