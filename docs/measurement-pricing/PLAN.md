# Measurement-based pricing and customer rate memory — technical plan

**Status: technical plan APPROVED WITH CONDITIONS by the Critic. The feature is NOT implemented — only P1 (exact math) is. Not released. Not production-approved.**

- **Requirements of record:** [`REQUIREMENTS.md`](REQUIREMENTS.md) — business requirements R1–R36, owner-confirmed ("yup correct", 2026-12-01). This plan implements those requirements; it does not restate or alter them.
- **Provenance:** Architect `ses_dd25fe7f2ffep6fQTfaTHFao69` produced the design; Critic `ses_dd2532a32ffesxT62s3ZIAAU03` **approved the final revision after clearing 11 blockers**, subject to the **six implementation conditions** in §10.
- **P1 (exact math) is IMPLEMENTED. The feature is not.** The pure-math module `src-tauri/src/units/` (`mod.rs`, `rat.rs`, 775 lines) is implemented and registered at `src-tauri/src/lib.rs:13`. It carries **no database, command or UI surface**. Writer-reported checks (Backend P1 `ses_dd224e5c5ffe8o7qj6NnvwIa9s`, terminal): **23 new tests**; **26 focused tests pass** (the focused run also includes 3 pre-existing tests); **413 library tests pass**; **clippy clean across all targets**; **no DB, UI or dependency change**. An **independent Adversary math probe** (`ses_dd1e328a9ffeDmNOV1TsxVQYp7`, terminal) returned **NO_DEFECTS_REPRODUCED**: **35 Rust tests plus Python `Fraction` oracles over many millions of cases, 0 mismatches**, and no `panic`/`unsafe`/`f64` in production paths. **These results cover P1 math only.** They are **not** a project-wide green claim: **no current integrated broad check exists** because other writers are active, and the 595/70 frontend baseline stays historical (§9.2).
- Every table, column, command, file path and phase below is a *plan*, not a description of the tree.
- **DB activation is BLOCKED.** See §10 condition C3 and §9.
- This plan confers no implementation approval, no release approval and no production approval.

Path proposals are marked as such. The only paths that already exist are cited as existing.

---

## 1. Confirmed business requirements (R1–R36, unchanged)

This plan satisfies the requirements as written in [`REQUIREMENTS.md`](REQUIREMENTS.md). It does not modify them. The binding decisions below are how the plan satisfies each one.

### 1.1 Units and the sale line

- **The sale unit is the bill rate basis.** An item's sale unit decides what its price is expressed per: `pcs` → per piece, `sqft` → per square foot. Ordinary items keep a unit chosen per item. A gate uses `Stock = PCS`, `Sell = SQFT`.
- **Compatible entry units preserve the basis.** A dimension may be entered in a unit compatible with the item's family (inches and feet for a length; square units for an area) and is converted into the item's basis for pricing. Entry units never silently change what the price is quoted per.
- **Dimensions and default area come from the item; the actual bill may override.** The item master carries default dimensions / default area. A bill may use a different actual measurement (R10) or a directly entered area (R11), or derive area from dimensions (R12).
- **Area is length × width × pieces.** Area for a line is `L × W × pieces`. **There is no direct length→area factor** (R14): area comes from two dimensions or from a direct entry, never from one dimension and an assumed other.

### 1.2 Rate vs total

- **Last edit controls.** Whichever of rate or total the cashier edited last is authoritative; the other is derived (R2).
- **Total is paise-authoritative and exact.** An entered total is preserved exactly (R3) and is never repriced from a display-rounded rate.
- **A derived fractional-paise rate is remembered as a rate**, not as a whole total (R7). The remembered value is the effective rate for the area, e.g. ₹10.50/sqft — never ₹1050 and never ₹2100.

### 1.3 Numeric goldens (binding)

| Case | Pieces | Area | Agreed total | Effective rate |
|---|---|---|---|---|
| A | 1 | 100 sqft | ₹1000 | ₹10.00/sqft |
| B | 1 | 100 sqft | ₹1050 | ₹10.50/sqft |
| C | 2 | 200 sqft | ₹2100 | ₹10.50/sqft |

A and B are the same area at different agreed totals; B and C are the same rate at different quantities. The rate is a property of the area.

### 1.4 Negotiation, discounts and the floor

- **The cashier negotiates.** No new discount UI is introduced. The existing discount mechanism carries the negotiated value; this feature does not add a discount system.
- **The item floor is optional** (R27) and set per item.
- **A fresh owner approval is required only below the floor** (R28), and the check fires whether the rate or the total was entered (R29).
- The floor check is computed on the **net amount after discount**, so a discount cannot be used to cross the floor.

### 1.5 Remembered rate

- **Key:** named customer + same item variant (shade/size kept separate). The **latest successful FINAL sale** wins, ordered by actual commit sequence with the line id as the tie-break. Ordering is **not** by business date — a backdated bill does not become "latest" (R24).
- **Walk-in (no customer): no history read, no history written** (R21).
- **Quote, FBill, draft and failed lines write nothing** (R22). Only a committed final sale writes memory.
- **Historical bills are never repriced** (R26). A refund does **not** renegotiate the agreed rate: the remembered rate is retained. (Proposed minimal policy, consistent with "latest final sale".) Returns are accounted separately in analytics.

### 1.6 Roles and reporting

- **Owner:** shop-wide aggregate reports.
- **Cashier:** **any** individual customer's history and remembered rates (R35) — not only a customer they served.
- **Stocker:** no financial reporting.

### 1.7 Explicitly excluded

No cutting / offcuts / cutting-off / nesting. No CRM, campaigns or marketing automation. No liquid dispensing workflow.

---

## 2. Units source contract

### 2.1 `sale_units` becomes the sole authority for new measurement metadata

`sale_units` is the live unit table (`src-tauri/src/db/schema_final.sql:1050-1058`); items resolve `sell_unit_id` against it (`src-tauri/src/db/schema_final.sql:1117-1123`). New measurement metadata extends this table. Legacy `units` is untouched.

New columns on `sale_units` (**proposed**, P2):

| Column | Type | Meaning |
|---|---|---|
| `dimension` | TEXT | family: `count`, `length`, `area`, `volume`, `mass` |
| `factor_num` | INTEGER | numerator of the factor to the family's SI base unit |
| `factor_den` | INTEGER | denominator of the factor to the family's SI base unit |

`factor_num`/`factor_den` express the unit's size **relative to its own family's SI base** (pcs→1, m→1, m²→1, L→1, kg→1). They are **not** a general conversion engine between arbitrary units.

### 2.2 Precision: widen the existing validator, do not overload it

`quantity_precision` already exists and drives quantity entry decimals (`src-tauri/src/commands/sale_purchase_units.rs:119-123` rejects anything other than `0 | 3`). The plan **widens the accepted range to a bounded `0..=9`** and keeps the column meaning what it says today: **display/entry decimals for that unit**. It is **not** a conversion factor and must not be reused as one. Entry precision and display precision are separate concerns from `factor_num`/`factor_den`.

The frontend unit editor currently offers a Whole/Decimal radio (`src/shell/routes/settings/CatalogSettings.tsx:395`, `:499`); it must be widened to the new bounded range.

### 2.3 Legacy tables

- **`units` is LIVE and WRITABLE and stays that way.** It is created in the schema (`src-tauri/src/db/schema_final.sql:154-164`), asserted present by the migration test (`src-tauri/src/db/migrations.rs:65`), and still has registered Stocker-ACL'd commands `list_units`/`create_unit`/`update_unit`/`deactivate_unit` (`src-tauri/src/commands/units.rs`, registered at `src-tauri/src/lib.rs:471-474`). **The measurement work does not use it and does not modify it.**
- **`unit_conversions` is NOT LIVE.** `src-tauri/src/db/schema_final.sql` creates it (`:176`), seeds factors including `sqft`↔`sqm` (`:908-945`), then **drops it in the same file** at `:1253` (`-- N16. Drop unit_conversions table (no longer needed with 3 fixed units)`). It exists in no shipped database. **Do not revive those legacy factors.**

### 2.4 Seed values (exact, binding)

Seeded against the family's SI base:

| Unit code | Dimension | factor_num | factor_den |
|---|---|---|---|
| `in` | length | 127 | 5000 |
| `ft` | length | 381 | 1250 |
| `m` | length | 1 | 1 |
| `sqft` | area | 145161 | 1562500 |
| `sqm` | area | 1 | 1 |
| `L` | volume | 1 | 1 |
| `ml` | volume | 1 | 1000 |
| `kg` | mass | 1 | 1 |
| `g` | mass | 1 | 1000 |
| `pcs` | count | 1 | 1 |

Verified exact: `127/5000 m = 0.0254 m` (1 inch); `381/1250 m = 0.3048 m` (1 foot); `12 in = 1 ft`; `145161/1562500 m² = 0.09290304 m²` (1 sqft) exactly, and `1 sqft = 1 ft²` under these factors.

### 2.5 No new dependency

`rust_decimal` is **not** a direct dependency of this crate (`src-tauri/Cargo.toml` does not list it); it appears in `Cargo.lock` only transitively, via `byte-unit` under `tauri-plugin-log`. **No direct edge to it is introduced, and it is not used.** The rational arithmetic is a small standard-library module at `src-tauri/src/units/rat.rs` with no third-party dependency. Its module doc states the constraint this plan requires: *"Pure math only: no database, no commands, no UI formatting, no dependencies beyond the standard library."*

**The §2.4 factors are a design contract, not an available API.** The three conversion constants that appear in `rat.rs` — `INCH_M = (127, 5000)`, `FOOT_M = (381, 1250)`, `SQFT_M2 = (145161, 1562500)` — live **only inside the `#[cfg(test)]` test module**. They are **not** exported, not production-visible, and are **not** a conversion facility. They match the §2.4 seed table, which is the point: they pin the contract the numbers in this plan assert. Turning them into a **production conversion mapping** (unit → family base, and a measured value → the item's billing basis) is **P2 work** and is not available today. This plan exposes no production constant and changes no Rust.

---

## 3. Exact math

### 3.1 The `Rat` type

- Representation: `num: i128`, `den: i128`, with `den > 0`, the fraction **reduced by GCD**, and the **sign carried on `num`**.
- **Reduced-result bound: `|num| <= 1e15` and `den <= 1e15`.** Both are checked on the *reduced* result. A result that exceeds either bound is **rejected** with a validation error — it is not silently clamped, rounded, or allowed to wrap. There is **no assumed headroom** beyond the stated cap; a document claiming "worst case 1e26" is wrong and must not be used to justify a wider bound.
- **Lexical decimal input — the actual P1 contract.** `Rat::parse_decimal` accepts: whitespace trimmed from both ends; **one optional** leading `+` or `-`; then `digits` or `digits.digits` with **at least one digit on each side of the point**. Everything else is `Malformed` — exponent (`1e5`, `1E5`), `NaN`/`inf`, thousands separators, a second decimal point, `1.`, `.5`, `--1`, `+-1`, `0x10`, `1/2`, `12%`. **No currency factor is applied**: `parse_decimal("12.50")` returns **25/2 in the input's own units** — the caller **must** checked-multiply by **100** to obtain **1250 paise** when the input is rupees. The parser applies **no currency factor**; that multiply is the caller's responsibility and is itself checked.
- **Digit limits, precisely.** Fraction digits ≤ **9** (`TooManyFractionDigits`). "Significant digits" means: **after leading integer zeros are stripped, the integer digit count plus the count of ALL fractional digits — trailing fractional zeros included — must be ≤ 12** (`TooManySignificantDigits`). So `"123456789012"` is accepted and `"1234567890123"` is not; `"1.123456789"` is accepted and `"1.1234567890"` is not; `"9007199254740993"` (2^53+1) is rejected rather than silently rounded through `f64`.
- **This stricter, fail-closed bound is intentional in the current P1 scope, not a math error.** It is deliberately asymmetric with the constructor: `parse_decimal("1000000000000")` is **rejected** as `TooManySignificantDigits` even though `Rat::new(1_000_000_000_000, 1)` is **legal** (1e12 is within the 1e15 bound). The contract is **not** silently relaxed to match the constructor; any widening is an explicit, separately reviewed change.

### 3.2 Operations

- **Multiply/divide:** cross-cancel by GCD **before** multiplying, then reduce, then check the bound. Cancellation happens first so intermediate products stay small.
- **Comparisons:** cross-multiplication is **not** used, because it can overflow. Comparison uses **division and remainder** ordering instead.
- **Valid operands do not guarantee a valid product.** Two individually valid operands may multiply or divide into a result that exceeds the reduced bound, or out of money range. Every intermediate and every product is checked, and the check happens **before any write** — intermediate, product and range failures all surface as a clear validation error.
- **Overflow stays checked and reported, not proven unreachable.** Arithmetic uses `checked_mul`/`checked_add`/`checked_pow` and surfaces `RatError::Overflow`; the range bound surfaces `RatError::Range`. An observation that overflow does not occur across some operation set is **not** generalised into a claim that the checks are redundant: the checked code and the error variants **stay**, and the type-level guardrails stay.

### 3.3 Money

- Money is **paise, integers** (`src/lib/money.ts`, `src-tauri/src/commands/sales/helpers.rs:190-201`).
- Rounding is **half-up, applied exactly once**, at the final money boundary. The **Rust preview is authoritative** (`cmd_preview_cart_total`, `src-tauri/src/commands/sales/helpers.rs:232-247`); the frontend mirror (`src/lib/cartMath.ts`) stays a mirror, never the authority.
- Money results are bounded at **`<= 1e11` paise** and must fit `i64`. **Two different bounds apply at two different places, and they are not interchangeable.**
  - **`from_paise` enforces the *rational* bound, not the money cap.** It builds a `Rat`, so it is checked against `MAX_ABS` (1e15). It does **not** enforce `MAX_PAISE`.
  - **The money cap is enforced at `round_to_paise`** — the final business boundary. It rounds **half away from zero** (positive values half up; `-0.5` → `-1`, symmetric around zero) and **rejects** any result outside ±`MAX_PAISE` (1e11) with `RatError::Range`. **Future callers must reject signed business money and must enforce this cap before any write**; nothing upstream does it for them.
- **Wire values** that can exceed JavaScript's safe integer are transported as **strings** — `Rat::to_string_parts()` yields `(String, String)`, so the wire form is **string parts**, never a raw `i128` JSON number that would lose precision past 2^53.
- **An entered total is never repriced from a display-rounded rate** (R3, R8).

### 3.4 Binding numeric goldens

| Golden | Value | Assertion |
|---|---|---|
| 12 in × 12 in | 1 sqft | exact |
| 13 in × 7 in | 91/144 sqft | exact fraction, not 0.6319 |
| 91/144 sqft × 100 paise/sqft | 2275/36 paise | exact fraction |
| 2275/36 paise × 1050 paise/sqft | 398125/6 paise | → **66354 paise** half-up |
| rate 100000/3 paise/sqft over 3 sqft | **100000 paise exactly** | the line total is exact, not 99999/100000 |
| derived rate 1000000000/999999999 | **must be accepted** | a large reduced denominator is legal input |
| rate 105000/100 paise/sqft | 1050 paise/sqft | reduces to the §1.3 rate |
| historical 100 × 6319 | 631900 | **no quantization model** — legacy money is not re-quantized |

---

## 4. Item, stock and variant separation

### 4.1 Billing unit vs stock unit

- `items.sell_unit_id` **remains the billing unit**.
- A **new nullable `stock_unit_id`** on `items` (**proposed**, P2) holds the stock unit. It **defaults to the legacy sell unit wherever nothing changed**, so no existing item's behaviour moves.
- When `stock_unit_id` differs from `sell_unit_id`, the item takes the **new different stock/billing path** — a **whole-piece** stock path (P2). This is the *only* place the whole-piece limit applies.
- **Generic billing units remain generic.** The whole-piece restriction is scoped to the new stock≠bill path. It does **not** restrict what units a bill may be priced in.

### 4.2 Defaults and variants

- Items carry **default dimensions and default area** (P2) — the prefilled values of R9.
- A **stable `variant_id`** is persisted once and is **not** mutable free text. Shade and size are **derived on read** from the variant, not stored as text that can drift.
- **Renaming a label preserves the id.** The memory key is normalized to SI geometry, so **12 in = 1 ft** resolves to the same key, while a **different geometry is a different memory key**.
- **No remapping UI** is added.

### 4.3 Legacy ambiguity: owner reconciliation, never a guess

Legacy items carry ambiguous unit strings (`sqft`/`mtr`/`pcs`/`litre` and similar). The system **must not guess**. The owner reconciles them. Until reconciled, the legacy values are **preserved** and the history reads as **unknown** — it is not silently reinterpreted.

### 4.4 Fractional stock is a legacy boundary, not a zero-drift target

Existing fractional stock and fractional purchase packaging use `REAL` quantities (`stock_balances.qty` is REAL; `item_purchase_packaging.qty_per_purchase_unit` is REAL). The plan does **not** attempt to make every family zero-drift. It draws an explicit **legacy boundary**:

- **New whole-piece path:** stock line quantity and stock balance are **integers**, capped at **`<= 2^53` inclusive**, checked **before** validation and before any write.
- **Integer piece packs** are supported on the new path only. A **fractional new pack is blocked**.
- **No wholesale ledger or purchase-engine rewrite.** The existing purchase and stock engines keep their behaviour for legacy paths.

---

## 5. `sale_items` — versioning and the DTO

### 5.1 Legacy rows are preserved bit-for-bit

Existing `sale_items` rows keep `qty REAL`, the existing ids, history and money exactly as they are (`src-tauri/src/db/schema_final.sql:592-607`). The legacy `unit_type` `CHECK (unit_type IN ('pcs','mtr','kg'))` at `:600` is **narrowed only if a transactional rebuild is genuinely required**; the plan does **not** pretend an additive change is compatible with other codes.

### 5.2 New columns (proposed, P3)

| Column | Type | Meaning |
|---|---|---|
| `measure_version` | INTEGER | `0` = legacy, `1` = measured |
| `billed_qty_num` / `billed_qty_den` | INTEGER | exact billed quantity |
| `billed_qty_unit` | TEXT | the unit the quantity is in |
| `stock_qty_num` / `stock_qty_den` | INTEGER | exact stock quantity deducted |
| `stock_qty_unit` | TEXT | the stock unit |
| `rate_num` / `rate_den` | INTEGER | effective rate as an exact fraction |
| `rate_basis` | TEXT | the unit the rate is per |
| `authoritative` | TEXT | `rate` or `total` — which field the cashier last edited |
| `measure_json` | TEXT | **immutable** snapshot: entry dimensions, entry units, factors used, rate, amount |
| `category_snapshot` | TEXT | category at commit time |
| `brand_snapshot` | TEXT | brand at commit time |

- `measure_json` is **immutable** once written.
- **Snapshots prevent rewriting the past**: a later category or brand change must not alter what an old line recorded.
- **Legacy rows read as `UNKNOWN`** for category/brand snapshots — they are not back-filled by guessing.

### 5.3 Readers must branch on version

**Every** reader of a sale line branches on `measure_version`. **There is no measured-float fallback**: a v1 row is never reconstructed by reading a float and hoping.

### 5.4 Worked example

A legacy-shaped gate line is exactly: legacy `qty = 1`, stock `pcs`, billed **100 sqft**, rate **1050 paise/sqft**, total **105000 paise**.

### 5.5 Legacy price reconstruction is approximate, and is not authority

For a legacy row, `price = total / stock_qty` rounded to paise is an **approximation**, not a reconstruction: with 3 stock and 100000 paise it cannot be recovered exactly. It must never be treated as the authoritative rate.

### 5.6 Ledger version guard — forward only

A **new** binary guards against reading rows it does not understand, via a **future ledger-version marker**. This protects **new** binaries only: a **released old binary is not protected** by the new marker and will mislabel v1 rows. **Downgrade is unsupported** once v1 rows exist.

### 5.7 No partial feature ships

There is no "measured lines only" release. **All readers gate** on version. Shipping half the readers against v1 rows is not an option.

---

## 6. Customer memory and the floor approval

### 6.1 Memory is derived, not stored as a mutable cache

The remembered rate is **derived from indexed final line history**: customer + item + variant + normalized dimensions + basis, ordered by **actual commit sequence** with the **line id as tie-break** — **not** back-dated (R24).

Snapshots mean a current label or a current category cannot rewrite what the past line recorded.

### 6.2 Recall is a fresh suggestion

Recall produces a **fresh suggestion** for the current bill. A change of customer **resets** the suggestion. Walk-in has **no reuse** (R21).

Existing payment and outstanding records are **not** price memory and are not reused as such.

### 6.3 Approval token

An approval below the floor is a **one-time token with a TTL**, bound to: the bill **nonce**, customer, item variant, normalized dimensions, pieces, rate basis, the **net amount after discount**, and the **floor version**. **Every mutation bumps the nonce.** Consumption is **atomic with the commit**. The floor is **re-checked on recall of an old rate**, so a rate remembered before a floor change cannot slip under a raised floor.

Owner verification is **counter-aware** and reuses the existing `verify_owner_pin` shared lockout budget and private owner entry (`src-tauri/src/commands/auth/session.rs:31`). It creates **no session**, performs **no raw wrap** of auth state, and **stores no secrets**.

---

## 7. Returns and reporting

### 7.1 Measured returns are server-computed and exact

The server computes the returnable amounts **exactly**: remaining **whole pieces**, billed area, and the retained rate. The new v1 path has **no 3-decimal-places floored-rate fallback** — the existing `refundable.ts` helper floors the per-unit rate (`src/pos/sales/refundable.ts:16-17`), which is acceptable for legacy money and **not** for v1.

A **partial-area** refund requires the **stock side to be whole pieces**; no fractional stock is produced. The **last return reconciles** against the posted, rounded line so a **cent cannot be over-refunded**. Legacy behaviour is preserved.

### 7.2 Owner time-dated reports: two axes, stated separately

- **Original value** = current total + all refund totals (relying on source-event retention, which must be verified).
- **Net for a period** = original sales **business date** minus return events **business date**. This is **not** the shrunken total minus the refunds again — that would double-count.
- **Receipts** are cut by `created_at`; **state is as of a commit cutoff** (`asOfTs`). When a business date is backdated, the **disclosure must state the axis** the report is using.

### 7.3 Outstanding is chronological

`opening + sales obligations − receipts − refund`, with **refund APPLIED to DUES kept separate from cash refunded** — i.e. a credit reduction and a cash refund are different things and are not netted into one number.

Counterexamples the implementation must satisfy:

| Case | Credit sale | Payment | Return | Resulting outstanding |
|---|---|---|---|---|
| 1 | 100 | — | 20 | owed **80** |
| 2 | 100 | 100 paid | 20 cash refunded | owed **0**, net 80, refund paid 20 |
| 3 | mixed | mixed | mixed | mixed tests must pin the split |

### 7.4 Report shape

`netPurchasesPaise`, `paymentsReceivedPaise`, `refundsPaidPaise`, `outstandingAsOfPaise`, `asOfTs`, `billCount`, `lastPurchaseAt`, plus customer and category breakdowns. **Historical category is `UNKNOWN`** where it was not recorded.

The **return-date attribution** of the existing `cmd_top_customers` must be aligned with this model — see §8.

---

## 8. ACL and dashboard gate

- New owner-aggregate commands are ACL'd **owner** at the **backend root `commands.toml`** (`commands.toml` is the single source of truth; `src-tauri/build.rs` generates `src-tauri/src/security/acl_generated.rs` and the TS ACL mirror), **and** in `COMMAND_ACL` (`src-tauri/src/security/ipc_auth.rs`), with the **drift test** that compares them (`src-tauri/src/security/ipc_auth.rs:1349`).
- The **existing** `cmd_top_customers` is currently **cashier** (`commands.toml:158`, `src-tauri/src/security/ipc_auth.rs:616`). It is shop-wide customer spend, so it must be raised to **owner** in both places, with the drift test updated.
- The **cashier dashboard Business tab currently shows "Top customers"** via `cmd_top_customers` (`src/shell/routes/dashboard/BusinessTab.tsx:69`, `:206-225`), and the tab is readable by any non-stocker (`src/shell/routes/dashboard/access.ts:28-30`). Gating only the **new route** is not enough: the **query** and the **component** must both be gated to owner.
- **Preserve** the other legitimate cashier financial functions, and preserve cashier access to **any** individual's customer history (R35).

---

## 9. Phases

Phases are ordered; a phase starts only when its predecessors' contracts are in place.

| Phase | Scope | Owner |
|---|---|---|
| **P1** | Exact math module — **implemented** (`src-tauri/src/units/rat.rs`, math only) + units metadata (**not started**) | Backend |
| **P2** | Item stock separation, defaults, variant | Backend |
| **P3** | Line preview + DTO, versioned `sale_items` | Backend |
| **P4** | Customer memory + floor approval | Backend |
| **P5** | Measured returns | Backend |
| **P6** | Reports + ACL | Backend |
| **P7** | Cart, item, history, report, printing readers | Frontend |
| **P8** | Property, golden, migration, ACL, token, return, overflow tests | Tester |
| **P9** | As-built documentation | Docs |

- **P7 may run in parallel with backend phases only where the contracts are disjoint and ready.** No shared-file edits.
- **The active security writers' scopes must finish first.** There are **no concurrent feature edits in files** the security lanes are touching.

### 9.1 Verification obligations

- **Tester (P8):** meaningful property tests; the §3.4 golden table; migration **idempotency**; **legacy bit-equal** preservation; ACL drift; token mutation failures; return reconciliation; math overflow; derived denominators.
- **Verifier:** project `tsc`, `cargo`, tests, lint, build; plus a **safe isolated dry run** and **rollback failure injection**.
- **Docs (P9):** as-built documentation.

### 9.2 Baselines

The 595-test / 70-file frontend baseline (`docs/security-audit/verification-matrix.md:11`) is dated 2026-11-30 and **predates the active security and shortcut writers**. It is **historical**. **No new green claim is made** for the current tree. The P1 writer's and the Adversary's results (§Provenance) cover **P1 math only** and are likewise **not** a project-wide green claim.

### 9.3 DB activation gate — BLOCKED

**No DB activation** may occur until **both** are true:

1. A **working** v2 backup exists, and
2. **Rollback** is verified.

The v2 backup format and its owner-verified restore **are approved by the user** — that approval is **granted and is not the blocker**. The blocker is **execution**: the approved format is not yet implemented, and no working backup and no verified restore has been demonstrated. The **F-02a** execution-verification gate therefore remains **open**, and **DB activation stays blocked until the approved format is implemented *and* rollback is verified**. Format design is under **Critic review** (Architect `ses_dd1cd257fffeHTldRACvwD0Nsz`); that work is **not ready to be detailed into this plan**, so this document records only the gate, not the format's internals. **Key rotation and backup history are not approved.**

### 9.4 Backup handling rules

- **Stop / checkpoint** before any database-family copy.
- Copy a **consistent whole database family**: `db`, `wal`, `shm`, keystore, `.al`, and cache **where present**. Preserve **wrapped keys** and **private permissions**.
- **No automated secret copy** until the backup owner policy is implemented. **Do not** use `backup_now` while it is broken.
- **No data wipe, no key rotation, no commits, no releases, no version bumps** are authorized by this plan.
- **Old backup files are preserved.**

---

## 10. The six implementation conditions (Critic)

The Critic's approval is conditional on all six. They are implementation obligations, not options.

- **C1 — Numeric invariant table and property tests.** The §3.4 golden table must be an executable invariant table, backed by property tests over the `Rat` module (reduction, bound rejection, cancellation-before-multiply, comparison without cross-products, single half-up rounding). A golden that is only documented is not satisfied. *P1 status:* the `Rat` module ships with its own test suite, and an independent probe cross-checked it against Python `Fraction` oracles over many millions of cases with 0 mismatches (§Provenance). That is **P1 evidence for the math module only**; whether the condition as a whole is met is judged later, against the stable integrated tree, by the Final Verifier.
- **C2 — Backup gate.** DB activation stays blocked until a **working** v2 backup and a **verified rollback** exist, with the §9.4 family-consistency rules observed. F-02a stays open until then.
- **C3 — Migration legacy boundary.** The legacy boundary must be explicit and tested: legacy rows bit-equal, legacy fractional stock/packaging preserved as a boundary rather than "fixed", legacy unit ambiguity reconciled by the owner and never guessed, and legacy price reconstruction never treated as authority.
- **C4 — ACL drift.** Every ACL change lands in **`commands.toml`**, **`COMMAND_ACL`**, and the generated mirrors together, and the **drift test** runs green. `cmd_top_customers` must end up **owner** in all of them.
- **C5 — All readers gate.** **Every** reader of a sale line branches on `measure_version`, with **no measured-float fallback**, and **no partial feature ships**. The dashboard Business tab query **and** component are gated to owner.
- **C6 — Approvals and memory safety.** Approval tokens are one-time, nonce-bound, atomically consumed with the commit, floor-rechecked on recall, and store no secrets; memory is derived from commit-ordered final history with snapshots that prevent rewriting the past; no walk-in memory in either direction.

---

## 11. Consumer matrix

Every consumer of a sale line, a unit or a money value. Each row is a **required** check for the phase that touches it.

| Consumer | Path | What it must handle |
|---|---|---|
| Item edit / units / defaults | `src/domain/items/ItemForm.tsx`, `src/shell/routes/settings/CatalogSettings.tsx` | new unit metadata fields; precision range `0..=9`; default dims/area |
| Final sale | `src/pos/sales/SalesPage.tsx`, `src/pos/sales/useSaleDraft.ts` | rate/total last-edit authority; exact total |
| Quotation | same surface, `kind = "quotation"` | writes no memory |
| FBill | `src-tauri/src/commands/sales/fbill.rs` | custom lines; writes no memory |
| Sale edit | `src-tauri/src/commands/sales/edit.rs` | historical bills never repriced |
| Quotation → sale conversion | `src-tauri/src/commands/sales/quotation.rs` | memory written only on the final commit |
| Server preview | `src-tauri/src/commands/sales/helpers.rs:232` | authoritative totals; exact fractions |
| Cart math | `src/lib/cartMath.ts` | mirror only; never the authority |
| `useSaleDraft` amount→qty | `src/pos/sales/useSaleDraft.ts:299-307` | **existing amount→qty recompute is incompatible** with a fractional-paise rate; must not silently recompute a measured line |
| Stock / purchases / import | `src-tauri/src/commands/sales/helpers.rs:532`, `src-tauri/src/commands/purchases.rs`, `src-tauri/src/commands/import.rs` | whole-piece new path; fractional new packs blocked; legacy REAL boundary preserved |
| Versioned drafts | `src-tauri/src/db/schema_final.sql:983-992` (`drafts`) | draft payloads are versioned; a draft never writes memory |
| Returns | `src-tauri/src/commands/sales/return_sale.rs`, `src/pos/sales/refundable.ts` | server-exact whole pieces; no 3-dp floored-rate fallback on v1 |
| Print DTO / PDF / thermal receipts | `src/pos/print.ts`, `src/pos/sales/printReceipt.ts` | rate shown with its unit; total matches the bill |
| Reports / downloads | `src/pos/salesReport/`, `src/domain/customers/CustomerDetailPage.tsx` | owner aggregates; net-of-returns rule; `UNKNOWN` historical category |
| Customer history / memory | `src/domain/customers/CustomerDetailPage.tsx` | commit-ordered history; remembered rate as a fresh suggestion |
| Min-stock basis | `src-tauri/src/commands/reports.rs:883-900` | minimum compared in the **stock** unit, not the billing unit |
| Barcode labels | `src/barcodes/labelJobs.ts` | **label copies are excluded** from measure-quantity migration |

**UI constraints.** No shared component is replaced and no new framework is introduced. The existing Base UI / CVA / Tailwind kit and the `MoneyInput` contract (`src/components/ui/MoneyInput.tsx`) are used as they are. Dimensions, pieces, billing rate and total are all **visible and explicitly labelled**; existing components are reused.

---

## 12. Provenance

- Requirements: [`REQUIREMENTS.md`](REQUIREMENTS.md) — owner-confirmed 2026-12-01, R1–R36 unchanged by this plan.
- Design: Architect `ses_dd25fe7f2ffep6fQTfaTHFao69`.
- Review: Critic `ses_dd2532a32ffesxT62s3ZIAAU03` — **approved the final revision after clearing 11 blockers**, subject to the six conditions in §10.
- Backup format track (separate): the owner **approved** the encrypted v2 format and owner-verified restore — **approval is granted and is not the blocker**. Format design is under **Critic review** (Architect `ses_dd1cd257fffeHTldRACvwD0Nsz`), not yet detailed into this plan. **F-02a remains open**: the approved format is **not yet implemented**, so **DB activation stays blocked** until it is implemented **and** rollback is verified. Key rotation and backup history **not approved**.
- **P1 (exact math) is implemented** — `src-tauri/src/units/` (`mod.rs`, `rat.rs`), registered at `src-tauri/src/lib.rs:13`. Backend writer `ses_dd224e5c5ffe8o7qj6NnvwIa9s` (terminal) reported **23 new tests**, **26 focused tests pass** (including 3 pre-existing), **413 library tests pass**, **clippy clean across all targets**, **no DB/UI/dependency change**. Independent Adversary math probe `ses_dd1e328a9ffeDmNOV1TsxVQYp7` (terminal) returned **NO_DEFECTS_REPRODUCED** — **35 Rust tests plus Python `Fraction` oracles over many millions of cases, 0 mismatches**, no `panic`/`unsafe`/`f64` in production paths. **Both results are scoped to P1 math.** They are **not** an integrated or project-wide green claim: no current integrated broad check exists while other writers are active, and the 595/70 frontend baseline remains historical (§9.2). The Backend security-repair, typed-policy and money writers are active; their work is untouched by this document.
- **The Final Verifier runs later, against a stable integrated tree.**

**No runtime proof is claimed for anything beyond P1 math, and no implementation of the feature is claimed.** Every table, column, command, path and phase above is planned work. Where this document cites an existing path, that path exists; where it proposes one, it is marked as a proposal.
