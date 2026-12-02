# Capture manifest (Final Verifier adjudication applied)

Status: **PROVISIONAL.** Every PNG in `captures/`, by filename, with SHA-256. Classes are exclusive. Canonical scores come from the Final Verifier adjudication (session `ses_dd7aa20dcffe52SemQxSkZIdpE`) and use the DESIGN.md baseline 90. All are Obscura-engine, first viewport unless noted; not Tauri-WebView evidence; not accepted (no pass verdict exists).

## Counts (computed from disk; recomputed, not assumed)

| Class | Files |
|---|---|
| canonical (verdict JSON in `verdicts/`) | 102 |
| duplicate (invalid as bottom; no canonical verdict) | 1 |
| superseded (invalid originals; replaced by a recapture canonical) | 2 |
| recapture, captured and unscored | 5 (one confirmed blank) |
| captured, unscored (not individually reviewed) | 13 |
| **total PNG** | **123** |

Check: 102 + 1 + 2 + 5 + 13 = 123.

Canonical verdict JSON: **106** = 102 capture verdicts + 4 earlier evidence verdicts (showcase x3, locked x1). Capture verdicts: 92 scored normal originals (62 light + 19 at 375 + 3 at 768 + 8 dark) + 9 scored recaptures + 1 probe (`sales--new--search-result-probe`) = 102.

Normal originals (94): 92 scored + 2 superseded + 0 UNVERIFIED.
Recaptures (15): 9 scored canonical + 1 duplicate + 5 unscored (one blank).

Page-bottom pairs: two real stitched pairs (`reports--sales`; `settings--backup`). `settings--catalog--brands` is NOT a pair (part 2 duplicates part 1).

## 1. Captures in `captures/`

| File | Dimensions | Status | SHA-256 |
|---|---|---|---|
| `barcodes--1280-light.png` | 1280x800 | canonical (score 56, verdict revise, category_match true) | `593ca4430b046fe77ba389ce87f9d655d26dfbd2fa3b7892b2cb6791f6995db0` |
| `customers--detail-1--1280-dark.png` | 1280x800 | canonical (score 80, verdict revise, category_match true) | `6b0f487ce9d681a754a489f04ae29e69fb2fafe54eefe84c9795652051dc5ae3` |
| `customers--detail-1--1280-light.png` | 1280x800 | canonical (score 74, verdict revise, category_match true) | `92ab4eae76ad8f3969bb987f7fda1e01ff1dbf185a42281bc1b513e16a36eee6` |
| `customers--detail-1--375-light.png` | 375x812 | canonical (score 76, verdict revise, category_match true) | `b7cb7d9736644cefbd6049ea3711d89a19b15cf223476461eaae72a0021bab64` |
| `customers--detail-1--button-probe--1280-light.png` | 1280x800 | captured, unscored (not individually reviewed) | `4805661688f36f7b6b610a5993c0e637dc3dcfacb272dfe6824b10e97dce6558` |
| `customers--detail-1-edit-dialog--1280-light.png` | 1280x800 | canonical (score 54, verdict revise, category_match false) | `171f40a393793f7f6f87adf6ede6e3be8f81dcd2204803ec0d5a71a1a91dc6d5` |
| `customers--detail-1-more-actions--1280-light.png` | 1280x800 | canonical (score 74, verdict revise, category_match true) | `4805661688f36f7b6b610a5993c0e637dc3dcfacb272dfe6824b10e97dce6558` |
| `customers--detail-1-payment-dialog--1280-light.png` | 1280x800 | canonical (score 64, verdict revise, category_match false) | `ffd1dda8140349afa49bacb1e8650cb89709e17fcd4f3fbef94c1b3e1142fa01` |
| `customers--list--1280-light.png` | 1280x800 | canonical (score 62, verdict revise, category_match true) | `e2ff50eeddb0b2859fb634a23aa25a68f660e6fb532254a3b23206aebdb277d5` |
| `customers--new-dialog--1280-light.png` | 1280x800 | canonical (score 60, verdict revise, category_match false) | `68358015666c3c2e3787dbb0b1aaaf42afc4f571b0abc88bf8e85cb132749061` |
| `dashboard--business--1280-dark.png` | 1280x800 | canonical (score 78, verdict revise, category_match true) | `25a82fc50b7d1cc42fd0a62641afcb3413ea74b7fca56dc5a9e8b0fc5cea7783` |
| `dashboard--business--1280-light.png` | 1280x800 | canonical (score 78, verdict revise, category_match true) | `c3314d26bbf95025cd3cb89bd901eae561d474581c8484ff4090b7723a817369` |
| `dashboard--business--375-light.png` | 375x812 | canonical (score 66, verdict revise, category_match true) | `d9690f22031e6aa6535c2e90e1a01f7ad26b4c96fe4c80f6cf54e5895f457152` |
| `dashboard--business--768-light.png` | 768x1024 | canonical (score 82, verdict revise, category_match true) | `07aa278e15633a2263196af9370ff35113d7361cb7cd9440e2f1c74367f4d444` |
| `dashboard--stock--1280-light.png` | 1280x800 | canonical (score 74, verdict revise, category_match true) | `30d25c2189798687b8978588bd21aa5250fb346736c8392eebafc602e5a260d2` |
| `day-close--detail-2026-11-27--1280-light.png` | 1280x800 | canonical (score 74, verdict revise, category_match true) | `a97da506b37ea74aa79b2ee846faf86fc5d8c1a2f43876eeffce96fe532e1c3b` |
| `day-close--detail-2026-11-27--375-light.png` | 375x812 | canonical (score 78, verdict revise, category_match true) | `e8345f39eb2b83650340d1178fe3c525963f0a297d55a9ac1a791d4074867a73` |
| `day-close--detail-2026-11-29-open--1280-light.png` | 1280x800 | canonical (score 60, verdict revise, category_match true) | `c72fe95a1e999b4f31d774f2b6ddfbf1206847d07a904f34d12e57a5f8d3542f` |
| `day-close--list--1280-light.png` | 1280x800 | canonical (score 66, verdict revise, category_match true) | `30573e8d8304d3da2bf0cae5ab1e1564b8a98833869da213aa01b9742cc1361e` |
| `day-close--list-probe.png` | 1280x800 | captured, unscored (not individually reviewed) | `30573e8d8304d3da2bf0cae5ab1e1564b8a98833869da213aa01b9742cc1361e` |
| `day-close--list-rows-probe--1280-light.png` | 1280x800 | captured, unscored (not individually reviewed) | `30573e8d8304d3da2bf0cae5ab1e1564b8a98833869da213aa01b9742cc1361e` |
| `day-close--new--1280-light.png` | 1280x800 | canonical (score 78, verdict revise, category_match true) | `ef570c2be9a6792346d217c2d123823e89b73f22b074d72f3155901a4c48b671` |
| `formulas--detail-1--1280-light.png` | 1280x800 | canonical (score 62, verdict revise, category_match true) | `7b2d0ed0567c9f784d3d6c193ecab84bc2ac28381282507f47401bf1b42d4509` |
| `formulas--detail-1--375-light.png` | 375x812 | canonical (score 64, verdict revise, category_match true) | `281e14d75ba169c7cd62f37268ce3447142b54cabca10e8f590c94bd85df17ec` |
| `formulas--list--1280-light.png` | 1280x800 | canonical (score 60, verdict revise, category_match true) | `d5901942ab8d1b95be2d813ef8ece5a4693f10a2ec2a8780191a25dbc64d57b3` |
| `formulas--new--1280-light.png` | 1280x800 | superseded invalid original (wrong route, UNSCORED); replaced by recapture canonical 72 | `d5901942ab8d1b95be2d813ef8ece5a4693f10a2ec2a8780191a25dbc64d57b3` |
| `health--1280-dark.png` | 1280x800 | canonical (score 86, verdict revise, category_match true) | `60c972038450fb8ca05e0e501239e92e0b40851b9568025c37ab88a2033b5b34` |
| `health--1280-light.png` | 1280x800 | canonical (score 82, verdict revise, category_match true) | `d2591401378f55138800daa2ec1e88548c51ccdcbe5c9816afa7cbcf509ae76e` |
| `health--375-light.png` | 375x812 | canonical (score 82, verdict revise, category_match true) | `979a2b771022c3285919b94b4b656f94c9053a7803499ae11998c7dc6065e471` |
| `inward--detail-1--1280-light.png` | 1280x800 | canonical (score 58, verdict revise, category_match true) | `6fa27afbb7b724d8cfa502473df8cc194c656e4dfa3c1a1fced199a21ec740d7` |
| `inward--detail-1--375-light.png` | 375x812 | canonical (score 56, verdict revise, category_match true) | `1056bea77e6a88aaa78f41e4085ad1fb428f1790e613cc0e101acd580a6b1f44` |
| `inward--detail-2--1280-light.png` | 1280x800 | canonical (score 58, verdict revise, category_match true) | `1dec5f60bc73eb5dcef0a8e52c0276a502d1df00e5c911b08601688fad60c13b` |
| `inward--list--1280-light.png` | 1280x800 | canonical (score 60, verdict revise, category_match true) | `e2005d207c4ebc33c8a1922ad37b8b20a24a2f7976f0ad1828c4c0ea909d8278` |
| `inward--new--1280-light.png` | 1280x800 | canonical (score 80, verdict revise, category_match true) | `3b1f0c6bae9bba57cd1d6078ea78b4edeeb73cca54cda4b50bfdd9791e2408e9` |
| `items--detail-1--1280-light.png` | 1280x800 | canonical (score 56, verdict revise, category_match true) | `40cbebbba2d9be422cc48e6716df0ca4a92ff816bbbbf9c3e4039715f685fe77` |
| `items--detail-1--375-light.png` | 375x812 | canonical (score 58, verdict revise, category_match true) | `edb7b985ac487979b70af5e8f3710dd1d21309c80cc2ac75fc93a2745fcd1bd5` |
| `items--edit-1--1280-light.png` | 1280x800 | canonical (score 72, verdict revise, category_match true) | `f7d200376aa1bd5d8904807c182c6cbd4b916cd211a28789eae001ba0d78c01a` |
| `items--list--1280-dark.png` | 1280x800 | canonical (score 80, verdict revise, category_match true) | `fa19bd2a4005633ab2b923cfdd440d621fce4b1a0831a1a6ee6a68386b2b3a6d` |
| `items--list--1280-light.png` | 1280x800 | canonical (score 52, verdict revise, category_match true) | `d479ac3563e4a99f0b391c6be66198d8cd22e47cb74aeec12824a87a16d6c7ab` |
| `items--list--375-light.png` | 375x812 | canonical (score 62, verdict revise, category_match true) | `0eda2a05d2ef0c5c778ef9e536fce39ec79e857edb8a15936c43e027dbbac820` |
| `items--list--768-light.png` | 768x1024 | canonical (score 76, verdict revise, category_match true) | `4f081c90edd67e6b3f11a2c3991ccd2cec9e8ec6ac6556364b54927028da455e` |
| `items--new--1280-light.png` | 1280x800 | canonical (score 74, verdict revise, category_match true) | `1c43e923c4f9108fbd6824288f5e01f2067e929f5154e953db03e0e99f3be978` |
| `items--new-dialog-probe--1280-light.png` | 1280x800 | captured, unscored (not individually reviewed) | `1c43e923c4f9108fbd6824288f5e01f2067e929f5154e953db03e0e99f3be978` |
| `logs--1280-dark.png` | 1280x800 | canonical (score 82, verdict revise, category_match true) | `7b6ac9bb04fb60273fd6727afa0fa953f998d3c9021e74b47101cf28d27dc6e5` |
| `logs--1280-light.png` | 1280x800 | canonical (score 40, verdict fail, category_match true) | `0c9500249523454e65d35330bcaa7db73b28569ccb68ca60d6a2f82cb24e0e64` |
| `logs--375-light.png` | 375x812 | canonical (score 38, verdict fail, category_match true) | `3793c4998261b30a436b56b53e8f810be339ebb5e1aa14d55553d334a9da4117` |
| `not-found--1280-light.png` | 1280x800 | canonical (score 70, verdict revise, category_match true) | `cc731f9b8dd73afe0ddbc9a56ed39c7ae44b23301906366874a088570e4637fe` |
| `not-found--375-light.png` | 375x812 | canonical (score 82, verdict revise, category_match true) | `2337d72583bd74c95eecd14c9ed2cad1a27671ffc452ee0d3bb59d1e93ce9bf6` |
| `recapture--customers--detail-1-more-actions--1280-light.png` | 1280x800 | canonical (score 70, verdict revise, category_match true) | `ed46bf541869bda2bec48f691be1264a59c1662af44a59630d9a544a076f10e2` |
| `recapture--formulas--new--1280-light.png` | 1280x800 | canonical (score 72, verdict revise, category_match true) | `dec18c3a5f04d6fa99a339e8a0981faf3c51452a4dd69c527227277662145f58` |
| `recapture--locked-after-supported-lock--1280-light.png` | 1280x800 | canonical (score 70, verdict revise, category_match true) | `6e128aacb4893451d098897e117996e5e033c625132e19de812636eda621c96f` |
| `recapture--logs--1280-light--part-1-of-1.png` | 1280x800 | unscored: CONFIRMED blank; SHA-256 equals blank vendors--detail-1-edit-dialog original | `4cae832e84ff96ce04f885ab23d23b6ccb822b8265132001849e0a0681a58190` |
| `recapture--reports--sales--1280-light--part-1-of-2.png` | 1280x800 | unscored: top viewport; visually identical to reports--sales (bytes differ; not pixel-compared) | `db3169de170afbc68f2cf4965d04664b79fc077d6d6aa70bd3fb3b473177682a` |
| `recapture--reports--sales--1280-light--part-2-of-2.png` | 1280x800 | canonical (score 66, verdict revise, category_match true) | `53dd133fa1401facd43e676e7354b52966a621bc314f3742dbb69126809abe64` |
| `recapture--sales--detail-1-actions-menu--1280-light.png` | 1280x800 | canonical (score 68, verdict revise, category_match true) | `9b05250797e5ee94adeee89759724dcac2f794d6de1ced8f341ad7d82acbed95` |
| `recapture--sales--new--cart-line--1280-light.png` | 1280x800 | unscored: duplicate state (search results open, cart empty); name misleading | `807580e3025544a7dbceef00b464199391447eabccbc1a72d3dfb73f4c8d8228` |
| `recapture--sales--new--more-menu-probe--1280-light.png` | 1280x800 | unscored: probe failed (empty New Bill; no menu open) | `4bd540ca9af76a8774bff2e2408185cada52a63b76fbb63520630d011b92f8ab` |
| `recapture--settings--backup--1280-light--part-1-of-2.png` | 1280x800 | unscored: top viewport; visually identical to settings--backup (bytes differ; not pixel-compared) | `5226b6e3563ee1c1f9246f045004576c59585257d701db4b68febc1cfddcc711` |
| `recapture--settings--backup--1280-light--part-2-of-2.png` | 1280x800 | canonical 84 revise (Final Verifier); genuine page-bottom pair with part-1 | `9b8cb4423b6bd02ca8a1927501e7e4b2fce981c19d107ba65a42232ff6d72b14` |
| `recapture--settings--catalog--brands--1280-light--part-1-of-2.png` | 1280x800 | canonical 72 revise (Final Verifier); top viewport; byte-identical to part-2-of-2 | `5585d903fa9c331f1ad14e3fe33433ffea13248396b26b6830163900f35c7f70` |
| `recapture--settings--catalog--brands--1280-light--part-2-of-2.png` | 1280x800 | DUPLICATE, INVALID AS BOTTOM: byte-identical to part-1-of-2 (top viewport). Historical 64 removed from canonical; pointer: canonical 72 on part-1-of-2. Not page-bottom coverage. | `5585d903fa9c331f1ad14e3fe33433ffea13248396b26b6830163900f35c7f70` |
| `recapture--unlocked-after-pin--customers--1280-light.png` | 1280x800 | canonical 84 revise (Final Verifier); count-vs-empty-row gap attributed to Obscura render, no app penalty | `78a4fb3b84cfa181a58caf1a57c042f41bf75f52745b62c85954d450b758fc97` |
| `recapture--vendors--detail-1-edit-dialog--1280-light.png` | 1280x800 | canonical (score 60, verdict revise, category_match true) | `a3d572e20f0df44719ad5388ac0385bc3450762fee73c8b93cae04f5b4ecda68` |
| `redirect-pos-inward--1280-light.png` | 1280x800 | captured, unscored (not individually reviewed) | `e2005d207c4ebc33c8a1922ad37b8b20a24a2f7976f0ad1828c4c0ea909d8278` |
| `redirect-sales-report--1280-light.png` | 1280x800 | captured, unscored (not individually reviewed) | `98dd3e67d32cc80d4625b0e46a23105beb3975fa7004b3aac9881a4534206e74` |
| `redirect-settings-currency--1280-light.png` | 1280x800 | captured, unscored (not individually reviewed) | `a73630ddd8e0285a92eaecd2bf52de77f89619af49def1ad591fac9daed0567f` |
| `reports--customers--1280-light.png` | 1280x800 | canonical (score 70, verdict revise, category_match true) | `e5329973a4738831c592fffa54e7d0542277b6fcaf7c8e31f4aefcaf0d819d68` |
| `reports--customers--375-light.png` | 375x812 | canonical (score 68, verdict revise, category_match true) | `97e8f1b8cc99d4f8615c9cb1553c5ddf7c52a108565d8515fde834c4580dbcf8` |
| `reports--inventory--1280-light.png` | 1280x800 | canonical (score 52, verdict revise, category_match true) | `f6cd01f8ef3261fbc9e5e161fce837ada8e7191cb29f0692ab310c76cdf07e17` |
| `reports--sales--1280-dark.png` | 1280x800 | canonical (score 80, verdict revise, category_match true) | `0ccdc66892c788c5d120100e380366e0583b6b96a5746e343350508800642820` |
| `reports--sales--1280-light.png` | 1280x800 | canonical (score 70, verdict revise, category_match true) | `98dd3e67d32cc80d4625b0e46a23105beb3975fa7004b3aac9881a4534206e74` |
| `reports--sales--375-light.png` | 375x812 | canonical (score 68, verdict revise, category_match true) | `4ae0d750d3cc340abced11639624cb3091ca76d79dccce67faee689e19de1bfb` |
| `returns--detail-1--1280-light.png` | 1280x800 | canonical (score 56, verdict revise, category_match true) | `ed467b4d49cb0148035304a13af866840ff7f57b9d31891a05a715dc419c0230` |
| `returns--list--1280-light.png` | 1280x800 | canonical (score 60, verdict revise, category_match true) | `80262d76bf7641a6fa174ffef32e38a4bcca8ab00da7429228c1ed9cbe1e1842` |
| `returns--list--375-light.png` | 375x812 | canonical (score 80, verdict revise, category_match true) | `9377a02a354834b95ca94287b90b8250cbc32b831bd90458c846d86509bc08de` |
| `returns--new--1280-light.png` | 1280x800 | canonical (score 56, verdict revise, category_match true) | `d39f0509539430d1da079655a38eda8b3321e696f3ddfca5a57a47bbd10c2f7e` |
| `sales--detail-1--1280-dark.png` | 1280x800 | canonical (score 56, verdict revise, category_match true) | `5202f0bb68deb25d57a034f57cc5a9b6384aae6376f32d2557a84db8fa0ca446` |
| `sales--detail-1--1280-light.png` | 1280x800 | canonical 60 revise (Final Verifier, visual only); historical 58 and proposal 74 superseded | `398224afc7f5b61614e78580e054c9db22aca562130fb7bb47d2fef35e2300d2` |
| `sales--detail-1--375-light.png` | 375x812 | canonical (score 62, verdict revise, category_match true) | `27710fbde0881dfbabccc0ddc06f5bb9dc461246c555979111a0b7f6ecd432be` |
| `sales--detail-1-actions--1280-light.png` | 1280x800 | canonical (score 58, verdict revise, category_match true) | `b1d33fe979e7eda49eb06e58be91b739f470d0af8ab4553f7aa62fdba9011717` |
| `sales--detail-2--1280-light.png` | 1280x800 | canonical (score 60, verdict revise, category_match true) | `7c2ed7227a3937c1ac1c6822ac881dfb7a2219fd8a347c01a8fa0ef607b382b3` |
| `sales--edit-1--1280-light.png` | 1280x800 | canonical (score 50, verdict revise, category_match true) | `423868f06879f178d024ee20e4fa45c375880a12ec77577778d164cd03c197d9` |
| `sales--edit-2-past--1280-light.png` | 1280x800 | canonical (score 50, verdict revise, category_match true) | `1f1bfaa271b4ebe07cce0fd024c261ad43ca8d362786fa4476dd03678693480e` |
| `sales--list--1280-light.png` | 1280x800 | canonical (score 55, verdict revise, category_match true) | `9f42dfefa312f63a2a18db8a72c4c75f79d79837434f82344e9e883d7f95fe18` |
| `sales--list--375-light.png` | 375x812 | canonical (score 56, verdict revise, category_match true) | `fdc81b89e96829a64b2b4be2e33c1e197cecb66ee5e75a4955e41847fa46b216` |
| `sales--list--768-light.png` | 768x1024 | canonical (score 72, verdict revise, category_match true) | `4aa705bfadcc0fba71035f9f671769f5204368dadf6bf7fa95ca90255c93df3e` |
| `sales--list--kind-bill--1280-light.png` | 1280x800 | canonical (score 55, verdict revise, category_match true) | `ceee65d7a3707dfe750142026b423552e9b3e280cd75531382b4db23814e2ac0` |
| `sales--list--kind-fbill--1280-light.png` | 1280x800 | canonical (score 50, verdict revise, category_match true) | `cea0951ebeabda31bcd8e98f5a558503398ffa19d024a668549f27a5c44ed194` |
| `sales--list--kind-probe--1280-light.png` | 1280x800 | captured, unscored (not individually reviewed) | `9f42dfefa312f63a2a18db8a72c4c75f79d79837434f82344e9e883d7f95fe18` |
| `sales--list--kind-quotation--1280-light.png` | 1280x800 | canonical (score 50, verdict revise, category_match true) | `5cea220412ac8e29bfc11fdd200438e930b45d204b343ae91a8bf435058c548b` |
| `sales--list--kind-unpaid--1280-light.png` | 1280x800 | canonical (score 50, verdict revise, category_match true) | `05691cc60ab2de0510d7611268946a550767e1e7eb03addee320b4e7235d9edd` |
| `sales--list-rowprobe--1280-light.png` | 1280x800 | captured, unscored (not individually reviewed) | `9f42dfefa312f63a2a18db8a72c4c75f79d79837434f82344e9e883d7f95fe18` |
| `sales--new--1280-light.png` | 1280x800 | canonical (score 80, verdict revise, category_match true) | `35de87f8374fb888af3b873dc6cb11e76309221be77460109eb075586184082a` |
| `sales--new--375-light.png` | 375x812 | canonical (score 72, verdict revise, category_match true) | `0c6d5d061dfbfb05f9a36e7662f6b914de581bc84082412cd1497d36de70a7e3` |
| `sales--new--cart-line-probe--1280-light.png` | 1280x800 | captured, unscored (not individually reviewed) | `555d7e37305421187e47b63011c4497236618bc3edbbbb10d25e15c94c2f71ff` |
| `sales--new--held-probe--1280-light.png` | 1280x800 | captured, unscored (not individually reviewed) | `bc622640b8060d8bb8bab58f59b84501fce673c82c509caaf597b09dfd3fb4ed` |
| `sales--new--search-result-probe--1280-light.png` | 1280x800 | canonical (score 82, verdict revise, category_match true) | `932f51fa8d528abe13a922717d3e9260d076069d5d1ca5c7c6ee5db2d99a85e3` |
| `settings--backup--1280-light.png` | 1280x800 | canonical (score 74, verdict revise, category_match true) | `59fbf4d97c7a9fa12170746a77891935d517242246dd0c7ff09410f7a2ddc5b8` |
| `settings--catalog--brands--1280-light.png` | 1280x800 | canonical (score 60, verdict revise, category_match true) | `810a9f518f9d9083825ad6fcd6f6138adbe1a02d263f8bed88059d8ad648874e` |
| `settings--catalog--categories--1280-light.png` | 1280x800 | canonical (score 62, verdict revise, category_match true) | `3d3e5acb8f4e9929d7b001dfa4029dee17901ad58977d4ecdb0c129467dd0745` |
| `settings--catalog--customer-types--1280-light.png` | 1280x800 | canonical (score 64, verdict revise, category_match true) | `0192c8b173b3e3882dfd2403be22f5c97cfbb370692cc31f8865d1b137b09461` |
| `settings--catalog--locations--1280-light.png` | 1280x800 | canonical (score 66, verdict revise, category_match true) | `f667208c9c9f9ac0d5f8db7cc606d7a1c7f2dab24bd3c9e5f67e8272724bb970` |
| `settings--catalog--units--1280-light.png` | 1280x800 | canonical (score 64, verdict revise, category_match true) | `decc57b94d73b373f2ed4aec2bce9a2662f5ab14ffc003bf8e1b776d6ffaf8d2` |
| `settings--devices--1280-light.png` | 1280x800 | canonical (score 58, verdict revise, category_match true) | `3838a333c6149020c40992807c2ee4c953e5d0e053a44f242a3459812447694a` |
| `settings--owner-security--1280-light.png` | 1280x800 | canonical (score 72, verdict revise, category_match true) | `bcc0d0615445301640ca6fff76561e67e3b6b227f6b0ddd8770bd9accf4344b4` |
| `settings--printers--1280-light.png` | 1280x800 | canonical (score 70, verdict revise, category_match true) | `bebf87a9665b5cd94d29c0f696fc56115c7407cb2eafe485f6a957cbff1bd7c5` |
| `settings--scanner--1280-light.png` | 1280x800 | canonical (score 70, verdict revise, category_match true) | `36806642603bc4e29d35aab0aa0e7e8e74f145ee83ad016a63aa76efc0e2e72f` |
| `settings--security--1280-light.png` | 1280x800 | canonical (score 66, verdict revise, category_match true) | `3e0a95ceac4f26b66fbf275c0ecd6b57e468f555b1d619bf9443c34e1bfed032` |
| `settings--shop-info--1280-light.png` | 1280x800 | canonical (score 72, verdict revise, category_match true) | `a73630ddd8e0285a92eaecd2bf52de77f89619af49def1ad591fac9daed0567f` |
| `settings--shop-info--375-light.png` | 375x812 | canonical (score 84, verdict revise, category_match true) | `d29862c45862a97d9c99313934487c2aeae3827273b1fec0ba5020108936f11d` |
| `settings--theme--1280-dark.png` | 1280x800 | canonical (score 86, verdict revise, category_match true) | `66337eababe7945855583941ad04f3171db0a961ed1c2937b3280f5570490c24` |
| `settings--theme--1280-light.png` | 1280x800 | canonical (score 76, verdict revise, category_match true) | `300c89b38d184dfe33e7be19c4e5e5e612b4c6fed6f8ea519e34350921865af9` |
| `settings--theme--375-light.png` | 375x812 | canonical (score 84, verdict revise, category_match true) | `2808b5650a05512ddbdfd4f8421f2fc85b440ca9acecb7eb9ab76ebf1c13e272` |
| `settings--updates--1280-light.png` | 1280x800 | canonical (score 76, verdict revise, category_match true) | `0b6a7992adf6b0577da8bfdb53f346548385bc8fdb4e29b455865658639d980b` |
| `settings--users--1280-light.png` | 1280x800 | canonical (score 56, verdict revise, category_match true) | `ca57e1988c6240ec98e5cf12627f86a03381fedeebd5513eef6c4431f30e0684` |
| `unlock-probe--1280-light.png` | 1280x800 | captured, unscored (not individually reviewed) | `89e1acd689cd55e3bee25b9b87482feb0fcbd74ab04c52a5ea427522d48dc195` |
| `vendors--detail-1--1280-light.png` | 1280x800 | canonical (score 66, verdict revise, category_match true) | `0b818643791f9a457bcd2ce7bb2bf865e19dcba496d62c02057caf8141e47c41` |
| `vendors--detail-1--button-probe--1280-light.png` | 1280x800 | captured, unscored (not individually reviewed) | `39fc460505fa83d59aec03d65beb40b3836b47f08c551437db6dfb1ff522e03f` |
| `vendors--detail-1-edit-dialog--1280-light.png` | 1280x800 | superseded invalid original (blank, UNSCORED); replaced by recapture canonical 60 | `4cae832e84ff96ce04f885ab23d23b6ccb822b8265132001849e0a0681a58190` |
| `vendors--detail-1-payment-dialog--1280-light.png` | 1280x800 | canonical (score 56, verdict revise, category_match false) | `7586540ef142f455753988f3b626ca76b5164a852629f5342f5d761c328c1444` |
| `vendors--list--1280-light.png` | 1280x800 | canonical (score 60, verdict revise, category_match true) | `cab2cec25b1fc14daba725d5280899da8b0fbaa520ec50727ed8f4fa1ddbcc9e` |
| `vendors--list--375-light.png` | 375x812 | canonical (score 62, verdict revise, category_match true) | `91a74452cb643c3043b62c1af5102fab7def61487c69b5b4f5afdaaf474e4e36` |
| `vendors--new-dialog--1280-light.png` | 1280x800 | canonical (score 56, verdict revise, category_match false) | `339be98d67e698fd64161f372fd6ae6b8c4d7a6042ad041352a42696b0be01b2` |

## 2. Earlier provisional captures in `evidence/` (outside `captures/`)

| File | Status |
|---|---|
| `showcase-probe.png` | canonical (score 74, revise) |
| `showcase-1280-dark.png` | canonical (score 72, revise) |
| `showcase-375.png` | canonical (score 76, revise) |
| `locked-1280.png` | canonical (score 70, revise) |

## 3. History

Superseded, proposed and withdrawn values are in `scoring-corrections.md`. Images are kept.

## 5. Runtime and fixture artifacts (separate from the 123 canonical captures)

These are not part of `captures/` and are not counted in the 123. Enumerated counts: 15 runtime PNG in `runtime-measurements/captures/`; 41 fixture PNG in `runtime-measurements/security-fixtures/`; 1 control PNG in `runtime-measurements/control/`. Full inventory: `runtime-measurements/README.md` and `runtime-measurements/security-fixtures/MANIFEST.md`. They carry no verdict JSON in `verdicts/`. Designer security fixture verdicts (24, normalized to canonical baseline 90) are a separate set in `evidence/security-fixture-verdicts/` (8 pass, 16 revise) and are not counted in the 106 canonical.
