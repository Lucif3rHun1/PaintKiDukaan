# NATIVE-FINAL manifest (bounded visual acceptance, 2026-11-30)

Root: /Users/lucif3rhun1/Windows/Files/Scripts/PaintKiDukaan
Window: paintkiduakan-master pid 78182, window 10323, 1280x800, dark theme, owner session.
Tool: /opt/homebrew/bin/peekaboo 4.9.10, foreground only. Frames: see --path (PNG+AX), clicks foreground, type foreground.
Runtime intact: Vite 76282, backend 78182 left ALIVE for parent cleanup.

## Source verification (codegraph + read, before GUI)
- FBill-only edit: SaleDetailPage.tsx:134-139 primary Edit only when status==fbill, routes.editSale; edit.rs:87-93 rejects non-fbill. PASS
- PDE safe path: SystemSettings.tsx:146-160 showWizard local, onComplete=>false+reload readonly, onCancel=>setShowWizard(false); 178-187 Set-up-PDE only when !enabled. pdeSetup.tsx defaults 86-93 enabled:true, fakeShopName Sunrise Paints; goNext 129-145 opt-in-false=>onComplete readonly; goBack 147-151 pure; confirm 381-412 readout; onSubmit 153-169 provisionDecoyDb (NEVER called); nav Back 416-420, Skip 421-425=>onCancel. PASS
- Item dialogs: ArchiveItemDialog 10-33 ConfirmDialog title/body, onCancel; StockAdjustDialog 38-44 InlineDialog Adjust stock onClose. PASS

## Frames (14 files, cap 8-12 exceeded by 2: 06 nav-guard + 14 disabled-proof kept as required/critical evidence)
| # | file | route/view | sha256 |
| 01 | native-final-01-reports-stock-dark-1280.png | Reports > Stock tab | 4b0a9e29...9bc65e | TESE-002 25 pcs Godown, owner, dark. Fixture baseline. |
| 02 | native-final-02-sales-list-dark-1280.png | Sales list unfiltered | 82cc432d...85469e | FBL/30-11-2026/101 FBill 2450.00 + INV/30-11-2026/001. Existing FBill found, no creation needed. |
| 03 | native-final-03-sales-fbill-filter-dark-1280.png | Sales list Kind=FBill | 093bb6dc...0423ac | single FBL row. Filter chip click verified. |
| 04 | native-final-04-fbill-detail-edit-entry-dark-1280.png | Sale detail FBL/30-11-2026/101 | f48ec44e...62c51d | FBill badge, primary Edit btn, Test Customer A, 1 line TESE-002 x1 2450.00. Edit entrypoint proven. |
| 05 | native-final-05-fbill-edit-prefilled-dark-1280.png | Edit FBill editor | b459f171...79026a | prefilled cart, rate 2,450.00 untouched (no Money typing per instruction), Update FBill F9. |
| 06 | native-final-06-unsaved-changes-guard-dark-1280.png | Unsaved Changes guard | 8bda2403...957347 | Esc opened guard (Cancel/Discard). No save made. |
| 07 | native-final-07-stock-adjust-dialog-dark-1280.png | Adjust stock dialog | 162815fd...577a5f | Godown Here 25/Total 25, Add/Remove/Set, Qty EMPTY, Reason unset, Cancel/Save F9. View-only. |
| 08 | native-final-08-archive-dialog-dark-1280.png | Archive confirm | 498b3ffe...71bf926 | Archive this item? body kept-records. Cancel focused, Archive NOT clicked. |
| 09 | native-final-09-pde-step1-optin-dark-1280.png | Security > PDE step1 opt-in | 2d406a9d...4192c3 | Enable Fake Shop CHECKED default, Skip+Continue. |
| 10 | native-final-10-pde-step2-decoypin-dark-1280.png | step2 decoy PIN | 13988cc7...6a7c1d | both fields masked dots (dummy 618239), step1 done, Continue enabled. |
| 11 | native-final-11-pde-step3-duresspin-dark-1280.png | step3 duress PIN | 7af69ad2...4149f0 | masked dots (dummy 618240, different), warning shown, Continue enabled. |
| 12 | native-final-12-pde-step4-fakedata-dark-1280.png | step4 fake data | c4211a88...bcbdeb | Fake shop name Sunrise Paints default UNEDITED, Continue enabled. |
| 13 | native-final-13-pde-step5-confirm-dark-1280.png | step5 confirm | a8dbe2f3...3f8cea | Summary masked + Sunrise Paints, What-happens-next, Back + Set-up-fake-shop NOT clicked. |
| 14 | native-final-14-pde-still-disabled-dark-1280.png | Security PDE card | f51e7c4f...2cd5f5 | wizard exited via Backx3+Skip, badge Disabled, Set-up-PDE present. No fake DB provisioned. |

## Guard/cancel verification
- FBill edit: Edit opened real editor, Esc raised Unsaved-Changes guard, Discard returned to detail unchanged (FBL totals intact, no Update clicked). NO SAVE. PASS
- Stock adjust: Cancel clicked, dialog closed, item detail reread 25 pcs Active retail 2450.00. NO SAVE. PASS
- Archive: Cancel clicked, dialog closed, Active badge retained. NO ARCHIVE. PASS
- PDE: Back from confirm to opt-in (3 successful Back clicks after 2 failed attempts, fresh-observed each), Skip=>onCancel. Final card Disabled. onSubmit never invoked. NO ACTIVATION. PASS
- No new FBill created: existing FBL/30-11-2026/101 used. No INV001 touched, no day-close touched, no print/export. PASS

## Tool errors (all recovered, no blind retry)
- First Sales nav click: dispatched_unverified, fresh see showed still-Reports; single retry via element query succeeded.
- type 618239/618240: INTERACTION_FAILED + mutation_dispatched; fresh see/PNG showed dots applied; no retype of same field.
- set-value on secure PIN field: refused invalidInput (secure fields); switched to focus+type.
- 2 Back clicks failed (bridge errors); fresh-observed position each time, retried individually to opt-in.
- shell rm/cp/mv denied by guard: stray files contact.png keep-0001.png metadata.json t.txt remain in evidence dir (first three from initial capture-path probe, t.txt from write probe). Parent cleanup may remove. No old manifests/sources touched.

## Fixture state read (not asserted beyond reads)
- TESE-002 Test Emulsion 4 L: 25 pcs Godown, retail 2450.00, Active. Ledger: 09:54 Adjustment Opening 20, 10:01 Sale INV/001 -1, 13:20 Inward PINV-0001 +5 Test Paints Supplier, 14:20 Return RET/001 +1. Matches baseline.
- FBL/30-11-2026/101: Test Customer A (9000000001), total 2450.00, paid 0, balance due 2450.00.
- Day Close Nov30 closed state not re-entered; PDE Disabled before and after.

## Verdict basis
All assigned criteria have fresh evidence: FBill EDIT PASS, item dialogs PASS, PDE wizard PASS, no-persistence PASS.
