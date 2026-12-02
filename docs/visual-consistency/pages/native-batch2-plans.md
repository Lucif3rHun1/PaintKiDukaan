# Native batch 2 — plans for the 6 under-90 eligible captures (PROPOSAL; no UI writes)

Status: **PROPOSAL.** Source: FINAL batch-2 review (Designer `ses_dd534ec72ffeGgleTTVgNzB8iT`, part 10). Eligible verdicts: 28 (22 pass, 6 revise, 0 fail after returns-list correction; baseline 90; index `../evidence/native-batch2-verdicts/index.md`). The 14 excluded captures (route drift and redundant surface) are not scored and have no plan. Visual judgments; not WCAG; not product acceptance; native batch 3 is active.

Reuse rule: existing shared components only (`DataTable`, `Select`, `Field`, `Button`, `Card`, `EmptyState`, `MetricCard`, `InlineDialog`). No new kit, palette or component.

Scroll vs clip: contained horizontal scroll inside a table is acceptable if every column is reachable and focusable (accessibility). A deduction is taken only for visible clipping or truncation of needed text.

## Withdrawn batch-2 claims (history kept; not defects)

These were speculative and withdrawn by the Designer after source checks. They are not plans.
- Save F9 vs Fire scan F6 "conflict": distinct actions (`src/shell/routes/settings/HardwareSettings.tsx` lines 313–314 bind F9 save and F6 fire test scan).
- Purple reports and green inward accents: explicit domain accents permitted by DESIGN (`ReportsPage.tsx`, `InwardPage.tsx`).
- Category "Interior Paints" placeholder: a placeholder, not a leftover saved value (`CategoryAdmin.tsx`).
- Plain-text empty states, zero-balance and inline-add contexts: contextual; no mandatory icon or CTA.
- Settings nav chevron: a hover or group state, not proven stray.
- Duplicate headings (Owner PIN, Backup): meaningful hierarchy, not an automatic bug.
- Empty horizontal track: polish only.
- Primary PDE setup CTA: normal when the feature is inactive.
- Financial −145% (purchases as expense): expected computed value. Money `—` for zero: intended shared convention (`Money.tsx`).

## 7 entries: 6 under-90 plus 1 withdrawn

### 1. `native-batch2-settings-security-1280-dark.png` — 87 revise
- Observed (visual): the wipe-timeout slider shows "0 min" between "Min 1 min" and "30 min". This is a visible label contradiction. It stays a **visual** deduction (-3) and is the independent visual score of 87. It is not scored as HIGH and is not a pixel proof of the code defect.
- Source (visual): `src/shell/routes/settings/SystemSettings.tsx`, Safety Settings wipe-timeout input (`wipeTimeout`, `policy.wipe_timeout_minutes`, lines ~399–407).
- Security finding (source, not pixels): **F-33** `[HIGH, conditional]` — "Destructive-control policy shown in the UI can disagree with the backend": [`../../security-audit/findings.md#f-33-destructive-control-policy-shown-in-the-ui-can-disagree-with-the-backend-high-conditional`](../../security-audit/findings.md#f-33-destructive-control-policy-shown-in-the-ui-can-disagree-with-the-backend-high-conditional). Source-confirmed by the Security lane and the independent Verifier (`ses_dd6e51994ffedY3UkCiRxPX3pO`, ACCEPT). The findings describe a missing key (`get_setting` returns `""`, decoded with `??` defaults), non-persistence of `security.*` keys, a `"false"` reverse mismatch, and the `hostile_response` string mismatch.
- Preconditions (from F-33): duress wipe requires a provisioned PDE duress keywrap; hostile wipe requires a hostile score at or above 60 with policy `wipe`.
- Runtime: **UNVERIFIED**. No trigger was executed and no wipe was run. The native batch-2 manifest records PDE disabled and 0 min as a **record**, not a live profile query. PDE being disabled protects only the duress path; the hostile-wipe path is independent of PDE. No claim that the current profile is actively armed.
- Test evidence (reported by the Security lane, not re-run here): the 11-test file for the `get_setting` contract passed (exit 0). The security pins are stated as 10 of 10 passing on current code, which proves the defect rather than a fix. No aggregate suite count is stated here; pending Final Verifier.
- Plan (not a UI change): verify the slider binding and default in source; fix the label only after that. The security remediation (owner gate O6, PROPOSED, not approved) is in the security audit. Do not change wipe behaviour from this design plan.
- Acceptance: visual label sequence consistent with its bound value (source-verified) at 1280 dark. Security acceptance is owned by the security lane and the Verifier.

### 2. `native-batch2-returns-list-1280-dark.png` — 90 pass (CORRECTED; plan withdrawn)
- Earlier 88 revise withdrawn after reading the PNG: REFUNDED is reached through a deliberate, contained horizontal scroll. No trapped overflow.
- No min-width change in `DataTable`. No plan action.

### 3. `native-batch2-sales-list-1280-dark.png` — 88 revise
- Observed: customer name truncated ("Test Custome…") while other columns have slack. Polish with contained scroll.
- Source: `src/pos/sales/SalesListPage.tsx` (shared `DataTable`).
- Plan: a flexible min width on the Customer column; reduce Date spacing. This is a different capture from the batch-1 sales list (88, same surface); the two photos share one plan.
- Acceptance: customer name readable or fully reachable at 1280 dark.

### 4. `native-batch2-inward-new-1280-dark-form.png` — 87 revise
- Observed: the vendor search placeholder "Search vendor by name or phone" is truncated to "phon". Visible text clipping (the placeholder text is cut).
- Source: `src/pos/purchases/InwardPage.tsx` (placeholder at line 289; the vendor field is a `Field`/search control).
- Plan: shorten the placeholder or widen the field using existing `Field` sizing. The green accent is an explicit domain accent and is not a deduction.
- Acceptance: placeholder not clipped at 1280 dark.

### 5. `native-batch2-reports-sales-1280-dark-tab.png` — 82 revise
- Observed: "By brand" and "By customer type" table headers and values are truncated ("B…", "T…", "U…", "R…"). Purple accent withdrawn (explicit domain accent).
- Source: `src/pos/salesReport/ReportsPage.tsx` (shared `DataTable`).
- Plan: a min width for the name columns in `DataTable`; labels wrap or fit. Keep the summary and payment table.
- Acceptance: labels not truncated at 1280 dark.

### 6. `native-batch2-reports-stock-1280-dark-tab.png` — 86 revise
- Observed: the "By group" side panel is clipped at the right edge ("Retail value as of no…"). Financial text partly cut (a scroll exists). The empty-track claim is withdrawn.
- Source: `src/pos/salesReport/StockReport.tsx`: outer grid line 88 `grid gap-4 lg:grid-cols-[1fr_22rem]`; side card is the existing `TopItemsCard` (lines 141–166, title "By group" line 142, columns line 145).
- Hypothesis (NOT measured): the `1fr` track's min-content width may push the `22rem` side panel off the viewport. Plan: investigate caller-local `minmax(0,1fr)` / `min-w-0` or a later stack breakpoint in `StockReport.tsx` only. Reuse `TopItemsCard`; no shared-component or global `DataTable` change; measure bounds before and after.
- Acceptance: "Retail value as of …" fully visible at 1280 dark.

### 7. `native-batch2-stock-1280-dark.png` — 86 revise
- Observed: the same clipped retail side panel, in an earlier stock state (19 pcs). Same defect as item 6.
- Plan: the same fix as item 6 (one change serves both captures).
- Acceptance: same as item 6.

## Coverage limits (do not overclaim)

- Health, Logs, Returns-new, Day Close-new and Back, Sales-new bill, Dashboard Stock tab, lock screen and light theme are **not** covered by batch 2 (route drift or not captured). No native coverage is claimed for them.
- Scroll-to-bottom captures are absent in batch 2.
- No WCAG or contrast claim. No product fix. No claim that the whole product is native-complete.
