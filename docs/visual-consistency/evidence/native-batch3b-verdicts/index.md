# Native batch 3B — eligible and excluded index

Status: **Designer review of batch 3B (13 PNG).** Reviewer: Designer `ses_dd534ec72ffeGgleTTVgNzB8iT` (user-supplied provenance). Raw export not copied (sensitive history); sanitized JSON and metadata are the record.

## Counts (computed from this index and the 11 JSON files)

| Class | Count |
|---|---|
| PNG on disk (`native-batch3b-*.png`) | 13 |
| Eligible (scored) | **11** |
| Excluded (same functional state / menu not open) | 2 |
| Eligible verdicts: pass / revise / fail | **11 / 0 / 0** |

Batch 3B PNG are 1280x800. Batch 3B has no under-90 items, so no action plan is required; functional follow-ups are in the review.

| # | Screenshot (native-tauri) | Class | Actual route / state | Theme | Dimensions (PNG header) | SHA-256 | Verdict JSON | Reason |
|---|---|---|---|---|---|---|---|---|
| 1 | `native-batch3b-returns-new-f6-1280-dark.png` | ELIGIBLE: 90 pass | Visual pass | dark | 1280x800 | `8e698f65cfef5fe01519474661df3478ddb89ad4245e443090d6ebf00f9ffdfd` | `native-batch3b-returns-new-f6-1280-dark.json` | New return: bill picker open; Save initially disabled; red page accent intentional. |
| 2 | `native-batch3b-returns-bill-selected-1280-dark.png` | ELIGIBLE: 90 pass | Visual pass | dark | 1280x800 | `b7fb3df670f1a74cd42b517aee00c8fe74931fc6ada05ba72a2c967c1a448a15` | `native-batch3b-returns-bill-selected-1280-dark.json` | Bill selected; qty 0; Save disabled and refund ₹0.00 are a valid state. |
| 3 | `native-batch3b-barcode-label-configurator-preview-1280-dark.png` | ELIGIBLE: 90 pass | Visual pass | dark | 1280x800 | `1d8871aa823799ed0c6f9d939b90190c29512e4ebc617e64978b836174677407` | `native-batch3b-barcode-label-configurator-preview-1280-dark.json` | Configurator preview readable; no physical print. Label code near bottom edge not measured; not deducted. |
| 4 | `native-batch3b-return-saved-detail-1280-dark.png` | ELIGIBLE: 90 pass | Visual pass | dark | 1280x800 | `4da10857af22e7fe12b092e8223bec328d369ab9e06f3951fd5eb7faabb296bf` | `native-batch3b-return-saved-detail-1280-dark.json` | RET/30-11-2026/001 detail: Dues ₹2,450.00; zero-balance dash is legitimate. |
| 5 | `native-batch3b-formula-detail-saved-1280-dark.png` | ELIGIBLE: 90 pass | Visual pass | dark | 1280x800 | `b68f0e21ac4cdb9b17b9d5f1f468061ea7c89bbce80d91cef317ded8ce392543` | `native-batch3b-formula-detail-saved-1280-dark.json` | Formula 9001 Active, zero sales. Saved price ₹0.00 is data finding F-B1, unscored here. |
| 6 | `native-batch3b-barcode-search-1280-dark.png` | ELIGIBLE: 90 pass | Visual pass | dark | 1280x800 | `8978f4a1bf478f7a60fcce265124bf1c2751ebb29eaec5662efa129c54ecb753` | `native-batch3b-barcode-search-1280-dark.json` | Search suggestion readable; normal overlay over Copies label. |
| 7 | `native-batch3b-returns-qty-dues-1280-dark.png` | ELIGIBLE: 90 pass | Visual pass | dark | 1280x800 | `7063d0e2fd303b672ff6fc638f64065aed8b97f70c474f021f0961e743af8988` | `native-batch3b-returns-qty-dues-1280-dark.json` | Qty 1, Dues ₹2,450.00, tenders match, Save enabled; two-line item-name wrap legitimate. |
| 8 | `native-batch3b-sale-detail-after-return-1280-dark.png` | ELIGIBLE: 90 pass | Visual pass | dark | 1280x800 | `e489e97ef8c63e3b10d6957a80064f9313b92426226935ec5e312afed2876dd8` | `native-batch3b-sale-detail-after-return-1280-dark.json` | Paid INV001: subtotal ₹2,450.00, return ₹2,450.00, effective total ₹0.00, balance —. Legitimate financial state, not a money bug. |
| 9 | `native-batch3b-formula-edit-price-check-1280-dark.png` | ELIGIBLE: 90 pass | Visual pass | dark | 1280x800 | `4ab1270a2688cd8f985a50e5db9d533fca39e3fa6709dbd039d7a624aff7aa07` | `native-batch3b-formula-edit-price-check-1280-dark.json` | Edit 9001 modal: price field 0.00; field and required-marker hierarchy coherent. Price value unscored. |
| 10 | `native-batch3b-formula-filled-1280-dark.png` | ELIGIBLE: 90 pass | Visual pass | dark | 1280x800 | `a0bd254612e83fecae5478447372c9d18e8457fb6d495ea2570d2b2bf9f23598` | `native-batch3b-formula-filled-1280-dark.json` | New formula filled with price 2500.00; caret not verified; no deduction. Visual pass only (F-B1 not scored). |
| 11 | `native-batch3b-barcode-item-preview-1280-dark.png` | ELIGIBLE: 90 pass | Visual pass | dark | 1280x800 | `a885b7775de530776576d448623563bbdd20a3c24369a828b2f1f60e4598d15d` | `native-batch3b-barcode-item-preview-1280-dark.json` | Item TESE-002 selected; Batch 0; no labels committed or printed. |
| 12 | `native-batch3b-sale-menu-open-1280-dark.png` | EXCLUDED: wrong target / redundant state | not scored | dark | 1280x800 | `2e96b3789335b449ad1a5ffcedc342812211fc6b69ac4c1bbfeeb089f85a7a44` | not scored | SaleDetail with ⋯ focused; menu NOT open (same functional state as sale-menu-space) |
| 13 | `native-batch3b-sale-menu-space-1280-dark.png` | EXCLUDED: wrong target / redundant state | not scored | dark | 1280x800 | `12e03101d1f31bf7b000e317c767ad4b7722435645da66a859c5626fdace5045` | not scored | SaleDetail with ⋯ focused after Space; menu NOT open (same functional state) |

No byte-identical pair is claimed for the two excluded sale-menu captures.
