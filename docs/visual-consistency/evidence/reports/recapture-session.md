# Exported report: session ses_dda1ffae7ffelBF7UzIffyPKra

Source: `opencode session export ses_dda1ffae7ffelBF7UzIffyPKra` (approved temp folder, export file sha256 b0df5e2dc8d5fc45dd43cad94a2c7951608af5eed66ffb39fad713bcf158f5ec). Raw assistant text parts, unedited; tool-call parts omitted. Retained as prose evidence; not a verdict.

---

[assistant:text] Status: PARTIAL. The visual audit could not cover every page. Scores exist only for the primitive showcase and the locked screen. Every other route is UNSCORED and blocked. No source writes. Browser was Obscura only.

**Result**

1. **Browser access.** The Obscura MCP server is not in this host's catalog. I used the installed `~/.local/bin/obscura serve --port 9333 --allow-private-network` as a CDP endpoint and drove it with a small Node CDP script. Screenshots worked. Obscura is not Chromium. Its CSS and font rendering may differ from the Tauri WebView, so every finding below is provisional until checked on a real WebView. Vite (`127.0.0.1:1420`) and Obscura were stopped after capture.
2. **Reachable surfaces.** Only three were reachable without Tauri IPC:
   - `#/__showcase`, dev-only primitive showcase (1280 light, 1280 dark, 375 light).
   - `#/` locked/PIN screen, showing the bootstrap failure.
   - Nothing else. Every unlocked route, including `#/not-found`, is blocked behind `app_bootstrap`.
3. **Blocker for the rest.** `src/dev/browserBridge.ts` needs the `tauri:dev:browser` backend on `127.0.0.1:1422`, which is not running. Starting it needs the Rust backend and a session on shop data. That is a Tauri-owner task, not a Browser-only one. Page-level fixtures do not exist; only `src/dev/showcaseFixtures.ts` does.
4. **Preserved checkout.** `git status` shows pre-existing deletions and `.gitignore` edits (`calendar.tsx`, `popover.tsx`, `lib/print.ts`, `printing/ReceiptRenderer.ts`). These belong to General cleanup session `ses_dda2263b9ffe4Sv2G7zbgQ5DIX`. I did not touch them.

**Per-surface visual-verdict JSON (captured surfaces only)**

Scores are provisional because Obscura's engine may not match the WebView. The showcase is a primitive reference, so its score measures internal consistency against DESIGN.md §6, not a supplied design target.

```json
[
  {
    "surface": "#/__showcase, light, 1280x800",
    "screenshot": "/private/var/folders/0z/w045n5q55416kc7_zpn172yw0000gn/T/opencode/vdi/showcase-probe.png",
    "score": 74,
    "verdict": "revise",
    "category_match": true,
    "differences": [
      "Customer type Select collapses to about 46px. Select.tsx puts className on the <select> only; the wrapper is `relative inline-flex` with no width, so `w-full` has no effect.",
      "Text in SearchInput and MoneyInput sits high and inset (Exterior emulsion starts about 37px from the box edge), suggesting a missing icon inset or a line-height/padding mismatch.",
      "QuantityInput value '2' is top-left in a 64px box, not vertically centered; its input uses `rounded` (4px), not the DESIGN.md sm/md radius."
    ],
    "suggestions": [
      "Pass width classes to the Select wrapper, or make the wrapper `relative inline-flex w-full` when className contains w-full.",
      "Audit SearchInput/MoneyInput padding and leading-icon inset against one shared input recipe (h-10, rounded-md, px-3, text-sm, items-center).",
      "Change QtyInput input to `rounded-md`, center the value (`text-center leading-10`), and align it with its steppers."
    ],
    "reasoning": "Tiers A/B structure and token colors match DESIGN.md, but selects and inputs are geometrically inconsistent. Confirm in Chromium/WebView before fixing."
  },
  {
    "surface": "#/__showcase, dark, 1280x800 (localStorage paintkiduakan.theme=dark)",
    "screenshot": "/private/var/folders/0z/w045n5q55416kc7_zpn172yw0000gn/T/opencode/vdi/showcase-1280-dark.png",
    "score": 72,
    "verdict": "revise",
    "category_match": true,
    "differences": [
      "Same Select and input geometry defects as light.",
      "Dark inputs have very low border contrast against the #0a1020-range panel; the input border is hard to see.",
      "Error text (Choose an item that exists...) is the same hue family as the surface; check contrast against WCAG AA."
    ],
    "suggestions": [
      "Measure dark input border and error-text contrast against the dark surface-panel token; raise to AA where needed.",
      "Apply the light-theme geometry fixes above; they are theme-independent."
    ],
    "reasoning": "Dark theme token mapping works. Problems are the same geometry issues plus contrast on dark inputs."
  },
  {
    "surface": "#/__showcase, light, 375x800",
    "screenshot": "/private/var/folders/0z/w045n5q55416kc7_zpn172yw0000gn/T/opencode/vdi/showcase-375.png",
    "score": 76,
    "verdict": "revise",
    "category_match": true,
    "differences": [
      "Narrow layout stacks correctly; no horizontal overflow visible in the first viewport.",
      "Button row wraps cleanly; the 44px mobile targets (min-h-11 on Button) appear respected.",
      "Select geometry defect persists in the stacked layout."
    ],
    "suggestions": ["Apply the Select wrapper fix and re-check the 375 Customer type field."],
    "reasoning": "Responsive primitive wrapping is sound. Select defect remains. Below-the-fold content not captured."
  },
  {
    "surface": "#/ locked (PIN, bootstrap failed)",
    "screenshot": "/private/var/folders/0z/w045n5q55416kc7_zpn172yw0000gn/T/opencode/vdi/locked-1280.png",
    "score": 70,
    "verdict": "revise",
    "category_match": true,
    "differences": [
      "Unlock primary button: label sits at the top of a 46px button, not centered. Likely a flex/line-height issue or an Obscura rendering artifact.",
      "PIN field key icon sits below the dots, not inline with the input.",
      "Two raw error toasts ('Current version unavailable: error sending request for url (127.0.0.1:1422)') appear in the browser-only run. This is expected without the bridge, not a design defect, but it means the locked screen is not a clean reference."
    ],
    "suggestions": [
      "Confirm in WebView: if the Unlock label is off-center there too, fix the Button flex alignment (items-center/justify-center) on the security primary action.",
      "Position the PIN key icon inline (absolute left, vertically centered) or drop it from the row.",
      "Capture the locked screen again with the bridge running or with bootstrap stubbed in dev."
    ],
    "reasoning": "Card, typography and spacing follow the security surface. Button and icon alignment need confirmation on a real WebView."
  }
]
```

**Consistency inventory (source, not rendered)**

- **Stack.** React 19, Tailwind 3.4, `class-variance-authority`, `tailwind-merge`, `@base-ui/react` 1.6 (used by `Tabs.tsx` and `Button`), lucide-react, react-hook-form, zod, zustand, TanStack Query, recharts, react-day-picker, @tanstack/react-virtual. `components.json` declares shadcn style `base-nova`, iconLibrary lucide. Visual language is shadcn/base-ui.
- **Shared UI.** `src/components/ui/` has 47 files. 109 files import from it, so adoption is broad.
- **Tokens.** No raw Tailwind palette classes (`bg|text|border-zinc|slate|…`) in `.tsx`/`.ts` (0 hits). Only 5 hex/rgb hits, all intentional print/barcode colors (`BarcodeThumb.tsx`, `TsplLabelPreview.tsx`). No `transition-all`, no arbitrary z-index, no `text-[9–11px]`, no gradients.
- **Native elements.**
  - `<select>`: only inside `components/ui/Select.tsx`.
  - Radio/checkbox: 10 raw native `input type=checkbox|radio` outside `components/ui` (CatalogSettings, ThemeSettings, SystemSettings, HardwareSettings, SalesPage, ConvertDialogs, lockScreen, pdeSetup, CustomerForm, FormulaForm, plus DataList and SpreadsheetImportDialog inside UI/import code). `components/ui/Radio.tsx` exists and is not used everywhere.
  - Raw `<input>` outside `components/ui`: 113 occurrences in 34 files. There is no shared `Input` primitive, which is the largest consistency gap.
  - Raw `<button>` outside `components/ui`: 41 occurrences in 24 files, mostly `underline` text-retry or link actions. `Button` already has a `link` variant.
- **Dialogs.** No `window.alert`/`prompt`. `confirm()` in `pos/sales/ConvertDialogs.tsx:74` is a local function, not `window.confirm`.
- **Naming debt.** `TabsLegacy` is used by Dashboard, Catalog, Reports and BulkLabels. `Tabs.tsx` also exports the newer base-ui Tabs, which only the showcase uses.
- **Uppercase eyebrow.** 8 `uppercase` class usages; DESIGN.md §9 bans tiny uppercase eyebrows. Not checked visually; low priority.

**Framework assessment (evidence, not migration)**

- The base-ui plus CVA plus shadcn-config setup already matches the project's own `components.json`. Migrating to another component library is not justified by any evidence here.
- Recommend adding the missing primitives (`Input`, `Checkbox`) by hand or with the shadcn base-nova registry into `components/ui`, using the same CVA/token recipe. Do not install a second design system.

**Routes and tabs to capture (unscored, blocked)**

- Dashboard `#/` (Business / Inventory tabs; stocker sees Inventory only).
- Sales `#/sales` list, `#/sales/new`, `#/sales/:id`, `#/sales/edit/:id`, `#/sales/return`, `#/sales/return/new`, `#/sales/return/:id`, with kind tabs from `KIND_TABS`.
- Inward `#/inward`, `#/inward/new`, `#/inward/:id`.
- Items `#/items`, `#/items/new`, `#/items/:id`, `#/items/:id/edit`.
- Customers `#/customers`, `#/customers/:id`. Vendors `#/vendors`, `#/vendors/:id`.
- Formulas `#/formulas`, `#/formulas/new`, `#/formulas/:id`.
- Reports `#/reports/sales|inventory|customers` (`ReportsPage` section tabs).
- Day close `#/day-close`, `#/day-close/new`, `#/day-close/:day`.
- Barcode labels `#/barcodes`. Health `#/health`. Logs `#/logs`.
- Settings `#/settings/*` (11 pages: shop/shop-info, catalog/catalog with `?tab=` brands|categories|units|locations|customer-types, printing/printers, printing/scanner, team/users, team/devices, system/backup, system/security, system/owner-security, system/theme, system/updates).
- Security phases: `first-launch`, `keystore-error`, `restore-recovery`, `locked`.
- Not found: `#/not-found`.

Internal reference groups (not supplied design targets):
- Lists: `#/items` as the list reference, `#/customers` and `#/sales` as same-category comparators.
- Settings: `#/settings/system/theme` as the settings-page reference.
- Detail pages: `#/customers/:id` as the detail reference.

**Shared fixes to specify for Frontend (coherent, not isolated CSS patches)**

1. **Select wrapper width.** Make `Select` pass width-related classes to the wrapper, or make the wrapper `w-full` when a width class is provided. Check all importers first with `grep -r "components/ui/Select"`.
2. **Shared text input.** Add one `Input` primitive (h-10 default, h-8 sm, `rounded-md`, `border-input`, `bg-background`, `px-3`, `text-sm`, focus-visible ring, invalid state, disabled state), and build `SearchInput`, `MoneyInput` and `QtyInput` on it. Migrate the 34 files over time, not in one commit.
3. **Checkbox and radio.** Use `Radio.tsx` for radios. Add a `Checkbox` primitive for the 8 checkbox sites.
4. **Text-action buttons.** Replace raw underline/retry `<button>`s with `<Button variant="link" size="sm">`. Keep the focus ring.
5. **Radius.** Standardize on `rounded-md` for controls (DESIGN.md §2), replacing bare `rounded` in `QtyInput`.
6. **Button alignment.** Confirm the Unlock label centering on WebView. If it is off, fix `Button` flex alignment for the security primary action.

**Acceptance checks for Frontend**

- Customer-type Select renders at its width class (`w-full` fills the field) at 375, 768 and 1280.
- Input text and leading icons are vertically centered at h-10; the showcase Tier A/B row shows no clipping.
- Dark theme input border and error text meet WCAG AA against the dark surface token.
- Each native checkbox/radio site renders the shared primitive with keyboard focus and a visible focus ring.
- Zero raw `<input>` outside `components/ui` after migration, except intentional print/barcode inputs.
- `pnpm exec tsc -b` and `pnpm lint` pass (Verifier owns the final run).

**Remaining**

- Every unlocked route and tab is UNSCORED. Needs the `tauri:dev:browser` backend on 1422 (Tauri-owner decision) or a dev-only page fixture harness.
- Obscura rendering differs from Chromium/WebView. Confirm the Select, input-alignment and Unlock-button findings on a real WebView.
- Screenshot artifacts are in `/private/var/folders/0z/w045n5q55416kc7_zpn172yw0000gn/T/opencode/vdi/`. This is the approved temp root, not a project artifact directory. The project has no existing screenshot artifact convention I could confirm.
- `docs/WORKFLOW.md` does not exist in this repo, so the browser policy came from the root AGENTS.md (Obscura default).
- Docs writer should persist this report if the parent wants it saved. I made no edits.

**Reason:** the requested full-route visual audit is blocked on the Tauri backend, not on the design work. Captured surfaces are scored; uncaptured ones are not.

[assistant:text] Status: PARTIAL. Capture coverage is broad: 108 PNGs from the Obscura session. Only 8 surfaces were actually viewed and scored. Everything else is captured but unscored.

**Result**

- **Runtime.** Vite (PID 25348, port 1420) and the backend (PID 25390, port 1422) were up before capture and untouched. Obscura CDP is PID 28063 (`obscura serve --port 9333 --allow-private-network`), started by me. Stop it with `pkill -f "obscura serve --port 9333"` when done. No other browser was launched.
- **Session.** The owner session idle-locked at 15 minutes. I unlocked it through the PIN field in-page, typing the owner PIN from `local-test-creds.env` in-process. The PIN was never printed, logged or saved. Locked-screen captures were discarded and re-run after unlock.
- **Harness.** `cap2.mjs` in the approved temp folder: navigate, optional click, `captureScreenshot`, read DOM text. Obscura ignores full-page clip, so every capture is first viewport only.
- **Writes.** Only PNGs in `docs/visual-consistency/evidence/captures/`. No source, docs or verdict-file edits. Verdicts and the manifest are returned inline for Docs to persist.
- **Model routing.** AGENTS.md routing text changed mid-task. It does not affect this audit; I continued.

**Captured surfaces (108 PNG)**

Names are `<route>--<state>--<viewport>-<theme>.png`. Probe-named files are DOM probes, not page evidence.

- **Dashboard.** Business and Stock tabs at 1280 light; Business at 1280 dark, 768, 375.
- **Sales.** List, kind filters Bill/FBill/Quotation/Unpaid, new bill, sale detail 1 and 2, edit 1 and past sale 2, detail actions probe, mobile and 768 variants, search-result probe, cart-line probe.
- **Returns.** List, new, detail 1, mobile list.
- **Inward.** List, new, detail 1 and 2, mobile detail 1.
- **Items.** List (1280 light/dark, 768, 375), new, detail 1 (1280, 375), edit 1.
- **Customers.** List, new dialog, detail 1 (1280 light/dark, 375), payment dialog, edit dialog, more-actions probe.
- **Vendors.** List (1280, 375), new dialog, detail 1, edit dialog, payment dialog (Pay vendor).
- **Formulas.** List, new, detail 1 (1280, 375).
- **Day close.** List, new, detail 2026-11-27 (1280, 375), open-day 2026-11-29.
- **Reports.** Sales (1280 light/dark, 375), inventory (1280), customers (1280, 375). Stock tab on the dashboard is also captured.
- **Barcodes, Health, Logs.** 1280 light; health and logs also dark; health and logs 375.
- **Settings.** 11 pages at 1280 light; theme dark and 375; shop-info 375. Five catalog tabs captured (brands, categories, units, locations, customer-types).
- **Redirects.** `pos/inward`, `settings/currency`, `sales-report`.
- **Not found.** 1280 and 375.
- **Unlock probe.** Captured after PIN unlock.

**Visual-verdict JSON (viewed surfaces only)**

Scores are provisional. Obscura is not Chromium, and virtualized lists did not render rows in these captures. Scores use the internal DESIGN.md baseline, with `sales--new` and `dashboard--business` as same-category references. Engine-artifact suspects are called out, not treated as defects.

```json
[
  {
    "surface": "dashboard--business--1280-light",
    "screenshot": "docs/visual-consistency/evidence/captures/dashboard--business--1280-light.png",
    "score": 78,
    "verdict": "revise",
    "category_match": true,
    "differences": [
      "Metric cards have large empty gaps between value and footer rows.",
      "Top customers name truncates ('Visual QA …') in a narrow column.",
      "Sales vs Purchases chart is cut at the viewport bottom; capture is first viewport only."
    ],
    "suggestions": [
      "Tighten metric card vertical rhythm so footer sits closer to the value.",
      "Give the Top customers name column a wider min width or move the value column.",
      "Re-capture full page once Obscura full-page or a WebView capture is available."
    ],
    "reasoning": "Hierarchy, sidebar and action row follow DESIGN.md. Spacing and truncation need fixing. Provisional: Obscura engine not verified against WebView."
  },
  {
    "surface": "dashboard--business--1280-dark",
    "screenshot": "docs/visual-consistency/evidence/captures/dashboard--business--1280-dark.png",
    "score": 76,
    "verdict": "revise",
    "category_match": true,
    "differences": [
      "Card borders and metric surfaces have low separation from the canvas in dark mode.",
      "Same metric-card gap and truncation issues as light."
    ],
    "suggestions": [
      "Check dark surface-raised vs surface-panel contrast against WCAG AA for card edges.",
      "Apply the light-theme card spacing fixes; they are theme-independent."
    ],
    "reasoning": "Dark token mapping works. Card separation is weak. Provisional, same engine caveat."
  },
  {
    "surface": "sales--new--1280-light (empty cart)",
    "screenshot": "docs/visual-consistency/evidence/captures/sales--new--1280-light.png",
    "score": 80,
    "verdict": "revise",
    "category_match": true,
    "differences": [
      "Totals panel hierarchy is clear: Total is bold, Save bill is disabled with reason text.",
      "Payment mode chips and Scan input align with the workflow.",
      "Scan input text and leading icon inset look off, consistent with the earlier showcase finding."
    ],
    "suggestions": [
      "Apply the shared input recipe fix (see components-framework-plan) to the scan field.",
      "Keep the Draft chip and Save bill disabled state as the reference for POS states."
    ],
    "reasoning": "Strongest reference surface for POS hierarchy. Input geometry is the only issue. Provisional."
  },
  {
    "surface": "sales--new--search-result-probe--1280-light",
    "screenshot": "docs/visual-consistency/evidence/captures/sales--new--search-result-probe--1280-light.png",
    "score": 82,
    "verdict": "revise",
    "category_match": true,
    "differences": [
      "Search dropdown shows item and shade rows with price and 'no base' badge; readable.",
      "Input text sits high in the scan field, as in the empty-cart capture."
    ],
    "suggestions": ["Center input text vertically in the shared input recipe."],
    "reasoning": "Search result state is clear and correctly layered over the cart. Only the input geometry needs work. Provisional."
  },
  {
    "surface": "sales--list--1280-light",
    "screenshot": "docs/visual-consistency/evidence/captures/sales--list--1280-light.png",
    "score": 55,
    "verdict": "revise",
    "category_match": true,
    "differences": [
      "Summary line and search row render, but the table body is empty despite 'Sales 2' and 'Bills 2'.",
      "Kind segmented control ('All Bill FBill Quotation') labels crowd their segment edges."
    ],
    "suggestions": [
      "Verify populated rows in a WebView before any layout change.",
      "If rows are absent in WebView too, inspect the list virtualizer (DataList uses react-virtual).",
      "Give segmented items horizontal padding that matches the Button sm recipe."
    ],
    "reasoning": "Populated state is not visible in this capture, so the score reflects missing evidence as much as design. Engine-artifact suspect: virtualized rows."
  },
  {
    "surface": "items--list--1280-light",
    "screenshot": "docs/visual-consistency/evidence/captures/items--list--1280-light.png",
    "score": 52,
    "verdict": "revise",
    "category_match": true,
    "differences": [
      "Header with 'Items 1' count and actions is clear, but the table body is empty while 'Active 1 · Retail value ₹3,600' says one item exists.",
      "Filter row (brand, category, status selects) shows the select chevrons offset from text."
    ],
    "suggestions": [
      "Capture populated rows in WebView; the items list is the primary reference for all lists.",
      "Check the Select wrapper width fix (see components-framework-plan) on these three selects."
    ],
    "reasoning": "Empty body contradicts the summary; likely engine virtualization artifact, not confirmed. Score not usable for a populated verdict."
  },
  {
    "surface": "items--list--375-light",
    "screenshot": "docs/visual-consistency/evidence/captures/items--list--375-light.png",
    "score": 50,
    "verdict": "revise",
    "category_match": true,
    "differences": [
      "Top mobile nav chips are truncated to fragments ('ashb…', 'i …', 'etc…'), so labels are unreadable.",
      "Items table body empty at 375, same as 1280."
    ],
    "suggestions": [
      "Set mobile top-nav items to icon plus visible short label, or move to a drawer with full labels.",
      "Verify the table at 375 in WebView before layout changes."
    ],
    "reasoning": "Mobile nav truncation is a real defect in this capture. Table evidence is missing."
  },
  {
    "surface": "customers--detail-1-payment-dialog--1280-light",
    "screenshot": "docs/visual-consistency/evidence/captures/customers--detail-1-payment-dialog--1280-light.png",
    "score": 58,
    "verdict": "revise",
    "category_match": true,
    "differences": [
      "Payment dialog renders top-left, not centered, overlapping the customer header and the 'Ledger' heading.",
      "No visible scrim behind the dialog.",
      "Close X overlaps the 'Balance due now' line; 'Full balance Alt+F' button overflows the Amount field."
    ],
    "suggestions": [
      "Confirm in WebView whether InlineDialog (native <dialog>) opens as modal (top layer, centered, backdrop) there.",
      "If Obscura is the cause, record it as an engine artifact and re-check in WebView.",
      "Fix the Amount row so the Full balance button sits inside the field group, and move the close control clear of the title row."
    ],
    "reasoning": "Dialog placement suggests a non-modal open in Obscura; dialog internals (amount row, close control) are a real layout issue."
  }
]
```

**Remaining (honest)**

- **Unscored captures (not viewed by me).** Most of the 108 PNGs. Captured, not reviewed, so no score exists for them. A Docs writer or Verifier should review them before any score.
- **Populated list rows.** Items and sales list bodies are empty in Obscura even though counts say one or two rows. Virtualized rendering in Obscura is the likely cause. This blocks populated-state scoring for every list. Unblocking needs a WebView capture or user authorization for another engine. I did not switch engines.
- **Held bill.** Not captured. Holding writes a draft to the DB, so I stopped at the cart-line state (search result and cart state captured only). A safe held-bill check needs General or user authorization.
- **Security phases.** `first-launch`, `keystore-error`, `restore-recovery` not captured. The lock or setup flows would change the backend session or DB. Only the locked screen (score 70) exists from earlier.
- **Customers "More actions".** Button label did not match on the second run. Retry with the actual label from the button-probe JSON.
- **Vendor edit and customer edit dialogs.** Captured but not viewed; no score.
- **Mobile and dark coverage.** Mobile 375 and dark were captured only for a subset. Not a full product matrix; combinations not done are listed above.
- **Fullpage.** Obscura does not honor the full-page clip. Every capture is the first viewport, so page bottoms are missing.

**Under-90 plans (for Docs, no UI implementation)**

Priority:

1. **Verify populated lists in WebView.** Items, sales, customers, vendors. Blocks all list scores.
2. **Dialog placement.** Confirm modal behavior of `InlineDialog`; fix the Amount row and close control in customer/vendor payment dialogs.
3. **Shared input and select geometry.** One input recipe (h-10, rounded-md, px-3, vertical centering), Select wrapper width. Shared across POS, items, reports.
4. **Mobile nav labels.** Fix truncation in the 375 top nav.
5. **Dashboard metric card rhythm and truncation.**
6. **Segmented controls** (sales kind filter) to use the Button sm padding recipe.

Finally, Verifier runs after Docs persists the manifest and captures. I have not run the final Verifier.

**Reason:** the listed routes and tabs are captured. Scores exist for 8 viewed surfaces only. Populated lists, several dialogs and the security phases are blocked on runtime or authorization, not on capture effort.

[assistant:text] Status: PARTIAL. Four of the five requested repairs are verified by screenshot and DOM. The held-bill workflow is not supported by the current UI. The security phases were not forced, as instructed. Several engine-artifact suspects remain provisional.

**Result**

- **Vendor 1 edit.** Fixed. The earlier blank capture was a wrong-element click. Clicking the `Edit F4` button opens the "Edit vendor" dialog with Name, Phone, Opening balance and Notes populated. Captured: `recapture--vendors--detail-1-edit-dialog--1280-light.png`.
- **Customer 1 more-actions.** Fixed. Clicking the `More actions` button opens a menu with Flag and Archive. Captured: `recapture--customers--detail-1-more-actions--1280-light.png`.
- **Sale 1 actions.** Fixed. Clicking `More actions for INV/29-11-2026/001` opens Download PDF, Share and Convert to FBill. Captured: `recapture--sales--detail-1-actions-menu--1280-light.png`.
- **Formulas new.** Fixed on the final run. The first runs redirected `#/formulas/new` to `#/formulas`; the final run stayed on `#/formulas/new` and shows the New formula form. The redirect is unexplained and was not reproduced on the last run. Captured: `recapture--formulas--new--1280-light.png`.
- **Locked, then unlocked.** Done through the supported `Lock app` button, then PIN unlock typed in-process. The PIN was not logged. The earlier bootstrap-error screen is not the lock state; the locked screen now shows "Enter your PIN" with the Owner PIN field. Captured: `recapture--locked-after-supported-lock--1280-light.png` and `recapture--unlocked-after-pin--customers--1280-light.png`.
- **Held bill.** Not supported in this build. `grep` over `src/pos/sales` finds no Hold action, and `src/pos/heldBills/` does not exist. The toolbar and cart expose only Save bill, Save & print, Cancel and Clear all. I created no draft and no DB record. The file `recapture--sales--new--cart-line--1280-light.png` shows search results only; the cart stayed empty, so its name is misleading.
- **Security phases.** `first-launch`, `keystore-error` and `restore-recovery` were not captured. Reaching them needs a destructive reset or keystore change, which I did not force. Only the locked phase is captured.
- **Page bottoms.** Captured by scroll-and-stitch on the `main` scroller in the Obscura viewport sequence. Reports sales, catalog brands and settings backup each have two parts. The logs page scroller was not detected, so logs has one viewport only.

**Reviewed recaptures and verdicts**

All scores are provisional. The Obscura engine is not Chromium or WebView, and virtualized lists may render empty. Each score uses the internal DESIGN.md baseline, with `sales--new--1280-light` as the POS reference and `items--list` as the list reference. Only the images I actually viewed are scored.

```json
[
  {
    "surface": "vendors--detail-1-edit-dialog (recapture)",
    "screenshot": "docs/visual-consistency/evidence/captures/recapture--vendors--detail-1-edit-dialog--1280-light.png",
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
    "reasoning": "Form fields and labels are correct and populated. Placement and clipping need confirmation in WebView."
  },
  {
    "surface": "customers--detail-1-more-actions (recapture)",
    "screenshot": "docs/visual-consistency/evidence/captures/recapture--customers--detail-1-more-actions--1280-light.png",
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
    "reasoning": "Menu behavior and placement are correct. Header density is the main issue."
  },
  {
    "surface": "sales--detail-1-actions-menu (recapture)",
    "screenshot": "docs/visual-consistency/evidence/captures/recapture--sales--detail-1-actions-menu--1280-light.png",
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
    "reasoning": "Menu is correct. The sale detail table layout is the real defect."
  },
  {
    "surface": "formulas--new (recapture)",
    "screenshot": "docs/visual-consistency/evidence/captures/recapture--formulas--new--1280-light.png",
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
    "reasoning": "Form hierarchy and actions follow the DESIGN.md reference. The native checkbox breaks the visual system."
  },
  {
    "surface": "locked-after-supported-lock (recapture)",
    "screenshot": "docs/visual-consistency/evidence/captures/recapture--locked-after-supported-lock--1280-light.png",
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
    "reasoning": "This is the correct locked state, unlike the earlier bootstrap-error capture. Same provisional alignment findings as before."
  },
  {
    "surface": "reports--sales part 2 of 2 (recapture)",
    "screenshot": "docs/visual-consistency/evidence/captures/recapture--reports--sales--1280-light--part-2-of-2.png",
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
    "reasoning": "Populated report tables confirm DataTable renders in this engine. Truncation and an empty row are real layout issues."
  },
  {
    "surface": "settings--catalog--brands part 2 of 2 (recapture)",
    "screenshot": "docs/visual-consistency/evidence/captures/recapture--settings--catalog--brands--1280-light--part-2-of-2.png",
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
    "reasoning": "Table rows and sidebar rail are correct. Tab badge overlap is a clear defect."
  }
]
```

**Evidence**

- DOM probes confirmed each target before capture: `More actions` is an ARIA `aria-haspopup="menu"` button; `Edit` is `EditF4`; sale actions are `More actions for INV/29-11-2026/001`.
- The owner session idle-locked during the run and was re-unlocked in-process from the mode-600 creds file. The PIN was never printed or written to disk.
- Obscura stayed on port 9333. Vite (port 1420) and the backend (port 1422) were used, not started. No alternate browser.

**Remaining**

- Held-bill workflow: unsupported in this build (no Hold action or `heldBills` directory). Not captured; not a coverage gap.
- Security phases `first-launch`, `keystore-error`, `restore-recovery`: not captured. Reaching them needs a destructive reset or keystore change, so they stay not applicable here. A separate nonroutine recovery run would be needed.
- Recaptures I did not view: `recapture--customers--detail-1-more-actions` is viewed; customer edit, reports part 1, settings backup parts, logs and `sales--new--more-menu-probe` are captured but not viewed. No scores for them.
- Items list and sales list bodies still appear empty in Obscura. Treat populated list evidence as a WebView follow-up, not as a pass.
- Logs scroll: the scroller was not detected, so logs has one viewport only.
- All runtime engine bugs above are provisional until WebView confirms them.

**Browser ownership.** Obscura serve PID 28063 is mine, on port 9333. Stop it with `pkill -f "obscura serve --port 9333"` when final checks are done. Vite PID 25348 (port 1420) and backend PID 25390 (port 1422) are General's and remain running.

**Reason:** the requested repairs and the lock/unlock check are done and verified. The held-bill workflow is not in the product, and the security phases were not forced. Further checks need a WebView capture for the provisional findings.
