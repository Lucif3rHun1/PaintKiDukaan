# Latest desktop review — summary (provisional)

Status: **PROVISIONAL. HISTORICAL parent-supplied summary** (canonical: the `verdicts/` folder (files named by capture stem), `scoring-corrections.md`). Scores are Obscura-engine, first-viewport, internal DESIGN.md consistency only. No WCAG measurement, no full-page coverage, no Tauri WebView confirmation. Nothing here is accepted. Suspected overlaps, native dialog placement and virtualizer gaps are **suspects, not confirmed bugs**.

Designer session: `ses_dd7b0093bffeVsq0pUKxZUlgWX`.

## 1. Report retrieval — BLOCKED

- The child report text was **not** retrieved. The available session tools (`session_move`, `session_rename`, worktree and MCP-resource calls) cannot read a child session's messages.
- Exact missing input: the child's full desktop report text (per-capture differences and suggestions, and the category_match value for each reviewed capture). The parent message supplied scores and priorities only.
- Consequence: the 62 scores below are **parent-supplied summary values**. No per-capture `differences` or `suggestions` exist in this writer's inputs, so no new six-key verdict JSON was written for them. Writing them would invent defect text.

## 2. Counts

| Set | Count | Meaning |
|---|---|---|
| Normal desktop 1280 light viewed | 64 | 62 scored + 2 unscored |
| Scored | 62 | includes 5 earlier desktop reviews already in `verdicts/` |
| Unscored | 2 | vendor edit (blank); formulas new (wrong route) |
| Probes viewed, not meaningful | 4 | not identified in the parent summary |
| Mobile/tablet/dark not viewed by this review | 30 | earlier verdicts covered dashboard dark (76, now 78) and items 375 (50, now 62); see `scoring-corrections.md` |
| Probes not viewed | 10 | separate lane |

Totals: 64 + 4 + 30 + 10 = 108 (all PNGs in `evidence/captures/`). Scores are not the same as verification.

## 3. Scores by surface (desktop 1280 light, parent-supplied)

| Surface | Score(s) | Capture stems (mapped by name) |
|---|---|---|
| Sales list | 55 (list), 55 (bill), 50 (unpaid), 50 (quotation), 50 (fbill) | `sales--list--1280-light`, `sales--list--kind-*--1280-light` |
| Sales new | 80 | `sales--new--1280-light` |
| Sales edit | 50 (edit-1), 50 (edit-2) | `sales--edit-1--1280-light`, `sales--edit-2-past--1280-light` |
| Sales detail | UNVERIFIED (historical 58 superseded) (detail-1), 58 (detail-1 actions), 60 (detail-2) | `sales--detail-1--1280-light`, `sales--detail-1-actions--1280-light`, `sales--detail-2--1280-light` |
| Inward | 60 (list), 80 (new), 58 (detail, two entries implied by count) | `inward--list--1280-light`, `inward--new--1280-light`; detail stems **not confirmed** |
| Customers | 62 (list), 60 (new dialog), 74 (detail-1), 58 (payment dialog), 54 (edit dialog), 74 (more actions) | `customers--*--1280-light` |
| Vendors | 60 (list), 56 (new dialog), 66 (detail-1), 56 (payment dialog); edit **UNSCORED** (blank) | `vendors--*--1280-light`; edit stem `vendors--detail-1-edit-dialog--1280-light` (inferred) |
| Items | 52 (list), 74 (new), 56 (detail-1), 72 (edit-1) | `items--*--1280-light` |
| Formulas | 60 (list), 62 (detail-1); new **UNSCORED** (wrong route) | `formulas--list`, `formulas--detail-1`; new stem `formulas--new--1280-light` (inferred) |
| Returns | 60 (list), 56 (new), 56 (detail-1) | `returns--*--1280-light` |
| Day close | 66 (list), 78 (new), 74 (closed 2026-11-27), 60 (open 2026-11-29) | `day-close--*--1280-light` |
| Barcodes | 56 | `barcodes--1280-light` |
| Logs | 40 (**fail**) | `logs--1280-light` |
| Health | 82 | `health--1280-light` |
| Not found | 70 | `not-found--1280-light` |
| Dashboard | 78 (business), 74 (stock) | `dashboard--business--1280-light`, `dashboard--stock--1280-light` |
| Reports | 70 (sales), 52 (inventory), 70 (customers) | `reports--*--1280-light` |
| Settings | security 66; catalog units 64, customer-types 64, brands 60, categories 62, locations 66; shop-info 72; theme 76; backup 74; devices 58; users 56; updates 76; printers 70; scanner 70; owner-security 72 | `settings--*--1280-light` |

Mapping notes:
- Stems are inferred from capture names. Where the parent summary did not name a file, the inference is labeled.
- Inward detail: resolved by the later per-file list. `inward--detail-1` and `inward--detail-2` are both 58.
- Sales detail-1 and detail-1 actions are separate entries, both 58, per the per-file list. The actions capture's menu did not open (ACTION STATE NOT VERIFIED).

## 4. Verdict-file disagreement (recorded, not overwritten)

- `customers--detail-1-payment-dialog--1280-light`: HISTORICAL earlier verdict 58 with `category_match: true` is SUPERSEDED by canonical 64, `category_match: false` (IntegrityVerifier).
- Resolved: the IntegrityVerifier value (64, false) is canonical. The per-file list gave no category value for this stem; no disagreement remains open.
- Action: Designer to supply the later value and the reason before either verdict is treated as settled.

## 5. Shared priorities (proposal; each item needs source confirmation)

1. **Logs bounded text.** Logs scored 40 (fail). Long and unbroken messages need a bounded, scrollable message cell. Confirm the source of the overflow before changing layout.
2. **Shared dialogs — verify engine first.** Dialog placement, scrim, and close-button overlap seen across customer and vendor dialogs may be engine artifacts. Confirm in the Tauri WebView before any dialog change. Do not promote to confirmed bugs.
3. **Detail tables and cart overflow.** Detail pages (sales detail, vendor detail, returns detail, items detail) and the sales cart show overflow at 1280. Measure column widths and overflow containers before change.
4. **Settings minimum width.** Settings panels lose layout below a minimum width. Measure the minimum-width setting of the settings content container.
5. **Catalog active state.** Catalog tab active state is not clearly distinct. Measure the active tab against the inactive tab (contrast unmeasured).
6. **Tight actions.** Action clusters (sales detail actions, customer more-actions) are tight. Measure gap and target size (DESIGN.md section 5, 44px primary targets).
7. **Stock report overflow.** Reports inventory (52) overflows its table. Measure the table container and the long-label columns.
8. **Barcode hint.** Barcodes (56) hint text is weak or clipped. Measure hint text placement and size.
9. **Sales cash/paid line — resolved, not a defect.** Source/runtime shows no mismatch (see `scoring-corrections.md` section 3). Label clarity is a proposal only.

Acceptance for each item: light and dark at 375, 768, 1280; measured geometry; WCAG AA measured; re-capture and Designer re-review for new scores. This summary sets no new scores.

## 6. Unviewed and remaining

- 15 `recapture--*` files now sit in `evidence/captures/` (6 existed at the per-file list; 9 added later by another lane). All are captured, unscored, pending Designer review; none are reviewed or scored here (see `manifest.md`).

- 30 mobile/tablet/dark captures not viewed by this review (separate lane).
- 10 probes not viewed (separate lane).
- 4 probes viewed but not meaningful; not identified in the parent summary.
- Full child report text: BLOCKED (section 1).
- Engine differences (Obscura vs Tauri WebView): unverified.
- WCAG contrast: unmeasured.
- Full-page: unsupported; first viewport only.
