# Security fixture verdicts (Designer, normalized to canonical baseline 90)

Status: **PROVISIONAL. Fixture evidence only.** These 24 files are real phase components rendered in DEV with inert fixtures (`#/__security/*`). They are **not** live security flows, no Tauri IPC was exercised, no keys were touched, and no reset was run. These verdicts are **separate from the 106 canonical capture verdicts** in `../verdicts/` and do not change those counts. Obscura engine, not the Tauri WebView.

## Normalization (source audit)

- The Designer applied a rubric that **starts at 100**. The supplied rubric starts at **90**.
- Canonical score = raw − 10. Every deduction is preserved; nothing is re-scored.
- Verdict: `pass` only when canonical score ≥ 90 **and** no measured AA failure. Otherwise `revise`. No `fail` (no 'fail' raw verdict was issued).
- Result: **24 files = 8 pass + 16 revise** (raw verdicts were 16 pass + 8 revise).
- Raw report kept for history: `../reports/designer-security-fixtures-session.md`.

## Files (exact filename table, in phase order)

Each JSON file is named after its PNG. Metadata below is outside the six keys. The PNG path is the exact path under `runtime-measurements/security-fixtures/`.

| JSON file (in this folder) | PNG path | Route | Viewport / theme | Kind | Raw (base 100) | Canonical (base 90) | Verdict |
|---|---|---|---|---|---|---|---|
| `first-launch--1280-light.png` | `evidence/runtime-measurements/security-fixtures/first-launch--1280-light.png` | `#/__security/first-launch` | 1280 light | TOP | 100 | 90 | pass |
| `first-launch--1280-light--BOTTOM.png` | `evidence/runtime-measurements/security-fixtures/first-launch--1280-light--BOTTOM.png` | `#/__security/first-launch` | 1280 light | BOTTOM | 100 | 90 | pass |
| `first-launch--375-light.png` | `evidence/runtime-measurements/security-fixtures/first-launch--375-light.png` | `#/__security/first-launch` | 375 light | TOP | 96 | 86 | revise |
| `first-launch--375-light--BOTTOM.png` | `evidence/runtime-measurements/security-fixtures/first-launch--375-light--BOTTOM.png` | `#/__security/first-launch` | 375 light | BOTTOM | 96 | 86 | revise |
| `first-launch--1280-dark.png` | `evidence/runtime-measurements/security-fixtures/first-launch--1280-dark.png` | `#/__security/first-launch` | 1280 dark | TOP | 100 | 90 | pass |
| `first-launch--1280-dark--BOTTOM.png` | `evidence/runtime-measurements/security-fixtures/first-launch--1280-dark--BOTTOM.png` | `#/__security/first-launch` | 1280 dark | BOTTOM | 100 | 90 | pass |
| `locked--1280-light.png` | `evidence/runtime-measurements/security-fixtures/locked--1280-light.png` | `#/__security/locked` | 1280 light | TOP | 84 | 74 | revise |
| `locked--1280-light--BOTTOM.png` | `evidence/runtime-measurements/security-fixtures/locked--1280-light--BOTTOM.png` | `#/__security/locked` | 1280 light | BOTTOM | 84 | 74 | revise |
| `locked--375-light.png` | `evidence/runtime-measurements/security-fixtures/locked--375-light.png` | `#/__security/locked` | 375 light | TOP | 84 | 74 | revise |
| `locked--375-light--BOTTOM.png` | `evidence/runtime-measurements/security-fixtures/locked--375-light--BOTTOM.png` | `#/__security/locked` | 375 light | BOTTOM | 84 | 74 | revise |
| `locked--1280-dark.png` | `evidence/runtime-measurements/security-fixtures/locked--1280-dark.png` | `#/__security/locked` | 1280 dark | TOP | 96 | 86 | revise |
| `locked--1280-dark--BOTTOM.png` | `evidence/runtime-measurements/security-fixtures/locked--1280-dark--BOTTOM.png` | `#/__security/locked` | 1280 dark | BOTTOM | 96 | 86 | revise |
| `restore-recovery--1280-light.png` | `evidence/runtime-measurements/security-fixtures/restore-recovery--1280-light.png` | `#/__security/restore-recovery` | 1280 light | TOP | 100 | 90 | pass |
| `restore-recovery--1280-light--BOTTOM.png` | `evidence/runtime-measurements/security-fixtures/restore-recovery--1280-light--BOTTOM.png` | `#/__security/restore-recovery` | 1280 light | BOTTOM | 100 | 90 | pass |
| `restore-recovery--375-light.png` | `evidence/runtime-measurements/security-fixtures/restore-recovery--375-light.png` | `#/__security/restore-recovery` | 375 light | TOP | 96 | 86 | revise |
| `restore-recovery--375-light--BOTTOM.png` | `evidence/runtime-measurements/security-fixtures/restore-recovery--375-light--BOTTOM.png` | `#/__security/restore-recovery` | 375 light | BOTTOM | 96 | 86 | revise |
| `restore-recovery--1280-dark.png` | `evidence/runtime-measurements/security-fixtures/restore-recovery--1280-dark.png` | `#/__security/restore-recovery` | 1280 dark | TOP | 100 | 90 | pass |
| `restore-recovery--1280-dark--BOTTOM.png` | `evidence/runtime-measurements/security-fixtures/restore-recovery--1280-dark--BOTTOM.png` | `#/__security/restore-recovery` | 1280 dark | BOTTOM | 100 | 90 | pass |
| `keystore-error--1280-light.png` | `evidence/runtime-measurements/security-fixtures/keystore-error--1280-light.png` | `#/__security/keystore-error` | 1280 light | TOP | 88 | 78 | revise |
| `keystore-error--1280-light--BOTTOM.png` | `evidence/runtime-measurements/security-fixtures/keystore-error--1280-light--BOTTOM.png` | `#/__security/keystore-error` | 1280 light | BOTTOM | 88 | 78 | revise |
| `keystore-error--375-light.png` | `evidence/runtime-measurements/security-fixtures/keystore-error--375-light.png` | `#/__security/keystore-error` | 375 light | TOP | 84 | 74 | revise |
| `keystore-error--375-light--BOTTOM.png` | `evidence/runtime-measurements/security-fixtures/keystore-error--375-light--BOTTOM.png` | `#/__security/keystore-error` | 375 light | BOTTOM | 84 | 74 | revise |
| `keystore-error--1280-dark.png` | `evidence/runtime-measurements/security-fixtures/keystore-error--1280-dark.png` | `#/__security/keystore-error` | 1280 dark | TOP | 94 | 84 | revise |
| `keystore-error--1280-dark--BOTTOM.png` | `evidence/runtime-measurements/security-fixtures/keystore-error--1280-dark--BOTTOM.png` | `#/__security/keystore-error` | 1280 dark | BOTTOM | 94 | 84 | revise |

Phase counts: first-launch 4 pass + 2 revise (375 light TOP and BOTTOM); locked 0 pass + 6 revise; restore-recovery 4 pass + 2 revise (375 light); keystore-error 0 pass + 6 revise. Total: **8 pass, 16 revise**.

Diagnostic PNG (not new states; no verdict): 17 files in `security-fixtures/` with `CONTRAST-SAMPLE`, `FOCUS-PIN-*`, or `EMPTY-UNLOCK-CLICK` in the name.

## Source vs normalized audit (contradictions recorded)

1. **Rubric:** the Designer used baseline 100 and called raw 96 and 94 "pass". Under the supplied baseline 90 they are 86 and 84, so they are `revise`. Recorded as normalized, not overwritten.
2. **Under-90 plan coverage:** the Designer's plan covered 8 captures (raw < 90: locked light ×4, keystore 375 light ×2, keystore 1280 light ×2). Normalized, 16 captures are under 90. The 8 omitted were first-launch 375 ×2, restore 375 ×2, locked dark ×2, keystore dark ×2. All 16 now have plan rows in `../pages/security-fixtures.md`.
3. **Dark contrast:** the Designer wrote that dark contrast is unmeasured. General's DOM measurement of dark chips is **6.4–7.2 PASS** (`runtime-measurements/security-fixtures/contrast-fixtures.md`). Only the dark `Next` and `Unlock` labels remain unmeasured. The Designer's blanket statement is narrowed here.
4. **Diagnostic count:** the Designer stated all 17 diagnostic PNG are byte-identical to `locked--1280-light.png` or `locked--1280-dark.png`. Measured SHA-256: **11 identical** (to light 6, to dark 5); **6 differ**, all `CONTRAST-SAMPLE` files for first-launch, keystore-error and restore-recovery. The 6 differing files were not reviewed for state and carry no verdict.
5. **Measured viewport:** the Designer did not state the viewport of the chip and reason measurements. The four figures are applied to light captures only (as the Designer stated).
6. **Target sizes:** button heights (38 px, 42 px) are **estimates from image pixel coordinates**, not DOM measurements. Preserved as estimates.
7. **Disabled controls:** the restore `Next` is disabled on step 1. Contrast for disabled or inactive controls is not counted as a failure here. Applicability is for the Verifier.

## Not measured or not claimed

- Focus ring: **not measured** (Obscura does not match `:focus` or `:focus-visible`; control page reproduces it).
- Empty-unlock validation: no validation text in DOM after click. Not a measured defect and not a pass.
- Keystore dark reason text contrast: not measured. Dark `Next` and `Unlock` labels: not measured.
- Native Tauri capability: **MISSING**. The user chose to connect a desktop tool, but it is not actually available. Overall status **BLOCKED**; completion is not claimed.
- Designer screenshot review: this file is the Designer's review of the 24 images. Final Verifier applicability and acceptance: pending.
