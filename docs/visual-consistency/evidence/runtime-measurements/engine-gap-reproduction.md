# Engine gap reproduction (CONTROL ONLY, not product UI)

Status: Obscura-only observation. No alternate browser engine was run (browser policy). Not a fix. Do not treat as the expected rendering of the Tauri WebView.

## Gap A: percentage height under a stretched flex item → content height
- File: `control/CONTROL-ONLY-percent-under-stretched-flex.html` (HTML saved verbatim).
- Results (`raw/out-control.json`, job `control-percent-stretched`): a1 (block parent) = 400 (expected 400); b1 (under stretched flex item, parent 300) = **900** (expected 300); c1 (under stretched item, parent 200) = **900** (expected 200). Expected values follow CSS Flexbox §9.8 (stretched item sizes are definite). Expected values are from the spec, not measured in a standards engine.
- Controls that pass: plain flex column with explicit 400px parent (302, `raw/r3-engine-out.json`). Block percentage (400).
- Impact on app (suspected, not proven): `src/` Sales list chain uses `h-full` under flex-1 parents. Obscura gives the scroller 2px height. See `README.md` M2/M3.

## Gap B: brands page scroll pixels (page-specific, NOT reproduced)
- Control `control/CONTROL-ONLY-scroll-paint.html` repaints correctly on scrollTop change. Brands page does not. Cause unknown. Recorded as open.

## Gap C: native dialog computed style (existing, see README M4)
- Modal dialog computed `position: static`, `::backdrop` computed background white, while `src/index.css:253` sets a scrim. Consistent with Obscura not applying UA `dialog:modal`/`::backdrop` computed styles. Not reproduced in a control page in this batch.

## Not claimed
- No pixel-perfect or WebView rendering claim. No CSS height forced in product code. No alternate engine (Playwright, Chromium, WebKit, Tauri WebView) used or claimed.
