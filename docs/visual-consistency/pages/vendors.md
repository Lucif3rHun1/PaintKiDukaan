# Vendors (`#/vendors`, `#/vendors/:id`) — per-page plan (proposal)

Status: **PROPOSAL, not implementation.** Desktop 1280 light: list **60**, new dialog **56**, detail-1 **66**, payment dialog **56**; edit dialog **UNSCORED** (blank). Provisional, Obscura, first viewport. Create, edit and payment are in-page dialogs, not routes (`unscored-routes.md` section 3).

Captures: `vendors--list--1280-light.png`, `vendors--new-dialog--1280-light.png`, `vendors--detail-1--1280-light.png`, `vendors--detail-1-payment-dialog--1280-light.png` (scored); `vendors--detail-1-edit-dialog--1280-light.png` (UNSCORED, blank: edit dialog did not render content in this capture); `recapture--vendors--detail-1-edit-dialog--1280-light.png` (another lane's recapture; captured, unscored, not reviewed); `vendors--detail-1--button-probe--1280-light.png`, `vendors--list--375-light.png` (captured, unscored).

## Plan
1. Edit dialog blank: this is **not** scored. Confirm in the Tauri WebView whether the dialog renders. Do not classify the blank as an app bug until a second engine or Tauri capture shows it. Treat as an engine-artifact suspect.
2. Payment dialog (56): shared dialog concerns (placement, scrim, close overlap) apply. Verify modal behavior in the Tauri WebView first (shared priority 2).
3. Detail (66): no defect listed; collect child report differences before change.
4. List (60): verify rows render with an allowed instrument before any list change (virtualizer suspect).

## Acceptance (later)
- Edit dialog content rendered and captured (Tauri or second engine) before it is scored.
- Payment dialog: placement, scrim and close control verified in the Tauri WebView.
- Light and dark, 375/768/1280; Designer re-review gives new scores.

## Unverified
- Edit dialog render (blank); dialog placement (engine suspect); WCAG; full-page.

## Per-file findings (later desktop review, verbatim)

Canonical per-file table: `evidence/desktop-review-per-file.md`. Scores are provisional, Obscura, not confirmed bugs.

| Capture | Score | Differences | Suggestions | Status |
|---|---|---|---|---|
| `vendors--list--1280-light.png` | 60 | rows absent; icon clipped | verify rows; action padding | verdict JSON written (revise) |
| `vendors--new-dialog--1280-light.png` | 56 | label clipped; kbd overlaps; inline form | fix verified button width; do not mandate overlay without spec | verdict JSON written (revise) |
| `vendors--detail-1--1280-light.png` | 66 | action overlap | 8px action gap | verdict JSON written (revise) |
| `vendors--detail-1-edit-dialog--1280-light.png` | UNSCORED | blank image | recapture,NO verdict JSON | UNSCORED: no verdict JSON; recapture pending Designer |
| `vendors--detail-1-payment-dialog--1280-light.png` | 56 | no scrim; fullpayable/action overflow | verify dialog engine; field group sizing | verdict JSON written (revise) |

## Responsive, dark and recapture findings (integration; verbatim from verdict JSON)

Canonical JSON: `evidence/verdicts/`. Provisional: Obscura, first viewport, internal DESIGN.md consistency; WCAG unmeasured. Source column names the session that produced the value.

| Capture | Score | Verdict | Differences | Suggestions | Source |
|---|---|---|---|---|---|
| `vendors--list--375-light.png` | 62 | revise | Vendors rows not rendered (provisional, verify) (-6); Filter chips ~28px high, below 44px target for interactive chips (-4); Top nav labels clipped (-4); New vendor button nested under title, not in action row (-4) | Verify rows in Tauri; 44px chip height; Nav fallback | IntegrityVerifier |
| `recapture--vendors--detail-1-edit-dialog--1280-light.png` | 60 | revise | Edit vendor dialog renders inline at top-left, overlapping the Ledger heading, not centered with a scrim.; Save button sits at the viewport bottom edge, partly clipped (Ctrl+S hint cut).; Opening balance and Phone fields show values with text top-aligned in the input box. | Confirm InlineDialog opens as a modal in WebView; if not, that is a real placement defect.; Keep dialog actions inside the viewport: scroll the dialog body and pin Save/Cancel. | Recapture session |

## Native (Tauri) evidence — preferred where it applies (proposal; see `native-plans.md`)

- `audit-vendor-detail-dark-1280` **90 pass** (corrected from 88 revise; the dash-to-zero deduction is withdrawn under the shared Money convention, `Money.tsx` lines 9 and 17). No plan. Missing values are never converted to zero.
- `audit-focus-ring-tab-vendor-dark-1280` 89 revise: G-vendor-form-dialog (`VendorForm.tsx`, `InlineDialog.tsx`): nested inner border; Phone focus ring visible (visual; AX not read).
