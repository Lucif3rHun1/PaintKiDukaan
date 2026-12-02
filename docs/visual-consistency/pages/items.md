# Items — per-page improvement plan (proposal)

Status: **PROPOSAL, not implementation.** Provisional reviews (all below 90; see tables). Not a verified or accepted page. Route family: `#/items`, `#/items/new`, `#/items/:id`, `#/items/:id/edit` (`unscored-routes.md`).

Scores (provisional, internal DESIGN.md consistency, first viewport only):

| Capture | Score | Verdict | Verdict file |
|---|---|---|---|
| `items--list--1280-light.png` | 52 | revise | `evidence/verdicts/items--list--1280-light.json` |
| `items--list--375-light.png` | 62 | revise (IntegrityVerifier; earlier 50 superseded, see `../evidence/scoring-corrections.md`) | `evidence/verdicts/items--list--375-light.json` |

Other item captures in `evidence/captures/` (`items--list--1280-dark`, `items--list--768-light`, `items--detail-1-*`, `items--edit-1`, `items--new--1280-light`, `items--new-dialog-probe`) are **captured and unscored**.

## Observed (from Designer review of viewed images)

Items list 1280 light (score 52):
1. List body empty although 1 item exists. **ENGINE-ARTIFACT SUSPECT** (virtualized rows). Not a confirmed app bug.
2. Select chevron offset from the text.

Items list 375 light (score 50):
1. Mobile navigation labels fragmented.
2. List body empty (same suspect as above).

## Plan (ordered)

1. **List rendering first.** Confirm the single item renders with an allowed instrument before any list fix. If it renders, drop the empty-body item.
2. **Select chevron.** Measure chevron offset against the shared `Select` (`src/components/ui/Select.tsx`). Propose the fix on the shared recipe, after the Select width and chevron checks in `components-framework-plan.md` section 10 (P1, P5).
3. **Mobile navigation labels (375).** Measure nav label wrapping and 44px targets (DESIGN.md section 5). Shell nav is owned by the shell; confirm the owner before proposing changes.

## Role notes (to confirm in captures, not yet captured)

- Cashier cannot create or edit items.
- Stocker sees items without price fields.
- Owner can archive and adjust stock.

## Acceptance (for later implementation)

- Single item renders in the Tauri WebView list; re-captured at 1280 and 375.
- Select chevron measured aligned to text at 1280 light and dark.
- Mobile nav labels legible at 375 with 44px primary targets measured.
- Role-hidden fields verified per role in captures.
- Designer re-review produces new scores; this file does not set them.

## Unverified

- Engine list rendering; role captures; WCAG; full-page layout.

## Latest desktop review (1280 light, parent-supplied, provisional)

| Capture | Score |
|---|---|
| `items--list--1280-light.png` | 52 (earlier verdict kept) |
| `items--new--1280-light.png` | 74 |
| `items--detail-1--1280-light.png` | 56 |
| `items--edit-1--1280-light.png` | 72 |

Priorities added: detail-1 (56) line and table overflow to be measured against the container; the new-item and edit captures have no differences supplied, so collect child report differences before change. Items list 52 keeps the existing plan (empty-body suspect, select chevron).

## Per-file findings (later desktop review, verbatim)

Canonical per-file table: `evidence/desktop-review-per-file.md`. Scores are provisional, Obscura, not confirmed bugs.

| Capture | Score | Differences | Suggestions | Status |
|---|---|---|---|---|
| `items--list--1280-light.png` | 52 | rows absent | verify virtualization | earlier verdict kept (not overwritten); later row recorded in desktop-review-per-file.md |
| `items--new--1280-light.png` | 74 | pricing below first viewport | capture lower sections,not automatically defect | verdict JSON written (revise) |
| `items--detail-1--1280-light.png` | 56 | Ref overlaps Party; actions overlap; headers clipped | ledger widths; action gaps | verdict JSON written (revise) |
| `items--edit-1--1280-light.png` | 72 | barcode preview tight | verify spacing | verdict JSON written (revise) |

## Responsive, dark and recapture findings (integration; verbatim from verdict JSON)

Canonical JSON: `evidence/verdicts/`. Provisional: Obscura, first viewport, internal DESIGN.md consistency; WCAG unmeasured. Source column names the session that produced the value.

| Capture | Score | Verdict | Differences | Suggestions | Source |
|---|---|---|---|---|---|
| `items--list--375-light.png` | 62 | revise | Top nav labels fragmented ('ashb…','i…','tet…') (-4); Filter chips about 22px high, under 44px primary target (-4, estimated from image); List body empty though 1 item exists (provisional engine suspect, not confirmed) (-20) | Re-capture after nav label fallback; check Obscura font metrics; Measure chip height at 375; 44px for primary mobile actions; Verify rows in Tauri WebView with the 1-item fixture before judging body | IntegrityVerifier |
| `items--list--768-light.png` | 76 | revise | Items rows not rendered (provisional, verify) (-6); 'New item F6' key badge clipped (-4); Top-bar 'New sale' button icon clipped (-4) | Verify rows in Tauri; Badge padding | Designer 768 |
| `items--list--1280-dark.png` | 80 | revise | Items rows not rendered (provisional, verify) (-6); 'New item F6' badge clipped (-4) | Verify rows in Tauri; Badge padding | Designer dark |
| `items--detail-1--375-light.png` | 58 | revise | Metric/info grid overlap: barcode panel covers 'Retail' metric card text (-12); Info grid values truncated: 'Asian…', 'Shop …', '29 N…' (-10); Stock ledger columns overflow (-6); Top nav labels clipped (-4) | Fix stacking so panels do not overlap; single-column info list; Ledger as card list at 375; Nav fallback | IntegrityVerifier |

## Runtime notes (General)

- `items/new` bottom: valid (612 px scroll; pixels change). Pricing sections are below the first viewport; the bottom capture is the evidence for them.

## Native (Tauri) evidence — preferred where it applies (proposal; see `native-plans.md`)

- `audit-items-list-dark-1024`: **90 pass** (errata; prior 84 is history). STOCK column reachable through the contained scroll; value visible. No active plan.
- `audit-item-form-filled-dark-1280` 80 and `audit-item-form-scrolled-bottomsave-dark-1280` 80 revise: G-item-form (`ItemForm.tsx`); Sale Unit select overlaps Units per pack (reported as native defect; source review needed).
- `audit-items-list-light-1280` 86 revise: G-shared-header-icons (faint header icons, F2; not WCAG-measured).
- `audit-item-saved-detail-dark-1280` 90 pass (no plan).
