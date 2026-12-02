# Native batch 3 manifest (PaintKiDukaan window only, foreground-authorized)

Status: INCOMPLETE. Partial route coverage. Batch 1 (`NATIVE-AUDIT-MANIFEST.md`, 20 `audit-*.png`) and batch 2 (`NATIVE-BATCH2-MANIFEST.md`, 33 `native-batch2-*.png`) are unchanged. Batch 3 files are all new `native-batch3-*` names.
Window: id 10323, title "PaintKiDukaan v0.4.0", bounds 116,52, 1280x800. PIDs: Vite 76282, Tauri 78182 (unchanged this batch).
Capture: `peekaboo see --window-id 10323 --mode window --no-elements --path <file>`, one frame per state, window-only. Input: `peekaboo click|press|scroll --foreground` with window-relative coordinates (`--window-id 10323`). Each capture viewed after writing. No reset, no PIN entry, no payment, no save, no print, no day close, no source/config edits.
Idle lock did not recur this batch. Session unlocked throughout.

## Captures (each viewed; route and visible heading verified)
| File | Route / state | Viewed finding |
|---|---|---|
| native-batch3-sales-list-1280-dark.png | Sales list, not written (cp denied, see Reason) | NOT PRESENT: capture was taken to temp only |
| native-batch3-sales-detail-1280-dark.png | Sale INV/30-11-2026/001 (heading verified) | Items (1) Test Emulsion 4 L qty 1 ₹2,450.00; Returns none; Later payments none; Totals subtotal/total ₹2,450.00, paid ₹0.00, balance due ₹2,450.00 |
| native-batch3-sales-detail-menu-1280-dark.png | Sale header ⋯ clicked | ⋯ button shows focus/highlight; dropdown NOT visibly open in frame. Menu contents NOT verified |
| native-batch3-sales-new-1280-dark.png | New Bill (Draft 10:01 AM) | Cart empty; Walk-in; Payments Cash/UPI/Card/Bank/Cheque; Paid ₹0.00 shows "Fully paid ₹0.00" with empty cart (label on empty cart is misleading). Draft left via Sales back arrow |
| native-batch3-returns-list-1280-dark.png | Returns list (heading verified) | "No returns in this period"; table header REFUNDED column clipped at right edge with horizontal scrollbar |
| native-batch3-returns-new-1280-dark.png | Returns list after New return click | Form NOT reached: frame still Returns list. Recorded as not reached |
| native-batch3-dayclose-list-1280-dark.png | Day Close list (heading verified) | "Backup overdue" banner; "No days closed yet"; no day closed |
| native-batch3-sidebar-scrolled-1280-dark.png | Sidebar scrolled to bottom | Health and Logs visible below fold after sidebar scroll |
| native-batch3-health-1280-dark.png | Health (heading verified) | Healthy; Operations: Day close "0 h ago" (no day closed, wording suspicious); Low stock 0; Pending 0; Application 0.4.0, DB bundled, last backup never; System drive protection "unknown", Disk 73.0 GB; no visible scroll problem |
| native-batch3-logs-1280-dark.png | Logs (heading verified) | "Last 500 lines... 0 errors 0 warnings", Problems 0, All entries 303, DB BEGIN/COMMIT INFO rows |
| native-batch3-customers-light-1280.png | Customers, LIGHT theme | Light surfaces; sidebar stays dark. Top-right lock icon nearly invisible on white header (matches batch 1 F2). Row Test Customer A ₹2,450.00 |
| native-batch3-customer-detail-1280-dark.png | Test Customer A detail (heading verified) | Balance due ₹2,450.00, Billed ₹2,450.00, Received ₹0.00; ledger Opening b/f, Bill 30 Nov INV/30-11-2026/001 ₹2,450.00, Closing ₹2,450.00. POSSIBLE text overlap in REF cell of bill row (glyphs of "001" overlap another string); not confirmed at zoom (ROI crop refused: needs element snapshot) |
| native-batch3-customer-edit-1280-dark.png | Edit customer modal | Fields Name, Phone, Type Retailer, Opening balance 0, Flag checkbox, Notes; Cancel / Save Ctrl+S. Cancelled, nothing saved |
| native-batch3-vendors-list-1280-dark.png | Vendors list (heading verified) | Test Paints Supplier 9000000002, payable ₹6,000.00 |
| native-batch3-vendor-detail-1280-dark.png | Test Paints Supplier detail | Payable ₹6,000.00, Purchases ₹6,000.00, Paid ₹0.00; ledger PINV-0001 Inward ₹6,000.00, closing ₹6,000.00 |
| native-batch3-reports-top-1280-dark.png | Reports > Sales (top) | Net sales ₹2,450.00, bills 1, credit ₹2,450.00. (File captured before scroll; view identical to bottom capture) |
| native-batch3-reports-bottom-1280-dark.png | Reports > Sales after scroll | Payment modes, By brand, By customer type cards. Column headers truncated ("B...", "T...", "U...", "R..."), "Credit (un..." truncated. Page did not scroll: content fits |
| native-batch3-stock-report-1280-dark.png | Reports > Stock (sidebar Stock) | Item Test Emulsion 4 L, SKU TESE-002, Godown, qty 24 pcs, reorder 1, status 24 pcs. "By group" side panel clipped at right viewport edge (horizontal scroll) |
| native-batch3-outstanding-report-1280-dark.png | Outstanding | Customers owe you ₹2,450.00 (Test Customer A); You owe suppliers ₹6,000.00 (Test Paints Supplier) |
| native-batch3-barcodes-1280-dark.png | Barcode labels (heading verified) | Compose label, Items/Custom tabs; Batch 0 items; Print preview empty ("actual TSPL layout, 50 x 25 mm cell"); Print 0 labels. NO print |
| native-batch3-formulas-list-1280-dark.png | Shade formulas (heading verified) | Empty "No formulas yet"; Total 0 |
| native-batch3-formula-new-1280-dark.png | Formulas (+ New formula, header button) | Click no-op: list still shown. Not used as New formula evidence |
| native-batch3-formula-new-2-1280-dark.png | New formula form (heading "New formula" verified; reached via empty-state button) | Shade ID required, Name optional, Mixed on base checkbox, Retail price required ₹0.00; Cancel Esc / Save F9. NOT saved; Cancel clicked after capture |
| native-batch3-settings-shopinfo-1280-dark (not written) | Settings > Shop info | Quotes still persist: shop name `" PKB Local Test Shop"`, phone `"9876543210"`, address `"Test Lane 1, Test City 123456"` (F1 unchanged, not fixed) |
| native-batch3-appearance-restored-system-1280-dark.png | Settings > Appearance, after restore | System selected ("Currently dark"). Theme returned to System after Light capture |

## Findings (observed, not root-caused)
- F1 quotes still present in shop profile (see batch 2). Not re-tested for write path.
- F2 light theme: top-right lock icon nearly invisible on white header (visual, unmeasured).
- F5 Sales new empty cart shows "Fully paid ₹0.00" label (misleading state text).
- F6 Returns list and Reports Stock: horizontal clip / truncated columns at 1280 (REFUNDED header clipped; "By group" panel cut at right edge; Reports card headers truncated).
- F7 Health: "Day close 0 h ago" while no day ever closed (wording/state mismatch, unverified).
- F8 Customer ledger REF cell: possible glyph overlap on bill row (needs zoom capture).
- F9 Returns "New return" button click and Formulas header "New formula" click did not navigate (empty-state button worked for formulas). Click reliability issue, not a verified app defect.
- F10 Sales ⋯ menu: click focused button; open menu not seen in frame.

## Not done (explicit)
- Returns new form and return detail: New return did not open. Not captured.
- Day Close detail / Today day view / close-day form: no day closed; close-day not run. Not captured.
- Barcode label preview with composed item: no item added to batch. Not captured.
- Formula detail after save: no formula saved (none created).
- Reports > Customers tab bottom scroll: not captured (tab not found in this frame).
- Owner PIN / Security / PDE forms: batch 2 captures only; not re-captured. No submit.
- Sales menu contents, second sale, payments: not done.
- Lockout test, staff gating, PIN change: not run.
- Light theme: 2 reps only (customers list, settings appearance). Light batch 2 pages not covered.
- 375 width: N/A (min 1024).
- AX bounds / focus attribute / computed overlap geometry: not read (--no-elements, no snapshot).

## Reason for missing file
- `cp` into repo denied by shell guard once (`permission.rejected`), so the sales-list frame was not copied. Frame exists only in temp (`$TMPDIR/opencode/b3-sales.png`). Not evidence in repo.
