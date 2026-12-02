# Native batch 3C — action plan for under-90 capture (PROPOSAL)

Status: **PROPOSAL, not implementation.** One under-90 item (88 revise). Source of truth: Designer review. Shared-kit rule: existing local kit only; no new palette, no framework rewrite, no global `DataTable` min-width.

## 1. `native-batch3c-dayclose-after-close-1280-dark.png` — 88 revise

- **Observed:** the bills table Customer column truncates `Test Custome…` (same pattern as batch-1 `sales-list`). Status is reachable only by contained horizontal scroll; that scroll is EXPECTED and is not a defect.
- **Source:** UNVERIFIED exact file. Candidate: the Day Close detail bills table, which uses the shared `DataList` (locate by the visible "Closed" / "Matched" header before editing).
- **Plan:** inspect the existing Customer column definition and its width before proposing any change. A local flexible width for that one column is the candidate. No global min-width, no table redesign, and keep the contained scroll so Status remains reachable.
- **Acceptance:** at 1280 dark, the Customer name is readable or truncation is deliberate and visible; Status stays reachable by the contained scroll; other columns unchanged in other captures.
- **Shared cause:** batch-1 `sales-list` customer truncation (planned once in `native-plans.md`; re-check after a fix there).
