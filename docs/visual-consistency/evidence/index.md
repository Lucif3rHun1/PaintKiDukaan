# Evidence index (Final Verifier adjudication applied)

Status: **PROVISIONAL.** Obscura-engine, first viewport unless noted, DESIGN.md baseline 90. Not acceptance. Summary: `../README.md`.

| Path | Contents | Count (current disk) |
|---|---|---|
| `captures/` | All PNG captures by filename; images kept | 123 |
| `manifest.md` | One row per PNG: dimensions, status, SHA-256 | 123 rows |
| `verdicts/` | Canonical six-key verdict JSON (image filename outside the object) | 106 (102 capture + 4 earlier evidence) |
| `proposed-verdicts/` | ARCHIVED, SUPERSEDED proposals (not canonical) | 4 |
| `scoring-corrections.md` | History, adjudication (§9 current), count reconciliation | — |
| `recapture-review.md` | Recapture verdicts; duplicate and unscored list; current adjudication section | 9 scored + 1 duplicate + 5 unscored |
| `responsive-review.md` | 375, 768, dark verdicts (schema-repaired) | — |
| `desktop-review-per-file.md`, `desktop-review-summary.md` | HISTORICAL parent-supplied desktop values | — |
| `reports/` | Raw assistant text from the exported sessions, hash-headed | 5 files |
| `contrast-audit.json`, `contrast-audit.md` | Tester static token audit: light 63/69 pass (6 FAIL), dark 65/68 pass (3 FAIL). Not written by the docs pass | — |
| `native-verdicts/` | Native Tauri Designer verdicts (20 JSON + `index.md` + `SCORING-CORRECTIONS.md`), baseline 90; preferred over Obscura where they overlap | 9 pass, 11 revise (first batch, after errata; history in SCORING-CORRECTIONS.md) |
| `native-review.md` | Native review summary, supersession and cross-batch totals | 77 scored: 55 pass, 22 revise (FINAL, timestamped) |
| `native-batch2-verdicts/` | Native batch 2 FINAL: 28 eligible verdict JSON + `index.md` (46 files, 18 excluded with reasons, SHA-256) | 22 pass, 6 revise (after returns-list correction) |
| `native-batch3-verdicts/` | Native batch 3: 18 eligible verdict JSON + `index.md` (23 PNG on disk, 5 excluded; 2 manifest rows without PNG) | 13 pass, 5 revise |
| `native-batch3b-verdicts/` | Native batch 3B: 11 eligible verdict JSON + `index.md` (13 PNG, 2 excluded) | 11 pass, 0 revise |
| `native-final-verdicts/` | Native FINAL: 14 eligible verdict JSON + `index.md` (14 frames, 1280x800) | 7 pass, 7 revise |
| `native-batch3c-verdicts/`
| `security-wizard-verdicts/` | Security wizard fixtures (DEV widget, Obscura): 24 verdict JSON + `index.md`, separate from the old 24 security-fixture set and from native | 16 pass, 8 revise |

| `native-raw-inventory.md` | Every batch PNG (107 across 5 families) with dimensions and SHA-256; 15 unscored preliminary files listed separately | 82 scored, 25 excluded |
| `security-fixture-verdicts/` | Designer security fixture verdicts (24 JSON + `index.md`), normalized to baseline 90, separate from the canonical 106 | 8 pass, 16 revise |
| `runtime-measurements/` | General runtime measurements, rendered contrast, scroll geometry, engine-gap control. Not written by the docs pass | 15 PNG captures; 41 fixture PNG under `security-fixtures/`; 1 control PNG |

## Earlier provisional captures (outside `captures/`)

| File | Score | Verdict JSON |
|---|---|---|
| `showcase-probe.png` | 74 | `verdicts/showcase-probe-1280-light.json` |
| `showcase-1280-dark.png` | 72 | `verdicts/showcase-1280-dark.json` |
| `showcase-375.png` | 76 | `verdicts/showcase-375.json` |
| `locked-1280.png` | 70 | `verdicts/locked-1280.json` |

## Notes

- A verdict exists only for a capture a reviewer viewed. A file without a verdict is captured, not scored.
- The brands part-2 image is byte-identical to part-1 and has no canonical verdict.
- Source-folder captures not copied (`showcase-1280-full.png`, `notfound-375.png`) remain outside this set.
