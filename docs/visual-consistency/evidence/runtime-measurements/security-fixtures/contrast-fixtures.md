# Runtime contrast on security fixtures (Obscura, computed styles, real DOM)

Status: PROVISIONAL. Obscura, dev fixture `#/__security/*`, NOT live flow. Method identical to `../contrast-runtime.md` (bg composited over white; text 4.5, non-text 3.0). Raw: `raw/out-bottom.json` (CONTRAST-SAMPLE jobs), sampler `raw/SAMPLE.json`.

## Applicable failures (real text, measured)
| Where | Theme | Text | fg | bg | ratio | Result |
|---|---|---|---|---|---|---|
| Fixture banner text (muted) on info Alert | light | "Fixture state, not a live…" | rgb(100,116,139) | rgb(231,239,243) | 4.087 | FAIL (dev fixture banner only) |
| Locked user role chip "owner" | light | rgb(100,116,139) | rgb(233,239,253) | 4.132 | FAIL |
| Locked user role chip "cashier" | light | rgb(100,116,139) | rgb(241,245,249) | 4.344 | FAIL |
| KeystoreError reason text on `surface-risk` | light | "Fixture reason: the security store could not be opened." | rgb(100,116,139) | rgb(254,241,241) | 4.321 | FAIL |
| Phase tab "Keystore error" etc. | both | rgb(2,8,23) on white / sunken | — | — | ≥18 | PASS |

## Passing samples (real text)
- Light: "Secure shop access" muted on white 4.759 PASS. Dark: muted on panel 7.007–7.237 PASS. Dark owner/cashier chips 6.39–6.45 PASS.
- Destructive button "Erase & Start Fresh" (keystore-error): light fg rgb(177,27,27) on rgb(247,232,232) 5.797 PASS; dark fg rgb(244,124,124) on rgb(51,35,55) 5.569 PASS. Button is inert in this fixture; do not click.
- Keystore-error alert text dark: 6.588 PASS.

## Non-text
- Locked PIN input border (`border-input`) vs page: light rgb(226,232,240) on rgb(255,255,255) 1.233 (boundary, applicability: PIN field has a visible label "Owner PIN" and a leading key icon, so border is not sole identifier; needs review). Dark rgb(30,41,59) on rgb(8,18,43) 1.268.
- Account chip border (selected): light rgb(37,99,235)-like blue 5.169 PASS.

## Focus ring
- UNMEASURED. Programmatic focus and CDP mouse-click focus on `#pin` produce `document.activeElement` = PIN input, but `:focus-visible` and `:focus` do not match in Obscura (also in control `../control/CONTROL-ONLY-focus-visible.html`). Ring color cannot be read from this engine. Do not claim ring contrast.

## Dark sunken
- PIN input background = `surface-sunken` dark rgb(23,32,46) (light rgb(241,245,249)). Sunken text not present (input empty; mask is placeholder). Not measured as text.

## Not measured
- Live (non-fixture) destructive tint: absent in fixture beyond the destructive button; no live page run this batch.
