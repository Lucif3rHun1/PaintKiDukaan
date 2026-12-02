# Native batch 3C — review

Status: **Designer review persisted (Reviewer `ses_dd534ec72ffeGgleTTVgNzB8iT`; GUI producer Native Verifier `ses_dd4805fa0ffevlRYCwLhizc4l5`; user-supplied provenance). Final Verifier after 3D.** Index: `native-batch3c-verdicts/index.md`. Plan: `../pages/native-batch3c-plans.md`.

Scope: 5 native 1280x800 frames, Day Close (form, confirm gate, after-close detail) and Sale detail (returned state, ⋯ action menu). Visual judgments only; not WCAG; not product acceptance.

## Counts

| Item | Value |
|---|---|
| PNG | 5 (all viewed; all eligible) |
| Verdicts | 4 pass, 1 revise, 0 fail |
| Scored native total after 3C | 82 = 59 pass, 23 revise, 0 fail |
| Prior total (3C excluded) | 77 = 55 pass, 22 revise (unchanged) |

## Notes

- Day Close after-close (88): Customer column truncated `Test Custome…`. Contained horizontal scroll keeps Status reachable; the scroll is expected, not a defect. Fix only through a local column change; no global min-width.
- Day Close state is fake data (zero cash, skip backup close, 30 Nov 18:21 historical). No physical funds.
- Sale detail returned state: no Edit on a returned bill is expected. Source guard (verified by parent): `src/pos/sales/SaleDetailPage.tsx` lines 134–139 show Edit only for status `fbill`; `src-tauri/src/commands/sales/edit.rs` lines 87–93 reject non-fbill edits. Not a returned-bill bug.
- Sale ⋯ menu: opened by ArrowDown only. Download PDF, Share, Convert to FBill were not activated. No export or conversion performed.
- Functional F35 (formula F9 commit order): last observed 2500 after Tab control; earlier 0 is historical, not an app improvement. Docs fidelity accepted; see `../../security-audit/evidence/formula-f9-commit-order.md`. Not duplicated here.
- No live secret or security flow is proven by 3C.

## Checks run in this pass

- 5 JSON written; six keys exact; score >= 90 iff pass.
- PNG dims and full SHA-256 from bytes (all 1280x800).
- Markdown links in touched files: checked by script (see final report).

## Remaining

- Batch 3D (in progress) not scored or counted.
- Final Verifier acceptance after 3D.
- Dedicated Day Close and Sale menu coverage beyond these frames: not claimed.
