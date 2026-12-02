# Desktop review — per-file findings (later review, verbatim)

Status: **PROVISIONAL. HISTORICAL parent-supplied values** (canonical values: the `verdicts/` folder (files named by capture stem) and `scoring-corrections.md`). Source: the per-file list supplied in the parent message (later desktop review). Engine: Obscura. Internal DESIGN.md consistency only; first viewport; WCAG unmeasured. Engine-artifact suspects are **unconfirmed**. Scores are not acceptance.

Counts (verified against the 64 supplied rows):
- rows: 64; scored: 62; unscored: 2
- earlier verdicts kept as canonical: 4 (sales list, sales new, items list, dashboard business); superseded: 1 (customers payment dialog, now 64/false)
- new verdict JSON written: 57
- logs is the only `fail` (score 40); all other scored rows are `revise`.
- Responsive (mobile/tablet/dark) scores are **not** in this list and are pending a separate integrity checker. 15 `recapture--*` files on disk (6 at the time of the per-file list, 9 added later by another lane) are pending their Designer; none are reviewed here.

| Stem | Score | Verdict | category_match | Differences | Suggestions | Verdict status |
|---|---|---|---|---|---|---|
| `sales--list--1280-light.png` | 55 | revise | true | rows absent despite 2 bills; Quotation label clipped | verify virtualized rows with supported runtime; fit segmented label | earlier verdict kept (not overwritten); later row recorded in desktop-review-per-file.md |
| `sales--list--kind-bill--1280-light.png` | 55 | revise | true | rows absent; Bill clipped | verify rows; fit chip | verdict JSON written (revise) |
| `sales--list--kind-unpaid--1280-light.png` | 50 | revise | true | no zero-result copy | verify empty state rendering then shared EmptyState | verdict JSON written (revise) |
| `sales--list--kind-quotation--1280-light.png` | 50 | revise | true | no empty copy; Quotation clipped | verify empty state; fit chip | verdict JSON written (revise) |
| `sales--list--kind-fbill--1280-light.png` | 50 | revise | true | no empty copy; FBill tight | verify empty state; fit chip | verdict JSON written (revise) |
| `sales--new--1280-light.png` | 80 | revise | true | kbd badges tight; disabled contrast unmeasured | verify badge fit, retain hierarchy | earlier verdict kept (not overwritten); later row recorded in desktop-review-per-file.md |
| `sales--edit-1--1280-light.png` | 50 | revise | true | cart overflows; Disc clipped; back label clipped | contain table horizontal scroll; back label minwidth | verdict JSON written (revise) |
| `sales--edit-2-past--1280-light.png` | 50 | revise | true | same cart Disc clipping | contain cart overflow | verdict JSON written (revise) |
| `sales--detail-1--1280-light.png` | UNVERIFIED (historical 58 superseded; cash-based breakdown not reproducible) | — | — | — | pending visual-only review | no verdict JSON |
| `sales--detail-1-actions--1280-light.png` | 58 | revise | true | menu not actually open | mark ACTION STATE NOT VERIFIED; recapture | verdict JSON written (revise) |
| `sales--detail-2--1280-light.png` | 60 | revise | true | table collapsed; wrapped text | table fullwidth verify engine first | verdict JSON written (revise) |
| `inward--list--1280-light.png` | 60 | revise | true | 2 rows absent; header kbd clipped | verify virtualizer; badge spacing | verdict JSON written (revise) |
| `inward--new--1280-light.png` | 80 | revise | true | scan/newitem tight | verify control spacing | verdict JSON written (revise) |
| `inward--detail-1--1280-light.png` | 58 | revise | true | collapsed table; Qty subline overlaps Cost | table width; subline under item | verdict JSON written (revise) |
| `inward--detail-2--1280-light.png` | 58 | revise | true | same Qty Cost overlap | same shared fix | verdict JSON written (revise) |
| `customers--list--1280-light.png` | 62 | revise | true | filter style differs; rows absent | compare intended filters; verify rows | verdict JSON written (revise) |
| `customers--new-dialog--1280-light.png` | 60 | revise | false | inline form not overlay but readable | verify intended inline pattern before deciding overlay | verdict JSON written (revise) |
| `customers--detail-1--1280-light.png` | 74 | revise | true | actions tight; ledger absent | 8px gaps; verify ledger empty/rendering | verdict JSON written (revise) |
| `customers--detail-1-payment-dialog--1280-light.png` | 64 (SUPERSEDES historical 58/true; canonical 64/false, IntegrityVerifier) | revise | false | no scrim/background bleed; action overflow | confirm native dialog engine behavior; amount row spacing | canonical JSON 64/false (superseded: earlier verdict 58/true) |
| `customers--detail-1-edit-dialog--1280-light.png` | 54 | revise | false | no scrim; background bleed | verify native dialog before changes | verdict JSON written (revise) |
| `customers--detail-1-more-actions--1280-light.png` | 74 | revise | true | menu not open,duplicate detail | recapture menu | verdict JSON written (revise) |
| `vendors--list--1280-light.png` | 60 | revise | true | rows absent; icon clipped | verify rows; action padding | verdict JSON written (revise) |
| `vendors--new-dialog--1280-light.png` | 56 | revise | false | label clipped; kbd overlaps; inline form | fix verified button width; do not mandate overlay without spec | verdict JSON written (revise) |
| `vendors--detail-1--1280-light.png` | 66 | revise | true | action overlap | 8px action gap | verdict JSON written (revise) |
| `vendors--detail-1-edit-dialog--1280-light.png` | UNSCORED | — | — | blank image | recapture,NO verdict JSON | UNSCORED: no verdict JSON; recapture pending Designer |
| `vendors--detail-1-payment-dialog--1280-light.png` | 56 | revise | false | no scrim; fullpayable/action overflow | verify dialog engine; field group sizing | verdict JSON written (revise) |
| `items--list--1280-light.png` | 52 | revise | true | rows absent | verify virtualization | earlier verdict kept (not overwritten); later row recorded in desktop-review-per-file.md |
| `items--new--1280-light.png` | 74 | revise | true | pricing below first viewport | capture lower sections,not automatically defect | verdict JSON written (revise) |
| `items--detail-1--1280-light.png` | 56 | revise | true | Ref overlaps Party; actions overlap; headers clipped | ledger widths; action gaps | verdict JSON written (revise) |
| `items--edit-1--1280-light.png` | 72 | revise | true | barcode preview tight | verify spacing | verdict JSON written (revise) |
| `formulas--list--1280-light.png` | 60 | revise | true | rows absent | verify rows | verdict JSON written (revise) |
| `formulas--new--1280-light.png` | UNSCORED | — | — | list instead of form | recapture,NO verdict JSON | UNSCORED: no verdict JSON; recapture pending Designer |
| `formulas--detail-1--1280-light.png` | 62 | revise | true | date fields ~18px wide | date minwidth | verdict JSON written (revise) |
| `returns--list--1280-light.png` | 60 | revise | true | rows absent; icon clipped | verify rows | verdict JSON written (revise) |
| `returns--new--1280-light.png` | 56 | revise | true | picker top clipped | contain card overflow | verdict JSON written (revise) |
| `returns--detail-1--1280-light.png` | 56 | revise | true | collapsed table; Print clipped | table width/icon padding | verdict JSON written (revise) |
| `day-close--list--1280-light.png` | 66 | revise | true | rows absent | verify rows | verdict JSON written (revise) |
| `day-close--new--1280-light.png` | 78 | revise | true | mono note; muted placeholder unmeasured | verify input recipe | verdict JSON written (revise) |
| `day-close--detail-2026-11-27--1280-light.png` | 74 | revise | true | table below viewport; name truncated | lower capture; column width | verdict JSON written (revise) |
| `day-close--detail-2026-11-29-open--1280-light.png` | 60 | revise | true | empty-state/title differs | align intentional detail pattern | verdict JSON written (revise) |
| `barcodes--1280-light.png` | 56 | revise | true | printer hint overflows; printicon overlaps; grey bar | verify hint containment/icons | verdict JSON written (revise) |
| `logs--1280-light.png` | 40 | fail | true | unbounded encoded message unreadable | clamp/wrap with fulltext expansion and keyboard access | verdict JSON written (fail) |
| `health--1280-light.png` | 82 | revise | true | unknown data values no confirmed visual defect | do not invent fix; provisional score reviewer supplied | verdict JSON written (revise) |
| `not-found--1280-light.png` | 70 | revise | true | dashboard action clipped | button padding verify | verdict JSON written (revise) |
| `dashboard--business--1280-light.png` | 78 | revise | true | metric gaps; name truncates | metric rhythm/name width | earlier verdict kept (not overwritten); later row recorded in desktop-review-per-file.md |
| `dashboard--stock--1280-light.png` | 74 | revise | true | repetitive equal metric wall | review hierarchy not mandatory redesign | verdict JSON written (revise) |
| `reports--sales--1280-light.png` | 70 | revise | true | headers/credit truncated | table widths | verdict JSON written (revise) |
| `reports--inventory--1280-light.png` | 52 | revise | true | group panel exceeds 1280; chip gap | responsive stacking; chip gap | verdict JSON written (revise) |
| `reports--customers--1280-light.png` | 70 | revise | true | empty text style differs | shared empty-state recipe | verdict JSON written (revise) |
| `settings--security--1280-light.png` | 66 | revise | true | scale 0min vs minimum 1min; label offset | verify scale semantics; align labels | verdict JSON written (revise) |
| `settings--catalog--units--1280-light.png` | 64 | revise | true | badge overlaps customer-types; active tab weak; ellipsis | badge position/active state | verdict JSON written (revise) |
| `settings--catalog--customer-types--1280-light.png` | 64 | revise | true | badge overlaps; active weak | same shared tabs | verdict JSON written (revise) |
| `settings--catalog--brands--1280-light.png` | 60 | revise | true | narrow table; badge overlap; active weak | table width/tabs | verdict JSON written (revise) |
| `settings--catalog--categories--1280-light.png` | 62 | revise | true | badge overlap; active weak | shared tabs | verdict JSON written (revise) |
| `settings--catalog--locations--1280-light.png` | 66 | revise | true | badge overlap; active weak | shared tabs | verdict JSON written (revise) |
| `settings--shop-info--1280-light.png` | 72 | revise | true | Save letter clipped | button padding verify | verdict JSON written (revise) |
| `settings--theme--1280-light.png` | 76 | revise | true | minimal visual issue | do not invent fix; retain reviewer score provisional | verdict JSON written (revise) |
| `settings--backup--1280-light.png` | 74 | revise | true | path midtoken wrap | deliberate path wrapping verify | verdict JSON written (revise) |
| `settings--devices--1280-light.png` | 58 | revise | true | table narrow; emptyicon absent; input collapsed | table/input minwidth; verify icons engine | verdict JSON written (revise) |
| `settings--users--1280-light.png` | 56 | revise | true | name input ~38px; table narrow | form minwidth | verdict JSON written (revise) |
| `settings--updates--1280-light.png` | 76 | revise | true | check action alignment | verify alignment | verdict JSON written (revise) |
| `settings--printers--1280-light.png` | 70 | revise | true | F6 badge clipped | button padding | verdict JSON written (revise) |
| `settings--scanner--1280-light.png` | 70 | revise | true | high input text; tight Firescan | shared recipe verify | verdict JSON written (revise) |
| `settings--owner-security--1280-light.png` | 72 | revise | true | minimal issue | no speculative change | verdict JSON written (revise) |

## Existing verdicts kept (not overwritten)

These five stems already have verdict JSON from the earlier Designer review. The later row is recorded here as a separate review.

| Stem | Earlier verdict (kept) | Later row (separate) |
|---|---|---|
| `sales--list--1280-light.png` | 55; differences: empty body despite 2 bills; segmented labels crowded | 55; rows absent despite 2 bills; Quotation label clipped; suggestions: verify virtualized rows with supported runtime; fit segmented label |
| `sales--new--1280-light.png` | 80 (`sales--new--1280-light`); differences: scan input inset/high text | 80; kbd badges tight; disabled contrast unmeasured; suggestions: verify badge fit, retain hierarchy |
| `customers--detail-1-payment-dialog--1280-light.png` | HISTORICAL 58; category_match true (SUPERSEDED by canonical 64, false) | HISTORICAL: no scrim, close overlaps balance, Full balance overflow | superseded (see scoring-corrections.md) |
| `items--list--1280-light.png` | 52; differences: empty body despite 1 item; select chevron offsets | 52; rows absent; suggestions: verify virtualization |
| `dashboard--business--1280-light.png` | 78; differences: metric gap, name truncation, viewport cutoff | 78; metric gaps; name truncates; suggestions: metric rhythm/name width |

**customers--detail-1-payment-dialog (resolved):** the historical earlier verdict (58, `category_match: true`) is superseded by the IntegrityVerifier canonical value 64, `category_match: false` (`evidence/verdicts/customers--detail-1-payment-dialog--1280-light.json`). The per-file list gave no category value for this stem; the disagreement is closed by the IntegrityVerifier value.
