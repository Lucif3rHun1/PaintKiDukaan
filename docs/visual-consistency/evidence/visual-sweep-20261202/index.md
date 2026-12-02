# Visual sweep 2026-12-02

Staged capture persisted from `/tmp/pkb-vis/` with no edits (JSON `screenshot` paths still point at staging).

- 46 PNG + 37 verdict JSON in this folder (`*.png`, `verdicts/*.json`).
- 6-key schema verified on all 37 JSONs: `score, verdict, category_match, differences, suggestions, reasoning` (plus `screenshot` capture source).
- 36 pass (34 + 2 Logs rescores), 1 revise superseded (page-logs-dark 78 revise, scored against `page-logs-dark2.png`; superseded by Logs rescores 95/94).

## Per-screen scores

| Verdict file | Score | Verdict | Capture source |
| --- | --- | --- | --- |
| dashboard-business-dark.json | 96 | pass | unlocked.png |
| dashboard-business-light.json | 95 | pass | dashboard-business-light.png |
| dashboard-stock-dark.json | 93 | pass | dashboard-stock-dark.png |
| dashboard-stock-light.json | 95 | pass | dashboard-stock-light.png |
| page-barcodes-dark.json | 94 | pass | page-barcodes-dark.png |
| page-customers-dark.json | 95 | pass | page-customers-dark.png |
| page-dayclose-dark.json | 94 | pass | page-dayclose-dark.png |
| page-formulas-dark.json | 95 | pass | page-formulas-dark.png |
| page-health-dark.json | 93 | pass | page-health-dark.png |
| page-inward-dark.json | 95 | pass | page-inward-dark.png |
| page-items-dark.json | 95 | pass | page-items-dark.png |
| page-logs-dark.json | 78 | revise | page-logs-dark2.png |
| page-outstanding-dark.json | 94 | pass | page-reports-outstanding-dark.png |
| page-reports-dark.json | 94 | pass | page-reports-dark.png |
| page-reports-stock-dark.json | 93 | pass | page-reports-stock-dark.png |
| page-returns-dark.json | 90 | pass | page-returns-dark.png |
| page-sales-dark.json | 94 | pass | page-sales-dark.png |
| page-stock-dark.json | 93 | pass | page-stock-dark.png |
| page-vendors-dark.json | 95 | pass | page-vendors-dark.png |
| settings-appearance-dark.json | 96 | pass | settings-appearance-dark.png |
| settings-appearance-light.json | 96 | pass | settings-appearance-light.png |
| settings-backup-dark.json | 93 | pass | settings-backup-dark.png |
| settings-catalog-brands-dark.json | 95 | pass | settings-catalog-dark.png |
| settings-catalog-categories-dark.json | 94 | pass | settings-catalog-categories-dark.png |
| settings-catalog-custtypes-dark.json | 95 | pass | settings-catalog-custtypes-dark.png |
| settings-catalog-locations-dark.json | 94 | pass | settings-catalog-locations-dark.png |
| settings-catalog-units-dark.json | 95 | pass | settings-catalog-units-dark.png |
| settings-devices-dark.json | 94 | pass | settings-devices-dark.png |
| settings-ownerpin-dark.json | 95 | pass | settings-ownerpin-dark.png |
| settings-printers-dark.json | 94 | pass | settings-printers-dark.png |
| settings-scanner-dark.json | 93 | pass | settings-scanner-dark.png |
| settings-security-dark.json | 92 | pass | settings-security-dark.png |
| settings-shop-info-dark.json | 94 | pass | settings-shop-info-dark.png |
| settings-updates-dark.json | 96 | pass | settings-updates-dark.png |
| settings-users-dark.json | 94 | pass | settings-users-dark.png |
| page-logs-dark-rescore3.json | 95 | pass | page-logs-dark-rescore3.png |
| page-logs-light-rescore.json | 94 | pass | page-logs-light-rescore.png |

## Pairing notes

- 4 verdict filenames differ from their capture PNG; pairing resolved via each JSON's `screenshot` field: dashboard-business-dark/unlocked, page-logs-dark/page-logs-dark2, page-outstanding-dark/page-reports-outstanding-dark, settings-catalog-brands-dark/settings-catalog-dark.
- 8 PNGs have no verdict (unscored, kept for context): locked, pin-cleared, pin-digits, pin-entered, pin-state2, pin-state3, settings-appearance-dark2, settings-dark.
