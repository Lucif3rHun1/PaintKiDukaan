# Dashboard — per-page improvement plan (proposal)

Status: **PROPOSAL, not implementation.** Provisional reviews (all below 90; see tables). Not a verified or accepted page. Captures: `evidence/captures/dashboard--business--1280-light.png`, `dashboard--business--1280-dark.png`, `dashboard--business--375-light.png`, `dashboard--business--768-light.png`, `dashboard--stock--1280-light.png` (the last three are captured and unscored).

Scores (provisional, internal DESIGN.md consistency, first viewport only):

| Capture | Score | Verdict | Verdict file |
|---|---|---|---|
| `dashboard--business--1280-light.png` | 78 | revise | `evidence/verdicts/dashboard--business--1280-light.json` |
| `dashboard--business--1280-dark.png` | 78 | revise (IntegrityVerifier; earlier 76 superseded) | `evidence/verdicts/dashboard--business--1280-dark.json` |

Route: `#/` (Business and Inventory are local state tabs; see `unscored-routes.md`).

## Observed (from Designer review of viewed images)

1. Metric row spacing gap between cards (light).
2. Long name truncated in a card (light).
3. Content cut off at the bottom of the 1280x800 first viewport (light; full page unsupported, so this may be a viewport artifact).
4. Weak surface separation between cards and background in dark theme, with the same spacing as light (dark).

## Plan (ordered)

1. **Confirm the cutoff.** Capture the full scroll region (not full-page screenshot) and record whether the cut is viewport-only. No layout change until confirmed.
2. **Measure metric gaps** against the shared spacing scale. Source to read: the Dashboard metric cards and `components/ui/MetricCard.tsx`. Pick the existing spacing token, do not add a new one.
3. **Long-name truncation.** Test with a long-name fixture. Decide wrap versus truncate-with-title. Keep the full name reachable (keyboard and screen reader).
4. **Dark surface separation.** Measure card and background contrast (WCAG unmeasured). Adjust only through existing surface tokens (`surface-raised`, `surface-panel`) if the measurement fails.

## Acceptance (for later implementation)

- Light and dark at 375, 768, 1280 (per the VISUAL_QA_MATRIX dashboard row).
- Measured gaps match the chosen token; no new spacing values.
- Long-name fixture shows a full name reachable by keyboard.
- Dark card-to-background contrast measured and recorded; WCAG AA for text and non-text boundaries (DESIGN.md section 8).
- Designer re-review produces new scores; this file does not set them.

## Unverified

- Engine differences (Obscura vs Tauri WebView).
- Full-page layout; WCAG ratios; role-hidden metrics.

## Latest desktop review (1280 light, parent-supplied, provisional)

- `dashboard--business--1280-light.png`: 78 (earlier verdict kept).
- `dashboard--stock--1280-light.png`: 74 (Inventory local tab).

Business and Inventory are local state tabs on `#/`, not routes. Stock tab capture is scored but has no differences supplied; collect child report differences before change.

## Per-file findings (later desktop review, verbatim)

Canonical per-file table: `evidence/desktop-review-per-file.md`. Scores are provisional, Obscura, not confirmed bugs.

| Capture | Score | Differences | Suggestions | Status |
|---|---|---|---|---|
| `dashboard--business--1280-light.png` | 78 | metric gaps; name truncates | metric rhythm/name width | earlier verdict kept (not overwritten); later row recorded in desktop-review-per-file.md |
| `dashboard--stock--1280-light.png` | 74 | repetitive equal metric wall | review hierarchy not mandatory redesign | verdict JSON written (revise) |

## Responsive, dark and recapture findings (integration; verbatim from verdict JSON)

Canonical JSON: `evidence/verdicts/`. Provisional: Obscura, first viewport, internal DESIGN.md consistency; WCAG unmeasured. Source column names the session that produced the value.

| Capture | Score | Verdict | Differences | Suggestions | Source |
|---|---|---|---|---|---|
| `dashboard--business--375-light.png` | 66 | revise | Top nav labels clipped to fragments ('ashb…','i…') (-4); Quick-action row wraps; Close Day button sits on separate row with mismatched width (-8); Business metric cards stack long, Overdue chip misaligned (-6); Ghost nav labels: provisional engine artifact, not confirmed (-8 counted above as layout) | Two-column equal-width action grid below 480px; Nav: icon plus short label or tooltip, no clipping; Verify nav label render in Tauri | IntegrityVerifier |
| `dashboard--business--768-light.png` | 82 | revise | Top-bar 'New sale' primary button icon clipped at left edge (-4); 'Close Day · Overdue' chip overflows its button border (-4) | Button min-width and icon inset; Chip inside button padding | Designer 768 |
| `dashboard--business--1280-dark.png` | 78 | revise | Header 'New sale' label shows glyph gap; Ctrl+N badge crowds button edge (-4, provisional); Quick-action 'New Sale' icon cut at left edge of button (-4, provisional); Card-to-background separation weak in dark theme; not measured (-4) | Measure card vs canvas contrast; compare surface-raised token in DESIGN §2; Check header and quick-action padding in Tauri WebView; Do not penalise fold cropping of chart in first viewport | IntegrityVerifier |

## Native (Tauri) evidence — preferred where it applies (proposal; see `native-plans.md`)

- `audit-dashboard-light-1280` 86 revise: G-shared-header-icons (faint lock icon on white; raw-pixel contrast 1.05, non-text comparison; live colour not measured; bell claim withdrawn). The chart cut at the viewport bottom is expected (fold), not a defect.
