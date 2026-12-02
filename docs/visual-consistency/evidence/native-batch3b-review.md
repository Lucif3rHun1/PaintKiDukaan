# Native batch 3B — review

Status: **Designer review persisted (Reviewer Designer `ses_dd534ec72ffeGgleTTVgNzB8iT`, user-supplied provenance); Verifier acceptance pending.**

Scope: visual judgments only. Financial-state rows are legitimate states, not money-bug claims. Not WCAG certification. Not product acceptance.

## Counts

| Item | Value |
|---|---|
| PNG on disk | 13 (all 1280x800) |
| Eligible scored | 11 |
| Excluded | 2 (same functional state; menu not open) |
| Eligible verdicts | 11 pass, 0 revise, 0 fail |

No under-90 items: no visual action plan required. Functional follow-ups below are not visual deductions.

## Excluded

- `native-batch3b-sale-menu-open-1280-dark.png` and `native-batch3b-sale-menu-space-1280-dark.png`: both show SaleDetail with the ⋯ button focused and **no menu visible**. Same functional state. Not scored as menu coverage.

## Functional follow-ups (not scored)

- **F-B1 Formula price mismatch** (functional; blocks Formula acceptance). **Control complete (Debugger `ses_dd4476bcafferVELiiGtL6FVu2`).** Source and native evidence: unblurred F9 saved stale price 0; Tab (blur) then F9 saved the correct 2500. The cause is the frontend commit order, not backend persistence. Causal proof and the 37 heading IDs are in `../../security-audit/evidence/formula-f9-commit-order.md` (F35; source fidelity accepted; not exploits). Not duplicated here. No automated F35 test exists; test counts 587/68 unchanged. Current live formula 9001 price is ₹2500. The batch-3B frames showing ₹0.00 (`formula-detail-saved`, `formula-edit-price-check`) are immutable historical frames and stay valid as history. Debugger reported `INTERACTION_FAILED` with `mutation_dispatched` TRUE and the text applied with a warning; do not retry blind. No production fix authorised in this lane.
- **F-B2 Header click no-op** (Returns "New return", Formulas "New formula"). The F6 shortcut opens the same form. Input-delivery problem at the click point is **unverified**, not an app navigation bug.
- **F-B3 Sale ⋯ menu** did not open on click or Space. Functional or input cause **unverified**.
- **F-B4 / F-B5** tool-side noise (`peekaboo type` outcome message; one connection refused). Tool output, not app defects. One action may have landed; not repeated.
- Earlier items from batch 3 still stand as data/visual findings in `native-batch3-review.md`.

## Financial-state reconciliation (observed, not a bug claim)

- Return RET/30-11-2026/001 against INV/30-11-2026/001 (qty 1, ₹2,450.00, Dues). Sale now Paid; effective total ₹0.00; balance —. Legitimate after-return state.
- Stock: 20 opening − 1 sale + 5 inward + 1 return = 25. Barcode search shows "25 in stock". Matches.
- Customer receivable: ₹2,450.00 − ₹2,450.00 dues = ₹0.00. Vendor payable ₹6,000.00 unchanged.

## Not covered by batch 3B

- Day Close detail / prior-day close: not attempted in 3B (UNVERIFIED); targeted by 3C (not counted).
- Sale EDIT: not attempted in 3B; targeted by 3C (not counted).
- Owner PIN / Security view: not a gap; batch-2 verdicts are valid and source/styles unchanged. Live security flows remain UNVERIFIED (a separate gap from the 15 unscored preliminary wizard/lock frames). No PIN change, PDE save or submit.
- Reports > Customers tab: not found in the UI; not invented.
- Header-icon live colour; barcode-label bottom edge (not measured, not deducted).
- No print; no physical label output.

## Checks run in this pass

- Verdict JSON: 11 files parsed; six keys exact; all `pass`, score 90; 0 schema errors.
- PNG dimensions and full SHA-256 computed from bytes; all 1280x800.
- Verifier validation: **pending** (`ses_dd6e51994ffedY3UkCiRxPX3pO`). Not run by this writer.

## Remaining

- Verifier acceptance.
- F-B2/F-B3 input delivery: UNVERIFIED. Current GUI owner is Native Verifier `ses_dd4805fa0ffevlRYCwLhizc4l5` (3C, not scored). Debugger is not the GUI owner.
