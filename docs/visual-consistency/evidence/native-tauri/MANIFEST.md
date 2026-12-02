# Native Tauri evidence (Peekaboo, macOS WKWebView) — manifest

Status: PARTIAL. Only the locked screen was captured natively. The four required views (items list, sales list, customer payment dialog, catalog brands bottom, keyboard focus ring) are BLOCKED. The app stayed locked. See "Blocked".

## Runtime (PIDs, left running)
- Vite dev server: pid 62020 (`node_modules/.bin/../vite/bin/vite.js`, 127.0.0.1:1420).
- Tauri debug binary: pid 62057 (`target/debug/paintkiduakan-master`, from `pnpm tauri:dev`).
- Tauri log: `$TMPDIR/opencode/pkb-tauri-dev-005443.log`.
- Stop only after audit closes: kill 62057 and the `pnpm tauri:dev` parent, then 62020.

## Tool and authority
- Peekaboo 4.9.10 (`/opt/homebrew/bin/peekaboo`), MCP tools `tools.peekaboo.*`. Background-only. No `--allow-foreground`.
- Target: window ID 9907, title "PaintKiDukaan v0.4.0", app process `paintkiduakan-master`. Re-verified by `window list` in this session.
- Permissions: Screen Recording, Accessibility, Event Synthesizing: Granted.

## Captures
| File | Route / state | Window bounds | Capture | Viewed |
|---|---|---|---|---|
| `lock-1280x800-native.png` | `locked` (Owner PIN entry) | 116,52 1280×800 | `see` fresh, snapshot `ps1_55a9…` (lock) | yes |
| `lock-1024x812-min-width-native.png` | `locked` | 116,52 1024×812 | `see` fresh, snapshot `ps1_9c9a…` | yes |

Also in `docs/visual-consistency/evidence/native-tooling-paintkiduakan-lock-9907.png` (lock frame from window capture, 1280×800, first setup).

## Viewport limit (measured)
- Requested 375×812: Peekaboo reported `set-bounds` unverified. Window width clamped to 1024. Height 812 applied.
- Cause: `src-tauri/tauri.conf.json` line 19 `"minWidth": 1024`, line 20 `"minHeight": 700`. 375 is not reachable natively. Not a native-tool defect.
- Window restored to 1280×800 at 116,52 and verified by `window list`.

## Viewed findings (lock screen only, from images)
- 1280×800: card centred, no clipping of "Enter your PIN", "Owner PIN", helper line, "Unlock" button, "Forgot PIN?" link. Header bar shows title "PaintKiDukaan v0.4.0".
- 1024×812: layout stays centred, no clipping seen, card narrower but full text visible.
- PIN field shows a blue/indigo border at both sizes. Likely the focus ring of the autofocused field. Not proven: the AX focus attribute was not read.
- Unlock button appears disabled (light blue) before entry. Consistent with empty field.
- These are native observations. No score. Not compared to the Obscura lock capture as proof of a defect.

## Blocked
- Unlock: background typing refused by Peekaboo because the window reports no focused element (`type`: "exact target window reports no focused element"). `set-value` refused: "Direct value setting is not allowed for secure text fields" (elem_19 "Six digit PIN"). Foreground entry would need explicit user consent and focus stealing: not done.
- Consequence: no native pixels for items list, sales list (2 rows), customer payment dialog (backdrop/position/labels), catalog brands bottom scroll, dark theme toggle, keyboard focus ring on a real control.
- Previous engine findings still unresolved for native: sales list scroller 2px (Obscura), dialog `::backdrop` white (Obscura), brands bottom identical (Obscura). Need unlock to confirm in WKWebView.

## Secret exposure (disclosed)
- Owner PIN was typed into `peekaboo set-value` as a CLI argument. The first attempt had argument order wrong. Peekaboo echoed the value in its error text ("Unexpected argument: <PIN>") into this session's tool output. The value is therefore in this transcript.
- Later attempts used `"$(sed -n 's/^owner_pin=//p' …)"` command substitution, so the value was not typed in the command text. Output was filtered and temp output deleted.
- Recommended: rotate the test owner PIN in `pkb-runtime/local-test-creds.env` if this local test DB matters beyond this audit.

## Next user action to close the gaps
- Either approve one foreground PIN entry (user types PIN into the visible window), or unlock manually. Then tell the parent to re-run native capture (1 s duration, max frames 1, window 9907).
