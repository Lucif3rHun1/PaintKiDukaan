# Native scoring corrections — receipt

Status: **Applied; history retained.** Source: Designer corrections (session `ses_dd534ec72ffeGgleTTVgNzB8iT`, final JSON block; raw in `../reports/native-designer-corrections-session.md`) and Final Verifier acceptance (session `ses_dd6e51994ffedY3UkCiRxPX3pO`; raw in `../reports/native-verifier-acceptance-session.md`; verdict ACCEPT for the 20-verdict package with one metadata fix).

Three verdicts changed. The other 17 are unchanged.

| Capture (PNG, same stem) | Original (historical) | Corrected (canonical native) | Basis |
|---|---|---|---|
| `audit-vendor-detail-dark-1280.png` | 88 revise | 90 pass | Dash-to-zero is the shared Money convention (`src/components/ui/Money.tsx` lines 9 and 17). Deduction withdrawn. Not a defect. |
| `audit-customer-detail-dark-1280.png` | 87 revise | 88 revise | Dash deduction withdrawn (same convention). Only the Received sub-line wrap remains (minor, 2 points). |
| `audit-customer-payment-dialog-dark-1280.png` | 89 revise | 90 pass | Default Amount 0.00 is intentional (no spec says otherwise). Caret overlap unverified, not deducted. |

Effective counts after correction: **6 pass, 14 revise, 0 fail** (earlier 4 pass, 16 revise). The expected 5/15 was not reached because the payment dialog also moves to pass.

Original JSON (historical, verbatim from the earlier native review; not canonical):

`audit-vendor-detail-dark-1280.json` (original):
```json
{"score": 88, "verdict": "revise", "category_match": true, "differences": ["KPI cards 'Payable' and 'Opening' show bare '—' with no zero or empty copy", "Ledger shows only opening and closing rows, footer explains empty period"], "suggestions": ["Show ₹0.00 or short empty copy under dash KPIs"], "reasoning": "Header, Pay vendor primary (F7) and KPI row match customer detail pattern."}
```

`audit-customer-detail-dark-1280.json` (original):
```json
{"score": 87, "verdict": "revise", "category_match": true, "differences": ["'Balance due' KPI shows bare '—' instead of zero amount", "'Received' sub-line wraps: 'Payments ₹0.00' onto second line"], "suggestions": ["Show ₹0.00 for zero balance", "Put Received sub-line on one line or in grid"], "reasoning": "Hierarchy and action set are consistent with vendor detail; KPI copy needs fixing."}
```

`audit-customer-payment-dialog-dark-1280.json` (original):
```json
{"score": 89, "verdict": "revise", "category_match": true, "differences": ["Caret glyph overlaps digits of Amount (0.00) and balance (₹2,450.00); may be capture-only", "Amount defaults to 0.00, not balance; Full balance (Alt+F) present"], "suggestions": ["Confirm caret overlap in live view; keep default unless product says otherwise"], "reasoning": "Real native dim backdrop (not an Obscura artifact); modal structure, mode radios and primary/cancel actions are correct."}
```

Withdrawn proposals (history, not deleted): vendor "show ₹0.00 under dash KPIs"; customer "show ₹0.00 for zero balance" and its dash deduction; payment dialog default-amount and caret deductions. Superseded: the header-icon (F2) contrast figure (4.76:1 is a muted-foreground calculation that does not apply to the real icon; see `../pages/native-plans.md`). The ItemForm overlap candidate fix is re-scoped to the inner select, cause unverified.

Scope limit: this receipt records the correction only. It does not grant product acceptance. Native batch 2 (General) is in flight and is not part of this receipt.

## Errata 2026-11-30 — cross-batch alignment (Designer `ses_dd534ec72ffeGgleTTVgNzB8iT`, latest; raw in `../reports/native-batch2-designer-session.md` is batch 2 only; errata text is part 11 of the same export)

Four first-batch captures changed. The other 16 are unchanged. Batch 2 is unchanged.

| Capture | Prior (historical) | Corrected (canonical native) | Basis (source-checked by the Designer) |
|---|---|---|---|
| `audit-catalog-brands-bottom-dark-1280.png` | 88 revise | 90 pass | Settings chevron withdrawn (hover/group state, not proven stray). |
| `audit-catalog-brands-top-dark-1280.png` | 87 revise | 90 pass | 'Asian Paints'/'AP' are placeholders (`BrandAdmin.tsx:249,266`), not stored values; the double vertical scroll is the contained table pane (`DataTable.tsx:72` shared container). |
| `audit-items-list-dark-1024.png` | 84 revise | 90 pass | STOCK column reachable by the contained scroll and its value (19 pcs) visible; no accidental clip. |
| `audit-sales-list-populated-dark-1280.png` | 84 revise | 88 revise | Same surface and layout as batch-2 `native-batch2-sales-list-1280-dark.png` (88 revise). Customer truncation is polish with contained scroll. |

First batch totals now **9 pass, 11 revise, 0 fail** (previously 6 pass, 14 revise; earlier 4 pass, 16 revise). Prior values stay in this receipt as history. Withdrawn recommendations: placeholder-as-value fixes, nested-scroll fix, chevron-stray fix, Items 1024 horizontal-scroll-alone fix, and a no-scroll mandate for the sales list.


## Native batch 3 / 3B and FINAL cumulative (appended 2026-11-30; append-only receipt)

- Native batch 2 `native-batch2-returns-list-1280-dark`: 88 revise -> **90 pass**. Earlier REFUNDED clipping finding withdrawn: PNG read shows REFUNDED reached through deliberate, contained horizontal scroll. Batch-2 totals: 21/7 -> **22/6**.
- Native batch 3 `native-batch3-returns-list-1280-dark`: earlier 88 revise -> **90 pass** (same reason).
- Bell claim withdrawn: `audit-items-list-light-1280.json` text changed to lock-only; `audit-dashboard-light-1280.json` lock wording updated; `pages/native-plans.md` and `pages/dashboard.md` bell text removed. Bell measured ratio 20.34.
- Lock icon measured from raw PNG pixels (PIL 12.2.0; crop x 1225–1270, y 40–80; darkest 248,250,252 vs 255,255,255): contrast **1.05**, on `audit-dashboard-light-1280.png`, `audit-items-list-light-1280.png`, `native-batch3-customers-light-1280.png`. Non-text comparison vs 3:1 only; live computed colour not measured.
- Batch 3: 18 eligible = 13 pass, 5 revise (`native-batch3-stock-report` 86, `customers-light` 86, `reports-top` 82, `customer-detail` 88, `sales-new` 86); 5 excluded.
- Batch 3B: 11 eligible = 11 pass; 2 excluded (sale-menu open/space, menu not open).
- FINAL cumulative native scored: 77 = 55 pass, 22 revise, 0 fail (20 + 28 + 18 + 11). These are verdicts, not 77 unique pages.
- Earlier cumulative figures (48 = 30/18 at the batch-2 timestamp) are superseded history.
