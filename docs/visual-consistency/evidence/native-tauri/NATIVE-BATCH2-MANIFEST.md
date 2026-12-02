# Native batch 2 manifest (PaintKiDukaan window only, foreground-authorized)

Status: INCOMPLETE. Route coverage partial. Initial 20 `audit-*.png` and earlier receipts unchanged.
Window: id 10323, bounds 116,52, 1280x800, Dark theme (System = dark). PIDs: Vite 76282, Tauri 78182.
Capture method: `peekaboo see --window-id 10323 --mode window --no-elements`, one frame each. Input via `peekaboo click|type --foreground` with window-relative coordinates.

## Incident (recorded, not hidden)
- Session idle lock occurred mid-batch. Blind click/type sequence landed in the PIN field: one `Incorrect PIN`, counter 1/5 (`native-batch2-...` not captured; see `ib-added.png` in tmp).
- Recovery: one correct owner PIN from the protected creds file (mode 600, not echoed). Unlocked. Counter was not reported after success.
- Lockout test: NOT run (no user request for brute test; skipped).

## Captures (viewed)
| File | Route / state | Viewed finding |
|---|---|---|
| native-batch2-dash-business-1280-dark.png | Dashboard Business | Sales ₹2,450, Receivable ₹2,450, purchases ₹0 at this point |
| native-batch2-dash-stock-1280-dark.png | Dashboard after inward | Purchases ₹6,000; Cash margin −₹3,550 (−145%). Real computed value (purchases as expense). Not a visual defect |
| native-batch2-sales-list-1280-dark.png | Sales list | populated |
| native-batch2-sales-detail-1280-dark.png | Sale INV/30-11-2026/001 | items table, Due ₹2,450, totals, returns/payments empty |
| native-batch2-sales-detail-menu-1280-dark.png | sale header ⋯ | (captured; menu not verified open) |
| native-batch2-returns-list-1280-dark.png | Returns empty | "No returns in this period", New return |
| native-batch2-inward-list-1280-dark.png | Inward empty (before my inward) | empty state |
| native-batch2-inward-new-1280-dark(-form).png | New inward | vendor search, item search, Save F9 |
| native-batch2-inward-saved (ib4-saved in tmp, not copied) | PINV-0001 | 5 pcs × ₹1,200 = ₹6,000, vendor balance owed ₹6,000 |
| native-batch2-dayclose-list-1280-dark.png | Day Close | "Backup overdue" banner, "No days closed yet" |
| native-batch2-formulas-list-1280-dark(-v2).png | Shade formulas | empty state |
| native-batch2-barcodes-1280-dark(-v2).png | Barcode labels | compose panel, print preview empty; Print 0 labels |
| native-batch2-reports-sales-1280-dark.png | Reports tab (Sales) | populated default view captured |
| native-batch2-stock-1280-dark.png | Stock report | Test Emulsion 24 pcs (20−1+5), reorder 1, OK |
| native-batch2-outstanding-1280-dark.png | Outstanding | Customers owe ₹2,450; suppliers no dues (before inward) |
| native-batch2-customers-1280-dark-v2.png | Customers list | 1 row, Pay button |
| native-batch2-settings-shopinfo-1280-dark.png | Settings > Shop info | F1 quotes persist in shop name/phone/address |
| native-batch2-settings-printers-1280-dark.png | Printers | "No default printer" banner, empty |
| native-batch2-settings-scanner-1280-dark.png | Scanner | Min length 4, 25 ms/char, terminator Enter, manual test |
| native-batch2-settings-users-1280-dark.png | Users | Owner only; "No additional staff account" banner; add-user form |
| native-batch2-settings-devices-1280-dark.png | Devices | "No active trusted device", empty |
| native-batch2-settings-backup-1280-dark.png | Backup & restore | "Never" backup, Backup required, 2 targets Ready |
| native-batch2-settings-security-1280-dark.png | Security | PDE Disabled; delete-on-duress unchecked; timeout slider "0 min" with min "1 min" (label/value mismatch, unverified cause) |
| native-batch2-settings-ownerpin-1280-dark.png | Owner PIN | Change / Set recovery password rows |
| native-batch2-settings-updates-1280-dark.png | Updates | Installed 0.4.0, "up to date" |
| native-batch2-settings-catalog-categories-1280-dark-tab.png | Catalog > Categories | "No categories configured" |
| native-batch2-settings-catalog-units-1280-dark-tab.png | Catalog > Units | Sale units kg/mtr/pcs; purchase units 6 |
| native-batch2-settings-catalog-locations-1280-dark-tab.png | Catalog > Locations | Godown, Shop |
| native-batch2-settings-catalog-customertypes-1280-dark-tab.png | Catalog > Customer types | Contractor, Dealer, Painter, Retailer |
| native-batch2-settings-catalog-brands-* | Brands | from initial audit (`audit-catalog-brands-top/bottom`) |
| native-batch2-returns-new-1280-dark.png / returns-back / dayclose-new / dayclose-back / customers-1280-dark-v2 | attempted navigation | DRIFTED: captured wrong routes (Customers). Not used as evidence of those pages |

## Not captured (explicit, not claimed)
- Sales: new bill (captured earlier only as cart), edit, returns against bill, bill ⋯ menu.
- Returns: new return form, return detail.
- Day Close: close-day form, day detail, reconciliation (not closed; no day closed).
- Formulas: new formula form, detail (no formulas created).
- Barcodes: label composed/printed (no printer; no print).
- Reports: Sales/Stock/Outstanding tabs as separate scroll-to-bottom captures; customers report.
- Health page, Logs page: sidebar entries are below the fold; sidebar scroll attempt not verified.
- Settings: Owner PIN change, Security PDE setup, backup run, restore (destructive; not run), Users add (no staff account created).
- Customer detail edit, customer payment (dialog captured in initial audit only).
- Light theme for batch-2 pages: not captured.
- Scroll-to-bottom screenshots for long pages (batch 2): not done beyond the earlier brands pair.
- Focus ring: earlier Tab ring capture only.
- Lockout test: not run. Staff/cashier gating: not run.

## Obscura false positives (native evidence)
- Sales list / customers list: populated rows render (Obscura 2px scroller not reproduced).
- Modal backdrop: dims page natively (payment, new customer, unsaved-changes).
- Brands bottom: real content differs from top natively.
Confidence: high for these three.

## Remaining (required for completion)
- Continue route captures listed above, each with a verified state check before click.
- Shop info quote F1: a source-only debugger should trace the write path. No shop-profile mutation during capture.
- Lockout: user-explicit only; not requested in this turn.
