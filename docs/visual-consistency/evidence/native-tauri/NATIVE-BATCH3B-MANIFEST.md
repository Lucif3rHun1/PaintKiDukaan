# Native batch 3b manifest (PaintKiDukaan window 10323, foreground-authorized, disposable local DB)

Status: INCOMPLETE. Batch 3 (`NATIVE-BATCH3-MANIFEST.md`, 23 frames) preserved unchanged. Batch 3b adds new `native-batch3b-*` frames only.
Window: id 10323, 1280x800, PIDs Vite 76282 / Tauri 78182 (unchanged). Owner role. Dark theme (System).
Input: `peekaboo press|click|type|scroll --foreground --window-id 10323`. Every frame viewed; heading verified before naming.
Synthetic fixtures created through the normal UI (no source/config/key/security-policy writes, no PIN change, no PDE save, no print, no cash or external payment).

## Fixtures created (IDs and quantities)
| Fixture | Created by | Actual state after |
|---|---|---|
| Return RET/30-11-2026/001 against INV/30-11-2026/001 (Test Emulsion 4 L, qty 1, ₹2,450.00) | New return (F6) → bill pick → qty + → refund method Dues → F9 | Refund ₹2,450.00 "Dues"; sale now Paid, Ret 1, Balance due —, Total ₹0.00 |
| Formula shade ID 9001, name "Visual QA formula" | New formula (F6) → F9 | Detail shows Active, Created 30 Nov 2026. Price form showed ₹2500.00 before save; SAVED PRICE ₹0.00 (see F-B1) |
| Barcode label composed for Test Emulsion 4 L, copies 1 | Barcode labels → item search → select | Preview shows label (name + TESE-002 barcode). NOT added to batch; NOT printed |

## Stock / balance reconciliation (observed)
- Item stock: 20 opening − 1 sale + 5 inward + 1 return = 25. Barcode item search showed "25 in stock". Matches.
- Customer receivable: ₹2,450.00 − ₹2,450.00 dues adjustment = ₹0.00. Sale detail balance due "—". Matches.
- Vendor payable: ₹6,000.00 (PINV-0001), unchanged.

## Captures (viewed)
| File | Route / state | Viewed finding |
|---|---|---|
| native-batch3b-returns-new-f6-1280-dark.png | New return via F6 (heading "New return" verified) | Bill search, Save return F9; empty items |
| native-batch3b-returns-bill-selected-1280-dark.png | Bill INV/30-11-2026/001 picked (Draft 02:17 PM) | Items on bill: Sold 1, Avail 1; refund ₹0.00; Save disabled "Enter a quantity to return" |
| native-batch3b-returns-qty-dues-1280-dark.png | Qty 1, Dues ₹2,450.00 | "Tenders match"; Refund ₹2,450.00; Save enabled |
| native-batch3b-return-saved-detail-1280-dark.png | RET/30-11-2026/001 detail (heading verified) | Items (1) qty 1 refund ₹2,450.00; Dues ₹2,450.00; Total refunded ₹2,450.00; Open bill, Print buttons |
| native-batch3b-sale-detail-after-return-1280-dark.png | INV/30-11-2026/001 after return (heading verified) | Paid badge; Qty 1, Ret 1; Returns against bill RET/30-11-2026/001 ₹2,450.00; Total ₹0.00; Balance due — |
| native-batch3b-sale-menu-open-1280-dark.png | Sale ⋯ click | Button focused; NO menu visible |
| native-batch3b-sale-menu-space-1280-dark.png | Sale ⋯ focused + Space | NO menu visible. Second recovery exhausted |
| native-batch3b-barcode-search-1280-dark.png | Barcode labels, typed "Test Emul" | Suggestion "Test Emulsion 4 L · TESE-002 · 25 in stock" |
| native-batch3b-barcode-item-preview-1280-dark.png | Item selected | Selected: Test Emulsion 4 L; Barcode TESE-002; Line1 PKB Local Test Shop; Line2 Test Emulsion 4 L; Print 0 labels (no print) |
| native-batch3b-barcode-label-configurator-preview-1280-dark.png | Scrolled; label configurator preview | 50×25 mm label rendered: shop name, item name, barcode, TESE-002. Button "+ Add 1 label to batch" NOT clicked. Recent prints: "No print history yet" |
| native-batch3b-formula-filled-1280-dark.png | New formula (F6), Shade 9001, Name "Visual QA formula", price typed | Price field displays "2500.00" (typed 250); Save F9 |
| native-batch3b-formula-detail-saved-1280-dark.png | 9001 — Visual QA formula detail (Active) | Price ₹0.00, Base "No base", Sales 0, Created 30 Nov 2026. Toast "Added 9001" |
| native-batch3b-formula-edit-price-check-1280-dark.png | Edit 9001 (F4) | Retail price field EMPTY-looking showing 0.00; Save not clicked; Esc cancelled |

## Findings
- F-B1 (functional, blocking for Formula acceptance): form shows ₹2500.00 before save; saved/detail/edit show ₹0.00. Either the controlled price value did not commit from typed input, or the save drops price. Not root-caused. Writer/Debugger needed. Retail price is marked required, yet saved at 0.
- F-B2 header click no-op: Returns "New return" and Formulas "New formula" header buttons did not navigate on click; F6 shortcut opened the same form. Input-delivery issue on click at header position (1165,130 / 1160,130), not confirmed as app defect. Shortcut path works.
- F-B3 sale ⋯ menu: click and Space did not open a menu in frame. Functional or input issue; unverified.
- F-B4 `peekaboo type` printed "Typing did not return an accepted outcome" on several calls although text landed in the field. Tool output noise, not app defect.
- F-B5 one click returned "Connection refused" (peekaboo side); the next frame showed the Dues tender set, so action probably landed. Not repeated.
- Earlier F5 (empty cart "Fully paid ₹0.00"), F6 (clipping), F7 (Health "0 h ago") still stand from batch 3.

## Not done
- Day Close detail / prior-day close: NOT done. Closing a day needs counting cash and day selection in the normal UI; not attempted this lane (bounded budget). Remains UNVERIFIED.
- Sale EDIT: not attempted (sale now has a return; disabled-reason state not captured).
- Owner PIN change view, Security/PDE view: not re-captured this batch (batch 2 frames exist). No submit, no enable.
- Reports > Customers tab: not separately located in UI this batch; no invented tab.
- Sales/Stock/Outstanding bottom verification: Reports bottom captured earlier (batch 3); not repeated.
- Customer ledger REF overlap (batch 3, F8): not zoomed (ROI crop needs element snapshot).
- Health "0 h ago": source not checked this batch (no backend math confirmation).
- Light theme: no new reps (already captured in batch 3).
- Native geometry/AX bounds: not read.
- Lockout, PIN, brute, duress, PDE: not tested (out of lane).
- Barcode print: not run (by rule).

## Blocking
- F-B1 formula price mismatch (functional). Writer/Debugger required before Formula is ACCEPTED.
- Day Close detail and Sale ⋯ menu remain unreached: UNVERIFIED.
