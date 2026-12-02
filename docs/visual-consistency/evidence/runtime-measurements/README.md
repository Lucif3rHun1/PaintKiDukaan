# Runtime measurements (Obscura, Designer-free lane)

Status: PROVISIONAL. Obscura engine only (not Tauri WebView). Measurements, not visual scores.
Runtime: Vite `127.0.0.1:1420` (pid 54435), app bridge `127.0.0.1:1422` (pid 54477), Obscura CDP `127.0.0.1:9333` (pid 55021, started by this lane). Harness: `$T/vdi/cap2.mjs` (Designer CDP script, unchanged; unlock types owner PIN in-process from mode-600 creds, never logged).

## M1 Unlock path works
- `#/sales` after unlock, 1280x800 light: unlock result `unlocked`. Raw: `raw/r3-probe1.json`, shot `captures/probe-sales-list-unlock-1280-light.png`.

## M2 Sales list rows are in the DOM; the scroller is collapsed (2px)
- Scroller `div.surface-flat...overflow-auto`: rect height 2px, clientHeight 0, scrollHeight 106.
- DOM contains `[data-row-index]` 0 and 1 (2 data rows, matches "2 bills" header), `role=row` count 3 (header + 2).
- Visible viewport: empty list body. Raw: `raw/r3-probe2.json`.
- Correction: the earlier "virtualized rows absent" suspicion is not the cause. Rows render. Visibility fails because the container height is zero.

## M3 Ancestor chain of the collapsed scroller
- scroller h=2 (flex-1 1 0) < parent gap-3 flex-1 h=98 < `flex min-h-0 flex-1 flex-col gap-3` h=199 < `flex h-full flex-col` h=199 < MAIN h=744 (`flex min-h-0 flex-1 flex-col overflow-y-auto`). Raw: `raw/r3-probe3.json`.
- `h-full` child of a stretched flex item resolves to content height in Obscura. Test case 3 (`raw/r3-engine-test3.json`, output `r3-engine-out3.json`): expected 300 and 200 for percentage child of stretched flex item, observed 900 (content). Block-parent percentage works (400, correct).
- Control: plain flex column chain with explicit 400px parent resolves correctly (302, `r3-engine-out.json`). So flex sizing works in general; the failing case is percentage height under a stretched flex item.
- Engine hypothesis: Obscura does not treat stretched flex item size as definite. Standards engines (Chrome/WebKit) do per CSS Flexbox §9.8. NOT confirmed in a standards engine (no other browser launched, per policy). Second test (`r3-engine-out2.json`, main 400 / wrapper 1000 / scroller 902) is the same failure.
- Status: engine-suspected layout gap. Whether the Tauri WebView (WKWebView) lays out `h-full` under stretched flex items correctly is UNVERIFIED. Do not treat as app bug until WebView evidence.

## M4 Native dialog (customers `Record payment`) computed style
- Dialog `open` true, `:modal` true (top layer), rect [264,275,512,545].
- Computed `position: static` on a modal dialog (UA rule normally `position: fixed`). Computed `::backdrop` background `rgb(255, 255, 255)`. Source defines `dialog::backdrop { background: rgba(15,23,42,0.55) }` at `src/index.css:253`.
- Reading: Obscura does not compute `::backdrop` and does not apply UA `dialog:modal` positioning in this build. Consistent with the earlier "no scrim" finding. Engine-suspected, not an app bug. Raw: `raw/r3-dialog-out.json`.

## Not done in this lane
- Scroll-by-viewport observation of populated lists: blocked by M2/M3 (scroller 2px, nothing to scroll).
- Recovery states (`first-launch`, `keystore-error`, `restore-recovery`): not attempted. Need destructive reset or keystore change. Not run.
- Native Tauri WebView screenshots: no desktop-control tool in this catalog. Not claimed.

## Batch 2 (contrast, scroll, control gaps)
- Contrast runtime pairs: `contrast-runtime.md` / `.json`. Light muted badge 4.344 and avatar 3.515 reproduce the static fails (real text). Input border 1.18/1.37: applicability needs review (placeholder text present). Destructive tint, focus ring: not measured.
- Scroll geometry: `scroll-geometry.md`. Valid bottoms: items/new (612), backup (30), reports sales (67). Formulas/new fits (no MAIN overflow). Brands bottom pixels are the stale top image: the prior recapture part 2 is not a bottom capture.
- Engine gap control: `engine-gap-reproduction.md`, `control/` (CONTROL ONLY).
- Hashes of new captures: `SHA256-r3-captures.txt`.
- Native Tauri pixels: not captured (no desktop-control tool in this catalog). Not claimed.
