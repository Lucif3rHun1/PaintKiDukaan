# Responsive and dark verdicts (repaired schema)

Status: **PROVISIONAL.** Obscura engine (not Tauri WebView), first viewport only, internal DESIGN.md consistency only, WCAG unmeasured. Not acceptance. Replaces the earlier ordinal-keyed and non-schema text in this file.

Each JSON object has exactly the six verdict keys: `score`, `verdict`, `category_match`, `differences`, `suggestions`, `reasoning`. The capture filename is the heading above each object and the JSON filename in `verdicts/`; it is not a key inside the object.

Sources and corrections: `scoring-corrections.md`. Canonical copies: `verdicts/<capture stem>.json`. Designer-supplied values are not re-viewed by IntegrityVerifier, except `items--list--375-light` and `sales--list--375-light` (corrected) and `dashboard--business--1280-dark` (corrected).

Not scored here (no verdict): `sales--detail-1--1280-dark.png` is UNVERIFIED (its -8 deduction was non-visual money; a visual-only reassessment is pending).


## 375 light (19 captures)

Designer 375 JSON mapped by filename; `items--list` and `sales--list` are IntegrityVerifier corrections.

### `dashboard--business--375-light.png`

```json
{
  "score": 66,
  "verdict": "revise",
  "category_match": true,
  "differences": [
    "Top nav labels clipped to fragments ('ashb…','i…') (-4)",
    "Quick-action row wraps; Close Day button sits on separate row with mismatched width (-8)",
    "Business metric cards stack long, Overdue chip misaligned (-6)",
    "Ghost nav labels: provisional engine artifact, not confirmed (-8 counted above as layout)"
  ],
  "suggestions": [
    "Two-column equal-width action grid below 480px",
    "Nav: icon plus short label or tooltip, no clipping",
    "Verify nav label render in Tauri"
  ],
  "reasoning": "PROVISIONAL, Obscura engine (not Tauri WebView), first viewport, internal DESIGN.md consistency only; WCAG unmeasured. Source: Designer 375 light ordinal JSON, mapped by filename (IntegrityVerifier mapping); not re-viewed by IntegrityVerifier. Baseline 90. Single column and card order follow §5. Deductions: nav clipping -4, action-row wrap -8, metric/chip alignment -6, provisional text clipping -8 (not confirmed)."
}
```

### `not-found--375-light.png`

```json
{
  "score": 82,
  "verdict": "revise",
  "category_match": true,
  "differences": [
    "Top nav labels clipped (-4)",
    "Top bar repeats 'Page not found' title beside page heading (-4)"
  ],
  "suggestions": [
    "Hide duplicate title in top bar on not-found route",
    "Nav label fallback as above"
  ],
  "reasoning": "PROVISIONAL, Obscura engine (not Tauri WebView), first viewport, internal DESIGN.md consistency only; WCAG unmeasured. Source: Designer 375 light ordinal JSON, mapped by filename (IntegrityVerifier mapping); not re-viewed by IntegrityVerifier. Baseline 90. Centered empty state, copy and single action match §6 empty pattern. Deductions -4 nav, -4 duplicate title."
}
```

### `returns--list--375-light.png`

```json
{
  "score": 80,
  "verdict": "revise",
  "category_match": true,
  "differences": [
    "Returns rows not rendered for 1 return; empty-state absent (provisional, verify) (-6)",
    "Top nav labels clipped (-4)"
  ],
  "suggestions": [
    "Verify rows in Tauri with data",
    "Nav label fallback"
  ],
  "reasoning": "PROVISIONAL, Obscura engine (not Tauri WebView), first viewport, internal DESIGN.md consistency only; WCAG unmeasured. Source: Designer 375 light ordinal JSON, mapped by filename (IntegrityVerifier mapping); not re-viewed by IntegrityVerifier. Baseline 90. Header and single-column layout correct. Deductions -6 unverified missing row, -4 nav."
}
```

### `logs--375-light.png`

```json
{
  "score": 38,
  "verdict": "fail",
  "category_match": true,
  "differences": [
    "Message column overflows viewport; Level pill takes ~1/5 width; text cut ('[DB] COMM', 'tables=47') (-30)",
    "Horizontal overflow violates §5 'no viewport horizontal scroll' (-12)",
    "Top nav labels clipped (-4)",
    "Entries wrap mid-token ('checking for…', 'iDukaan/rele…') (-6)"
  ],
  "suggestions": [
    "Mobile log row layout: time and level on one line, message full width, wrapped and clamped to 2 lines, full text on tap",
    "No horizontal overflow",
    "Nav label fallback"
  ],
  "reasoning": "PROVISIONAL, Obscura engine (not Tauri WebView), first viewport, internal DESIGN.md consistency only; WCAG unmeasured. Source: Designer 375 light ordinal JSON, mapped by filename (IntegrityVerifier mapping); not re-viewed by IntegrityVerifier. Baseline 90. Core log readability broken at 375; §5 violated. Deductions total -52, scored 38 (fail). Light 1280 log state differs (blob line), so not directly comparable."
}
```

### `customers--detail-1--375-light.png`

```json
{
  "score": 76,
  "verdict": "revise",
  "category_match": true,
  "differences": [
    "Metric cards in 2×2 grid, §5 asks one column (-6)",
    "Action row wraps; orphan '…' button on second row (-4)",
    "Record payment button touches right edge (-4)",
    "Top nav labels clipped (-4)"
  ],
  "suggestions": [
    "One-column metric stack at 375",
    "Consistent action row with overflow menu",
    "Nav fallback"
  ],
  "reasoning": "PROVISIONAL, Obscura engine (not Tauri WebView), first viewport, internal DESIGN.md consistency only; WCAG unmeasured. Source: Designer 375 light ordinal JSON, mapped by filename (IntegrityVerifier mapping); not re-viewed by IntegrityVerifier. Baseline 90. Header, ledger and notes sections clean. Deductions -18."
}
```

### `vendors--list--375-light.png`

```json
{
  "score": 62,
  "verdict": "revise",
  "category_match": true,
  "differences": [
    "Vendors rows not rendered (provisional, verify) (-6)",
    "Filter chips ~28px high, below 44px target for interactive chips (-4)",
    "Top nav labels clipped (-4)",
    "New vendor button nested under title, not in action row (-4)"
  ],
  "suggestions": [
    "Verify rows in Tauri",
    "44px chip height",
    "Nav fallback"
  ],
  "reasoning": "PROVISIONAL, Obscura engine (not Tauri WebView), first viewport, internal DESIGN.md consistency only; WCAG unmeasured. Source: Designer 375 light ordinal JSON, mapped by filename (IntegrityVerifier mapping); not re-viewed by IntegrityVerifier. Baseline 90. Deductions -18."
}
```

### `reports--customers--375-light.png`

```json
{
  "score": 68,
  "verdict": "revise",
  "category_match": true,
  "differences": [
    "Customers-owe table overflows: BALANCE column cut at right edge (-14)",
    "'All clear' empty copy oversized relative to panel (-4)",
    "Top nav labels clipped (-4)"
  ],
  "suggestions": [
    "Table card-list at 375 or horizontal scroll inside card only",
    "Empty state at body scale",
    "Nav fallback"
  ],
  "reasoning": "PROVISIONAL, Obscura engine (not Tauri WebView), first viewport, internal DESIGN.md consistency only; WCAG unmeasured. Source: Designer 375 light ordinal JSON, mapped by filename (IntegrityVerifier mapping); not re-viewed by IntegrityVerifier. Baseline 90. Tabs and purple active underline clear. Deductions -22."
}
```

### `inward--detail-1--375-light.png`

```json
{
  "score": 56,
  "verdict": "revise",
  "category_match": true,
  "differences": [
    "Items table squeezed: Item column wraps 5 lines; Qty and Cost sub-lines crowded (-20)",
    "Print labels button under 44px (-4)",
    "Sub-lines like 'Visual QA Carton × 12' crushed (-6)",
    "Top nav labels clipped (-4)"
  ],
  "suggestions": [
    "Item row as stacked card at 375",
    "44px action buttons",
    "Nav fallback"
  ],
  "reasoning": "PROVISIONAL, Obscura engine (not Tauri WebView), first viewport, internal DESIGN.md consistency only; WCAG unmeasured. Source: Designer 375 light ordinal JSON, mapped by filename (IntegrityVerifier mapping); not re-viewed by IntegrityVerifier. Baseline 90. Vendor card and totals stacking correct. Deductions -34."
}
```

### `sales--new--375-light.png`

```json
{
  "score": 72,
  "verdict": "revise",
  "category_match": true,
  "differences": [
    "Placeholder text overlaps Scan control (-8)",
    "Segmented labels 'Bill/FBill/Quotation' crowded (-6)",
    "Top nav labels clipped (-4)"
  ],
  "suggestions": [
    "Scan button outside input padding",
    "Segmented control wraps to 2 rows at 375 or uses shorter labels",
    "Nav fallback"
  ],
  "reasoning": "PROVISIONAL, Obscura engine (not Tauri WebView), first viewport, internal DESIGN.md consistency only; WCAG unmeasured. Source: Designer 375 light ordinal JSON, mapped by filename (IntegrityVerifier mapping); not re-viewed by IntegrityVerifier. Baseline 90. Cart empty state and customer card clear. Deductions -18."
}
```

### `settings--shop-info--375-light.png`

```json
{
  "score": 84,
  "verdict": "revise",
  "category_match": true,
  "differences": [
    "Top nav labels clipped (-4)",
    "Helper and banner text wraps 3 lines in warning card (-2)"
  ],
  "suggestions": [
    "Nav fallback",
    "Shorter banner copy"
  ],
  "reasoning": "PROVISIONAL, Obscura engine (not Tauri WebView), first viewport, internal DESIGN.md consistency only; WCAG unmeasured. Source: Designer 375 light ordinal JSON, mapped by filename (IntegrityVerifier mapping); not re-viewed by IntegrityVerifier. Baseline 90. Single column, full-width fields, scope selector at top match §5. Deductions -6."
}
```

### `settings--theme--375-light.png`

```json
{
  "score": 84,
  "verdict": "revise",
  "category_match": true,
  "differences": [
    "Top nav labels clipped (-4)",
    "Duplicate 'Appearance' heading (page title and section title) weakens §3 hierarchy (-2)"
  ],
  "suggestions": [
    "Single heading or distinct section title",
    "Nav fallback"
  ],
  "reasoning": "PROVISIONAL, Obscura engine (not Tauri WebView), first viewport, internal DESIGN.md consistency only; WCAG unmeasured. Source: Designer 375 light ordinal JSON, mapped by filename (IntegrityVerifier mapping); not re-viewed by IntegrityVerifier. Baseline 90. Option cards full width, 44px+ targets, selected state visible. Deductions -6."
}
```

### `reports--sales--375-light.png`

```json
{
  "score": 68,
  "verdict": "revise",
  "category_match": true,
  "differences": [
    "Table columns off right edge: BILLS, CASH, UPI cut (-14)",
    "KPI grid 2-col, §5 asks one column (-6)",
    "Download button crowds filter row (-4)",
    "Top nav labels clipped (-4)"
  ],
  "suggestions": [
    "Stacked KPIs; table card-list or scroll inside card",
    "Nav fallback"
  ],
  "reasoning": "PROVISIONAL, Obscura engine (not Tauri WebView), first viewport, internal DESIGN.md consistency only; WCAG unmeasured. Source: Designer 375 light ordinal JSON, mapped by filename (IntegrityVerifier mapping); not re-viewed by IntegrityVerifier. Baseline 90. Deductions -28."
}
```

### `items--list--375-light.png`

```json
{
  "score": 62,
  "verdict": "revise",
  "category_match": true,
  "differences": [
    "Top nav labels fragmented ('ashb…','i…','tet…') (-4)",
    "Filter chips about 22px high, under 44px primary target (-4, estimated from image)",
    "List body empty though 1 item exists (provisional engine suspect, not confirmed) (-20)"
  ],
  "suggestions": [
    "Re-capture after nav label fallback; check Obscura font metrics",
    "Measure chip height at 375; 44px for primary mobile actions",
    "Verify rows in Tauri WebView with the 1-item fixture before judging body"
  ],
  "reasoning": "PROVISIONAL, Obscura engine (not Tauri WebView), first viewport, internal DESIGN.md consistency only; WCAG unmeasured. Source: IntegrityVerifier (authoritative correction). Baseline 90 (DESIGN §5, 375). Deductions -28; -20 is provisional, so score is provisional. Prior 50 has no reproducible breakdown and is superseded."
}
```

### `sales--list--375-light.png`

```json
{
  "score": 56,
  "verdict": "revise",
  "category_match": true,
  "differences": [
    "Top nav labels fragmented (-4)",
    "Unpaid chip wraps alone onto second row (-6)",
    "Segmented 'Quotation' label tight to segment edge, not clipped (-4)",
    "List body empty though header says 2 bills (provisional engine suspect) (-20)"
  ],
  "suggestions": [
    "Single-row chip group or fit-content segmented control at 375",
    "Verify rows in Tauri WebView before judging body",
    "Nav label fallback"
  ],
  "reasoning": "PROVISIONAL, Obscura engine (not Tauri WebView), first viewport, internal DESIGN.md consistency only; WCAG unmeasured. Source: IntegrityVerifier (authoritative correction). Baseline 90. Deductions -34, same -20 empty-body rule as items 375 and 1280 sales list (55). Designer's 72 is not supported."
}
```

### `formulas--detail-1--375-light.png`

```json
{
  "score": 64,
  "verdict": "revise",
  "category_match": true,
  "differences": [
    "From/To date inputs collapsed to ~18px wide (-12)",
    "Copy ID and Edit buttons ~32px high, under 44px (-4)",
    "Table headers beyond viewport (-6)",
    "Top nav labels clipped (-4)"
  ],
  "suggestions": [
    "Date input min width",
    "44px actions at 375",
    "Table scroll inside card"
  ],
  "reasoning": "PROVISIONAL, Obscura engine (not Tauri WebView), first viewport, internal DESIGN.md consistency only; WCAG unmeasured. Source: Designer 375 light ordinal JSON, mapped by filename (IntegrityVerifier mapping); not re-viewed by IntegrityVerifier. Baseline 90. Summary block and empty state clear. Deductions -26."
}
```

### `day-close--detail-2026-11-27--375-light.png`

```json
{
  "score": 78,
  "verdict": "revise",
  "category_match": true,
  "differences": [
    "Title wraps beside back link (-4)",
    "Closed/Matched pills tight (-4)",
    "Top nav labels clipped (-4)"
  ],
  "suggestions": [
    "Title on own line",
    "Pill spacing"
  ],
  "reasoning": "PROVISIONAL, Obscura engine (not Tauri WebView), first viewport, internal DESIGN.md consistency only; WCAG unmeasured. Source: Designer 375 light ordinal JSON, mapped by filename (IntegrityVerifier mapping); not re-viewed by IntegrityVerifier. Baseline 90. Reconciliation card single column, variance Matched pill with text, Reopen day visible. Deductions -12."
}
```

### `sales--detail-1--375-light.png`

```json
{
  "score": 62,
  "verdict": "revise",
  "category_match": true,
  "differences": [
    "Items table crushed: Qty Ret and Rate Disc columns wrap (-20)",
    "Print and Return items buttons ~32px, under 44px (-4)",
    "Top nav labels clipped (-4)"
  ],
  "suggestions": [
    "Item card at 375",
    "44px action buttons"
  ],
  "reasoning": "PROVISIONAL, Obscura engine (not Tauri WebView), first viewport, internal DESIGN.md consistency only; WCAG unmeasured. Source: Designer 375 light ordinal JSON, mapped by filename (IntegrityVerifier mapping); not re-viewed by IntegrityVerifier. Baseline 90. Returns and later-payment sections single column. Deductions -28."
}
```

### `health--375-light.png`

```json
{
  "score": 82,
  "verdict": "revise",
  "category_match": true,
  "differences": [
    "'Learn' helper links ~24px text target (-4)",
    "Top nav labels clipped (-4)"
  ],
  "suggestions": [
    "44px link target",
    "Nav fallback"
  ],
  "reasoning": "PROVISIONAL, Obscura engine (not Tauri WebView), first viewport, internal DESIGN.md consistency only; WCAG unmeasured. Source: Designer 375 light ordinal JSON, mapped by filename (IntegrityVerifier mapping); not re-viewed by IntegrityVerifier. Baseline 90. Status banner, Operations and Application cards single column, status clear. Deductions -8."
}
```

### `items--detail-1--375-light.png`

```json
{
  "score": 58,
  "verdict": "revise",
  "category_match": true,
  "differences": [
    "Metric/info grid overlap: barcode panel covers 'Retail' metric card text (-12)",
    "Info grid values truncated: 'Asian…', 'Shop …', '29 N…' (-10)",
    "Stock ledger columns overflow (-6)",
    "Top nav labels clipped (-4)"
  ],
  "suggestions": [
    "Fix stacking so panels do not overlap; single-column info list",
    "Ledger as card list at 375",
    "Nav fallback"
  ],
  "reasoning": "PROVISIONAL, Obscura engine (not Tauri WebView), first viewport, internal DESIGN.md consistency only; WCAG unmeasured. Source: Designer 375 light ordinal JSON, mapped by filename (IntegrityVerifier mapping); not re-viewed by IntegrityVerifier. Baseline 90. Title and action row acceptable. Deductions -32."
}
```

## 768 light (3 captures)

Designer 768 JSON, order of metadata.

### `dashboard--business--768-light.png`

```json
{
  "score": 82,
  "verdict": "revise",
  "category_match": true,
  "differences": [
    "Top-bar 'New sale' primary button icon clipped at left edge (-4)",
    "'Close Day · Overdue' chip overflows its button border (-4)"
  ],
  "suggestions": [
    "Button min-width and icon inset",
    "Chip inside button padding"
  ],
  "reasoning": "PROVISIONAL, Obscura engine (not Tauri WebView), first viewport, internal DESIGN.md consistency only; WCAG unmeasured. Source: Designer 768 light JSON (tablet). Baseline 90. Rail nav matches §5 768–1023 compact chrome, quick actions single row, KPI 2×2 allowed. Deductions -8."
}
```

### `items--list--768-light.png`

```json
{
  "score": 76,
  "verdict": "revise",
  "category_match": true,
  "differences": [
    "Items rows not rendered (provisional, verify) (-6)",
    "'New item F6' key badge clipped (-4)",
    "Top-bar 'New sale' button icon clipped (-4)"
  ],
  "suggestions": [
    "Verify rows in Tauri",
    "Badge padding"
  ],
  "reasoning": "PROVISIONAL, Obscura engine (not Tauri WebView), first viewport, internal DESIGN.md consistency only; WCAG unmeasured. Source: Designer 768 light JSON (tablet). Baseline 90. Rail, filter row and search fit one row. Deductions -14."
}
```

### `sales--list--768-light.png`

```json
{
  "score": 72,
  "verdict": "revise",
  "category_match": true,
  "differences": [
    "Segmented 'Quotation' label clipped; chip row cramped (-8)",
    "Sales rows not rendered (provisional, verify) (-6)",
    "Top-bar 'New sale' button icon clipped (-4)"
  ],
  "suggestions": [
    "Segmented fit-content width",
    "Verify rows in Tauri"
  ],
  "reasoning": "PROVISIONAL, Obscura engine (not Tauri WebView), first viewport, internal DESIGN.md consistency only; WCAG unmeasured. Source: Designer 768 light JSON (tablet). Baseline 90. Deductions -18."
}
```

## 1280 dark (7 scored captures)

Designer dark JSON; `dashboard--business--1280-dark` is the IntegrityVerifier correction (78).

### `customers--detail-1--1280-dark.png`

```json
{
  "score": 80,
  "verdict": "revise",
  "category_match": true,
  "differences": [
    "Ledger rows not rendered (provisional, verify) (-6)",
    "Action cluster Edit/New sale/Record payment tight, 'Record payment F7' badge clipped (-4)"
  ],
  "suggestions": [
    "Verify ledger rows in Tauri",
    "Action gap 8px"
  ],
  "reasoning": "PROVISIONAL, Obscura engine (not Tauri WebView), first viewport, internal DESIGN.md consistency only; WCAG unmeasured. Source: Designer 1280 dark JSON. Baseline 90. Dark token surfaces and KPI colours (blue billed, green received) follow §1 semantic use. Contrast of muted grey text not measured. Deductions -10."
}
```

### `logs--1280-dark.png`

```json
{
  "score": 82,
  "verdict": "revise",
  "category_match": true,
  "differences": [
    "Connection IDs ('cid=…') wrap mid-token onto second line (-4)",
    "Header 'New sale' button clipped (-4)"
  ],
  "suggestions": [
    "Monospace ID without wrap; allow only at whitespace",
    "Header button padding"
  ],
  "reasoning": "PROVISIONAL, Obscura engine (not Tauri WebView), first viewport, internal DESIGN.md consistency only; WCAG unmeasured. Source: Designer 1280 dark JSON. Baseline 90. Level pills (INFO, DEBUG, TRACE) use text plus colour, §8 met. Data state differs from light capture. Deductions -8."
}
```

### `dashboard--business--1280-dark.png`

```json
{
  "score": 78,
  "verdict": "revise",
  "category_match": true,
  "differences": [
    "Header 'New sale' label shows glyph gap; Ctrl+N badge crowds button edge (-4, provisional)",
    "Quick-action 'New Sale' icon cut at left edge of button (-4, provisional)",
    "Card-to-background separation weak in dark theme; not measured (-4)"
  ],
  "suggestions": [
    "Measure card vs canvas contrast; compare surface-raised token in DESIGN §2",
    "Check header and quick-action padding in Tauri WebView",
    "Do not penalise fold cropping of chart in first viewport"
  ],
  "reasoning": "PROVISIONAL, Obscura engine (not Tauri WebView), first viewport, internal DESIGN.md consistency only; WCAG unmeasured. Source: IntegrityVerifier correction (authoritative; supersedes 76). Baseline 90. Deductions -12. Cards are colour-differentiated, so 'identical metric walls' is not supported. Earlier 76 superseded."
}
```

### `health--1280-dark.png`

```json
{
  "score": 86,
  "verdict": "revise",
  "category_match": true,
  "differences": [
    "Header 'New sale' button clipped (-4)"
  ],
  "suggestions": [
    "Header button padding"
  ],
  "reasoning": "PROVISIONAL, Obscura engine (not Tauri WebView), first viewport, internal DESIGN.md consistency only; WCAG unmeasured. Source: Designer 1280 dark JSON. Baseline 90. Banner and card structure strong; dark success banner tinted, text-plus-icon. Deductions -4."
}
```

### `reports--sales--1280-dark.png`

```json
{
  "score": 80,
  "verdict": "revise",
  "category_match": true,
  "differences": [
    "'Br…' and 'Credit (unp…' truncated headers and labels (-4)",
    "Credit label truncated (-4)",
    "Blank row inside daily table (-2)"
  ],
  "suggestions": [
    "Column widths",
    "Remove empty row"
  ],
  "reasoning": "PROVISIONAL, Obscura engine (not Tauri WebView), first viewport, internal DESIGN.md consistency only; WCAG unmeasured. Source: Designer 1280 dark JSON. Baseline 90. Purple tab underline, KPI strip, totals row align with light. Deductions -10."
}
```

### `items--list--1280-dark.png`

```json
{
  "score": 80,
  "verdict": "revise",
  "category_match": true,
  "differences": [
    "Items rows not rendered (provisional, verify) (-6)",
    "'New item F6' badge clipped (-4)"
  ],
  "suggestions": [
    "Verify rows in Tauri",
    "Badge padding"
  ],
  "reasoning": "PROVISIONAL, Obscura engine (not Tauri WebView), first viewport, internal DESIGN.md consistency only; WCAG unmeasured. Source: Designer 1280 dark JSON. Baseline 90. Segmented filter and selects follow dark tokens. Deductions -10."
}
```

### `settings--theme--1280-dark.png`

```json
{
  "score": 86,
  "verdict": "revise",
  "category_match": true,
  "differences": [
    "Stray small marks at option-tile top corners and card edge (provisional engine artifact) (-4)"
  ],
  "suggestions": [
    "Verify edge marks in Tauri",
    "Remove if real"
  ],
  "reasoning": "PROVISIONAL, Obscura engine (not Tauri WebView), first viewport, internal DESIGN.md consistency only; WCAG unmeasured. Source: Designer 1280 dark JSON. Baseline 90. Dark option selected with blue border, System and Light tiles readable. Deductions -4."
}
```
