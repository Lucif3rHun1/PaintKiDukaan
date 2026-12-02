# Native FINAL — review (14 frames persisted)

Status: **Persisted.** Reviewer: Designer `ses_dd534ec72ffeGgleTTVgNzB8iT` (FINAL). Index: `native-final-verdicts/index.md`. Plans: `../pages/native-final-plans.md`. Visual judgments only; not WCAG; not product acceptance. Native package is not an overall product or security pass.

## Scores

- Native FINAL: 14 scored, 7 pass, 7 revise, 0 fail.
- Combined native: 82 + 14 = **96 = 66 pass, 30 revise, 0 fail**. Verdict count, not unique pages.
- Under-90 native entries: 30 (23 earlier + 7 here). All mapped to plans; see plans file.
- Separate: canonical Obscura 106 (historical); old security fixtures 24 (8 pass, 16 revise); wizard fixtures 24 (16 pass, 8 revise).

## Per-frame findings (Designer text, persisted verbatim in JSON)

- `native-final-01-reports-stock-dark-1280`: 86 revise. 'By group' side panel clipped at right viewport edge with horizontal scrollbar at bottom (same pattern as batch-3 stock-report)
- `native-final-02-sales-list-dark-1280`: 88 revise. Customer column truncated 'Test Custome…' (same as earlier sales-list); Paid and Balance visible
- `native-final-03-sales-fbill-filter-dark-1280`: 88 revise. Same Customer truncation; selected filter chip is not visibly distinct in this frame (not deducted, noted)
- `native-final-04-fbill-detail-edit-entry-dark-1280`: 88 revise. Customer account balance and document balance both use the label 'Balance due', although their values can legitimately differ
- `native-final-05-fbill-edit-prefilled-dark-1280`: 80 revise. Cart table overflows its card: Stock/Rate/Amount columns cut at right with inner horizontal scrollbar; Amount not visible inside cart
- `native-final-06-unsaved-changes-guard-dark-1280`: 90 pass. None material. Discard in red destructive tone matches consequence
- `native-final-07-stock-adjust-dialog-dark-1280`: 90 pass. None material. Empty Qty and unset Reason are required-state values, not defects
- `native-final-08-archive-dialog-dark-1280`: 84 revise. Close (X) control sits on the end of body text line ('…from search and'): body text runs under the close button
- `native-final-09-pde-step1-optin-dark-1280`: 90 pass. None material
- `native-final-10-pde-step2-decoypin-dark-1280`: 90 pass. None material. Masked PIN dots not scored
- `native-final-11-pde-step3-duresspin-dark-1280`: 90 pass. None material. Warning callout in red is intentional for emergency-PIN consequence
- `native-final-12-pde-step4-fakedata-dark-1280`: 90 pass. None material. Default 'Sunrise Paints' is product default, unedited
- `native-final-13-pde-step5-confirm-dark-1280`: 90 pass. None material. 'Set up fake shop' below fold is expected contained scroll
- `native-final-14-pde-still-disabled-dark-1280`: 87 revise. Delete timeout slider shows '0 min' between 'Min 1 min' and '30 min' (visible label contradiction; binding not verified)

## Guards and scope (manifest, parent-verified)

- No save, archive, PDE activation, print, export or new FBill. FBL/30-11-2026/101 was existing and reused.
- Source guards in the manifest: `SaleDetailPage.tsx` 134–139 (Edit only for `fbill`); `edit.rs` 87–93 (rejects non-fbill). Normal Sale EDIT absent by design, not a returned-bill bug.
- PDE: `provisionDecoyDb` never invoked. Final card Disabled.

## Raw disk count

142 PNG in `native-tauri/` = 102 (old scoped families, scored 77) + 5 (`native-batch3c-*`, scored) + 15 (preliminary, unscored) + 14 (`native-final-*`, scored here) + 6 (`native-batch3d-*`, orphans, **UNREVIEWED / UNSCORED**, excluded from 96). Do not claim all 142 viewed.

## Cleanup

Four probe files removed after hash capture (`contact.png`, `keep-0001.png`, `metadata.json`, `t.txt`). Canonical frames intact. See `native-tauri/RUNTIME-CLEANUP.md`. Read-only check at this pass: PIDs 78182 and 76282 gone; no listener on 1420, 1421 or 1422. SIGTERM used, not `cmd_quit_app`; SQLite WAL on next launch UNVERIFIED.

## Limits (not claimed)

- Live Owner PIN, recovery and PDE mechanisms: UNVERIFIED. Native view does not prove them.
- FirstLaunch step-6 Settings view uses the same component; not a live first-launch transition.
- Full frontend suite (590/69), lint, tsc and build: parent-reported; not re-run by this writer.
- Security findings O1–O10 remain DRAFT and unfixed.
