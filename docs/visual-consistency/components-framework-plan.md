# Components and framework fit — plan

Status: **planning only.** No source was changed. Visual scores are **not assigned** here; the Designer screenshot audit is pending. Browser evidence is pending. Index: [`README.md`](./README.md).

Goal for later implementation: every page reaches a visual score ≥ 90 (scores come from the Designer audit) and uses the project's shared components rather than local copies.

## 1. Decision: keep the current stack

Recommendation: keep the current local UI kit. Do not rewrite onto Radix, React Aria, Mantine, or MUI.

Evidence:

- Installed versions (read from `node_modules/*/package.json`): React `19.2.7`, `@base-ui/react` `1.6.0`, Tailwind CSS `3.4.19`, `tailwind-merge` `3.6.0`. `package.json` declares `react ^19.0.0`, `@base-ui/react ^1.6.0`, `tailwindcss ^3.4.16`, `tailwind-merge ^3.6.0`.
- Shared primitives already sit in `src/components/ui/` and are re-exported from `src/components/ui/index.ts`. `AGENTS.md` requires importing from there and forbids duplicates.
- Source of this recommendation: Architect session `ses_dda1f6230ffedtqs6qbQSTulaJ` (supplied to this writer; not re-read here). Its rationale: a rewrite changes every consumer; the gap is consolidation, not missing primitives.

Hypothesis (not verified): a framework swap would not fix the duplication findings in section 3. Those are consolidation problems.

## 2. Current shared-component inventory (approximate)

Counts below come from grep, not an AST inventory. Architect counts are marked "(arch)". Where my grep and the architect disagree, both are shown and the difference is unresolved.

| Component | File | Consumers (approx.) | Notes |
|---|---|---|---|
| Button | `ui/Button.tsx` | 75 (arch) | Most-used primitive. |
| Alert | `ui/Alert.tsx` | 44 (arch) | |
| Badge | `ui/Badge.tsx` | 42 (arch) | |
| PageHeader | `ui/PageHeader.tsx` | 36 (arch) | |
| Card | `ui/Card.tsx` | 39 (arch) | |
| Field | `ui/Field.tsx` | 23 (arch); about 13 files import it from the barrel (my grep) | Duplicated locally — see F1, F2. |
| Select | `ui/Select.tsx` | 23 (arch) | |
| DataList | `ui/DataList.tsx` | 18 (arch) | Newer table primitive. |
| DataTable | `ui/DataTable.tsx` | 6 non-ui code files (grep: BrandAdmin, AdminLogs, PrimitiveShowcase, HardwareSettings, TeamSettings, CatalogSettings) | Legacy table. |
| LedgerTable | `ui/LedgerTable.tsx` | 2 non-ui files (grep: VendorDetailPage, CustomerDetailPage); arch says 3 | Difference unresolved. |
| Tabs / TabsLegacy | `ui/Tabs.tsx` | `TabsLegacy`: 8 non-ui files (grep); arch says 9 | Two tab APIs coexist. |
| ItemSearchInput | `ui/ItemSearchInput.tsx` | 7 non-ui files (grep) | **Not exported from the barrel.** Confirmed: `index.ts` has no export for it. |
| PaginationControls | `ui/PaginationControls.tsx` | 0 non-ui importers | **Used internally by `ui/DataList.tsx:20`.** Zero direct importers is not proof it is dead. |
| QtyInput | `ui/QtyInput.tsx` | used by `pos/sales/Cart.tsx`, `pos/sales/ReturnPage.tsx`, `dev/PrimitiveShowcase.tsx` (grep) | Stepper UX. Overlaps `Spinner` (section 5). |

Raw-markup counts (grep, line-level, unverified as an inventory): lines containing `className="input"` ≈ 66; lines containing `<input` ≈ 123 across `src/` (includes `ui/`); lines containing `<button` ≈ 64; raw `<table` in 9 non-`ui` files. The architect reported different figures (native input ≈ 30, className input ≈ 69, raw button ≈ 16). **Unresolved.** Do not use either set as a target until an AST pass or the Designer audit produces a count.

## 3. Evidence-backed findings

**F1. Local Field duplicates the shared Field with a different API.** `src/shell/routes/settings/components/SettingsFields.tsx:5` exports `Field({ label, help, children })`. Line 10 renders `help` as a `<span>` with no `id` and no `aria-describedby` link to the control. Read: lines 5 and 10 only. The rest of the file was not read.

**F2. A second local Field has no hint, error, or required-state wiring.** `src/domain/locations/CreateLocationForm.tsx:18` defines a local `Field({ label, required, children })`. It wraps children in a `<label>`, renders `*` as text, and has no `useId`, hint, or error. Read: line 18 in grep output.

**F3. Shared Field overwrites caller ARIA on its child.** `src/components/ui/Field.tsx` passes `cloneElement(children, { "aria-describedby": errorId ?? hintId, "aria-invalid": ..., "aria-required": ... })`. Read from source. When there is no hint and no error, `aria-describedby` is set to `undefined`. That replaces any `aria-describedby` the caller set on the control. Hypothesis to check before migration: a caller that passes its own `aria-describedby` loses it. Not reproduced. Also, `cloneElement` only applies when `children` is a single valid element.

**F4. `tailwind-merge` major version does not match Tailwind 3 (documented).** Primary source: the `tailwind-merge` v3.6.0 README (`https://github.com/dcastil/tailwind-merge/blob/v3.6.0/README.md`, read via the installed package at `node_modules/tailwind-merge/README.md`, line 21): "Supports Tailwind v4.0 up to v4.3 (if you use Tailwind v3, use tailwind-merge v2.6.0)". The project uses Tailwind `3.4.19` and `tailwind-merge` `3.6.0`. Used by `src/components/ui/cn.ts` → `src/lib/utils.ts` (`cn = twMerge(clsx(...))`).

Observed probe (Node, installed `tailwind-merge` 3.6.0, default config, no project config):

| Input | Output |
|---|---|
| `px-2 px-4` | `px-4` |
| `shrink-0 flex-shrink-0` | both kept |
| `rounded-r-none rounded-lg` | `rounded-lg` |
| `size-4 h-4 w-4` | all kept |
| `shadow-sm shadow` | `shadow` |
| `duration-fast transition-colors duration-200` | both `duration-*` kept |

Impact on the app: **UNVERIFIED.** The probe shows merge behavior on Tailwind v3-era class names differs from what v3 needs (`flex-shrink-0` vs `shrink-0` is a v3 alias case). A real visual regression needs a screenshot diff. `duration-fast` is a project token from `tailwind.config.js`; the default config passed to `twMerge` does not know it, so that row is expected and not a bug by itself.

**F5. Two table components and two tab APIs coexist.** DataTable (6 files), DataList (18, arch), LedgerTable (2–3). Tabs and TabsLegacy (8–9). Migration is per-consumer; see section 6.

**F6. ItemSearchInput is used directly, not via the barrel.** 7 non-ui files import `components/ui/ItemSearchInput`. Confirmed: not in `index.ts`. This is an inconsistency with the "import from the barrel" rule, not a bug.

**F7. PaginationControls is internal, not dead.** Used by `DataList.tsx:20` and `:458`. Do not remove it because it has no direct importers.

**F8. Working tree contains deletions from another writer.** `git status` at planning time showed `src/components/ui/calendar.tsx` and `popover.tsx` deleted (plus `src/lib/print.ts`, `src/printing/ReceiptRenderer.ts`, `src/shell/hooks/useActivityTracker.ts`, `src/shell/modals/ModalHost.tsx`). Grep for `components/ui/(calendar|popover)` in `src/` returned no importers. Those deletions are not this writer's work. Not reviewed further; owner must confirm.

## 4. Hypotheses (not verified)

- H1: Consolidating the two local Fields into `ui/Field.tsx` removes the SettingsFields `help` accessibility gap (F1) and the CreateLocationForm gap (F2). Needs a screenshot and an accessibility check per consumer.
- H2: Migrating to `tailwind-merge` v2.6.0 (Tailwind v3 line, per F4) changes merged class output on some components. Direction and size unknown. Requires a probe and screenshot diff before any version change.
- H3: Shared Field's ARIA override (F3) affects only controls that already set `aria-describedby`. Count unknown.
- H4: Local `Spinner` and `QtyInput` overlap (section 5). Unknown whether one can replace the other.

## 5. Unresolved: Spinner vs QtyInput

- `src/barcodes/LabelConfigurator.tsx:13` defines a module-scope `Spinner` with `label, value, step, min, max, unit, onChange`. It renders `Button size="icon-sm"` with `−`/`+` controls. Module scope is deliberate (comment at file top: it used to remount inputs per render).
- `src/components/ui/QtyInput.tsx` is the shared stepper. `src/index.css:212` hides native number-input arrows "QtyInput owns stepper UX".
- Not compared: value clamping, rounding (`Spinner` rounds to 0.1), keyboard behavior, and accessible names. **Record as open.** Do not merge until a side-by-side comparison exists.

## 6. Prioritized change list (for later implementation)

Each item is a separate merge step. Do not batch steps. Each step needs its acceptance tests (section 7) before the next one starts.

1. **Confirm the tailwind-merge question (F4).** Read the v2.6.0 docs and run the section 3 probe under v2.6.0 in an isolated scratch directory. Do not change `package.json` yet. Output: a decision record. Owner: Docs/Architect review; a writer applies any change.
2. **Consolidate local Fields (F1, F2).** Replace `SettingsFields.tsx` `Field` (map `help` → `hint`) and `CreateLocationForm.tsx` local `Field` with `ui/Field.tsx`. Keep the public call sites' props working. Fix F3 in the shared Field so it merges caller `aria-describedby` instead of overwriting it, **only after** a test shows the current behavior. Screenshot each consumer.
3. **Optional: barrel-export ItemSearchInput.** Only if a consumer needs the barrel. Additive; no behavior change.
4. **Defer table and tab migration.** DataTable → DataList and TabsLegacy → Tabs are per-consumer plans. Each plan lives under `pages/`, after the Designer audit.
5. **Spinner vs QtyInput (section 5).** Comparison first, then decision.

Do not do PaginationControls removal (F7).

## 7. Acceptance tests (per step)

Commands from `package.json`. Only run these in the implementation step, not this docs step. Current status of each: **UNVERIFIED** in this task (no command was run for this document except the Node probe in F4).

- `pnpm exec tsc -b` (or `pnpm typecheck`) — type-safety of changed call sites.
- `pnpm lint` — the single guard rule (no raw `.invalidateQueries()`). Note: lint reports only in CI today; pre-existing violations exist per `AGENTS.md`.
- `pnpm test` (vitest) — includes `src/components/ui/UpdateBanner.test.tsx` and `src/pos/sales/ReturnPage.test.tsx`; add a Field test if the step changes Field behavior (per the "non-trivial logic needs a test" rule).
- Browser: `docs/VISUAL_QA_MATRIX.md` states the browser-owned evidence: `#/__showcase` primitive states first, then each affected page at 375/768/1280, light and dark, 200% zoom, with loading/empty/error/populated states. Browser run must follow the project browser policy (Obscura default). **Pending.**
- Accessibility per Field consumer: label-to-control name, `aria-describedby` containing the hint or error text, `aria-invalid` on error, keyboard focus order. **Pending.**
- Tailwind merge: section 3 probe rerun after any version change; the output table must be recorded in the step's report.

Final acceptance: Verifier, after the visual report exists (per the parent assignment).

## 8. Merge dependencies

- Step 1 (F4 decision) gates any change to `cn.ts` or `tailwind-merge` in `package.json`. Steps 2–5 do not depend on it, but their screenshot baselines do: capture baselines before a merge-version change, or the diff mixes causes.
- Step 2 depends on the Designer audit for the affected pages (the audit lists which pages render local Fields).
- Step 3 is independent.
- Step 4 depends on Step 2 landing (Field conventions) and on per-page plans.
- Step 5 depends on a side-by-side comparison; it blocks nothing else.
- Shared-component rule from `AGENTS.md`: any change to a `ui/` component must be checked against all importers (`pnpm exec tsc -b` plus grep for the component import).

## 9. Remaining unknowns

- Designer screenshot audit: not done. No per-page scores exist.
- Browser evidence: not captured.
- Architect importer counts differ from grep counts (Field 23 vs ~13 files; LedgerTable 3 vs 2; TabsLegacy 9 vs 8; raw markup counts). Needs an AST pass.
- Runtime impact of F4 on rendered classes: not measured.
- Whether the `SettingsFields.tsx` `Field` file has further exports or uses: only lines 5 and 10 were read.
- Ownership of the working-tree deletions in F8.

## 10. Designer provisional findings — shared prioritized plan

Status: **PROVISIONAL.** Source for the observations: `../evidence/index.md` (four captures). Per-surface detail: `../pages/showcase.md`, `../pages/locked.md`. No UI edits are made by this section. Nothing here is decided; each item needs the source confirmation listed.

Framework: keep the current local kit (section 1). Do not add new `Input` or `Checkbox` primitives as decided. First reuse the existing global `.input` recipe (`src/index.css`, `h-10 w-full rounded-md border border-input bg-background px-3 text-sm …`) and existing `Select`, `QtyInput`, and `Radio` components.

| Priority | Item | Observed | Source confirmation required before change | Acceptance |
|---|---|---|---|---|
| P1 | Select width | Collapsed about 46px. Wrapper `relative inline-flex` (`Select.tsx:21`) with no width; select className has no width class | Callers' width usage (23 consumers, unverified count); computed box at 375/1280 | Measured select width matches the container at 375, 768, 1280, light and dark |
| P2 | Input text alignment and padding | Search and Amount text high, tight to top | Computed `line-height`, `padding`, element type; `.input` recipe applied or overridden | Text vertically centered in measured box; reuse `.input` first |
| P3 | QtyInput alignment and corners | Number top-left; bare rounded (`QtyInput.tsx:78` declares `text-center`) | Computed style in the Tauri WebView and in the capture; engine difference | Number centered in measured box; corners match the shared radius token |
| P4 | Dark border and error contrast | Looks weak; not measured | Token values (`--input`, `--destructive`) and computed colors | WCAG AA ratios per `DESIGN.md` §8 recorded for input border, invalid border/text, focus ring |
| P5 | Chevron overlap | Chevron overlaps select text when narrow | Follows P1; check `pr-8` against actual width | No overlap at 375 |
| P6 | Locked alignment and raw bootstrap error | Label/icon misaligned; raw error shown when the dev bridge (`src-tauri/src/dev_bridge.rs:21`, port 1422) is not running | Dev bridge state at capture; Tauri WebView capture | Two captures (bridge up/down); Tauri capture reviewed |
| P7 | Field consolidation | Section 6 step 2 | Unchanged from section 3 F1–F3 | Unchanged from section 7 |

Raw-markup inventory (uncertain, do not use as a target):

- Designer figures: raw inputs 113 in 34 files; buttons 41 in 24 files.
- My grep of `src/` (includes `ui/` and `dev/`): `<input` 123 lines in 41 files; `<button` 64 lines in 35 files; `className="input"` ≈ 66 lines.
- Scopes differ (Designer scope not recorded). **Unresolved.** An AST pass or a fixed scope is needed before any count is used.

Native controls: zero native `<input>`/`<button>` is **not** a goal. Native elements carry valid semantics. Recommend shared styling only where a specific defect is measured (P1–P5). Do not replace native controls for style alone.

Shared acceptance for every P-item: re-capture at 375, 768, and 1280, light and dark; measured geometry in the verdict JSON; WCAG AA contrast for text and borders per `DESIGN.md` §8; no horizontal scroll at 375; keyboard focus visible. Browser evidence follows the Obscura policy; Tauri WebView evidence is needed for release.

Final acceptance: Verifier, after the visual report exists. Full audit: not complete. Local non-production backend data is authorized and active; most routes are captured and unscored (see `evidence/manifest.md`).

## 11. Shared improvement priorities from the eight provisional reviews (proposal)

Status: **PROPOSAL, not implementation.** Source: eight provisional Designer reviews (`evidence/verdicts/`), all below 90, all `revise`, all provisional internal DESIGN.md consistency checks, first viewport only. Engine artifacts are suspects, not confirmed bugs. Per-page plans: `pages/dashboard.md`, `pages/sales.md`, `pages/items.md`, `pages/customers.md`. Capture inventory: `evidence/manifest.md`.

Priorities (do in order; each needs its source confirmation before change):

1. **Verify list rendering with an allowed instrument first.** Sales list (score 55) and items lists (52, 50) show empty bodies with seeded rows. Virtualized blank rows are an engine-artifact suspect. Use the Tauri WebView (or the allowed second engine) to confirm rows render before any list change.
2. **Confirm modal behavior.** Customer payment dialog (canonical 64; historical 58 superseded) shows top-left placement with no scrim. Native dialog placement is an engine-artifact suspect. Confirm placement, scrim, focus trap and Escape in the Tauri WebView before touching dialog code.
3. **Input and select recipe.** Scan and search inputs (sales 80, 82) and the showcase show high or inset text. Select chevron offset (items 52). Reuse the existing `.input` recipe in `src/index.css` and the `Select` component; measure before change. Do not add a new Input primitive as decided.
4. **Mobile navigation.** Items 375 (50) shows fragmented nav labels. Measure label wrapping and 44px targets (DESIGN.md section 5). Shell owner confirms before change.
5. **Metric rhythm.** Dashboard (78 light, 76 dark) shows metric gaps, truncation and weak dark surface separation. Measure against the shared spacing and surface tokens.
6. **Segmented padding.** Sales list (55) segmented labels are crowded. Measure the segmented control padding before change.

Acceptance for every priority: light and dark at 375, 768, 1280; measured geometry recorded; WCAG AA measured (currently unmeasured); keyboard focus visible; re-capture and Designer re-review for new scores. This section sets no scores.

## 12. Contrast-evidence-backed proposals (PROPOSAL ONLY; no colours chosen; no implementation)

Evidence: Tester static audit (`evidence/contrast-audit.json`, `.md`; light 6 FAIL, dark 3 FAIL, token-level) and General rendered computed styles (`evidence/runtime-measurements/contrast-runtime.md`; `security-fixtures/contrast-fixtures.md` for DEV fixtures). A proposal is not a fix. Each change needs a re-measured runtime ratio after it is applied in a later, separately approved lane.

Measured passes (no change proposed): dark sidebar avatar 4.854; dark muted badge 5.705; dark muted panel 7.518; destructive button (keystore fixture, inert) light 5.797 and dark 5.569.

| ID | Pair (theme) | Measured | Requirement | Proposal (no value chosen) | Affected pages | Re-check |
|---|---|---|---|---|---|---|
| C1 | muted badge text on `bg-muted` (light) | 4.344 FAIL (rendered; static 4.341) | text 4.5:1 | Change the muted text or fill token pair so the badge text reaches 4.5:1. Candidate values come from the contrast calculator, not chosen here. | `sales.md` (kind tabs; `bg-muted` 41 consumers, static) | runtime `/#/sales` |
| C2 | sidebar avatar "O" on `bg-sidebar-primary` (light) | 3.515 FAIL (rendered; static 3.510) | text 4.5:1 (single letter) | Adjust the avatar text or avatar fill pair. Shell-wide, so affects every unlocked page. | all unlocked pages (shell) | runtime, one unlocked page |
| C3 | muted helper text on `surface-sunken` / `muted` (light) | static 4.341 FAIL (MUT-04, MUT-06) | text 4.5:1 | Same token family as C1. Resolve in one token change if the calculator confirms, then re-check both uses. | helper text across forms | static then runtime |
| C4 | destructive tint text on `surface-sunken` + destructive 20% (light) | static 4.453 FAIL (TNT-destructive-20-SNK) | text 4.5:1 | Adjust the destructive text on the tinted fill. Not measured on a live page. | status tints | runtime on a page that renders it |
| C5 | input border on background / panel (light and dark) | 1.18 light, 1.368 dark (rendered); static 1.23 / 1.37 / 1.32 | non-text 3:1 **only if the border is the sole field identifier** | **Applicability review first.** Search input has placeholder text and the controls carry visible text, so the border may not be required. Decide applicability before any change. | `sales.md` search, `locked.md` PIN, forms | runtime border measurement, then decision |
| C6 | focus ring on background (dark) | static 2.977 FAIL (NTX-FOC-RING); runtime focus **UNMEASURED** | non-text 3:1 | Confirm the runtime focus indicator first (needs a method that makes `:focus-visible` match, or WebView). Only then adjust the ring token. | all focusable controls | runtime focus measurement |
| C7 | fixture role chip "owner" / "cashier" and keystore reason text (light) | 4.132 / 4.344 / 4.321 FAIL (fixture, rendered) | text 4.5:1 | Fixture evidence only. Re-check on the live locked and keystore screens; if they fail there, apply C1/C3 token family. | `locked.md`, keystore/recovery phases | live screen re-measure (recovery states not captured) |
| C8 | DEV fixture banner muted text (light) | 4.087 FAIL | — | DEV-only banner. **Excluded from product findings**; no change proposed. | none (DEV) | none |

Pending: Tester rendered-pair coverage beyond the listed rows; Designer review of the fixture PNG; Final Verifier acceptance.
