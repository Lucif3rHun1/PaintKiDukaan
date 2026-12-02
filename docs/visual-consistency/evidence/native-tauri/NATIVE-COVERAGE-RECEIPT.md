# Native coverage receipt (WKWebView, 1280x800 unless noted) — all viewed

Window 10323, bounds 116,52 1280x800, verified. PIDs running: Vite 76282, Tauri 78182. No restart performed (would lose unlocked state; bridge dead; PIN UI entry not authorized post-wizard).

## Viewed captures
| File | State | Finding |
|---|---|---|
| `dashboard-unlocked-dark-1280-native.png` | unlocked Owner, dark | sidebar, 4 colored metric cards, New sale, "Never backed up", "No sales in today". No clipping. |
| `items-list-empty-dark-1280-native.png` | Items, 0 rows | "No items yet", filters, Export/Receive/New item. Headers visible. |
| `item-new-form-dark-1280-native.png` | New item | Identity/Units/Location/Barcode/Opening sections render. Barcode preview renders. |
| `unsaved-changes-modal-dark-1280-native.png` + `-2` | nav guard | Centered modal, Cancel + Save as Draft, page DIMMED behind. Native backdrop works. |
| `outstanding-empty-dark-1280-native.png` | Reports > Outstanding | "All clear — nobody owes you", table headers. |
| `customers-list-empty-dark-1280-native.png` (+ `-2`) | Customers, 0 rows | "No customers yet", filters, search. |
| `wizard-*.png` (5) + `firstlaunch-*.png` | setup | All steps legible, no clipping. |
| `lock-*.png` (2) | locked | Card centered, PIN field indigo ring (autofocus), Unlock disabled. |

## Obscura-engine verdicts vs native
- Customer payment dialog no-scrim (canonical 64, cause UNVERIFIED): PARTIAL FALSE POSITIVE. Native modal (nav guard) shows correct dimmed backdrop, so the app's overlay/backdrop path works in WKWebView. The specific payment dialog still uncaptured (needs a customer row).
- Sales list 2px scroller / empty body: UNVERIFIED natively (no rows; fixture blocked, see below).
- Brands bottom byte-identical: UNVERIFIED (no brands created).
- Focus ring UNMEASURED: PARTIAL. Native PIN field shows visible indigo ring (autofocus) in both lock captures. AX `focused` not read; no WCAG measure.
- Clipping/fonts/key badges at 1280 and 1024 min-width: no clipping seen; sidebar kbd badges legible.

## Fixture boundary (exact, verified)
- Background AX click navigates (sidebar, New item/customer buttons) and dismisses? No: modal Cancel only via coordinate click; AX Cancel clicks on ghost IDs failed.
- `set_value` on plain inputs: 1 confirmed success (item Name), all others unverifiable/no-op or mis-targeted (IDs permute between snapshots; "2450"/"-002" landed in wrong fields).
- Money inputs (React state): impossible via AX. `type` refused (no window focus). `set-value` on secure PIN refused by policy.
- Dev bridge `PKB_BROWSER_BRIDGE=1` denies every command: `"<cmd> not allowed. Plugin not found"` (Tauri capability deny; no restart allowed to fix).
- AX tree desynced from pixels at end (ghost New-customer form, 37 els, sidebar gone). Pixel capture unaffected.
- Result: DB has zero fixtures. Populated lists, payment dialog, catalog bottom need one of: (a) another foreground session for text entry, or (b) bridge capability fix via source change (out of scope).

## Not done
Light theme, 375 (min-width 1024, N/A), populated rows, payment dialog, brands bottom, vendors/sales empty captures, focus AX attr. No scores claimed.
