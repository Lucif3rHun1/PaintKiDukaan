# Settings (11 pages plus catalog tabs) — per-page plan (proposal)

Status: **PROPOSAL, not implementation.** Desktop 1280 light scores, Obscura, provisional, first viewport. Canonical routes are in `../pages/unscored-routes.md` section 2 (from `src/shell/routing.ts`).

## Scores (desktop 1280 light)
| Page | Score | Capture |
|---|---|---|
| Security (`system/security`) | 66 | `settings--security--1280-light.png` |
| Owner security (`system/owner-security`) | 72 | `settings--owner-security--1280-light.png` |
| Shop info (`shop/shop-info`) | 72 | `settings--shop-info--1280-light.png` |
| Theme (`system/theme`) | 76 | `settings--theme--1280-light.png` |
| Backup (`system/backup`) | 74 | `settings--backup--1280-light.png` |
| Updates (`system/updates`) | 76 | `settings--updates--1280-light.png` |
| Devices (`team/devices`) | 58 | `settings--devices--1280-light.png` |
| Users (`team/users`) | 56 | `settings--users--1280-light.png` |
| Printers (`printing/printers`) | 70 | `settings--printers--1280-light.png` |
| Scanner (`printing/scanner`) | 70 | `settings--scanner--1280-light.png` |
| Catalog units | 64 | `settings--catalog--units--1280-light.png` |
| Catalog customer-types | 64 | `settings--catalog--customer-types--1280-light.png` |
| Catalog brands | 60 | `settings--catalog--brands--1280-light.png` |
| Catalog categories | 62 | `settings--catalog--categories--1280-light.png` |
| Catalog locations | 66 | `settings--catalog--locations--1280-light.png` |

Catalog is `#/settings/catalog/catalog?tab=brands|categories|units|locations|customer-types`.

## Observed (parent summary)
- Minimum width: settings content loses layout below a minimum width.
- Catalog active state: active tab is not clearly distinct.
- Tight actions in settings forms.

## Plan
1. Minimum width: measure the settings content container's min-width and the point where controls clip, at 768 and 1280. Propose one container minimum rather than per-page widths.
2. Catalog active state: measure active versus inactive tab (fill, border, text) at 1280. Contrast unmeasured; measure before choosing a token.
3. Tight actions: measure the gap between form actions (save, cancel, destructive) and their target size (44px primary, DESIGN.md section 5).
4. Users (56) and devices (58) are lowest: collect child report differences before change.

## Acceptance (later)
- Settings content has no clipping at the agreed minimum width, measured.
- Catalog active tab distinct from inactive at 1280 light and dark; contrast measured.
- Form action gaps and target sizes measured.
- Light and dark, 375/768/1280; Designer re-review gives new scores.

## Unverified
- Owner-only and role-hidden fields; WCAG; redirect targets (currency, hardware, customer-types, locations, master-health) not re-captured here.

## Per-file findings (later desktop review, verbatim)

Canonical per-file table: `evidence/desktop-review-per-file.md`. Scores are provisional, Obscura, not confirmed bugs.

| Capture | Score | Differences | Suggestions | Status |
|---|---|---|---|---|
| `settings--security--1280-light.png` | 66 | scale 0min vs minimum 1min; label offset | verify scale semantics; align labels | verdict JSON written (revise) |
| `settings--catalog--units--1280-light.png` | 64 | badge overlaps customer-types; active tab weak; ellipsis | badge position/active state | verdict JSON written (revise) |
| `settings--catalog--customer-types--1280-light.png` | 64 | badge overlaps; active weak | same shared tabs | verdict JSON written (revise) |
| `settings--catalog--brands--1280-light.png` | 60 | narrow table; badge overlap; active weak | table width/tabs | verdict JSON written (revise) |
| `settings--catalog--categories--1280-light.png` | 62 | badge overlap; active weak | shared tabs | verdict JSON written (revise) |
| `settings--catalog--locations--1280-light.png` | 66 | badge overlap; active weak | shared tabs | verdict JSON written (revise) |
| `settings--shop-info--1280-light.png` | 72 | Save letter clipped | button padding verify | verdict JSON written (revise) |
| `settings--theme--1280-light.png` | 76 | minimal visual issue | do not invent fix; retain reviewer score provisional | verdict JSON written (revise) |
| `settings--backup--1280-light.png` | 74 | path midtoken wrap | deliberate path wrapping verify | verdict JSON written (revise) |
| `settings--devices--1280-light.png` | 58 | table narrow; emptyicon absent; input collapsed | table/input minwidth; verify icons engine | verdict JSON written (revise) |
| `settings--users--1280-light.png` | 56 | name input ~38px; table narrow | form minwidth | verdict JSON written (revise) |
| `settings--updates--1280-light.png` | 76 | check action alignment | verify alignment | verdict JSON written (revise) |
| `settings--printers--1280-light.png` | 70 | F6 badge clipped | button padding | verdict JSON written (revise) |
| `settings--scanner--1280-light.png` | 70 | high input text; tight Firescan | shared recipe verify | verdict JSON written (revise) |
| `settings--owner-security--1280-light.png` | 72 | minimal issue | no speculative change | verdict JSON written (revise) |

## Responsive, dark and recapture findings (integration; verbatim from verdict JSON)

Canonical JSON: `evidence/verdicts/`. Provisional: Obscura, first viewport, internal DESIGN.md consistency; WCAG unmeasured. Source column names the session that produced the value.

| Capture | Score | Verdict | Differences | Suggestions | Source |
|---|---|---|---|---|---|
| `settings--shop-info--375-light.png` | 84 | revise | Top nav labels clipped (-4); Helper and banner text wraps 3 lines in warning card (-2) | Nav fallback; Shorter banner copy | IntegrityVerifier |
| `settings--theme--375-light.png` | 84 | revise | Top nav labels clipped (-4); Duplicate 'Appearance' heading (page title and section title) weakens §3 hierarchy (-2) | Single heading or distinct section title; Nav fallback | IntegrityVerifier |
| `settings--theme--1280-dark.png` | 86 | revise | Stray small marks at option-tile top corners and card edge (provisional engine artifact) (-4) | Verify edge marks in Tauri; Remove if real | Designer dark |
| `recapture--settings--catalog--brands--1280-light--part-2-of-2.png` | HISTORICAL 64: REMOVED (duplicate of part-1; invalid as bottom) | superseded | canonical for these pixels: 72 on part-1-of-2 |

## Adjudicated actions (canonical; Final Verifier; no UI writes)

Below-90 canonical captures on this page (plan reference):
- `recapture--settings--catalog--brands--1280-light--part-1-of-2.png`: canonical **72 revise** (top viewport; byte-identical to part-2-of-2, which is NOT bottom coverage; the earlier 64 and the 78 proposal are superseded). Actions: give the count pill its own gap or min-width so it does not overlap "Customer types"; set the Brands table to full content width with the existing `DataTable`; give the name column a min width or wrap, with the full name reachable; give the action column room for two `Button`s with a gap; add a clear active-tab indicator (DESIGN.md §6).
- `recapture--settings--backup--1280-light--part-2-of-2.png`: canonical **84 revise** (genuine page-bottom). Action: wrap the scheduled-path value at separators, or truncate with the full path in a title; keep the full path reachable (existing `Button`/text pattern). The earlier 94 pass proposal is superseded.

Superseded history on this page: `recapture--settings--catalog--brands--1280-light--part-2-of-2` (64) is removed from canonical; see `../evidence/scoring-corrections.md`.

## Runtime notes (General; PROPOSAL ONLY)

- Catalog brands bottom: the DOM scrolls, but the bottom screenshot is byte-identical to the top. Not bottom proof. The 84/72 canonical values stand on their images; no bottom coverage is claimed for brands.
- Backup bottom (84 canonical): valid bottom (30 px scroll; pixels change).

## Native (Tauri) evidence — preferred where it applies (proposal; see `native-plans.md`)

- `audit-catalog-brands-bottom-dark-1280` and `audit-catalog-brands-top-dark-1280`: **both 90 pass** (cross-batch errata; prior 88 and 87 are history). Chevron withdrawn; placeholders not stored values; contained table scroll is the shared `DataTable` container. No active plan.
- `audit-settings-appearance-dark-1280` 87 revise; `audit-settings-appearance-dark-1024` 88 revise: group G-settings-appearance (`ThemeSettings.tsx`).
- `audit-settings-shopinfo-dark-1280` 90 pass (no plan; the F1 literal-quote finding is a data check, not design).
