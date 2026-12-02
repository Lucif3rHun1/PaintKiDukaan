# Recapture verdicts (repaired schema)

Status: **PROVISIONAL.** Seven recaptures were viewed and scored by the Recapture session. Eight recaptures are captured and unscored; they are listed below without JSON. Obscura engine (not Tauri WebView), first viewport, internal DESIGN.md consistency only, WCAG unmeasured.

Each scored object has exactly the six verdict keys; the filename is the heading and the JSON filename, not a key. Canonical copies (actual files):
- `verdicts/recapture--vendors--detail-1-edit-dialog--1280-light.json`
- `verdicts/recapture--customers--detail-1-more-actions--1280-light.json`
- `verdicts/recapture--sales--detail-1-actions-menu--1280-light.json`
- `verdicts/recapture--formulas--new--1280-light.json`
- `verdicts/recapture--locked-after-supported-lock--1280-light.json`
- `verdicts/recapture--reports--sales--1280-light--part-2-of-2.json`
- (removed duplicate verdict; historical only)

Supersession: `vendors--detail-1-edit-dialog` and `formulas--new` (originals, UNSCORED) are superseded by the recaptures below. `customers--detail-1-more-actions` and `sales--detail-1-actions` originals were "menu not open"; the menu state is scored here.


## HISTORICAL: scored recaptures at the earlier pass (7; superseded, see the Final Verifier section)

Source: Recapture session (`ses_dda1ffae7ffelBF7UzIffyPKra`), exact JSON from its export.

### `recapture--vendors--detail-1-edit-dialog--1280-light.png`

```json
{
  "score": 60,
  "verdict": "revise",
  "category_match": true,
  "differences": [
    "Edit vendor dialog renders inline at top-left, overlapping the Ledger heading, not centered with a scrim.",
    "Save button sits at the viewport bottom edge, partly clipped (Ctrl+S hint cut).",
    "Opening balance and Phone fields show values with text top-aligned in the input box."
  ],
  "suggestions": [
    "Confirm InlineDialog opens as a modal in WebView; if not, that is a real placement defect.",
    "Keep dialog actions inside the viewport: scroll the dialog body and pin Save/Cancel."
  ],
  "reasoning": "PROVISIONAL recapture review, Obscura engine (not Tauri WebView), first viewport; internal DESIGN.md consistency only; WCAG unmeasured. Source: Recapture session. Form fields and labels are correct and populated. Placement and clipping need confirmation in WebView."
}
```

### `recapture--customers--detail-1-more-actions--1280-light.png`

```json
{
  "score": 70,
  "verdict": "revise",
  "category_match": true,
  "differences": [
    "Flag and Archive menu opens correctly, anchored under the ellipsis trigger.",
    "Archive is shown in destructive red without a separate confirmation cue visible in this state.",
    "Header action row is crowded: Edit, New sale, Record payment and the ellipsis sit close together."
  ],
  "suggestions": [
    "Keep the menu anchored as is; it is the correct reference for overflow menus.",
    "Give header actions more gap or move secondary actions into the menu."
  ],
  "reasoning": "PROVISIONAL recapture review, Obscura engine (not Tauri WebView), first viewport; internal DESIGN.md consistency only; WCAG unmeasured. Source: Recapture session. Menu behavior and placement are correct. Header density is the main issue."
}
```

### `recapture--sales--detail-1-actions-menu--1280-light.png`

```json
{
  "score": 68,
  "verdict": "revise",
  "category_match": true,
  "differences": [
    "Action menu opens with Download PDF, Share and Convert to FBill; alignment is correct.",
    "Items table: the item name column is too narrow, so 'Asian Paints · Visual Qa Emulsion 1 L' wraps across five lines while the Amount column has spare width.",
    "Print and Return items sit next to the menu trigger with no separator."
  ],
  "suggestions": [
    "Give the item column a min width or let the name span the row; the right columns need less width.",
    "Add a separator or spacing between Print and Return items."
  ],
  "reasoning": "PROVISIONAL recapture review, Obscura engine (not Tauri WebView), first viewport; internal DESIGN.md consistency only; WCAG unmeasured. Source: Recapture session. Menu is correct. The sale detail table layout is the real defect."
}
```

### `recapture--formulas--new--1280-light.png`

```json
{
  "score": 72,
  "verdict": "revise",
  "category_match": true,
  "differences": [
    "New formula form is clear: Shade ID and Name on one row, Retail price below, Cancel and Save at the bottom right.",
    "'Mixed on a base' checkbox is the browser default native checkbox, unbranded against the rest of the form.",
    "Retail price row has a ₹ prefix and value, aligned correctly."
  ],
  "suggestions": [
    "Replace the native checkbox with a shared Checkbox primitive (see components-framework-plan).",
    "Align the Shade ID input height with the Name input (both shown at the same height here)."
  ],
  "reasoning": "PROVISIONAL recapture review, Obscura engine (not Tauri WebView), first viewport; internal DESIGN.md consistency only; WCAG unmeasured. Source: Recapture session. Form hierarchy and actions follow the DESIGN.md reference. The native checkbox breaks the visual system."
}
```

### `recapture--locked-after-supported-lock--1280-light.png`

```json
{
  "score": 70,
  "verdict": "revise",
  "category_match": true,
  "differences": [
    "Lock card renders correctly with PIN field, helper text and recovery link.",
    "Unlock button label sits at the top of the button rather than centered.",
    "Key icon sits below the PIN dots instead of inline."
  ],
  "suggestions": [
    "Confirm Unlock label centering in WebView; if it is off there, fix the button flex alignment.",
    "Confirm key icon position in WebView before any change."
  ],
  "reasoning": "PROVISIONAL recapture review, Obscura engine (not Tauri WebView), first viewport; internal DESIGN.md consistency only; WCAG unmeasured. Source: Recapture session. This is the correct locked state, unlike the earlier bootstrap-error capture. Same provisional alignment findings as before."
}
```

### `recapture--reports--sales--1280-light--part-2-of-2.png`

```json
{
  "score": 66,
  "verdict": "revise",
  "category_match": true,
  "differences": [
    "Day table is populated (27 Nov and 29 Nov rows) with totals; rows render in this engine, unlike the items/sales lists.",
    "'By brand' and 'By customer type' label cells truncate ('A …', 'R …', 'Br …').",
    "Day table has an empty row gap below the last date before the totals row."
  ],
  "suggestions": [
    "Give the By brand and By customer type tables more column width, or wrap labels.",
    "Remove or collapse the empty row before the total."
  ],
  "reasoning": "PROVISIONAL recapture review, Obscura engine (not Tauri WebView), first viewport; internal DESIGN.md consistency only; WCAG unmeasured. Source: Recapture session. Populated report tables confirm DataTable renders in this engine. Truncation and an empty row are real layout issues."
}
```

### `recapture--settings--catalog--brands--1280-light--part-2-of-2.png` — HISTORICAL 64, REMOVED (duplicate of part-1; invalid as bottom)

```json
{
  "score": 64,
  "verdict": "revise",
  "category_match": true,
  "differences": [
    "Count badge '2' on the Locations tab overlaps the first letter of 'Customer types'.",
    "Row actions 'Edit prefix' and 'Deactivate' are cramped against the row edge; the table does not fill the 1256px content width.",
    "Long brand names truncate ('Birla Op…', 'Indi …Paints')."
  ],
  "suggestions": [
    "Fix the tab badge spacing so the count does not overlap the label.",
    "Widen the action column or stack the two actions; let the table fill the content width."
  ],
  "reasoning": "PROVISIONAL recapture review, Obscura engine (not Tauri WebView), first viewport; internal DESIGN.md consistency only; WCAG unmeasured. Source: Recapture session. Table rows and sidebar rail are correct. Tab badge overlap is a clear defect."
}
```

## Captured, unscored, not reviewed (earlier list of 8; now 5 unscored, see the Final Verifier section)

No verdict JSON. Not viewed by the Recapture session or the Integrity session.

- `recapture--sales--new--cart-line--1280-light.png`
- `recapture--sales--new--more-menu-probe--1280-light.png`
- `recapture--reports--sales--1280-light--part-1-of-2.png`
- `recapture--settings--backup--1280-light--part-1-of-2.png`
- `recapture--settings--backup--1280-light--part-2-of-2.png`
- `recapture--settings--catalog--brands--1280-light--part-1-of-2.png`
- `recapture--logs--1280-light--part-1-of-1.png`
- `recapture--unlocked-after-pin--customers--1280-light.png`

Blank capture (CONFIRMED by hash): `recapture--logs--1280-light--part-1-of-1.png` has the same SHA-256 as the blank original `vendors--detail-1-edit-dialog--1280-light.png`. It is a blank image, not a coverage record and not scored.

## Supplemental pass (proposals; canonical unchanged)

- `recapture--settings--catalog--brands--1280-light--part-2-of-2.png`: **INVALID AS BOTTOM.** Byte-identical to part 1 (SHA-256 `5585d903…f70`). Its canonical 64 stays until Verifier, but it is not page-bottom coverage. Proposed value for the image: part 1 at 78 (`proposed-verdicts/`).
- Proposed, non-canonical: `recapture--settings--backup--1280-light--part-2-of-2` 94 (pass); `recapture--unlocked-after-pin--customers--1280-light` 88 (revise, ambiguity flag).
- Unscored: `recapture--sales--new--cart-line--1280-light` (duplicate state; cart empty; name misleading), `recapture--sales--new--more-menu-probe--1280-light` (probe failed), `recapture--reports--sales--1280-light--part-1-of-2`, `recapture--settings--backup--1280-light--part-1-of-2` (top viewports, not scored as new), `recapture--logs--1280-light--part-1-of-1` (blank).

## Final Verifier adjudication (CURRENT; supersedes the sections above)

Source: `ses_dd7aa20dcffe52SemQxSkZIdpE`, latest report. Canonical JSON in `verdicts/` (six keys; image filename outside the object).

Scored recaptures (9):

| Recapture | Canonical |
|---|---|
| `recapture--vendors--detail-1-edit-dialog--1280-light.png` | 60 revise |
| `recapture--customers--detail-1-more-actions--1280-light.png` | 70 revise |
| `recapture--sales--detail-1-actions-menu--1280-light.png` | 68 revise |
| `recapture--formulas--new--1280-light.png` | 72 revise |
| `recapture--locked-after-supported-lock--1280-light.png` | 70 revise |
| `recapture--reports--sales--1280-light--part-2-of-2.png` | 66 revise (genuine page-bottom) |
| `recapture--settings--backup--1280-light--part-2-of-2.png` | 84 revise (genuine page-bottom) |
| `recapture--settings--catalog--brands--1280-light--part-1-of-2.png` | 72 revise (top viewport) |
| `recapture--unlocked-after-pin--customers--1280-light.png` | 84 revise |

Duplicate (no verdict): `recapture--settings--catalog--brands--1280-light--part-2-of-2.png` is byte-identical to part-1 (SHA-256 `5585d903…f70`). It is top viewport, not bottom coverage. Its earlier 64 is removed.

Unscored (5): `recapture--sales--new--cart-line--1280-light.png` (duplicate state; cart empty; name misleading), `recapture--sales--new--more-menu-probe--1280-light.png` (probe failed), `recapture--reports--sales--1280-light--part-1-of-2.png` and `recapture--settings--backup--1280-light--part-1-of-2.png` (top viewports, not scored as new), `recapture--logs--1280-light--part-1-of-1.png` (CONFIRMED blank, SHA-256 equal to the blank vendor-edit original).

Counts: 15 recaptures = 9 scored + 1 duplicate + 5 unscored.
