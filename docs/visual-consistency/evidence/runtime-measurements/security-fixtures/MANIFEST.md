# Security fixture screenshots (dev audit fixture, NOT live security flow)

Status: fixture captures of real phase components via `#/__security/<phase>` (`src/dev/SecurityPhaseShowcase.tsx`). Obscura engine only. No reset, no auth bypass, no account creation, no keystore change, no Tauri IPC (fixture submits fail inertly by design). Not canonical verdict JSON. Screenshots are not product acceptance; Designer review and Final Verifier pending.

Scroll: all viewports overflow the document (window scroll). No inner scroller found (`scrollers` = 0 in every job). "BOTTOM" = `window.scrollTo(0, scrollHeight)` (pre), recorded `winScrollY`.

| File | Kind | Route | Viewport | Theme | docClient H×W | docScrollH | winScrollY | scrollers | sha256[:16] |
|---|---|---|---|---|---|---|---|---|---|
| `first-launch--1280-light.png` | top | `#/__security/first-launch` | 1280x800 | light | 800x1280 | 943 | 0 | 0 | `b6b237c368497e0a` |
| `first-launch--375-light.png` | top | `#/__security/first-launch` | 375x812 | light | 812x375 | 1057 | 0 | 0 | `7acb236fc71d47a5` |
| `first-launch--1280-dark.png` | top | `#/__security/first-launch` | 1280x800 | dark | 800x1280 | 943 | 0 | 0 | `1da007a0be9bd1f3` |
| `locked--1280-light.png` | top | `#/__security/locked` | 1280x800 | light | 800x1280 | 943 | 0 | 0 | `a4da021423efc5d4` |
| `locked--375-light.png` | top | `#/__security/locked` | 375x812 | light | 812x375 | 1057 | 0 | 0 | `247ae342ffa7c04e` |
| `locked--1280-dark.png` | top | `#/__security/locked` | 1280x800 | dark | 800x1280 | 943 | 0 | 0 | `e07804228104b4ab` |
| `restore-recovery--1280-light.png` | top | `#/__security/restore-recovery` | 1280x800 | light | 800x1280 | 943 | 0 | 0 | `33202aad0a21c77d` |
| `restore-recovery--375-light.png` | top | `#/__security/restore-recovery` | 375x812 | light | 812x375 | 1057 | 0 | 0 | `a3670a7f92fcf66e` |
| `restore-recovery--1280-dark.png` | top | `#/__security/restore-recovery` | 1280x800 | dark | 800x1280 | 943 | 0 | 0 | `bc0c8ccb17e75ac3` |
| `keystore-error--1280-light.png` | top | `#/__security/keystore-error` | 1280x800 | light | 800x1280 | 943 | 0 | 0 | `81de381ef4b37e77` |
| `keystore-error--375-light.png` | top | `#/__security/keystore-error` | 375x812 | light | 812x375 | 1057 | 0 | 0 | `9941a3a2de73b970` |
| `keystore-error--1280-dark.png` | top | `#/__security/keystore-error` | 1280x800 | dark | 800x1280 | 943 | 0 | 0 | `54609581cb8e1159` |
| `first-launch--1280-light--BOTTOM.png` | bottom | `#/__security/first-launch` | 1280x800 | light | 800x1280 | 943 | 143 | 0 | `d8d5a1b261b988cf` |
| `first-launch--375-light--BOTTOM.png` | bottom | `#/__security/first-launch` | 375x812 | light | 812x375 | 1057 | 245 | 0 | `5a58fe1358705fa5` |
| `first-launch--1280-dark--BOTTOM.png` | bottom | `#/__security/first-launch` | 1280x800 | dark | 800x1280 | 943 | 143 | 0 | `28ca1ec85f87e7d0` |
| `locked--1280-light--BOTTOM.png` | bottom | `#/__security/locked` | 1280x800 | light | 800x1280 | 943 | 143 | 0 | `fcafbc93c4bae6b9` |
| `locked--375-light--BOTTOM.png` | bottom | `#/__security/locked` | 375x812 | light | 812x375 | 1057 | 245 | 0 | `5308cc1383d4a921` |
| `locked--1280-dark--BOTTOM.png` | bottom | `#/__security/locked` | 1280x800 | dark | 800x1280 | 943 | 143 | 0 | `4a43aa8d9dfda4ce` |
| `restore-recovery--1280-light--BOTTOM.png` | bottom | `#/__security/restore-recovery` | 1280x800 | light | 800x1280 | 943 | 143 | 0 | `119f51dca00066ec` |
| `restore-recovery--375-light--BOTTOM.png` | bottom | `#/__security/restore-recovery` | 375x812 | light | 812x375 | 1057 | 245 | 0 | `3f3fdca2d4239737` |
| `restore-recovery--1280-dark--BOTTOM.png` | bottom | `#/__security/restore-recovery` | 1280x800 | dark | 800x1280 | 943 | 143 | 0 | `ef22401f7023f372` |
| `keystore-error--1280-light--BOTTOM.png` | bottom | `#/__security/keystore-error` | 1280x800 | light | 800x1280 | 943 | 143 | 0 | `7645eb5401a1a92a` |
| `keystore-error--375-light--BOTTOM.png` | bottom | `#/__security/keystore-error` | 375x812 | light | 812x375 | 1057 | 245 | 0 | `75c5dcbd52a79b3c` |
| `keystore-error--1280-dark--BOTTOM.png` | bottom | `#/__security/keystore-error` | 1280x800 | dark | 800x1280 | 943 | 143 | 0 | `3b1368cb3584a7cb` |
| `locked--1280-light--EMPTY-UNLOCK-CLICK.png` | bottom | `#/__security/locked` | 1280x800 | light | 800x1280 | 943 | 0 | 0 | `a4da021423efc5d4` |

## Additional fixture captures

- `locked--1280-light--EMPTY-UNLOCK-CLICK.png`: pressed Unlock with empty PIN. Unlock button renders disabled-looking; no validation text in DOM after click (innerText checked). PIN field shows a mask placeholder (6 dots) that is the input `placeholder`, not typed input.
- `first-launch`: Continue is disabled on the "path" step (`canContinue` false), so no empty submit was made. No first-launch form submitted.
- `locked--*--FOCUS-PIN-*.png` (real PIN `#pin` focused by `.focus()` and by CDP mouse click, with/without Shift): computed `:focus-visible` false, `:focus` not matched even though `document.activeElement` is the input. Focus ring classes exist in source (`focus-visible:border-ring focus-visible:ring-2 focus-visible:ring-ring/40`, lockScreen.tsx:244). Control `../control/CONTROL-ONLY-focus-visible.html` shows the same: `:focus` not matched after click. Engine limitation for focus pseudo-classes, not a product finding. Focus ring UNMEASURED.
- `*--CONTRAST-SAMPLE.png`: state shots used for contrast sampling (see `../contrast-fixtures.md`).

## Visual read (each capture viewed at least once where listed)
- first-launch 1280 light: real FirstLaunch setup card renders with fixture banner and phase tabs; Step 1 "Get Started" and "Set up a new shop" / "Restore from a backup" options.
- locked 1280 light: real LockScreen; account chips Owner (selected)/Asha; PIN field; Unlock disabled-looking; "Forgot PIN? Use recovery password".
- keystore-error 375 light: real KeystoreError card: "Security Store Unavailable", destructive Alert "Fixture reason: the security store could not be opened.", buttons "Try PIN Unlock" and "Erase & Start Fresh" (both inert).
- Other captures: not individually viewed in this batch; their metrics and hashes are recorded above.
