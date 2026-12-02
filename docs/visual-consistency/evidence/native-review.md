# Native (Tauri WebView) review — summary, supersession and cross-batch totals

Status: **PROVISIONAL native visual review. Artifact packages accepted for bounded scope only. Not product approval; not a full native review.** Baseline 90; visual judgments; **not WCAG**.

## Totals (timestamped; each batch stated separately)

| Set | Files | Scored | Pass | Revise | Fail | Notes |
|---|---|---|---|---|---|---|
| First batch (`native-verdicts/`) | 20 `audit-*.png` | 20 | **9** | **11** | 0 | Current after the cross-batch errata. History: 4/16 (original) → 6/14 (corrections) → 9/11 (errata). |
| Batch 2 (`native-batch2-verdicts/`) | 46 `native-batch2-*.png` on disk | 28 eligible | **22** | **6** | 0 | 18 excluded, not scored: 14 route drift + 4 redundant surface (only 1 pair is byte-identical). Earlier 12/16 and 21/7 superseded; returns-list corrected 88 revise -> 90 pass (PNG read: contained scroll reaches REFUNDED). |
| Batch 3 (`native-batch3-verdicts/`) | 23 `native-batch3-*.png` on disk | 18 eligible | **13** | **5** | 0 | 5 excluded (wrong target / redundant). Manifest 25 rows; 2 rows without PNG (not scored). |
| Batch 3B (`native-batch3b-verdicts/`) | 13 `native-batch3b-*.png` | 11 eligible | **11** | **0** | 0 | 2 excluded (sale-menu states, same functional state). |
| Batch 3C (`native-batch3c-verdicts/`) | 5 `native-batch3c-*.png` | 5 eligible | **4** | **1** | 0 | Reviewed by Designer `ses_dd534ec72ffeGgleTTVgNzB8iT`; Customer truncation 88 (contained scroll expected). |
| Native FINAL (`native-final-verdicts/`) | 14 `native-final-*.png` | 14 eligible | **7** | **7** | 0 | Designer `ses_dd534ec72ffeGgleTTVgNzB8iT`; frame 04 = metric labels, not arithmetic. |
| **FINAL cumulative (current)** | 96 scored (82 earlier + 14); PNG on disk 142 incl. 15 preliminary (unscored) and 6 `native-batch3d-*` orphans (UNREVIEWED) | **96** | **66** | **30** | 0 | Verdicts, NOT unique pages. Separate: canonical 106; security fixtures 24 (8P/16R); wizard fixtures 24 (16P/8R). |
| *(prior, superseded)* FINAL 77 | 102 batch PNG | 77 | 55 | 22 | 0 | Kept as history. |

Photos are not unique pages or routes. The combined 48 scored verdicts cover fewer distinct routes than files (several captures are the same surface, for example the sales list in both batches).

Canonical Obscura capture verdicts (106) and security-fixture verdicts (24) are separate and are not added to the native total.

## Source and provenance

- Reviewer for ALL native sets (including batch 3C)
- Designer `ses_dd534ec72ffeGgleTTVgNzB8iT` (earlier detail): original native report;
- Verifier `ses_dd6e51994ffedY3UkCiRxPX3pO`: ACCEPT of the 20-verdict first-batch package (bounded scope). Raw in `reports/native-verifier-acceptance-session.md`.
- Screenshots: `native-tauri/` (General's folder; referenced, not copied or rewritten). Legacy `native-tauri/MANIFEST.md` (PARTIAL, first-batch era) is superseded by `native-tauri/NATIVE-AUDIT-MANIFEST.md`. The batch-2 manifest `native-tauri/NATIVE-BATCH2-MANIFEST.md` (partial, 33 files, pre-correction drift metrics, window bounds recorded there) is superseded by `native-batch2-verdicts/index.md`. No raw file was edited.

## Plans

- First batch, 11 active under-90 captures: `pages/native-plans.md`.
- Batch 2, 7 active under-90 captures: `pages/native-batch2-plans.md`.
- Total active under-90 native plan coverage: **18**, with the sales list planned once (it appears in both batches as the same surface).

## Security cross-reference (not a native pixel finding)

- F-33 (`docs/security-audit/findings.md`, HIGH, conditional): destructive-control policy display can disagree with the backend. Source-confirmed by the Security lane and the independent Verifier. Runtime UNVERIFIED; no trigger executed. The native "0 min" label (batch 2, 87) is an independent visual score. It is not scored as HIGH, and pixels do not prove the code defect.
- Data finding F1 (literal quotes): confirmed source, component and IPC bug (`tests/frontend/shop-name-json-setting.test.tsx`, pins). `REMEDIATION-PLAN.md` §15. No source fix implemented.

## Coverage limits

- Health, Logs, Returns-new, Day Close-new and Back, Sales-new bill, Dashboard Stock tab, Owner PIN change, lock screen and light theme are not covered by batch 2 (drift or not captured). The product is not native-complete.
- Scroll-to-bottom captures are absent in batch 2.
- No WCAG or contrast claim. No product fix. No aggregate test count claimed here (pending Final Verifier).
