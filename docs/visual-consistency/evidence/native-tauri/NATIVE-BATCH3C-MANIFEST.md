# Native batch 3c manifest (PaintKiDukaan window 10323, foreground-authorized, disposable local DB)

Status: INCOMPLETE for Sale EDIT (not exposed on returned bill; guard reason not observed). DONE for Day Close form/confirm/detail and Sale action-menu states.
Prior batches unchanged: NATIVE-AUDIT-MANIFEST.md (20), NATIVE-BATCH2-MANIFEST.md (33), NATIVE-BATCH3-MANIFEST.md (23), NATIVE-BATCH3B-MANIFEST.md (13).
Window: id 10323, 1280x800, dark theme (System). PIDs: Vite 76282, Tauri 78182 (unchanged; app still alive for parent cleanup).

## Idle lock incident (this pass)
- App showed the Owner PIN lock screen (idle lock). Recovery: the owner PIN from the protected test creds file (mode 600, keys `owner_pin`, `recovery_passphrase`; value not echoed). Field cleared with backspace x12 and verified; typed PIN (6 chars, length checked) and verified 6 dots before Unlock. Unlock succeeded on the first attempt. No lockout test, no brute force, no reset.

## Fixture state (IDs and balances, observed)
- Sale INV/30-11-2026/001: Paid badge, Qty 1, Ret 1, Total ₹0.00, Balance due —, Returns RET/30-11-2026/001 ₹2,450.00.
- Return RET/30-11-2026/001: refund ₹2,450.00 via Dues.
- Formula 9001 "Visual QA formula": price now ₹2,500.00 (after re-entry and blur). Earlier ₹0.00 saved state superseded per Debugger note; not re-tested here.
- Day close 30 Nov 2026: CLOSED 18:21, Matched, Expected ₹0.00, Counted ₹0.00, opening ₹0.00, Bills (1), Returns (1). Created via "Skip backup & close" (all-data test DB; backup gate present and skipped through normal UI option).
- Stock TESE-002: 25 pcs (not changed this pass). Receivable Test Customer A: ₹0.00. Vendor Test Paints Supplier payable: ₹6,000.00 (unchanged).
- No new sale created. No payment. No print. No export.

## Captures (viewed)
| File | Route / state | Viewed finding |
|---|---|---|
| native-batch3c-sale-detail-returned-state-1280-dark.png | INV/30-11-2026/001 detail (heading verified) | Paid, Ret 1, Return items disabled, ⋯ visible. No Edit button in header |
| native-batch3c-sale-actionmenu-1280-dark.png | ⋯ opened (click), ArrowDown pressed | Menu items: Download PDF, Share (highlighted by ArrowDown), Convert to FBill. NOT activated |
| native-batch3c-dayclose-form-1280-dark.png | Close Day (F6, heading "Close Day" verified) | Date Nov 30, 2026; "Backup overdue" notice; Counted 0.00; Cash in/out/opening 0.00; Reconciliation Expected ₹0.00, Counted ₹0.00, Matched; Close Day F9 |
| native-batch3c-dayclose-confirm-gate-1280-dark.png | Close Day F9 | Confirm dialog: Back up & close / Skip backup & close / Cancel; shows Date 30 Nov, Expected ₹0.00, Counted ₹0.00, Matched |
| native-batch3c-dayclose-after-close-1280-dark.png | "Day close · 30 Nov" detail (heading verified) | Closed, Matched; Closed 30 Nov 2026, 18:21; Bills (1) INV/30-11-2026/001 Paid; Returns (1). "Reopen day" present, NOT clicked |

## Blocked / not reached
- Sale EDIT: no Edit control on the returned bill (header shows Print, Return items [disabled], ⋯). Menu has no Edit item. Whether this is a designed guard or missing route was NOT confirmed from source in this pass. Not forced. Status UNVERIFIED for Edit.
- Prepopulated sale edit page: not reached. No new bill created (not needed for the state recorded).
- Day close PAST-date path (DatePicker): not used. Synthetic close for today only.

## Findings
- Idle lock again. Recovery via protected PIN, first attempt success. Lock occurred during an idle gap between frames.
- Confirm dialog offers "Skip backup & close" as a visible normal option; used because the test DB is all-fake and the notice said backup overdue. Backup remains "Never" (Health). Document only.
- Day close detail shows "Matched" for ₹0.00. Valid for zero-cash credit/dues data.
- Day close detail: bills table Total ₹0.00 for the returned bill (consistent with Total after return).

## Remaining (for parent)
- Sale EDIT state: UNVERIFIED (no Edit control on returned bill). Source check of sale edit guard is the owner of the explanation.
- Sale ⋯ menu item actions: NOT tested (intentional; PDF/Share/FBill could export or change state).
- Native geometry/REF-glyph zoom: not run.
- Owner PIN/Security and Reports tabs: already captured earlier; not re-captured.
- Final cleanup: parent to close app explicitly. App left running, PIDs 76282/78182, window 10323.
