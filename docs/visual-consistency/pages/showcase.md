# Primitive showcase (`#/__showcase`) — below-90 plan

Status: **PROVISIONAL.** Scores 72–76 come from Designer observation of three showcase captures (see `../evidence/index.md`). All are below the ≥ 90 target. No UI edits are made by this plan. Each item needs source confirmation before implementation.

Source of the showcase: `src/dev/PrimitiveShowcase.tsx` (DEV only, routed from `src/main.tsx`). Route and states: `docs/VISUAL_QA_MATRIX.md` "Primitive showcase".

## Observed issues (Designer, from captures)

| # | Observation | Captures | Likely source (to confirm) |
|---|---|---|---|
| S1 | "Customer type" Select collapses to about 46px; text and chevron cramped | 1280 light, 1280 dark | `src/components/ui/Select.tsx:21` wrapper `relative inline-flex`; select `className` (lines 24–27) has no width class |
| S2 | Search and Amount text sits high, tight to the top of the box | 1280 light | `.input` recipe `src/index.css` (`h-10 px-3`); cause not known (textarea, line-height, or layer order) |
| S3 | QtyInput number "2" top-left, not centered; corners bare | 1280 light | `src/components/ui/QtyInput.tsx:78` declares `h-10 w-16 text-center`; source and capture disagree |
| S4 | Chevron overlaps "Retail" text in Select | 1280 light | `Select.tsx` right padding `pr-8` and absolute chevron (line 43) when select width is too narrow (follows S1) |
| S5 | Segmented control label text crowds left edge | 1280 light | segmented control component in showcase (not yet traced) |
| S6 | Dark border and error contrast look weak | 1280 dark | tokens in `src/index.css` (`--input`, `--destructive`); not measured |
| S7 | Mobile target sizes and overflow not recorded | 375 | `DESIGN.md` §5 requires 44px primary targets at 375–767 |

## Plan (prioritized; each step separate)

1. **Confirm S1 and S4 with measurements.** At 1280 and 375, record bounding boxes of the Select wrapper, the `select`, and the chevron. Check whether showcase callers pass a width. Do not change `Select` defaults yet: Select has about 23 consumers (arch count, unverified) and any default change affects all of them.
2. **Confirm S2 cause.** Read computed `line-height`, `padding`, and element type for the Search and Amount fields. Decide between a `.input` recipe fix (preferred; reuse the existing global recipe) and a caller-side fix.
3. **Confirm S3.** Read computed style on the QtyInput `input` in the showcase. If `text-center` is applied, the cause is an engine artifact or a layer issue; record it and do not patch QtyInput until it reproduces in the Tauri WebView.
4. **Measure S6.** Compute WCAG AA contrast for input border, invalid border and text, and focus ring against the dark surfaces listed in `DESIGN.md` §8. Record ratios in the verdict JSON.
5. **Measure S7 at 375.** Record target sizes for primary controls and any horizontal scroll. Compare with `DESIGN.md` §5 (44px).

## Acceptance

- Re-capture: 375, 768, 1280 × light and dark, showcase route, same fixtures.
- Each control has measured geometry (not visual estimate) recorded in the verdict JSON.
- Contrast ratios meet WCAG AA per `DESIGN.md` §8 for text and control borders.
- No horizontal scroll at 375.
- Score is recomputed by Designer after the re-capture; this file does not set a new score.

## Unverified

- Engine: all captures are unverified against the Tauri WebView.
- Full showcase page (only the captured regions were observed).
- Score basis is internal `DESIGN.md` consistency only.

## Explicit verdict mapping

- `evidence/showcase-probe.png` → `evidence/verdicts/showcase-probe-1280-light.json` (74)
- `evidence/showcase-1280-dark.png` → `evidence/verdicts/showcase-1280-dark.json` (72)
- `evidence/showcase-375.png` → `evidence/verdicts/showcase-375.json` (76)
- Locked phase (`pages/locked.md`): `evidence/locked-1280.png` → `evidence/verdicts/locked-1280.json` (70)
