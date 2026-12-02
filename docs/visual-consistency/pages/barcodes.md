# Barcode labels (`#/barcodes`) — per-page plan (proposal)

Status: **PROPOSAL, not implementation.** Desktop 1280 light: **56**. Provisional, Obscura, first viewport. Route: `#/barcodes` (`src/lib/routes.ts:32`, `labels`). `#/items/barcodes` redirects to `#/barcodes` (`src/shell/routing.ts`).

Captures: `barcodes--1280-light.png` (scored); no dark or 375 barcode capture exists in `evidence/captures/` (not captured; do not cite).

## Plan
1. Barcode hint (priority): hint text is weak or clipped. Measure hint text size, placement and contrast (unmeasured) at 1280.
2. Confirm the empty-selection and invalid/missing-barcode states (VISUAL_QA_MATRIX "Barcode labels") are captured before scoring further.
3. Print path: printer and physical stock are Tauri/Windows evidence; browser capture does not prove print output.

## Acceptance (later)
- Hint text legible and not clipped at 375, 768, 1280 (light and dark).
- Empty and invalid states captured.
- Print output proven only by Tauri/Windows evidence.

## Unverified
- Print output; scanner; WCAG; full-page.

## Per-file findings (later desktop review, verbatim)

Canonical per-file table: `evidence/desktop-review-per-file.md`. Scores are provisional, Obscura, not confirmed bugs.

| Capture | Score | Differences | Suggestions | Status |
|---|---|---|---|---|
| `barcodes--1280-light.png` | 56 | printer hint overflows; printicon overlaps; grey bar | verify hint containment/icons | verdict JSON written (revise) |
