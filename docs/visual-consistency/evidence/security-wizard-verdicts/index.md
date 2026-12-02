# Security wizard fixtures — verdict index (24)

Status: **Designer FINAL review (`ses_dd534ec72ffeGgleTTVgNzB8iT`); all 24 viewed.** Totals: **16 pass, 8 revise, 0 fail**. Capturer: General `ses_dd3649402ffeng03MZj2vClDJi`. Fixtures are DEV-only components in Obscura at `#/__security/first-launch` (not native, no Tauri bridge). Pure widget coverage, not live restore, crypto, first-launch transition or PDE functionality.

Metadata sits outside each JSON. Reasoning text in the JSON is a docs-writer paraphrase of Reviewer findings; no new measurement was made. Baseline 90 (DESIGN).

Counts: 24 scored (not 24 pages). These do NOT change the native 82 (59 pass, 23 revise), the old security-fixture 24 (8 pass, 16 revise; `../evidence/security-fixture-verdicts/`), or the canonical 106.

| # | Screenshot (`runtime-measurements/wizard-step-fixtures/`) | Step | State | Score / verdict | Dimensions | SHA-256 | Verdict JSON |
|---|---|---|---|---|---|---|---|
| 1 | `first-launch--step2-shop--empty--1280-dark.png` | First launch step 2 SHOP | address placeholder (top) | 88 revise | 1280x800 | `5f2be70c10a8c457fbe42f9c78bea8acd46df459b4d72ede8482b4e90d89b24d` | `first-launch--step2-shop--empty--1280-dark.json` |
| 2 | `restore--step1-file--empty--1280-dark.png` | Restore step 1 FILE | empty (top) | 88 revise | 1280x800 | `9873ad42d6995edee0e1ad692d65d4265d4edd6232a1cc955c689ff7b9762f40` | `restore--step1-file--empty--1280-dark.json` |
| 3 | `first-launch--step2-shop--filled--1280-dark.png` | First launch step 2 SHOP | address value '12 Demo Road' (top) | 88 revise | 1280x800 | `63d64ef5d6be057a92aa311093deea60faf5e9cfd11002363c0e3054ac3cdd9b` | `first-launch--step2-shop--filled--1280-dark.json` |
| 4 | `restore--step1-file--filled--1280-dark.png` | Restore step 1 FILE | filled editable path (top) | 88 revise | 1280x800 | `6b0b8c57e5a7413dee40e58eb2277dc2eec72425d64a556868a3493b218685a3` | `restore--step1-file--filled--1280-dark.json` |
| 5 | `first-launch--step2-shop--empty--1280-dark--BOTTOM.png` | First launch step 2 SHOP | address placeholder (bottom, after scroll) | 88 revise | 1280x800 | `ec90b39f1c93eafac8be43a35786dfb13f0085c1435f6af4ac9ae5cc03ad17ea` | `first-launch--step2-shop--empty--1280-dark--BOTTOM.json` |
| 6 | `restore--step1-file--empty--1280-dark--BOTTOM.png` | Restore step 1 FILE | empty (bottom, after scroll) | 88 revise | 1280x800 | `c86c7ea09838c560308d511acb0b5b4cc9603768f81a97e3586ccf56503c4f3e` | `restore--step1-file--empty--1280-dark--BOTTOM.json` |
| 7 | `first-launch--step2-shop--filled--1280-dark--BOTTOM.png` | First launch step 2 SHOP | address value '12 Demo Road' (bottom, after scroll) | 88 revise | 1280x800 | `34752444673a27f14a03fc825de6269a4c02c1492e1053bbd7b9d21425b9b1c7` | `first-launch--step2-shop--filled--1280-dark--BOTTOM.json` |
| 8 | `restore--step1-file--filled--1280-dark--BOTTOM.png` | Restore step 1 FILE | filled editable path (bottom, after scroll) | 88 revise | 1280x800 | `a4c056603ac20496442899b7bdb7b6635bea9fdb4dcc533909fec3791959dcbd` | `restore--step1-file--filled--1280-dark--BOTTOM.json` |
| 9 | `first-launch--step3-pin--empty--1280-dark.png` | First launch step 3 PIN | empty (top) | 90 pass | 1280x800 | `f9695bf41e44a41921e848fe7d5654feefd04cee689ddc86da87c6c660421490` | `first-launch--step3-pin--empty--1280-dark.json` |
| 10 | `first-launch--step3-pin--empty--1280-dark--BOTTOM.png` | First launch step 3 PIN | empty (bottom) | 90 pass | 1280x800 | `4edd7ed383d6d17ec88ea5f2730301dc5f2ce62024e33729c6f6d6cb618a8aca` | `first-launch--step3-pin--empty--1280-dark--BOTTOM.json` |
| 11 | `first-launch--step3-pin--filled--1280-dark.png` | First launch step 3 PIN | filled (top) | 90 pass | 1280x800 | `bbd30018112d78082681b13195560b523d02d925a61f1991e2c7321e7a3ddcd2` | `first-launch--step3-pin--filled--1280-dark.json` |
| 12 | `first-launch--step3-pin--filled--1280-dark--BOTTOM.png` | First launch step 3 PIN | filled (bottom) | 90 pass | 1280x800 | `d89ef6f742fa9242e1ae22009e27091d4e89228a1e40a7b621c09817b21a67cb` | `first-launch--step3-pin--filled--1280-dark--BOTTOM.json` |
| 13 | `first-launch--step4-recovery--empty--1280-dark.png` | First launch step 4 Recovery | empty (top) | 90 pass | 1280x800 | `c0e82faa365507d5868850269520c84fd9f5b59562198ee27adc6892eb8df80e` | `first-launch--step4-recovery--empty--1280-dark.json` |
| 14 | `first-launch--step4-recovery--empty--1280-dark--BOTTOM.png` | First launch step 4 Recovery | empty (bottom) | 90 pass | 1280x800 | `46bef6c4f1dcb69df5452af275d9211bf283187c090760ce2fd581cd1180c4a6` | `first-launch--step4-recovery--empty--1280-dark--BOTTOM.json` |
| 15 | `first-launch--step4-recovery--filled--1280-dark.png` | First launch step 4 Recovery | filled (top) | 90 pass | 1280x800 | `bc46a7469375b8416dcb5bea525de751538aa70b75e6b887e402c99a5b73eddb` | `first-launch--step4-recovery--filled--1280-dark.json` |
| 16 | `first-launch--step4-recovery--filled--1280-dark--BOTTOM.png` | First launch step 4 Recovery | filled (bottom) | 90 pass | 1280x800 | `8d5b99317a91df1011b00353322b9410c5ad9d25dcf619683090022d33cdda51` | `first-launch--step4-recovery--filled--1280-dark--BOTTOM.json` |
| 17 | `first-launch--step5-inventory--1280-dark.png` | First launch step 5 Inventory | top | 90 pass | 1280x800 | `0944d434e57d625257345971e594541c32815bfde6984bcaf8d0a8f52222f9da` | `first-launch--step5-inventory--1280-dark.json` |
| 18 | `first-launch--step5-inventory--1280-dark--BOTTOM.png` | First launch step 5 Inventory | bottom | 90 pass | 1280x800 | `59de09251cffc264340f29d912ca21d23ec8ba4aaf5214db1a63d150b9e5897b` | `first-launch--step5-inventory--1280-dark--BOTTOM.json` |
| 19 | `restore--step2-passphrase--empty--1280-dark.png` | Restore step 2 Passphrase | empty (top) | 90 pass | 1280x800 | `a55ac60d7b067558bd3829341bdb21ab91e24a3596cf0d0b74147d9382a20596` | `restore--step2-passphrase--empty--1280-dark.json` |
| 20 | `restore--step2-passphrase--empty--1280-dark--BOTTOM.png` | Restore step 2 Passphrase | empty (bottom) | 90 pass | 1280x800 | `adf928e2a924fcc2b624f134fd7eec775eb9cf213684b2062cb96fc82fc5034d` | `restore--step2-passphrase--empty--1280-dark--BOTTOM.json` |
| 21 | `restore--step2-passphrase--filled--1280-dark.png` | Restore step 2 Passphrase | filled (top) | 90 pass | 1280x800 | `13a013809fe82639dec90ef4239f5f95e9d40b07e5b6e57a6876e5da8273de2a` | `restore--step2-passphrase--filled--1280-dark.json` |
| 22 | `restore--step2-passphrase--filled--1280-dark--BOTTOM.png` | Restore step 2 Passphrase | filled (bottom) | 90 pass | 1280x800 | `e5bdca641cfb33d2ca8c7ff03c443603b69badefcd483c48908771895d5634ec` | `restore--step2-passphrase--filled--1280-dark--BOTTOM.json` |
| 23 | `restore--step3-confirm--1280-dark.png` | Restore step 3 Confirm | top | 90 pass | 1280x800 | `d6dac5aa839bc60e83c7d21d14242a29aa8e5180cec1ad2ed24c0086f7a5efdb` | `restore--step3-confirm--1280-dark.json` |
| 24 | `restore--step3-confirm--1280-dark--BOTTOM.png` | Restore step 3 Confirm | bottom | 90 pass | 1280x800 | `9a0a8280cb32f9e585ac08e0c700cdcb3124476ba7cbcc194f75355869058541` | `restore--step3-confirm--1280-dark--BOTTOM.json` |

All 1280x800. Each TOP and BOTTOM pair has a different SHA-256 and visible content differs. Bottom captures come after a genuine scroll (143 px fixture banner above a component with 800 px min-height; 943 px DOM height). The banner is not a trapped-content defect.

Not in this index: the single Enter probe (see review) and `capture-run-log.json` / `restore-enter-safety-probe.json`.
