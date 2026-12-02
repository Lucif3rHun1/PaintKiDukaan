# Scroll geometry and bottom captures (Obscura, 1280x800, light)

Status: PROVISIONAL. Obscura engine. Scroll container found by `overflow-y` auto/scroll and `scrollHeight > clientHeight`. "Bottom" = `scrollTop` set to max on the page MAIN (not NAV). Raw: `raw/out.json`, `raw/out-backup.json`, `raw/out-geom.json`, `raw/out-wheel2.json`.

| Route | MAIN clientH / scrollH | max scrollTop | Bottom scrollTop (DOM) | Bottom pixels vs top | Verdict |
|---|---|---|---|---|---|
| `#/settings/catalog/catalog?tab=brands` | 744 / 1102 | 358 | 358 | **identical** (sha 5585d903…) | pixels NOT valid, see below |
| `#/items/new` | 744 / 1356 | 612 | 612 | differs (df52… → 7296…) | valid bottom |
| `#/settings/system/backup` | 744 / 774 | 30 | 30 | differs (5226… → 9b8c…) | valid bottom (30px) |
| `#/reports/sales` | 744 / 811 | 67 | 67 | differs (db31… → 53dd…) | valid bottom |
| `#/formulas/new` | no MAIN overflow | 0 | n/a | n/a | **fits, no bottom needed** |

Notes:
- Formulas/new: only the NAV sidebar overflows (696/657). My first bottom pass scrolled NAV, which is not page content. Its image is not a page bottom and is not used.
- Backup: first bottom pass also scrolled NAV (wrong container). Re-run targeted MAIN; that is the valid capture.
- Brands: DOM confirms the scroll. H1 "Catalog lists" moves 84 → -274 px; last row "Deactivate" moves 1049 → 691. The screenshot still matches the top capture after: JS scrollTop, real mouse wheel (`Input.dispatchMouseEvent mouseWheel`, deltaY 3000) and a 6 s wait. Prior recapture parts 1 and 2 (sha 5585…) are therefore the same stale top image. **Part 2 is not a bottom capture.**
- Items/new, backup, reports: pixel change confirms repaint on those pages.
- Long categories not covered: settings catalog categories, units, locations, customer types, edit pages. Only the routes above were run (minimum meaningful set).

## Control check (is it Obscura or the page?)
- `control/CONTROL-ONLY-scroll-paint.html` (minimal data-URL page, red/green/blue/yellow stripes, 400px scroller): scrollTop 0 → 400, pixels differ (e7e7… → 48d4…). Obscura repaints a minimal scroll.
- So the brands stale image is NOT a general Obscura inability to paint scroll. Cause not identified (page-specific). Do not call it an app bug or an engine bug until WebView evidence.
