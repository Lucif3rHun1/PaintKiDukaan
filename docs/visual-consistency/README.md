# Visual consistency — index and integration summary

Status: **PROVISIONAL, NOT COMPLETE. Entire product is NOT validated.** Canonical scores are Obscura-engine (not Tauri WebView), first viewport unless noted, against the DESIGN.md baseline 90. This folder claims representative coverage only. No pass verdict exists. Final Verifier acceptance runs after all lanes finish.

Current native status (2026-11-30): native total **96 scored = 66 pass, 30 revise, 0 fail** = 82 (59P/23R, earlier batches) + 14 (7P/7R, Native FINAL; `evidence/native-final-verdicts/`). Verdict count, not unique pages. Raw native PNG on disk **142** = 102 (old scoped) + 5 (3C) + 15 (preliminary, unscored) + 14 (Native FINAL) + 6 `native-batch3d-*` orphans (**UNREVIEWED / UNSCORED**, excluded from 96). Separate: canonical Obscura 106; old security fixtures 24 (8P/16R); wizard fixtures 24 (16P/8R). Cleanup verified; no runtime listeners on 1420/1421/1422 at this pass. Live PIN/recovery/PDE mechanisms UNVERIFIED.

Current native status (2026-11-30, supersedes the earlier 3C-ongoing note): raw native frames in four prefix families = **102** (batch 1 20, batch 2 46, batch 3 23, batch 3B 13) = **77 scored** (55 pass, 22 revise) + **25 excluded**. Plus **15** unscored preliminary wizard/lock/empty frames = **117** in this scope. **3C**: 5 `native-batch3c-*` PNG captured (`native-tauri/NATIVE-BATCH3C-MANIFEST.md`), under Designer review by `ses_dd534ec72ffeGgleTTVgNzB8iT`; **not in the 77 count; no 3C verdict JSON until the reviewer returns.** 3C content: Day Close zero-cash for TODAY 2026-11-30 (fake data, Skip Backup close, menu open observed). **3D**: 2-3 frames in progress (bill-only Edit, Native Verifier `ses_dd4805fa0ffevlRYCwLhizc4l5`, sole GUI owner); not included. Live secret/security flows remain UNVERIFIED; the 15 preliminary frames are not those flows.

Planning and review only. This folder contains no source, dependency, key, or commit changes and writes no colours. The UI stack is unchanged (local kit: React 19, `@base-ui/react`, Tailwind 3, `components/ui/`). No new UI primitive is decided.

## 0. NATIVE (TAURI) EVIDENCE — PREFERRED WHERE IT APPLIES

- Native first batch (Designer `ses_dd534ec72ffeGgleTTVgNzB8iT`, corrections and cross-batch errata; Verifier ACCEPT of the package, bounded scope): **20 verdicts** in `evidence/native-verdicts/`, **9 pass, 11 revise, 0 fail** (current; history 4/16 then 6/14 in `SCORING-CORRECTIONS.md`; baseline 90; visual judgments; not WCAG). Summary: `evidence/native-review.md`. Plans: `pages/native-plans.md`.
- Scope: native desktop minimum width 1024 px. 375 native acceptance is N/A; web 375 diagnostics remain valid for the web build.
- Preference: where native and Obscura evidence overlap, native wins. Superseded Obscura claims are listed in `pages/native-plans.md`: rows render in the populated lists; the native dialog backdrop dims; brands bottom differs from top; Tab focus ring is visible (AX not read).
- Still Obscura-only: the 106 canonical capture verdicts and the 24 security-fixture verdicts. They are kept as historical, provisional evidence and are **not deleted** or re-scored.
- Security cross-reference (not a native pixel finding): **F-33** (`../security-audit/findings.md#f-33-destructive-control-policy-shown-in-the-ui-can-disagree-with-the-backend-high-conditional`, HIGH, conditional) is source-confirmed by the Security lane and the independent Verifier; runtime UNVERIFIED; no trigger executed. The native batch-2 "0 min" label (87) is a visual score only and is not scored as HIGH.
- Native batch 2 (FINAL): 28 eligible scored (22 pass, 6 revise, 0 fail after returns-list correction 88 -> 90; earlier 21/7 superseded); 18 excluded (14 route drift, 4 redundant surface; not scored). Index: `evidence/native-batch2-verdicts/index.md`. Plans: `pages/native-batch2-plans.md`. **Native batch 3 (persisted): 18 eligible scored (13 pass, 5 revise); 5 excluded. Batch 3B: 11 eligible (11 pass); 2 excluded. FINAL cumulative native scored: 77 = 55 pass, 22 revise, 0 fail (verdicts, NOT 77 unique pages). Indices: `evidence/native-batch3-verdicts/index.md`, `evidence/native-batch3b-verdicts/index.md`; inventory `evidence/native-raw-inventory.md`. Verifier acceptance pending.** Canonical 106 and fixture 24 are separate.

## 1. Counts (enumerated from disk; each source named)

| Item | Count | Source of count |
|---|---|---|
| Canonical verdict JSON | **106** = 102 capture + 4 earlier evidence (unchanged) | `evidence/verdicts/` |
| PNG in `evidence/captures/` (the canonical capture folder) | **123** (unchanged) | `evidence/manifest.md` |
| Normal (route) originals | 94 = 92 scored + 2 superseded + 0 UNVERIFIED | |
| Recaptures | 15 = 9 scored + 1 duplicate + 5 unscored (one blank) | `evidence/recapture-review.md` |
| Runtime PNG (General, Obscura) | **15** in `evidence/runtime-measurements/captures/` | enumerated |
| Fixture PNG (Frontend DEV `#/__security/*`) | **41** in `evidence/runtime-measurements/security-fixtures/` | enumerated |
| Control PNG (engine reproduction only) | **1** in `evidence/runtime-measurements/control/` | enumerated |
| Runtime and fixture PNG, total | **57**, separate from the 123 canonical captures | not added to `captures/` |
| Archived superseded proposals | 4 (`evidence/proposed-verdicts/`) | |
| Security fixture verdicts (separate from the canonical 106) | **24** = 8 pass + 16 revise, normalized from the Designer's baseline 100 to canonical 90 (raw − 10) | `evidence/security-fixture-verdicts/` |
| Security wizard fixture verdicts (separate row, DEV widget in Obscura; not merged with native or the old 24) | **24** = 16 pass + 8 revise, 0 fail | `evidence/security-wizard-verdicts/` |

Verdict status for runtime and fixture artifacts: **none**. No verdict JSON exists for them. The 106 canonical verdicts stay until the Designer security report is ready.

## 2. Runtime and contrast facts (measured, not claimed beyond the rows)

Source reports: General `ses_dd774ad68ffeb7BtPKHmNzLOgH` (latest three), Tester `ses_dd77332fbffeqwrGWoUQ5aiJTH`. Facts were checked against the artifact files and `src/index.css`.

**Contrast, static token audit (Tester; `evidence/contrast-audit.json` and `.md`).** Light: 63 of 69 gated rows pass, **6 FAIL** (TXT-17, MUT-04, MUT-06, TNT-destructive-20-SNK, NTX-INP-BG, NTX-INP-PNL). Dark: 65 of 68 pass, **3 FAIL** (NTX-INP-BG, NTX-INP-PNL, NTX-FOC-RING). Token-level, suspect pairs. **Not runtime measurements.**

**Contrast, rendered computed styles (General, `/#/sales`; `evidence/runtime-measurements/contrast-runtime.md`).**
- Light muted badge text on `bg-muted`: **4.344 FAIL** (matches static).
- Light sidebar avatar "O" on `bg-sidebar-primary`: **3.515 FAIL** (matches static; single-letter text).
- Dark sidebar avatar: **4.854 PASS**. Dark muted badge: **5.705 PASS**. Dark muted panel: **7.518 PASS**.
- Input border: **1.18 light, 1.368 dark**. Not confirmed as a failure. Applicability needs review: the search input carries placeholder text and visible text on its controls, so the border is not the only identifier.

**Contrast, Frontend fixture text (DEV `#/__security/*`; `evidence/runtime-measurements/security-fixtures/contrast-fixtures.md`).** Fixtures, not the live product.
- Light owner role chip **4.132 FAIL**; light cashier chip **4.344 FAIL**; light keystore reason text on `surface-risk` **4.321 FAIL**.
- Light DEV fixture banner muted text **4.087 FAIL**: DEV-only banner, excluded from product findings.
- Destructive button "Erase & Start Fresh" (inert): light **5.797 PASS**, dark **5.569 PASS**.

**Focus ring: UNMEASURED.** Obscura does not match `:focus` or `:focus-visible` on the PIN field (script focus and CDP mouse click both leave `activeElement` set, with `:focus` and `:focus-visible` false). The control page shows the same. Engine limitation, not a product finding.

**Native capture by this docs writer: not performed.** Native Tauri screenshots exist from General and the Designer (§0). The earlier BLOCKED status applied only to this writer's capture capability and does not block the native review.

**Scroll and layout (General; `evidence/runtime-measurements/scroll-geometry.md`).**
- Rows in the DOM: present (for example two data rows in the sales list). The visible body is empty because the scroller is **2 px** in Obscura. Pixels are **unverified**; rows are not proven absent.
- Engine control: a percentage height under a stretched flex item resolves to content height in Obscura (900 where CSS Flexbox §9.8 gives 300/200). Engine-suspected gap, **not an app bug**; not confirmed in another engine.
- Native dialog: `:modal` true. Computed backdrop is white in Obscura; source defines `dialog::backdrop` as `rgba(15, 23, 42, 0.55)` at `src/index.css:253`. Engine gap, **not an app bug confirmed**.
- Long-content bottoms (MAIN scroller; pixels verified where stated): `items/new` bottom valid (612 px scroll; pixels change); `settings/system/backup` bottom valid (30 px; pixels change); `reports/sales` bottom valid (67 px; pixels change); `formulas/new` fits without overflow (no bottom needed).
- `settings/catalog?tab=brands`: DOM scrolls (heading moves), but the bottom screenshot is **byte-identical to the top**. Not bottom proof. Cause not identified.

**Security fixtures (Frontend; `evidence/runtime-measurements/security-fixtures/MANIFEST.md`).** Four phases (`first-launch`, `locked`, `restore-recovery`, `keystore-error`) rendered from real phase components at 1280 light, 375 light, and 1280 dark, with top and bottom captures. Document overflow measured on every viewport (1280×800: docScrollH 943, max scroll 143; 375×812: docScrollH 1057, max scroll 245). Fixture metrics are valid. **The Designer reviewed all 24 TOP/BOTTOM fixture images.** Normalized verdicts (8 pass, 16 revise) are in `evidence/security-fixture-verdicts/`, separate from the 106 canonical. The fixtures are not live security flows. Recovery phases are **not** exercised against real keys or a reset.

## 3. Coverage gaps (read first; NOT DONE)

- **Entire product:** not validated. Representative audit only.
- **Full role × viewport × theme matrix:** **NOT DONE.** Representative subsets only: one role per route family, plus the listed viewports. Every combination not listed in the manifests is unverified.
- **Native Tauri evidence:** present for 20 reviewed captures (§0). General batch 2 is in flight and unscored. The rest of the product has no native review.
- **Focus ring:** unmeasured (§2).
- **Populated lists, pixels:** historical Obscura finding (scroller 2 px). Native proof now shows populated rows render (§0).
- **Dialog backdrop:** engine gap; the rendered scrim is unverified.
- **Recovery and security flows:** fixtures only; not live. Real recovery needs a destructive reset or keystore change and was not run.
- **Contrast at runtime:** only the rows in §2 were measured. The Tester did not render-measure the others. Not measured: destructive tint on a live page; dark sunken muted; hover and active states; icon non-text 3:1; Radio, Select, Checkbox borders; scrim.
- **Page bottoms:** valid for items/new, settings/backup, reports/sales. Brands bottom is not valid (stale pixels). Other captures are first viewport.
- **Designer review:** the 24 TOP/BOTTOM fixture images are reviewed (normalized verdicts, separate). The 17 diagnostic fixture PNG and the runtime PNG have no verdicts.
- **Engine-only evidence:** the canonical 106 and the 24 fixture verdicts are Obscura. Native evidence for 20 captures is in §0 and supersedes Obscura where they overlap.

- Route, state and dialog inventory (current): `pages/unscored-routes.md` §0 and §1a. Native scored total is 82 (59 pass, 23 revise); Obscura-era 106 and the 24 security fixtures are historical or DEV-only; wizard step fixtures (24 PNG) and native final/3D are unscored and pending.

## 4. Where the scores come from

- Designer desktop `ses_dd7b0093bffeVsq0pUKxZUlgWX`: 1280 light, 375, 768, 1280 dark. Export: `evidence/reports/designer-desktop-session.md`.
- Recapture `ses_dda1ffae7ffelBF7UzIffyPKra`. Export: `evidence/reports/recapture-session.md`.
- Designer supplemental `ses_dd77456edffe6UFK8CbklXELTM` (proposals, archived). Export: `evidence/reports/designer-supplemental-session.md`.
- Designer security fixture review `ses_dd77456edffe6UFK8CbklXELTM` (latest report; raw baseline 100, normalized to canonical 90): `evidence/reports/designer-security-fixtures-session.md`; verdicts and the source-vs-normalized audit in `evidence/security-fixture-verdicts/`.
- Final Verifier `ses_dd7aa20dcffe52SemQxSkZIdpE` (latest, authoritative for the 106 canonical). Export: `evidence/reports/final-verifier-session-latest.md`. Earlier export: `evidence/reports/integrity-session.md`.
- General runtime `ses_dd774ad68ffeb7BtPKHmNzLOgH` and Tester contrast `ses_dd77332fbffeqwrGWoUQ5aiJTH`: artifacts are in `evidence/runtime-measurements/` and `evidence/contrast-audit.*`, which this folder reads but does not write.

Canonical files: `evidence/verdicts/<capture stem>.json` (six keys; image filename outside the object). Manifest: `evidence/manifest.md`. Runtime and fixture manifest: `evidence/runtime-measurements/README.md` and `security-fixtures/MANIFEST.md`.

## 5. Per-page plans (every below-90 canonical capture; evidence-backed contrast proposals in §6 of components plan)

- Settings (catalog brands part-1 72; backup part-2 84; 11 pages): `pages/settings.md`
- Customers (unlocked 84; detail and dialog): `pages/customers.md`
- Sales (detail-1 light 60; list, new, edit, detail, kind tabs): `pages/sales.md`
- Dashboard: `pages/dashboard.md`
- Inward: `pages/inward.md`
- Vendors: `pages/vendors.md`
- Items: `pages/items.md`
- Formulas: `pages/formulas.md`
- Returns: `pages/returns.md`
- Day close: `pages/day-close.md`
- Barcodes: `pages/barcodes.md`
- Logs: `pages/logs.md`
- Health and not-found: `pages/health.md`
- Reports: `pages/reports.md`
- Locked and security phases: `pages/locked.md`; security phase fixtures (normalized, 16 under-90 plans): `pages/security-fixtures.md`
- Native batch 2 plans: `pages/native-batch2-plans.md`; native batch 3 plans: `pages/native-batch3-plans.md`
- Showcase (primitive reference): `pages/showcase.md`
- Route coverage and deferred states: `pages/unscored-routes.md`
- Shared priorities and contrast proposals: `components-framework-plan.md` §10–§12

Plan actions reuse existing `DataTable` and `Button` where applicable. No UI is written by this folder.

## 6. Remaining

- Final Verifier acceptance: after all lanes finish.
- Designer security report: reviewed (24 fixture images). Final Verifier applicability and acceptance pending. The 106 canonical stay unchanged.
- Frontend: recovery fixture follow-ups as needed. Recovery states are not captured against real keys.
- Native batch 2: FINAL in `evidence/native-batch2-verdicts/` (46 on disk; 28 eligible scored: 22 pass, 6 revise after correction; 18 excluded).
- Native batch 3, 3B and 3C: persisted by Designer review
- Focus ring: a method that makes `:focus-visible` match, or WebView evidence (unmeasured).
- Brands bottom pixels: needs WebView evidence or a page-specific diagnosis.
- Full role × viewport × theme matrix: not planned as a full set; representative audit only.
- Source verification: this docs pass claims no test count and no baseline. New fixture components are DEV-only. New tests and broad checks are pending the Final Verifier; the earlier `tsc -b` blocker is recorded as archived history, not as the current state.
