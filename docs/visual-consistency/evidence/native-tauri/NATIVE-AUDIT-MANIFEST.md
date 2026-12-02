# Native audit manifest (foreground-authorized, PaintKiDukaan window only)

Window: id 10323, title "PaintKiDukaan v0.4.0", bounds 116,52. Runtime: Vite pid 76282, Tauri pid 78182 (unchanged since wizard). No reset, no bridge, no source/config edits.
Capture: `peekaboo see --window-id 10323 --mode window --no-elements`, one frame each, window-only. Foreground input via `peekaboo click|type|press --foreground`, targeted by window-relative coordinates from the viewed screenshot. Secure PIN typed from `pkb-runtime/local-test-creds.env` via shell variable (not echoed; mode 600).

## Test data created (fresh local DB 4b0cb3724dbf, synthetic only)
- Item: "Test Emulsion 4 L" (typed "Test Emulsion 4L"; backend title-cased), SKU TESE-002, retail ₹2,450.00, opening stock 20 Godown (now 19 after sale), cost ₹0.00.
- Customer: "Test Customer A", phone 9000000001, Retailer, opening 0.
- Vendor: "Test Paints Supplier", phone 9000000002, opening 0.
- Sale: INV/30-11-2026/001, credit bill to Test Customer A, ₹2,450.00, paid ₹0.00 (no payment, no money).
- No payment recorded. Payment dialog opened and cancelled.

## Captures (all viewed)
| File | Route/state | Viewed finding |
|---|---|---|
| audit-unlock-customers-dark-1280.png | after foreground unlock, Customers empty (pre-create) | unlocked shell, sidebar, owner footer |
| audit-items-list-dark-1024.png | Items populated, 1024 | row renders, columns fit, scroll bar at bottom |
| audit-items-list-light-1280.png | Items populated, light | row TESE-002 ₹2,450.00 19 pcs |
| audit-item-form-filled-dark-1280.png | New item filled | name, ₹2,450.00, qty 20, barcode auto-gen preview |
| audit-item-form-scrolled-bottomsave-dark-1280.png | New item scrolled | Cancel / Save & print 20 labels / Save F9 bar at bottom |
| audit-item-saved-detail-dark-1280.png | Item detail | on hand 20 pcs, retail ₹2,450.00, ledger row Opening stock |
| audit-customers-list-populated-dark-1280.png | Customers, 1 row | Balance due ₹2,450.00, Pay button |
| audit-customer-detail-dark-1280.png | Customer detail | ledger rows, balance cards |
| audit-customer-payment-dialog-dark-1280.png | Record payment modal | native dim backdrop over page; amount 0.00 default; Cancel present |
| audit-sales-search-dark-1280.png | POS search "Test Emul" | dropdown result ₹2,450.00 |
| audit-sales-cart-dark-1280.png | POS cart 1 line | stock 20 chip, qty 1, subtotal ₹2,450 |
| audit-sales-list-populated-dark-1280.png | Sales list | 1 row, Due ₹2,450.00 |
| audit-catalog-brands-top-dark-1280.png | Settings>Catalog lists>Brands top | table header + first rows |
| audit-catalog-brands-bottom-dark-1280.png | same, scrolled to bottom | real bottom: last row Snowcem, helper text; differs from top |
| audit-focus-ring-tab-vendor-dark-1280.png | New vendor, after Tab | blue focus ring moved Name -> Phone (keyboard focus) |
| audit-vendor-detail-dark-1280.png | Vendor detail | ledger, Pay vendor |
| audit-dashboard-light-1280.png | Dashboard light | sales ₹2,450, receivable ₹2,450, top customer, chart |
| audit-settings-appearance-dark-1280.png | Settings>Appearance | System/Light/Dark cards |
| audit-settings-appearance-dark-1024.png | same at 1024 | icon rail collapses, no clipping |
| audit-settings-shopinfo-dark-1280.png | Shop info | see finding F1 |
| wizard/lock/firstlaunch/outstanding/customers-empty files from earlier | setup/empty | as before |

## Findings (from viewed images)
- F1 (product, unverified cause): Shop info stores quoted values: shop name `" PKB Local Test Shop"`, phone `"9876543210"`, address `"Test Lane 1, Test City 123456"`. Header shows the same stray quote. Wizard screenshots (before submit) showed no quotes. Not established whether input path (my CLI `type`) or setup/settings write. Needs a targeted check; not fixed.
- F2 (possible low contrast, unmeasured): in light theme the top-right lock icon and right edge of the header are very faint on the white header. Visual only; no WCAG measurement.
- F3 (Obscura false positives, native evidence): 2px scroller — native shows rows and full sales list (populated). Modal backdrop — native dims page correctly (customer payment, unsaved-changes, new-customer modals). Brands bottom "byte-identical" — native bottom differs from top (real content).
- F4 (interaction): background AX click on in-panel buttons unreliable; foreground coordinate clicks reliable. Scroll via AX on scroll area reported error but applied.

## Not done
- Sales detail/edit pages, returns, inward, day close, formulas, reports other tabs, barcode labels, logs, health: not captured (time budget).
- Second sale and payment recording: skipped (no real or synthetic payments recorded).
- Dark theme after restore: restored to System (was System). Light captures only as representative.
- 375 width: N/A (min 1024).
- POS/cart consistency: one line only.
- AX focused attribute read: not done (visual ring only).
