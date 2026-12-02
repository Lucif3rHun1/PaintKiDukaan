# Security wizard fixtures — action plans (PROPOSAL; 8 under-90, both groups VERIFY FIRST)

Status: **PROPOSAL. NO APP PATCH until the native measurement confirms a mismatch.** Source of findings: `../evidence/security-wizard-review.md`. Verdicts: `../evidence/security-wizard-verdicts/index.md`. Visual scores only; functional items are cross-references.

## Group 1 — shop step font (4 captures, 88 revise)

Captures: `first-launch--step2-shop--{empty|filled}--1280-dark[--BOTTOM].png`.

- **Observed (provisional):** address textarea appears monospace in Obscura while other inputs are sans-serif.
- **Source:** `src/lib/security/firstLaunch.tsx` line 73 (`inputClass`, no font-family, no font-mono); lines 343–345 textarea uses `inputClass` + `min-h-[4.5rem] py-3`. Cause not established: global CSS in `src/index.css` (line 82) is not selector-matched here.
- **VERIFY FIRST:** compare computed `font-family` of `#address` and `#shopName` in the native build (or a Tauri-equivalent computed-style read). No app change before this.
- **Decision:**
  - If native is also sans-serif: the mismatch is an Obscura artifact. Zero app patch.
  - If native shows a real mismatch: consider a minimal existing font-inherit candidate, after measurement. No mandatory new font, palette or component.
- **Acceptance:** computed font-family of the two inputs recorded in native and documented; any patch verified by re-capture and the same measurement.

## Group 2 — restore step 1 spacing (4 captures, 88 revise)

Captures: `restore--step1-file--{empty|filled}--1280-dark[--BOTTOM].png`.

- **Observed (provisional):** File step label close to the option card; Backup file path label close under the card. PNG glyph estimates only, not DOM bounds.
- **Filled capture:** the editable path field uses a sans font, while the confirm step's read-only field uses monospace. This is intentional (different context) and NOT a defect. The font comparison is removed from this group's findings.
- **VERIFY FIRST:** measure element bounding boxes and the existing `space-y` gap in the native build. If no native DOM capability exists without new setup, do not reset the app to obtain it; record UNVERIFIED.
- **Decision:** adjust only after measured bounds confirm a real gap. Do not add an automatic `space-y-4`, a new token or a widget.
- **Acceptance:** measured gap recorded in native; any change verified by re-capture and bounds check.

## Not planned

- Live restore, crypto, first-launch transition, PDE activation: UNVERIFIED. Not tested by these fixtures.
- The 16 pass items need no plan.
- Enter probe native behaviour: UNVERIFIED; no plan until observed in native.
