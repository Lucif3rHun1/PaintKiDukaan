# Runtime contrast pairs (Obscura, /#/sales, 1280x800)

Status: PROVISIONAL. Obscura engine, not Tauri WebView. Measured from computed styles of actual DOM elements. Machine data: `contrast-runtime.json`. Method: bg = ancestor backgrounds alpha-composited over white; fg = computed color, alpha x ancestor opacity, composited over bg; WCAG 2.x luminance. Thresholds: text 4.5, non-text 3.0.

## Measured pairs (static audit row → runtime value)

| Row | Theme | Element (text / sample) | fg | bg (runtime) | ratio | Static ratio | Result |
|---|---|---|---|---|---|---|---|
| MUT-04/06 | light | badge "2" and "Bill" (`text-muted-foreground` on `bg-muted`) | rgb(100,116,139) | rgb(241,245,249) | 4.344 | 4.341 | FAIL, real text |
| MUT | light | header "LOCAL TEST SHOP · Owner" and "—" on white | rgb(100,116,139) | rgb(255,255,255) | 4.759 | — | PASS |
| TXT-17 | light | sidebar avatar letter "O" on `bg-sidebar-primary` | rgb(248,250,252) | rgb(59,130,246) | 3.515 | 3.510 | FAIL, real glyph |
| MUT | dark | badge "2", "Bill" on rgb(30,41,59) | rgb(148,163,184) | rgb(30,41,59) | 5.705 | — | PASS |
| MUT | dark | header and "—" on panel | rgb(148,163,184) | rgb(3,13,38) | 7.518 | — | PASS |
| TXT-17 | dark | avatar "O" | rgb(15,23,42) | rgb(59,130,246) | 4.854 | 4.854 | PASS |
| NTX-INP-BG/PNL | light | `.input` search border vs page behind | rgb(226,232,240) | rgb(249,250,251) | 1.180 | 1.232 (on white) | FAIL by number; applicability below |
| NTX-INP-BG/PNL | dark | `.input` search border vs page behind | rgb(30,41,59) | rgb(2,8,23) | 1.368 | 1.369 | FAIL by number; applicability below |

## Applicability (read from actual DOM, not blind)

- MUT badge text (light 4.344): real text in a `bg-muted` badge on the sales kind tabs. **Applicable.** Runtime confirms the static failure.
- TXT-17 avatar (light 3.515): a single-letter glyph in the sidebar avatar. It is text, so 4.5 applies. Glyph is redundant with the "Owner" label beside it. **Applicable as text**, lower impact. Runtime confirms static.
- Input border (1.18 light / 1.37 dark): the search `INPUT` carries placeholder text `Search bill no, customer, phone…` and the SELECT/BUTTON have visible text. Border is not the sole identifier of the field. **Applicability: needs review (WCAG 1.4.11 may not apply where text identifies the control).** Not counted as a confirmed failure. The static ratio (1.232) used white; runtime backdrop is `surface-canvas` rgb(249,250,251), so the static number is slightly off.
- NOT MEASURED in this batch:
  - `bg-destructive/20` tint (static TNT-destructive-20-SNK 4.453): 0 matching elements on `/#/sales`. Needs a page that renders the tint.
  - Focus ring (`focus-visible:border-ring`, dark 2.977): the selector matched 14 non-focused elements. Needs a focused input in the runtime; not done.
  - Sunken muted (MUT-04 on `surface-sunken` rgb(241,245,249) in dark): not sampled.

## Runtime vs static
- Static audit values reproduce within 0.003 on the four token pairs measured (muted-on-muted, avatar, input dark). The input light value differs because the runtime backdrop is `surface-canvas`, not white.
- No new failure found. Runtime measured only the rows above.
