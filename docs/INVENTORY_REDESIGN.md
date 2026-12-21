# Inventory redesign — consolidated design specification

**Status: RECONCILED SPEC — U1–U9 DECIDED. IMPLEMENTATION IS APPROVED, IN TESTED
SLICES, WITH MAXIMAL SAFE PARALLELISM, AND IS UNDER WAY — NO SLICE IS COMPLETE YET.** The nine
open owner business choices (U1–U9, previously §16.3) are now **decided**, and two further
decisions (U10, U11) have been added; the answers are in §16.3. The owner has explicitly
approved **implementation**, in **tested and verified slices**, with **maximal safe
parallelism** between independent slices, and separate pricing and schema lanes are now open.
That approval is **not** a claim that any code, schema, migration or UI change described here
is finished: **this document reports no implementation check results** (§16.5).
The session records for the Oracle (`ses_da5329649ffe4o8LbLWe2Uen61`) and Verifier
(`ses_da53abc79ffehGaL9C9D8cpaKo`) reviews were not directly accessible from this session;
their decisive findings were supplied in full and are reconciled here. Existing baseline
citations may shift as implementation proceeds.

The document is the single consolidated account of the inventory redesign: the group / axis /
variation model, the unified units registry, the milli-paise pricing resolver, the inward
workflow, the POS workflow, reports and labels, the final schema shapes, the legacy deletion
list, the phase plan, the RBAC matrix, the risks, and the resolved decisions. It is written to
guide implementation and acceptance.

**Design principle (owner).** This is a small business where the owner does most of the work,
but **role segregation is required** so a wrong-hands login cannot get all access and all
details. **Roles exist for that, and they must be respected and enforced everywhere** — least
privilege. Where the owner says a role may do something, that permission is granted
explicitly; everything not granted to a role is denied to it. The catalogue, the counter and the
books are three different views of the same shop, and the roles keep them apart.

This principle is the reason the specification is strict about several things that would
otherwise look fussy: a stocker may build the catalogue but never touch money (§14), a cashier
may never see a cost (§14), every financial and cost report is owner-only (§14), and the
server — not the UI — keeps economics out of the physical receipt (§8.8). It is also
why the roles are drawn as **named capabilities in one matrix** (§14) rather than scattered
per command: the matrix is the single statement of what each role may do. A future manager role
is **deferred** and would require its own change across the database, the frontend role maps,
the projections and the owner gates (§14.5) — this specification does not claim it is free or
that it needs no rework.

**This specification replaces `docs/measurement-pricing/PLAN.md`.** The owner has ruled that the
measurement-pricing plan is superseded by this document, on four points:

1. **Units design.** The plan keeps `units` live and writable and extends **`sale_units`** with
   `dimension` / `factor_num` / `factor_den` (`docs/measurement-pricing/PLAN.md` §2.1-§2.4).
   This spec replaces all three unit tables with **one `units` registry** using `base_code` and
   `factor_to_base` (§4).
2. **Pricing math.** The plan mandates exact rational arithmetic through the `Rat` module with a
   1e11-paise cap (`PLAN.md` §3.3). This spec uses **one rate unit — milli-paise — with `f64` and
   a single rounding at the line boundary** (§5).
3. **Exact rational arithmetic.** The `Rat` module (`src-tauri/src/units/rat.rs`, registered at
   `src-tauri/src/lib.rs:13`) is **not** part of this design. It has no caller outside its own
   tests today, and this spec does not add one.
4. **Floor and approval.** The plan requires a per-item floor with owner approval below it
   (`PLAN.md` §1.4, §6, §10 condition C6). This spec has **no floor and no approval step**: price
   edits are **log-only** (§5.7, §9.2).

The plan's **measured-line `sale_items` columns** (`measure_version`, `billed_qty_num` / `_den`,
`rate_num` / `_den`, `measure_json` — `PLAN.md` §5.2) are likewise not adopted; this spec
replaces `sale_items.unit_type` with `entered_unit_id` + `basis_unit_id` (§11.3).

The plan file itself is **not edited by this document** — it is outside its write scope, and the
owner has confirmed that it stays untouched (§16.1, note A1). This document states that the plan
is superseded; marking the plan file itself is the owner's separate action.

---

## 1. Goal and context

### 1.1 What the shop actually sells

PaintKiDukaan is a paint-shop billing system. The catalogue today is flat: one `items` row per
sellable thing, one price pair (`retail_price_paise`, `cost_paise`), one unit pair, one barcode
(`src-tauri/src/db/schema_final.sql:308-336`). That shape does not fit the two families that
dominate a paint shop's shelf:

- **Paint** is one product with many shades and many pack sizes. "Asian Paints Apex 4 L, shade
  124" is a different stock-keeping article from the same product in 1 L, and from a different
  shade in 4 L. Today each of those is a separate `items` row with its own hand-typed name, its
  own barcode and its own price, and nothing links them.
- **Plywood** is one product with many thicknesses and many sheet sizes. The rate is per square
  foot and it varies by thickness; the size does not change the rate, it changes how many square
  feet a sheet has. Vendors bill plywood in pieces, in square feet, and in dimensions (8 x 4 ft,
  6 x4 ft) depending on the mill.

The redesign gives the catalogue a **group → axes → variation** structure so that one product
line is entered once, and the variation becomes the stock-keeping unit that carries the barcode,
the stock and the price.

### 1.2 What is wrong with the current model (verified in the tree)

| Problem | Where it lives today |
|---|---|
| No product/variant split: one flat row per SKU | `src-tauri/src/db/schema_final.sql:308-336` |
| Three overlapping unit tables (`units`, `sale_units`, `purchase_units`) with three different command sets | `schema_final.sql:166-176`, `:1054-1077`; commands in `src-tauri/src/commands/units.rs`, `src-tauri/src/commands/sale_purchase_units.rs` |
| `unit_conversions` is created and dropped inside the same schema file — it exists in no shipped database | created `schema_final.sql:188-204`, dropped `schema_final.sql:1269` |
| Unit precision is hardcoded per code in the frontend | `src/lib/unitPrecision.ts:10` |
| Sale lines carry a three-value `unit_type` string with a hardcoded CHECK | `schema_final.sql:612` |
| Item unit is stored three times over as text (`unit_code`, `unit_label`, `unit`) plus `sell_unit` | `schema_final.sql:316-319` |
| Denormalized `items.brand` string alongside a real `brand_id` FK | `schema_final.sql:314`; writers `src-tauri/src/commands/items.rs:634`, `:695` |
| `items.category` is free text with no FK, although a `categories` table exists | `schema_final.sql:315`, table at `:167-173` |
| `items_fts` FTS index and its three triggers are maintained on every item write but never queried by any code | `schema_final.sql:1019-1047`; no reader anywhere in `src-tauri/src` or `src` |
| Two stock-movement kinds exist that no code ever uses | `schema_final.sql:919-920` (`transfer_in`, `transfer_out`) |
| Dead helpers kept alive by a unit system that no longer exists | `src-tauri/src/commands/purchases.rs:222` (`base_qty`), `:247` (`purchase_total` dead parameter), `src-tauri/src/commands/items.rs:177` (`to_base_units`) |
| `units_per_pack` is a stub column with one reader | `schema_final.sql:328`; only reader `src-tauri/src/commands/purchases.rs:374` |
| The full-text search index is maintained but unused | same as `items_fts` row above |

### 1.3 What the redesign changes

1. A **group** is a product line ("Plywood", "Asian Paints Apex"). A group owns a unit, a price
   basis, a default rate, and up to three **axes**.
2. An **axis** is a dimension of variation ("Thickness", "Shade", "Pack"). An axis has ordered
   **axis values**.
3. A **variation** is the concrete stock-keeping unit. It is the thing that has a barcode, stock,
   a sale price and a cost. Groups with no axes get exactly one hidden default variation, so
   "simple item" needs no special handling anywhere else in the system.
4. **One units registry** replaces the three unit tables, with dimension classes, conversion
   factors and quantity precision on the row.
5. **One price resolver** decides the effective rate for a variation, in **milli-paise**
   (1/1000 paise), with a single rounding at the line-total boundary.
6. **Inward** gets three entry modes (pieces / square feet / dimensions), a remembered per-vendor
   mode, real bill economics, and an owner-only void. **Physical receipt and financial
   completion are separate operations**: a stocker physically receives goods and posts stock
   first; the owner completes cost and payment afterwards. There is **no silent zeroing of paid
   goods in a finalized purchase** (§8.5; free goods and opening stock are their own receipt
   classifications — U9, decided).
7. **POS** gets a variation pop-up, cashier price editing with an audit trail (either a
   **per-sheet price or a per-square-foot rate**, clearly labelled, converting and previewing
   the exact total), whole-sheet enforcement, and reports that roll up by group with a drill-down
   to variations. A variation with **no catalogue price is visible**, and the counter supplies
   the price (U11, §9.1). The counter also offers a **customer price suggestion** derived from
   that customer's own completed purchases (U10, §9.6).
8. **Stock, entry and basis units are kept separate.** A variation has a stock/basis unit, an
   entry/sell unit, and a basis-units-per-piece measure; no area is ever multiplied twice, and
   the per-sheet cache is display-only (§3, §5).
9. **Finished documents are immutable snapshots** — quantity and unit as entered, basis quantity,
   the conversion and measure in force, the rate in milli-paise, and the gross/net/refund
   totals. History, receipts and reports read the stored totals; nothing re-resolves against
   the current catalogue (§5.8).

### 1.4 Ground rules that constrain the whole design

- Money is integer paise everywhere except inside the resolver, where the intermediate unit is
  milli-paise. `src/lib/money.ts` and the existing paise helpers stay authoritative for display.
- The Rust side is the authority for all money. The frontend mirror
  (`src/lib/cartMath.ts`) stays a mirror and never becomes the authority.
- Every new Tauri command must call `require_auth(...)`
  (`src-tauri/src/session.rs:66`), must have a `COMMAND_ACL` row in
  `src-tauri/src/security/ipc_auth.rs:45` before it is registered in `lib.rs`, must have a
  matching row in `commands.toml` (drift test at `ipc_auth.rs:1400`), and must return
  `fetch_item_stripped` for item responses (`src-tauri/src/commands/items.rs:1133`).
- Every new frontend page is wrapped in `<RoleGuard>` (`src/lib/security/roleGuard.tsx:16`) and
  registered in the nav matrix in `src/shell/access.ts:10-38` with its entry id from
  `src/shell/nav.ts:37-54`.
- No shared component is rebuilt. The inventory work reuses the existing kit in
  `src/components/ui/`.

---

## 2. Decision log

Every row is a question that was put to the owner and answered. "User's choice" is the answer as
given. "Code today" is the verified current behaviour, so a reader can see the delta.

### 2.1 Structure

| # | Question | User's choice | Code today |
|---|---|---|---|
| D1 | What is the SKU? | The **variation**: it carries stock, barcode, sales and purchases. | One flat `items` row is the SKU (`schema_final.sql:308-336`). |
| D2 | How is a product line shaped? | **Group → optional per-group axes (max 3) → variation.** | No such concept exists. |
| D3 | What is a product with no axes? | A group with **one hidden default variation**. | Every item is already effectively "one row, no variants". |
| D4 | Are group templates fixed? | **No.** Templates for new groups (Paint: Shade × Pack with per-variation price; Plywood: Thickness × Size with a square-foot rate by thickness; Simple item) are **editable**. | No templates exist. |
| D5 | Where does packaging live? | **Per variation**, through `item_purchase_packaging`. No group-level default. | `item_purchase_packaging` is keyed to `items(id)` (`schema_final.sql:1092-1100`); with `items` becoming the variation, this maps to the decision directly. |

### 2.2 Pricing

| # | Question | User's choice | Code today |
|---|---|---|---|
| D6 | Where does the price basis live? | **Per group**, from a fixed list: `per_unit`, `sqft`, `metre`, `kg`. | `items.sell_unit` is a three-value string (`schema_final.sql:319`). |
| D7 | How is the effective rate chosen? | **variation override → axis-value rate (retail only; cost is never on an axis) → group default.** | A single `items.retail_price_paise` / `items.cost_paise` pair (`schema_final.sql:320-321`). |
| D8 | What unit are rates stored in? | **One rate unit for all bases: milli-paise (1/1000 paise).** | Paise only. |
| D9 | What happens to `items.retail_price_paise` / `cost_paise`? | They **stay**, as an **effective per-sell-unit cache**, written by **one** resolver and nothing else. | They are written by `create_item` (`src-tauri/src/commands/items.rs:646`), by `update_item` (`:715-719`) and by inward MRP (`src-tauri/src/commands/purchases.rs:427-432`). Three writers today. |
| D10 | How is a line total computed? | **Exactly one rounding, in the rate's own basis.** Catalogue and measured sale lines are priced **per basis unit**: `round(basis_qty × basis_rate_milli / 1000)`. A cashier price edit may instead be **per piece** (D59): then `round(piece_qty × piece_rate_milli / 1000)`. The authoritative `rate_basis` mode — `per_piece` or `per_basis` — and its milli-paise rate are stored on the snapshot; the other form is a converted display only. | `line_value` rounds `qty × price` (`src-tauri/src/commands/sales/helpers.rs:196-199`). |
| D11 | Which sites must change together? | Rust `line_value` (`helpers.rs:196`), `cmd_preview_cart_total` (`helpers.rs:240`), `return_sale.rs` (`:281-283`, `:321`) and `src/pos/print.ts:206`. | All four confirmed at those lines. |
| D12 | Is the price floor still enforced? | **No floor block or warning.** Audit saved price changes; the explicit zero role rule still applies (§9.1). | The current final bill UI locks rates for non-owners (`src/pos/sales/Cart.tsx`, `priceLocked`). |

### 2.3 Plywood

| # | Question | User's choice | Code today |
|---|---|---|---|
| D13 | How is plywood stock stored? | **In square feet.** Sheet count is derived and shown beside it ("50 pcs = 1600 sqft"). | Stock is `REAL` qty in `stock_balances` (`schema_final.sql:419-431`). |
| D14 | How does a variation get its size? | From **dimensions** (L × W with a unit); `measure` = square feet per sheet, rounded to **3 decimals**; a match tolerance of **0.5 mm**, **orientation-insensitive**. | No dimension columns exist. |
| D15 | What does the rate depend on? | **Thickness only** (an axis value), not size. | n/a |
| D16 | Can a fraction of a sheet be sold? | **No.** Whole sheets only, at sale **and** at returns. Partial-sheet damage goes through **stock adjust**. | `stock_balances.qty` is `REAL` (`schema_final.sql:422`); returns refuse fractional qty only for units that are not `mtr`/`kg` (`src-tauri/src/commands/sales/return_sale.rs:268-274`). |
| D17 | What if a vendor bills a quantity that is not a whole sheet? | Reject posting and retain the draft until quantity or bill is corrected (U7). Any signed-in role may quick-create an odd size with a missing catalogue price; it is visible at POS (U11). | No variation quick-create path exists. |
| D18 | How do vendors bill? | In **mixed units**: pieces, square feet, or dimensions in in / ft / cm / m. Inward therefore has **three entry modes**, remembered **per vendor in a database table** (`vendor_inward_prefs`). | `InwardLine.unit_type` is one of three fixed strings (`src-tauri/src/commands/purchases.rs:147`, validated `:344`). |

### 2.4 Paint and the rest of the catalogue

| # | Question | User's choice | Code today |
|---|---|---|---|
| D19 | How is paint stocked? | **In cans (pieces).** | Same. |
| D20 | How is paint priced? | **Per variation.** | Single price per item row. |
| D21 | What are paint's axes? | **Shade × Pack**, with pack presets **200 ml, 500 ml, 1 L, 4 L, 10 L, 20 L**. | No presets exist. |
| D22 | What happens to shade formulas and tinting? | **Untouched and separate.** Formulas keep deducting from their base item. | `formulas.base_item_id` (`schema_final.sql:363`), ADR-011, ADR-013. |
| D23 | Some items sell by length, some by weight, some only in fixed packs. | `whole_units_only` is a **per-group flag**. | No such flag; the only related rule is the `mtr`/`kg` special case in `return_sale.rs:268`. |

### 2.5 Barcode, labels, archiving

| # | Question | User's choice | Code today |
|---|---|---|---|
| D24 | How are SKU and barcode minted? | **Automatically, per variation, using the existing sequence rules.** **The shop's own barcode is the only barcode stored** — no other barcode is captured or kept on a variation. | `mint_next_sku` (`src-tauri/src/commands/items.rs:378-396`) mints `{BRAND}-{NAME_ABBR}-{SEQ:03}`; the barcode defaults to the SKU when `auto_generate_barcode` is on (`items.rs:582-597`). |
| D25 | Where do labels print? | **Per variation.** | `label_print_log.item_id` points at `items(id)` (`schema_final.sql:890`), which becomes the variation. |
| D26 | Can a group be archived while stock remains? | **Yes, and only the owner may do it** (D49). The remaining stock **stays sellable**. | `items.is_active` gates both listing (`:782`) and lookup (`:997`); `archive_item` is already an owner-only frontend op (`src/lib/security/acl.ts:31`). |

### 2.6 Pop-up, price editing, reports

| # | Question | User's choice | Code today |
|---|---|---|---|
| D27 | What happens when the cashier picks an item that has variations? | A **pop-up of cards**. Each card shows variation name, unit and stock. | `handleItemPick` adds a flat item row (`src/pos/sales/useSaleDraft.ts:337-396`). |
| D28 | When is a price shown on the card? | **Only when it is a per-variation price.** Not when the price comes from the group or the axis. | n/a |
| D29 | What happens to an out-of-stock card? | It is **greyed out and cannot be added**, consistent with the existing negative-stock guard. | Negative stock is blocked by the `stock_movements_ai` trigger (`schema_final.sql:460-463`). |
| D30 | Who may edit a price at the counter? | **Owner or cashier; explicit zero is owner-only.** No floor, warning or approval step for a permitted price. Audit saved changes. | The final-bill `MoneyInput` is locked for non-owners (`src/pos/sales/Cart.tsx`, `priceLocked`). |
| D31 | What is recorded when a price is edited? | **Original price vs edited price, the user and the time, on the sale line**, reviewable by the owner. | No price-audit table or column exists anywhere. |
| D32 | How do reports aggregate? | **Group total by default, with a drill-down to variations.** | `stock_groups_query` rolls up by brand or category (`src-tauri/src/commands/reports.rs:174-190`); the UI calls it "By group" (`src/pos/salesReport/StockReport.tsx:142`). |

### 2.7 Inward economics and permissions

| # | Question | User's choice | Code today |
|---|---|---|---|
| D33 | How is cost entered at inward? | **Per piece or per square foot.** A bill-total mode is **not** offered — the operator must enter a rate. | One rate per line in the item's unit (`src-tauri/src/commands/purchases.rs:148`). |
| D34 | What is authoritative on an inward line — the rate or the total? | **The entered RATE is authoritative; the total is derived by the server** from that rate. There is **no bill-total entry mode** — the operator never types a line total, so there is no entered total to preserve. | `purchase_total` recomputes `round(qty × unit_price)` (`purchases.rs:247-252`), so the total is already server-derived today; the fix is to remove the bill-total narrative around it, not to add a total field. |
| D35 | What is on the bill header? | **Bill discount**, **freight in its own column**, and **tax as a plain amount**. GST is handled outside the app, so **no GST** here. | `purchases` already has `subtotal_paise`, `discount_paise`, `tax_paise`, `total_paise`, `paid_paise`, `balance_paise` (`schema_final.sql:490-495`) but only `total_paise` is written (`purchases.rs:413`). |
| D36 | What does "paid now" do? | It **writes a vendor payment row**, and it requires a **vendor** and a **validated amount/tender**. Paid-now is available only at the owner's financial completion (D58). | `vendor_payments` exists (`schema_final.sql:538-548`) but `vendor_ledger.rs:213` always writes `purchase_id = NULL`. |
| D37 | Who computes the grand total? | **The server.** | The server computes `total` today (`purchases.rs:400`), but there is no freight and no real discount. |
| D38 | What bill statuses exist? | **States are `received` (physically received, awaiting costing), `finalized` (financially complete) and `cancelled`.** A purchase for paid goods may never sit in a financially finalized state with a silently zeroed payable; free goods and opening stock are separate receipt classifications (U9, decided — §8.5). | CHECK allows `open`, `finalized`, `cancelled` (`schema_final.sql:496-497`); the insert never sets a status, so every bill is `open` today (`purchases.rs:412-417`) and nothing anywhere reads `purchases.status`. `received` replaces `open`. |
| D39 | What is a void? | **Owner-only, mandatory reason.** It reverses stock and is **excluded from vendor outstanding**. | No void path exists for purchases. |
| D40 | What can be edited on a bill header? | **Owner-only:** bill number, bill date, notes. | Bill number and date are written at insert (`purchases.rs:413-416`); there is no edit command. |
| D41 | How are wrong lines fixed? | **Void and re-enter.** No line-level edit. | No line edit exists. |
| D42 | How many locations per bill? | **One.** | Lines carry their own `location_id` (`purchases.rs:151`) and the header takes the first line's (`purchases.rs:367`). |
| D43 | Is there a "similar bill" matcher? | **No.** | None exists. |
| D44 | May a stocker do inward? | **Yes**, for physical receipt only. No cost, MRP, payable or payment in that operation. | `cmd_create_inward` is **cashier**-level (`commands.toml:141`). |
| D45 | May a cashier see the last cost? | **No.** `cmd_last_cost` **stays owner-only**. | It already is (`commands.toml:142`, `src-tauri/src/security/acl_generated.rs:124`). |
| D46 | Who may set group, axis and variation prices and costs? | **Owner only.** Building the catalogue is open to any signed-in role (D48); **pricing it is not**. | `create_item` / `update_item` are stocker-level in the ACL but require owner when a price or cost is non-zero (`items.rs:361-365`, `:490-497`). |
| D47 | How is MRP entered at inward? | **Per piece or per square foot, owner-only, routed through the resolver.** | MRP is a flat paise figure on the line (`purchases.rs:157`) and it is written straight onto the item (`purchases.rs:427-432`). |
| D48 | Who may build the catalogue — create groups, axes and variations? | **Any signed-in role.** Only the owner supplies price or cost fields. | The current item form sends zero for a new stocker-created item (`src/domain/items/ItemForm.tsx`). The redesign must preserve missing separately. |
| D49 | What may a stocker or cashier never do? | **Set a catalogue price or cost, or archive anything.** Cashier sale-line pricing is a separate capability (§9.2). | `archive_item` is an owner-only frontend operation (`src/lib/security/acl.ts`). |
| D50 | What does a cashier never see? | **Cost, margin and vendor prices.** Not in a list, not in a report, not in a price field. | `strip_sensitive_for_role` zeroes `cost_paise` for cashier and stocker (`items.rs:53-64`); no margin or vendor-price projection exists today. |
| D51 | Which reports may a cashier keep? | **Sales reports only.** All financial and cost reports are **owner-only**: margins, cost, valuation, vendor outstanding, the price-edit log and void history. | `cmd_stock_report`, `cmd_stock_group_summary`, `cmd_sales_breakdown` and `cmd_top_items_sold` are all **cashier**-level today (`commands.toml:156-158`, `:163`), and the nav gates the report pages to owner (`src/shell/access.ts:25-27`) — so the pages are already owner-only while the commands behind them are not. This decision closes that gap. |
| D52 | What happens to a variation that has no price yet? | **It is visible in the POS, and the counter supplies the price.** A variation with no catalogue price (**missing price**) is a normal state, not a defect: the POS shows it and requires an **explicitly entered price before the sale can be saved**. An **explicit zero** catalogue price is a different state, and a zero-rate sale line is **owner-only**. The two are distinct (U11, §9.1). | The pick-time toast refuses a zero-priced pick (`src/pos/sales/useSaleDraft.ts:373-378`), and there is no separate missing-price state today. |
| D53 | May a future "manager" role be added later? | **Deferred — no free manager role. This is not a redesign and does not claim to be free.** Adding a role requires a DB role CHECK change, frontend role maps/projections/gates re-examination (§14.5). | The role enum is a four-value ordered ladder (`src-tauri/src/security/roles.rs:14-23`), the ACL is one table keyed by command name (`commands.toml`, mirrored into `acl_generated.rs` by `src-tauri/build.rs:18-70`), and the drift test compares the two (`ipc_auth.rs:1400`). |

### 2.8 Data, rollout and workflow

| # | Question | User's choice | Code today |
|---|---|---|---|
| D54 | Is there production data? | **No — greenfield.** | — |
| D55 | How is the schema changed? | **Rewrite `schema_final.sql` in place**; delete the entire M-INLINE chain, `migrate_text_timestamps_to_ms` and `run_inline_migrations`; delete the N-section rebuild blocks. | M-INLINE chain: `src-tauri/src/db/mod.rs:272-1789`; `migrate_text_timestamps_to_ms` at `:1855`; N-section at `schema_final.sql:1065-1299`. |
| D56 | How is the schema marked? | Compatibility uses **`_schema_meta.schema_id = 'schema_final/v3'`** and **`PRAGMA user_version = 3`**. App release versions are diagnostic only. Unsupported databases are refused and preserved (§11.4). | `src-tauri/src/db/mod.rs`, `src-tauri/src/db/schema_final.sql` |
| D57 | What happens to old databases and backups? | **Upgrade only validated v2 databases and verified v2 PKB2 staging copies.** Refuse other generations (§11.4). | `src-tauri/src/db/mod.rs`, `src-tauri/src/commands/backup.rs` |
| D58 | Receipt and costing order | **RECEIVE FIRST, OWNER COSTS LATER.** A stocker physically receives goods and posts stock; the owner completes the financial cost and payment afterwards, as a separate operation. There is **no silent zeroing of paid goods** — a bill for paid goods cannot be financially finalized until its costs and payable are real (free goods and opening stock are separate classifications — U9, decided). | Today one transaction does both (`purchases.rs:467` inserts the header, `:477` the lines, `:487`/`:548` the stock movements, and `total` is computed from the lines at `:454`). |
| D59 | How may the cashier edit a price for a measured item? | **Either a per-sheet price or a per-square-foot rate**, each **clearly labelled**. The other form converts, and the **exact total previews** before the edit is saved. | Today one rate field (`Cart.tsx:128`). |
| D60 | What does a finished document keep? | An **immutable snapshot**: entered quantity and unit, basis quantity, the conversion measure and unit labels in force, the rate in milli-paise, and the gross/net/refund totals and discounts. History, receipts and reports read the **stored** totals. | Lines store qty, price and unit only (`schema_final.sql:612`); totals are recomputed on read (`reports.rs:894`). |
| D61 | What is the stock unit versus the sell unit? | **Separate concepts.** The **stock/basis unit** is what stock is held in and what the rate is per; the **entry/sell unit** is what the operator types; `measure` relates them. No area is multiplied twice, and the per-sheet cache is **display-only**. | One `sell_unit_id` serves both roles today (`purchases.rs:415-419`). |
| D62 | Fractional stock, per group | Stock follows the unit's storage rules: **paint (pc) stock is integer-validated** with no nullable measure; **length and kg are fractional where the unit's precision allows**. | `stock_balances.qty` is `REAL` with no per-unit validation (`schema_final.sql:422`). |

### 2.9 Legacy removals (user's list, with verified callers in section 12)

`base_qty` stub; `to_base_units`; the `units_per_box` narrative; the `purchase_total` dead
parameter; `items.units_per_pack`; the denormalized item unit strings (`unit`, `unit_code`,
`unit_label`, `sell_unit` — the JSON wire names are derived by join instead); `items.category`
and `items.brand` strings; `items_fts` and its triggers; the `transfer_in` / `transfer_out`
movement-kind seeds; the hardcoded `fallbackPrecision`; the v1 draft compatibility shim and the
silent draft deletion on parse error; the `m039_*` tests. A shared `test_seed_item()` helper
replaces the duplicated test item inserts.

Kept: formulas and `base_item_id`; the append-only `stock_movements` triggers and the negative
guard; `QTY_EPSILON`; `label_print_log`; `strip_sensitive_for_role`.

---

## 3. Domain model

### 3.1 The three levels

```
item_group                     an axis or an axis value
  id, name, brand_id,             \
  category_id, stock_unit_id,      >-- item_group_axis (position 1..3)
               sell_unit_id,
  price_basis,                     /
  whole_units_only,            item_group_axis_value
  retail_rate_milli,               (id, axis_id, value, position,
  cost_rate_milli,                  retail_rate_milli NULL)
  is_active, ts, created_by, updated_by
        |
        | 1 group : N variations
        v
items (= the variation)         item_variation_value
  id, group_id,                      (item_id, axis_id, axis_value_id)
  sku_code, barcode,
  variation_label,               A variation is the intersection of one
  is_default_variation,          value per axis. Two axes x two values
  dim_length, dim_width,         = four variations, four SKUs.
  dim_unit_id, measure,
  retail_rate_override_milli,
  cost_rate_override_milli,
  retail_price_paise,            <- the effective per-sell-unit cache,
  cost_paise,                       written only by the resolver
  promo_price_paise,
  label_line1/2,
  primary_location_id,
  sub_location_id, position,
  min_stock DEFAULT 0,
  barcode_format, is_active,
  created_at, updated_at, created_by, updated_by
```

`items` keeps its table name so that every existing foreign key into it — `stock_movements.item_id`
(`schema_final.sql:394`), `purchase_items.item_id` (`:521`), `sale_items.item_id` (`:608`),
`formulas.base_item_id` (`:363`), `label_print_log.item_id` (`:890`) — keeps pointing at the
stock-keeping unit, which is now the variation. Nothing in the ledger has to change meaning.

### 3.2 Group

A group is a product line. It owns:

| Field | Meaning |
|---|---|
| `name` | The product name ("Plywood", "Asian Paints Apex"). |
| `brand_id`, `category_id` | FKs to the existing `brands` and `categories` tables (`schema_final.sql:179-185`, `:278-287`). This is where the legacy `items.brand` / `items.category` strings go. |
| `stock_unit_id` | The group's **stock/basis unit** — what stock is held in and what the rate is per — from the unified `units` registry. Plywood: square feet. Paint: piece (can). |
| `sell_unit_id` | The **entry/sell unit** — what the operator types. For a measured group the rate is per basis unit and the sell price of one piece is the cache (§5.2). The two are kept apart so no area is ever multiplied twice (D61). |
| `price_basis` | One of `per_unit`, `sqft`, `metre`, `kg`. Decides what the rate is *per*. |
| `whole_units_only` | When set, a sale or return quantity must be a whole multiple of the sell unit. Set for plywood (whole sheets) and for paint (whole cans). |
| `retail_rate_milli`, `cost_rate_milli` | The group-level default rate, in milli-paise per basis unit. |
| `is_active` | Archive flag. Owner only. Archived groups and variations can sell through remaining stock but cannot receive new stock (U6). |

**`min_stock` is entered in sell units and compared in basis units (O5, decided).** The
variation's `min_stock` column stores the threshold in the group's sell unit — for plywood, in
**sheets** — because that is the number the shop thinks in when it says "keep ten sheets". The
reorder comparison converts it to basis units with the variation's `measure` before comparing it
against stock, which is held in square feet. So "minimum 10" for an 8x4 ft plywood variation
means 320.000 square feet of reorder threshold, not 10. Today the comparison runs against
`min_stock` directly (`stock_reorder_sql`, `reports.rs:879-884`), which works only because
stock and threshold share one unit; the conversion is the required change. Measured groups
without a threshold ship at 0, which means "no reorder warning" — the same default the column
has today.

### 3.3 Axes and axis values

An axis is one dimension of variation. **At most three per group** — `item_group_axes.position`
is constrained to 1..3.

An axis value is one point on that dimension. It carries an optional `retail_rate_milli`. The
value of that column is what "the rate varies by thickness" means for plywood: each thickness
value carries its own square-foot rate, and the size values carry none (D15).

**Cost is never on an axis.** An axis value may only carry a retail rate; cost comes from the
group default or a variation override (D7). This is deliberate: cost is a buying fact about a
specific article, while a thickness rate is a price list fact about a product line.

**At most one priced axis per group (DECIDED — U5).** Resolution order (D7) has no defined answer
for two axes that both carry rates, and an ambiguous price is worse than a rejected one. The
rule: a group may have **at most one** axis whose values carry a retail rate; adding a rate to
a second priced axis is rejected. Paint has no priced axis (the rate is per variation); plywood
has one (Thickness). The alternative — rank axes and take the first priced one — was **not
adopted**; it stays recorded here only so a future reader knows the option existed.

### 3.4 Variation

A variation is the SKU. It carries:

- **Identity**: `sku_code` (minted), `barcode` (the shop's own minted code — the only barcode a
  variation stores, D24), `variation_label` (the human name of this point in the matrix, e.g.
  "18mm · 8x4 ft" or "Apex · 4 L · Shade 124").
- **Axis membership**: rows in `item_variation_values`, one per axis of its group.
- **`is_default_variation`**: set on the single variation of a group that has no axes. That
  variation is hidden in the POS pop-up — picking the group adds it directly (D3).
- **Geometry**: `dim_length`, `dim_width`, `dim_unit_id` and `measure`. `measure` is the basis
  quantity one sell unit carries — for plywood, square feet per sheet (D14). For a per-unit
  group `measure` is **NULL**, and stock for that group is **integer-validated** (D62): a paint
  can is never 1.5 cans. For a length or mass group the quantity is fractional where the unit's
  precision allows (§4.1). `measure` is **frozen** once the variation is referenced by
  **any** stock movement or document — a receipt, an adjustment, a sale, a return, finalized or
  not (§11.3); a size change is a new variation, not an edit.
- **Rate overrides**: `retail_rate_override_milli` and `cost_rate_override_milli`, both nullable.
  A null override means "fall through to the axis, then the group".
- **The price cache**: `retail_price_paise` and `cost_paise`, the effective per-sell-unit prices
  in paise, written only by the resolver (D9).
- **Stock references**: `primary_location_id`, `sub_location_id`, `min_stock`, `position`.

**One variation per combination.** A group cannot hold two variations with the same axis-value
combination, and every variation must have a value for **every** axis of its group — a partial
combination is rejected, not stored (completeness). Both are validated inside the creation
transaction, atomically with the variation insert. A no-axes group has exactly one combination —
the empty one — which is the default variation (§3.5). Partial unique indexes enforce the
combination; the completeness check is application logic in the same transaction because SQLite
cannot express "one row per axis" declaratively.

**One default variation, unique.** A group's default variation is at most one row
(`UNIQUE(group_id) WHERE is_default_variation = 1`), created atomically with the group so a
group can never exist without its default variation or with two of them.

**What is frozen.** Once a variation is referenced by **any** stock movement or any document
line — a receipt, an adjustment, a sale, a return, whether finalized or not — its **stock unit,
sell unit, price basis, dimensions, `measure` and axis membership** are frozen: they may not be
edited. A **group's** `stock_unit_id`, `sell_unit_id` and `price_basis` are frozen on the same
trigger. A structural correction — a wrong size, a wrong basis — is made by **archiving** the
variation (or the group) and creating a new one. Stock, labels and history keep pointing at the
archived row, which is how the snapshot rule (§5.8) stays honest without duplicating the whole
catalogue into every document.

A group with no axes has exactly one variation, flagged `is_default_variation = 1`. Everything
else in the system treats it as a normal variation: it has a barcode, it appears in
`item_purchase_packaging`, it has stock, it can be a formula's base item, and it appears in the
POS pop-up — except that the pop-up hides it and adds it directly.

This is what makes "Simple item" a template rather than a special code path.

### 3.6 Templates (editable)

A template pre-fills the group editor. Templates are **database rows** in
`item_group_templates` — the owner decided they are data, not code, so they can be edited later
without a build (O11, decided). A template never carries a price or a cost:

| Template | Axes | Price basis | Rate placement |
|---|---|---|---|
| Paint | Shade × Pack | `per_unit` | Per variation |
| Plywood | Thickness × Size | `sqft` | On the Thickness axis values |
| Simple item | none | `per_unit` | Group default |

Templates are editable (D4): an owner can rename a template, add an axis to it, or change its
price basis. The three above are the starting set the shop asked for, not a fixed catalogue.

---

## 4. Units framework

### 4.1 One registry

The three unit tables collapse into one.

```sql
CREATE TABLE units (
  id                   INTEGER PRIMARY KEY AUTOINCREMENT,
  code                 TEXT    NOT NULL UNIQUE,
  label                TEXT    NOT NULL,
  dimension_class      TEXT    NOT NULL
                         CHECK(dimension_class IN ('length','area','volume','mass','count')),
  base_code            TEXT,                -- the unit this row converts to; NULL for packaging
  factor_to_base       REAL    CHECK(factor_to_base IS NULL OR factor_to_base > 0),
  -- base_code must name a unit of the SAME dimension_class; enforced at write time.
  quantity_precision   INTEGER NOT NULL DEFAULT 0 CHECK(quantity_precision IN (0,3)),
  is_sellable          INTEGER NOT NULL DEFAULT 1 CHECK(is_sellable IN (0,1)),
  is_purchase_packaging INTEGER NOT NULL DEFAULT 0 CHECK(is_purchase_packaging IN (0,1)),
  -- paired: packaging implies count class, NULL base/factor, not sellable;
  -- non-packaging implies a non-NULL base and a positive factor.
  CHECK(is_purchase_packaging = 0 OR (dimension_class = 'count' AND base_code IS NULL
        AND factor_to_base IS NULL AND is_sellable = 0)),
  CHECK(is_purchase_packaging = 1 OR (base_code IS NOT NULL AND factor_to_base IS NOT NULL)),
  is_preset            INTEGER NOT NULL DEFAULT 0 CHECK(is_preset IN (0,1)),
  is_active            INTEGER NOT NULL DEFAULT 1 CHECK(is_active IN (0,1)),
  created_at           INTEGER NOT NULL,
  updated_at           INTEGER NOT NULL,
  created_by           INTEGER REFERENCES users(id) ON DELETE NO ACTION,
  updated_by           INTEGER REFERENCES users(id) ON DELETE NO ACTION
);
```

Notes on the shape, and where each column earns its place:

- `dimension_class` replaces the `units.dimension` column that exists today
  (`schema_final.sql:170`) and the implicit class of `sale_units` / `purchase_units`. The five
  classes are the ones the shop actually buys and sells in.
- `base_code` plus `factor_to_base` replace `unit_conversions`. Conversion is
  `qty_base = qty × factor_to_base`, always inside one dimension class; a factor to a unit of a
  different class is not representable and must not be attempted.
- `quantity_precision` replaces the two-valued convention (`0` or `3`) that
  `src-tauri/src/commands/sale_purchase_units.rs:119-121` currently enforces, and it is the value
  the frontend's `useUnitPrecision` will read. The **hardcoded** `fallbackPrecision` in
  `src/lib/unitPrecision.ts:10` goes away (D-list, legacy removals).
- `is_sellable` marks a unit that may appear as a group's sell unit.
- `is_purchase_packaging` marks a packaging unit. These are the current `purchase_units` labels
  (`schema_final.sql:1088-1089`).
- `is_preset` marks a seeded row that the UI may not rename or delete.

**Integrity rules on the registry** (there is no global conversion engine — a factor that means
nothing is worse than no factor):

- A unit's `dimension_class` must be one of the five classes, and its `base_code` must name a
  unit of the **same** class. A base from another class is rejected at write time — a
  length-to-area factor is not representable and is never attempted.
- **Packaging units carry no conversion.** A packaging row has `base_code` and
  `factor_to_base` **NULL**: a carton is not a quantity of anything, it is a container. Its
  meaning on a variation is carried by `item_purchase_packaging` (pieces per package against
  the stock basis, §11.2), never by a factor on the unit row. Giving a packaging unit a global
  factor would be a false conversion — the same carton holds different counts for different
  articles.
- `quantity_precision` is **CHECK IN (0, 3)**, in the table, not only in the command. The range
  stays 0-or-3 (O10, decided).
- The registry is **owner-administered**. A stocker or cashier cannot create, rename,
  re-factor or deactivate a unit; the registry commands are owner-level in the ACL (§14.3).
  The preset rows (`is_preset = 1`) additionally cannot be renamed or deleted even by the
  owner — they can be deactivated.

The command surface collapses too: `list_units` / `create_unit` / `update_unit` /
`deactivate_unit` (`src-tauri/src/commands/units.rs:28`, `:60`, `:99`, `:149`) and
`list_sale_units` / `create_sale_unit` / … / `set_item_packaging`
(`src-tauri/src/commands/sale_purchase_units.rs`) become one set over one table, registered once
in `src-tauri/src/lib.rs` and once in `commands.toml`.

### 4.2 Seeded units

| Class | Base | Rows |
|---|---|---|
| length | `m` | `mm` (0.001), `cm` (0.01), `in` (0.0254), `ft` (0.3048), `m` (1) |
| area | `sqft` | `sqft` (1), `sqin` (1/144), `sqcm` (0.00107639104), `sqm` (**10.7639104**) |
| volume | `L` | `ml` (0.001), `L` (1) |
| mass | `kg` | `g` (0.001), `kg` (1) |
| count | `pc` | `pc` (1) |
| packaging | — (none) | `carton`, `roll`, `sack`, `piece`, `box`, `bundle` — all `is_purchase_packaging = 1`, `is_sellable = 0`, `base_code` and `factor_to_base` **NULL** |

Packaging rows have **no base and no factor**: a carton is a container, not a quantity. Their
seed therefore differs from the dimensional rows — `dimension_class` is `count` and
`base_code`/`factor_to_base` are NULL, and a CHECK enforces that a packaging row never carries
a conversion. The pack meaning lives on the variation's `item_purchase_packaging`, not on
the unit row.

The base unit per dimension class is **DECIDED** (O2): area `sqft`, length `m`, volume `L`,
mass `kg`, count `pc`. Only the square-metre factor (**10.7639104**) was pinned by the owner;
the other factors above are the exact standard conversions needed to reach those bases.

Two consequences worth stating plainly:

- The `sqm` factor is **truncated**: 1 m² = 10.7639104167… ft², not 10.7639104. The error is
  1.7 × 10⁻⁸ relative. For dimension matching at a 0.5 mm tolerance this is far below the
  threshold, but a document that claims the conversion is exact would be wrong (risk R6).
- `mm`, `cm`, `in`, `ft` are all exactly convertible to `m`, and `sqft` to `sqm` is not. Any
  feature that needs area in SI units will inherit that truncation.

### 4.3 Presets

```sql
CREATE TABLE unit_presets (
  id          INTEGER PRIMARY KEY AUTOINCREMENT,
  kind        TEXT    NOT NULL,   -- 'sheet_size' | 'thickness' | 'paint_pack' | 'carton'
  code        TEXT    NOT NULL UNIQUE,
  label       TEXT    NOT NULL,
  dim_length  REAL,               -- for sheet_size
  dim_width   REAL,
  dim_unit_id INTEGER REFERENCES units(id) ON DELETE NO ACTION,
  value       REAL,               -- for thickness (mm)
  sort_order  INTEGER NOT NULL DEFAULT 0,
  is_active   INTEGER NOT NULL DEFAULT 1
);
```

Seeded content:

| Kind | Rows |
|---|---|
| `sheet_size` | 8x4 ft, 8x3 ft, 6x4 ft, 7x4 ft, 6x3 ft |
| `thickness` | 4, 6, 9, 12, 15, 18, 19 mm |
| `paint_pack` | 200 ml, 500 ml, 1 L, 4 L, 10 L, 20 L |
| `carton` | the packaging units above |

Presets feed the group editor's axis-value pickers. They are suggestions: an owner can type an
axis value that is not in the preset list, and the preset list itself is editable.

### 4.4 What the registry replaces, concretely

| Today | After |
|---|---|
| `units` (`schema_final.sql:166-176`), `sale_units` (`:1066-1074`), `purchase_units` (`:1081-1087`) | one `units` table |
| `unit_conversions` (`:188-204`, dropped at `:1269`) | `base_code` + `factor_to_base` |
| `items.unit_code` / `unit_label` / `unit` / `sell_unit` (`schema_final.sql:316-319`) | derived by join at read time; the JSON wire names stay the same |
| `items.sell_unit_id` (added by the N-section rebuild, `purchases.rs:415-419`) | **`item_groups.stock_unit_id` + `item_groups.sell_unit_id`** — two separate FKs to the unified table; there is no single `items.unit_id` |
| `sale_items.unit_type TEXT CHECK IN ('pcs','mtr','kg')` (`:612`) | `sale_items.entered_unit_id` (what was typed) **plus** `sale_items.basis_unit_id` (the stock/basis unit) — the entered unit and the basis unit are different columns, never one ambiguous `unit_id` |
| `purchase_items.sale_unit_id` (`:523`), `stock_movements.sale_unit_id` (`:398`) | `stock_movements.basis_unit_id`; `purchase_items` carries `entered_unit_id` + `basis_unit_id` in its snapshot — no separate duplicate unit column |

---

## 5. Pricing

### 5.1 The rate unit

Catalogue rates use **milli-paise per basis unit**. A price snapshot uses milli-paise in its
recorded rate mode. The item display caches are in **paise**, not milli-paise (D8, D9).

Why a thousandth of a paise: ₹60.005 per square foot is 6,000.5 paise, and
₹60.0049 per square foot is 6,000.49 paise. A per-square-foot rate that cannot be written
down exactly is a rate that cannot be multiplied by an area without a rounding decision at every
step. Storing the rate in milli-paise lets the **rate** be exact and pushes **one** rounding to
the line boundary.

### 5.2 The resolver

```rust
pub enum PriceBasis { PerUnit, Sqft, Metre, Kg }

pub enum RateSource { Variation, Axis, Group, CounterEdit, Formula, Custom }

pub struct ResolvedRate {
    pub rate_milli_paise: i64,   // the winning rate, milli-paise per basis unit
    pub measure: Option<f64>,   // basis units in one sell unit (sqft per sheet)
    pub effective_paise: i64,    // price of ONE sell unit, in paise
    pub source: RateSource,
}

pub fn resolve_optional_rate(
    basis: PriceBasis,
    group_rate_milli: Option<i64>,
    axis_rate_milli: Option<i64>,
    variation_rate_milli: Option<i64>,
    measure: Option<f64>,
) -> AppResult<Option<ResolvedRate>>;

/// Mode-aware line pricing — SEPARATE from resolve_rate. resolve_rate picks the
/// catalogue rate by basis; price_line applies the snapshot's rate_basis mode.
/// A per_piece rate must NOT multiply area again.
pub fn price_line(
    mode: RateBasis,          // PerPiece | PerBasis, recorded on the snapshot
    piece_qty: f64,
    basis_qty: f64,
    rate_milli_paise: i64,
) -> AppResult<i64>;
```

**`counter_edit` source.** When the cashier edits a price, the snapshot's `rate_source` is
`counter_edit` — distinct from `variation`/`axis`/`group` — so a counter-edited line is never
mistaken for a catalogue-priced line by a later report or a later rate change. Formula-derived
and genuinely custom (non-catalogue, non-counter) lines must likewise set an explicit truthful
`formula` / `custom` source; no line may default to `group` to hide its origin. The counter-edit
path uses the shared `price_line` arithmetic module, not the catalogue `resolve_rate`, and does
not re-resolve against the catalogue.

Keep the explicit `PriceBasis` in optional cost resolution so a missing measured factor is
rejected even when cost is unknown. Use `has_catalogue_rate` and `cost_known` in projections
(redact cost for non-owners); never infer availability from cache truthiness.

Resolution order (D7), applied to the **retail** rate:

1. `variation_rate_milli` — the variation's own override. Source `Variation`.
2. `axis_rate_milli` — the axis value's rate, **retail only**. Source `Axis`.
3. `group_rate_milli` — the group default. Source `Group`. If no applicable rate exists,
   return missing, not zero.

The **cost** rate resolves with the axis step skipped, because cost is never on an axis (D7):
variation override, else group default. The resolver's single `axis_rate_milli` parameter is
passed as `None` when resolving cost; a caller that passes an axis cost rate is a bug, and the
resolver is the only place that knows the difference, so the cost-resolution call site is the
one that must not pass one.

Validation inside the resolver:

- `PriceBasis::PerUnit` requires `measure = None`. There is **no nullable-measure
  shortcut**: a paint variation's quantity is parts, and its stock is **integer-validated** at
  the line/record boundary (D62). A can is never 1.5 cans, and nothing about the pricing path
  may accept a fractional piece quantity by passing a null measure around it.
- **Quantity validation is per basis, never generic.** A per-unit line's quantity must be an
  integer (pieces). A measured whole-piece line's piece count must be an integer, and its basis
  quantity is **derived** as `pieces × measure` — the operator never types a fractional piece
  count, and the basis quantity is never typed independently. A length or mass line's quantity
  is fractional at the unit's precision. No validation path may treat a null `measure` as a
  reason to skip the integer check.
- A measured basis (`Sqft`, `Metre`, `Kg`) requires `measure` to be finite and `> 0`.
- `measure` is the number of basis units in one sell unit: 32.000 square feet for an 8x4 ft
  plywood sheet. It is read from the variation's **stored** value, never recomputed from the
  catalogue at line time (§6.4).
- Length and mass groups are **fractional where the unit's precision allows** (D62): a cut to
  2.375 m is legal, a paint quantity of 2.5 is not. The unit's `quantity_precision` is the
  authority; `whole_units_only` is the per-group whole-unit rule on top of it.
- All arithmetic is `f64`; rounding is `f64::round`, which rounds **half away from zero**
  (`0.5 → 1`, `-0.5 → -1`). Rust's `f64::round` has exactly that behaviour, so no hand-rolled
  rounding helper is needed.
- **Bounds.** Inputs must be finite, `measure` and quantities are checked with
  `is_finite()` before any multiply, and every intermediate product and every result must stay
  within the **safe-integer range** (`|value| <= 2^53`, so the paise figure survives the JSON
  round-trip to the frontend without precision loss). An absurd input is rejected with a
  validation error, never clamped. Overflow and half-tie behaviour are pinned by tests (§13
  Phase 1). The exact rational arithmetic of the superseded plan is **not** reintroduced: there
  is no `Rat` type in this design, and no path may import one.

Derived values — **all basis formulas in this section are scoped to `per_basis` mode; the formula depends on the authoritative `rate_basis` mode** (D59, §9.2):

```
per_basis mode:  line_total_paise = round(basis_qty  × basis_rate_milli / 1000)
                 effective_paise  = round(basis_rate_milli × measure / 1000)  // per sell unit, display/cache only, per_basis only
per_piece mode:  line_total_paise = round(piece_qty  × piece_rate_milli / 1000)
                 effective_paise  = round(piece_rate_milli / 1000)             // per sell unit, per_piece only; no measure multiplication
```

A per-sheet price can sometimes be converted exactly and sometimes not.
`₹1 920.00` over 32.000 sqft **is** exact: `192_000_000 / 32 = 6_000_000` milli-paise per sqft.
The non-exact case is e.g. `₹1 000.00` over 32.400 sqft (§5.3). Whether or not exact, the
conversion is **not** attempted for the authoritative value: the mode the
cashier edited is stored, and the other form is a rounded **display only**. The catalogue rule
for measured groups stays the basis rate (§5.2, D7); a per-piece edit at the counter is the
exception, and its snapshot records which form it took.

`basis_qty` is the line quantity in the group's basis unit; `piece_qty` is the piece count. For
a per-unit group they coincide.

**Binding test table (canonical form).** Every rate below is written in **milli-paise**, and
every result is in **paise**. This table is the contract the resolver is tested against; it
restates the owner's pinned examples in the one canonical unit so that no row can be read two
ways.

| Case | Rate basis | Rate | Rate in milli-paise | `measure` | Qty | Effective paise | Line total paise |
|---|---|---|---|---|---|---|---|
| Square foot, group rate | `per_basis` | ₹60.00 / sqft | `6_000_000` | 32.000 sqft | 64.000 sqft (2 sheets) | 192 000 (₹1 920.00 / sheet) | **384 000** (₹3 840.00) |
| Square foot, axis-value rate | `per_basis` | ₹75.00 / sqft | `7_500_000` | 32.000 sqft | 32.000 sqft (1 sheet) | 240 000 (₹2 400.00 / sheet) | **240 000** (₹2 400.00) |
| Sub-paise rate | `per_basis` | 1.235 paise / sqft | `1_235` | 32.000 sqft | 32.000 sqft (1 sheet) | **40** | **40** (round-half-away-from-zero on 39.52) |
| Per piece edit | `per_piece` | ₹1 920.00 / sheet | `192_000_000` | 32.000 sqft | 2 sheets | 192 000 | **384 000** |
| Per unit | `per_basis` (= per piece) | ₹850.00 / can | `85_000_000` | none | 3 cans | 85 000 (₹850.00 / can) | **255 000** (₹2 550.00) |

Reading the three owner-pinned examples against this table: the square-foot group example
("6000 x 32 = 1920") is the **₹60.00 / sqft** rate quoted in paise (`6 000` paise/sqft) over a
32.000 square-foot sheet, giving `192 000` paise = **₹1 920.00** per sheet; the axis example
("7500 -> 2400") is the same shape at **₹75.00 / sqft**; the third ("milli 1235 x 32 -> 40") is
already in milli-paise and is the rounding case — `round(32.000 × 1 235 / 1000) = round(39.52) =
40` paise. In canonical form the first two rows are `6_000_000` and `7_500_000` milli-paise; the
third is unchanged at `1_235`.

### 5.3 The one-rounding rule

**The line total is computed from the matching quantity and rate mode, once** (`per_basis`: basis quantity × basis rate; `per_piece`: piece quantity × piece rate). It is never computed
as `qty_sheets × effective_paise`, because `effective_paise` is already a rounded number and
composing two rounded numbers rounds twice. This is the point of the whole section: one rate
unit, one rounding, at the line boundary (D10).

Concretely, for plywood at ₹60.00 per square foot with a 32.000 square-foot sheet:

```
rate_milli_paise      = 6_000_000            (₹60.00 = 6 000 paise = 6 000 000 milli-paise)
effective_paise       = round(32.000 × 6 000 000 / 1000) = 192 000 paise  = ₹1 920.00 per sheet
line_total (2 sheets) = round(64.000 × 6 000 000 / 1000) = 384 000 paise  = ₹3 840.00
```

2 × 192 000 = 384 000 here, so the two agree in this case. They do **not** always agree, and
when they do not, the line total wins. The clean case is a per-sheet price with **no exact
per-square-foot milli-paise form**: ₹1 000.00 = 100 000 paise = 100_000_000 milli-paise
over a 32.400 sqft sheet is `100_000_000 / 32.4 = 3_086_419.753...` milli-paise per square
foot — not an integer, not
representable. Dividing is therefore never attempted: the edit is stored in the mode the
cashier chose, and the total is computed once, in that mode. The line total is authoritative;
the converted other form is a display and cache value only.

### 5.4 The sites that must change together (D11)

D11 names four sites. This table lists them first, then the additional sites the same rule
reaches.

| Site | Line | What it does today | What it must do |
|---|---|---|---|
| Rust `line_value` | `src-tauri/src/commands/sales/helpers.rs:196-199` | `round(qty × price)` then subtract the line discount | Branch on the line's stored `rate_basis`: `round(basis_qty × basis_rate_milli / 1000)` or `round(piece_qty × piece_rate_milli / 1000)`, then subtract the line discount |
| Rust `cmd_preview_cart_total` | `helpers.rs:240-255` | Recomputes `round(qty × price)` per line for the preview | Same rule, so the preview cannot drift from the saved bill |
| Rust return path | `src-tauri/src/commands/sales/return_sale.rs`, `load_refund_lines`, `create_sale_return` | Allocates bill discount by prefix difference and applies a cumulative cap | Preserve the behavior using original stored net and return snapshots (§9.4) |
| PDF receipt | `src/pos/print.ts:206` | Recomputes a line value | Read stored sale and return totals for posted documents |

**Additional sites the same rule reaches, which the frozen list did not name.** These were found
while reading the code and must be in the same change or the arithmetic will drift between
surfaces:

| Site | Line | Note |
|---|---|---|
| Frontend cart mirror | `src/lib/cartMath.ts:27-34` | `computeLineValue` mirrors `line_value` today. It stays a mirror, but it has to mirror the *new* rule. |
| Thermal receipt | `src/pos/sales/printReceipt.ts:76` | Uses `computeLineValue`, so it follows the mirror. |
| Thermal receipt, return lines | `src/pos/sales/printReceipt.ts:239` | `Math.round(it.qty * it.refund_paise)` — a separate expression of the same formula. |
| Return cap helper | `src/pos/sales/refundable.ts`, `refundQuote` | Already mirrors cumulative entitlement using `refund_net_paise` and `refunded_paise` when available. Keep the preview aligned with the snapshot-based server cap. |
| Sale detail / return detail pages | `src/pos/sales/SaleDetailPage.tsx:259`, `src/pos/sales/ReturnDetailPage.tsx:151`, `src/pos/sales/ReturnPage.tsx:140`, `:476` | All read through `computeLineValue`. |

### 5.5 Where the cache is written, and where it is not

`items.retail_price_paise` and `items.cost_paise` become the **effective per-sell-unit cache**
(D9). Exactly one function writes them: the resolver's caller. Today three places write them —
`create_item` (`src-tauri/src/commands/items.rs:646`), `update_item` (`:715-719`) and the inward
MRP write (`src-tauri/src/commands/purchases.rs:427-432`). All three become resolver calls.

The cache is for display and labels only. Do not use it for line totals or valuation.
Keep missing separate from explicit zero; a display default is not a pricing input.

**Cache recomputation is one transaction.** When a group rate, an axis-value rate or a variation
override changes, **every affected variation's cache is recomputed in the same transaction** as
the rate change, through the resolver. There is no lazy refresh and no background job:
a rate that has been saved but whose caches have not been recomputed is a half-written state,
and the shop would display a price that does not match the rate it is about to bill. The
recomputation walks the group's variations and writes each cache from the resolver —
variation override, else axis, else group, per D7 — in one commit.

One consequence has to be handled explicitly: `stock_health_summary` values stock as
`SUM(total_qty * i.retail_price_paise)` (`src-tauri/src/commands/reports.rs:894`). For a
per-unit group, `total_qty` is pieces and the cache is per piece — fine. For a measured group,
`total_qty` is square feet and the cache is **per sheet** — so the valuation is wrong by the
sheet factor. Valuation therefore **branches on the price basis** (O3, decided; §10.2): a
measured group is valued using its basis quantity and rate, a per-unit group using its piece
quantity and per-unit rate. This is
risk R7 and it is a required change, not an optional one.

**Every `qty × cache` expression site must be found and classified.** The same
wrong-by-the-sheet-factor shape appears wherever a quantity in basis units is multiplied by a
per-sell-unit price. The sites found in the current tree are `reports.rs:178` (the stock group
rollup), `reports.rs:894` (the stock health summary) and `reports.rs:1172` (a further
aggregate), plus the analytics aggregates in §10. Each one is converted to the basis-branch
shape or deleted; none may be left reading the cache against a basis quantity.

### 5.6 Per-variation price versus group price on screen (D28)

The POS pop-up card shows a price **only when the price is a per-variation price**. Concretely,
the resolver's source for that variation must be `RateSource::Variation`. A variation whose
price comes from its axis value or from its group shows no price on the card, because the number
depends on the size or on the group, and the card is the wrong place to explain that. The
customer-facing price, when it matters, is shown in the cart line after the variant is chosen.

For plywood this means the pop-up shows no price (the rate is on the thickness axis), and the
cart line shows the per-sheet effective. For paint the pop-up shows the price (the rate is per
variation).

### 5.7 The price-edit audit trail (D31)

Every price a cashier changes on a sale line is recorded. The record holds the original price,
the edited price, the user and the time, and it is attached to the sale line so the owner can
review it.

For permitted prices (§9.1), this trail is the **only** control on price editing: there is no floor, no warning
and no approval step, so the log is what makes the change attributable and therefore
reviewable.

**DECIDED (O4).** The log is a **separate table**, `sale_price_edits`, **one row per edit**:

```sql
CREATE TABLE sale_price_edits (
  id                      INTEGER PRIMARY KEY AUTOINCREMENT,
  sale_id                 INTEGER NOT NULL REFERENCES sales(id) ON DELETE RESTRICT,
  sale_item_id            INTEGER NOT NULL REFERENCES sale_items(id) ON DELETE RESTRICT,
  item_id                 INTEGER REFERENCES items(id) ON DELETE RESTRICT,
  piece_qty               REAL    NOT NULL CHECK(piece_qty > 0),
  basis_qty               REAL    NOT NULL CHECK(basis_qty > 0),
  measure                 REAL,                       -- NULL for per-unit
  measure_unit_label      TEXT,
  before_rate_milli       INTEGER CHECK(before_rate_milli >= 0),
  before_rate_basis       TEXT    CHECK(before_rate_basis IN ('per_piece','per_basis')),
  after_rate_milli        INTEGER NOT NULL CHECK(after_rate_milli >= 0),
  after_rate_basis        TEXT    NOT NULL CHECK(after_rate_basis IN ('per_piece','per_basis')),
  before_total_paise      INTEGER,
  after_total_paise       INTEGER NOT NULL,
  edited_by               INTEGER REFERENCES users(id) ON DELETE NO ACTION,
  edited_at               INTEGER NOT NULL
);
CREATE INDEX idx_sale_price_edits_sale ON sale_price_edits(sale_id);
CREATE INDEX idx_sale_price_edits_by ON sale_price_edits(edited_by, edited_at DESC);
```

**Only an edited line has a row.** A normal sale line — priced from the catalogue, never
touched at the counter — has **no** `sale_price_edits` row, and that absence is what the owner
reads as "never edited". A rule that required every sale to have a row would invalidate every
normal sale; it is not the rule.

The alternative — three columns on `sale_items` — was rejected because it records only the
**last** edit of a line. Under a log-only rule the trail is the only control on price editing
(§9.2), so losing the intermediate edits would lose exactly the history that makes the rule
auditable.

**The audit write is atomic with the sale.** For an **edited** line, the server resolves the
before-rate from the price offered on the line (or from the previous saved edit), then writes the sale line and its
`sale_price_edits` row **in the same transaction**, with the before/after **milli-paise**
values, the mode, the measure snapshot, the actor and the time. A price-edit row without its
sale cannot exist; a posted sale whose line was edited and lacks its row cannot exist.
Append-only audit rows reference the sealed final snapshots, not the replaceable provisional
line IDs. If no before-price existed, leave the before-rate, mode and total
`NULL`; do not fabricate a zero before-price.

"Every edit" means every **committed saved change** — it does not mean every keystroke in the
price field. **DECIDED (U8): committed saved change, not keystroke.** One row per saved edit,
with milli before/after, the mode and the measure snapshot.

**Append-only, no cascade.** `sale_price_edits` has **no `ON DELETE CASCADE`** from `sales` or
`sale_items` in the audit-meaning sense: deleting a posted sale — which this design forbids — would
destroy the audit. The foreign keys exist for integrity and are `ON DELETE RESTRICT` in effect
(for the sealed sale), so the trail outlives any later catalogue change and any
later price. The trail is append-only by convention and by review; no command updates or
deletes a row in it.

### 5.8 Immutable snapshots of finished documents (D60)

A finalized sale, purchase or return keeps a **snapshot** of what was true when it was made:

Only `sales.status = 'final'` is a posted, returnable sale. `held`, `quotation` and `fbill`
remain provisional, not sealed by the final-sale guards. In particular, the provisional
FBill edit in `src-tauri/src/commands/sales/edit.rs` deletes and reinserts lines; B4 must
adapt its fields without banning that operation.

| Snapshot field | Meaning |
|---|---|
| `entered_qty`, `entered_unit_id` (+ entered unit code/label) | exactly what the operator typed, in the unit they typed it in |
| `basis_unit_id` (+ basis unit code/label), `basis_qty`, `piece_qty` | the basis unit FK and the quantity in basis units and the piece count at commit time |
| `measure`, measure unit label | the conversion measure and unit labels in force on that day |
| `rate_milli_paise`, `rate_basis` (`per_piece` / `per_basis`), `rate_source` | the authoritative rate, mode and source. Applying a customer reference uses `counter_edit` with separate history provenance (§9.6), not a catalogue source. |
| `cost_rate_milli` (nullable), `cost_basis` | the **cost known at commit time**, in the same milli-paise unit and the same one-rounding rule as every other rate (§5.2). **`NULL` means the cost is unknown** — never zero (U1, decided): goods sold before the owner costed them carry an unknown cost, and **later costing never rewrites this snapshot** (§8.5). A cost of **zero** is a real cost (`0` with `cost_basis` set) — the shape free goods carry (U9, decided) — and is not the same thing as `NULL` |
| `gross_paise`, `line_discount_paise`, `net_paise` | the computed totals as committed. A **refund is not on this line** — it lives on `sale_return_lines` with its own quantity, unit, measure, original rate/mode/source and actual refund total. |
| bill discount and allocated line share | Store the committed bill discount and preserve each line’s allocated share for its original refundable net (§9.4). |

The physical receipt's snapshot is written **at receipt, before any owner costing**, and is
**immutable afterwards**: owner completion adds only the economics columns (cost rates, payable,
payment rows) and never edits a physical field. A receipt's physical snapshot therefore survives
completion unchanged, which is how the shop can prove what arrived on the day it arrived.

**History, receipts and reports read the stored totals.** Nothing re-resolves a historical line
against the current catalogue: a later price change, a later axis change, a later unit change
must not alter what an old bill shows. A **refund is computed from the stored snapshot**, never
from the current rate. The cap uses the original stored net and previously returned quantities
and amounts (§9.4), so a later price change cannot change what the shop owes the customer.

---

## 6. Plywood walkthrough

### 6.1 The catalogue

Group: **Plywood**

| Field | Value |
|---|---|
| `stock_unit_id` | square feet |
| `sell_unit_id` | piece (sheet) |
| `price_basis` | `sqft` |
| `whole_units_only` | **on** — whole sheets only at sale and at returns (D16) |
| `retail_rate_milli` (group default) | a fallback rate, used only if a thickness value carries none |
| `cost_rate_milli` (group default) | the group's default buying rate per square foot |

Axes:

| Axis | Position | Values | Rate on the value? |
|---|---|---|---|
| Thickness | 1 | 4, 6, 9, 12, 15, 18, 19 mm (from the `thickness` preset) | **Yes** — each value carries its own retail rate per square foot (D15) |
| Size | 2 | 8x4 ft, 8x3 ft, 6x4 ft, 7x4 ft, 6x3 ft (from the `sheet_size` preset) | **No** — size does not change the rate |

Variations: one per (thickness, size) pair that the shop stocks. For 18 mm and 8x4 ft:

| Variation field | Value |
|---|---|
| `variation_label` | "18mm · 8x4 ft" |
| `dim_length` / `dim_width` / `dim_unit_id` | 8 / 4 / the `ft` unit |
| `measure` | **32.000** square feet per sheet (3-decimal rounding, D14) |
| `retail_rate_override_milli` | `NULL` — the price comes from the 18 mm axis value |
| `retail_price_paise` (cache) | resolved, see below |
| `sku_code`, `barcode` | minted by the existing sequence rules (D24) |

### 6.2 The numbers

Thickness 18 mm carries a retail rate of **₹60.00 per square foot**.

```
rate_milli_paise = 60.00 × 100 paise × 1000 = 6_000_000 milli-paise per sqft

measure (8x4 ft) = 8 × 4 = 32.000 sqft per sheet

effective_paise (per sheet) = round(32.000 × 6_000_000 / 1000)
                            = round(192 000.0)
                            = 192 000 paise = ₹1 920.00
```

The owner-pinned example "sqft group 6000 × 32 = 1920" reproduces exactly under this reading:
6000 paise per square foot (₹60.00) over a 32 square-foot sheet is ₹1 920. The pinned axis
example "7500 → 2400" is the same computation at ₹75.00 per square foot:
`round(32.000 × 7 500 000 / 1000) = 240 000` paise = ₹2 400. This is the axis-value row of
the binding test table in section 5.3.

Selling **2 sheets** of 18 mm 8x4 ft at ₹60.00 per square foot:

```
qty_basis (sqft) = 2 × 32.000 = 64.000
line_total        = round(64.000 × 6_000_000 / 1000) = 384 000 paise = ₹3 840.00
```

Selling **1.5 sheets** is refused: `whole_units_only` is on, and 1.5 sheets is not a whole
multiple of the 32.000 square-foot measure. The refusal happens at the API, not in the UI.

### 6.3 Stock

Stock is booked in **square feet** (D13). Receiving 50 sheets of 8x4 ft:

```
50 sheets × 32.000 sqft = 1 600.000 sqft of stock
```

The UI shows both forms: **"50 pcs = 1600 sqft"** — the derived piece count next to the stored
square footage, exactly as the owner specified.

A stock adjust is how partial damage is handled (D16): **only the owner** may adjust the
square footage down by the damaged area, with a **non-blank reason** (U6).
No sale, return or inward ever creates a fraction of a sheet.

### 6.4 Dimension matching (D14)

When an operator types a size, the system looks for a variation whose dimensions match:

- Both dimensions are converted to a common unit — millimetres — using the registry's factors.
- The comparison is **orientation-insensitive**: 8x4 ft matches 4x8 ft, because a sheet is a
  sheet.
- The tolerance is **0.5 mm per side**. A sheet entered as 2438 x 1219 mm matches the 8x4 ft
  variation (8 ft = 2438.4 mm, 4 ft = 1219.2 mm; the differences are 0.4 mm and 0.2 mm, both
  inside the tolerance).
- On a match, `measure` is **not** computed — the matched variation's stored canonical
  `measure` is used (see below); only a new variation computes `measure` from its dimensions,
  rounded to **3 decimals**.

**Matching uses the variation's existing canonical `measure`.** When an entered size matches a
variation, the variation's stored `measure` is the answer — it is not recomputed from the
entered dimensions, and not overwritten. Recomputing would let a typed 2438 x 1216 mm sheet
silently change the square footage of an article the shop already stocks, and the same physical
sheet would then book different square feet on different days. A `measure` is computed **only
when a new variation is created** (quick-create, §8.3) — never on a match. The tolerance and
orientation-insensitivity are unchanged: **0.5 mm, orientation-insensitive**, so a match is a
match and a non-match is a quick-create.

### 6.5 The rate depends on thickness only

An 8x4 ft sheet and a 6x4 ft sheet of the same 18 mm plywood have the **same** rate per square
foot and different sheet prices (₹1 920.00 and ₹1 440.00 respectively, at ₹60.00 per square
foot). The size axis value carries no rate; the thickness axis value carries the rate. This is
the practical meaning of D15.

---

## 7. Paint walkthrough

### 7.1 The catalogue

Group: **Asian Paints Apex**

| Field | Value |
|---|---|
| `stock_unit_id` | piece (a can) |
| `sell_unit_id` | piece (a can) |
| `price_basis` | `per_unit` |
| `whole_units_only` | **on** — cans are whole |
| `retail_rate_milli` (group default) | a fallback rate for a variation with no override |
| `cost_rate_milli` (group default) | the group's default buying rate per can |

Axes:

| Axis | Position | Values | Rate on the value? |
|---|---|---|---|
| Shade | 1 | the owner's shade list (free text; e.g. "124", "White") | **No** — shade does not change the price in this template |
| Pack | 2 | 200 ml, 500 ml, 1 L, 4 L, 10 L, 20 L (from the `paint_pack` preset) | **No** |

Variations: one per (shade, pack). For shade "124" in 4 L:

| Variation field | Value |
|---|---|
| `variation_label` | "124 · 4 L" |
| `measure` | `NULL` — a per-unit basis has no measure (the resolver requires `measure = None`) |
| `retail_rate_override_milli` | the per-variation price (D20) |
| `retail_price_paise` (cache) | `round(rate_milli / 1000)` |

### 7.2 The numbers

Apex 4 L, shade 124, priced at **₹850.00 per can**:

```
rate_milli_paise = 850.00 × 100 × 1000 = 85_000_000 milli-paise per can
effective_paise  = round(85_000_000 / 1000) = 85 000 paise = ₹850.00 per can
```

Selling **3 cans**:

```
qty_basis (cans) = 3
line_total       = round(3 × 85_000_000 / 1000) = 255 000 paise = ₹2 550.00
```

The same shade in 1 L at ₹220.00 is a **different variation**, with its own SKU, its own
barcode and its own stock. It is not a scaled version of the 4 L can. That is the point of the
Pack axis.

The owner's third pinned example, "milli 1235 × 32 → 40 after rounding", is the rounding test
for a sub-paise rate: `round(32 × 1 235 / 1000) = round(39.52) = 40` paise, which is
`f64::round`'s half-away-from-zero behaviour applied to 39.52. This is the sub-paise row of the
binding test table in section 5.3.

### 7.3 Stock and formulas

Paint stock is in **cans** (D19). Shade formulas and tinting are **untouched** (D22): a formula
keeps its `id_code`, its `with_base` flag and its `base_item_id`, and a with-base formula still
deducts its base item's stock. Because `items` becomes the variation, `formulas.base_item_id`
now points at a **variation** — the specific shade-and-pack article that gets consumed. A
tint formula based on "Apex White 1 L" deducts that variation, not "Apex" as a whole. This is
the correct behaviour and it is a direct consequence of D1; it needs no change to the formula
code (`src-tauri/src/commands/sales/helpers.rs:570-587` already deducts by `base_item_id`).

### 7.4 Stocking a new pack size

The Pack axis values come from the `paint_pack` preset, but an owner can add a value that is not
in the preset — a 2.5 L can, say. Adding the axis value and then the variation is ordinary
catalogue work; nothing about the pricing path changes, because the rate is per variation
either way.

---

## 8. Inward

**Two operations, not one (D58).** An inward is received first and costed later:

1. **Physical receipt** — a stocker (or cashier, or owner) records what physically arrived and
   **posts stock**. No cost, no payable, no payment. The bill is in state `received` and is
   known to be awaiting costing.
2. **Financial completion** — the owner enters the cost rates, the economics and any payment,
   moving the bill to `finalized`.

There is **no silent zeroing of paid goods**: a purchase cannot be finalized until its costs
and payable are complete. Stock may sell before costing (U1; §8.5).

### 8.1 Three entry modes (D18)

The vendor decides how they bill. The inward screen therefore has three modes, and the mode is
**remembered per vendor** in a database table so the operator does not choose it every time.

```sql
CREATE TABLE vendor_inward_prefs (
  vendor_id     INTEGER PRIMARY KEY REFERENCES vendors(id) ON DELETE CASCADE,
  entry_mode    TEXT    NOT NULL DEFAULT 'pieces'
                  CHECK(entry_mode IN ('pieces','sqft','dimensions')),
  dim_unit_id   INTEGER REFERENCES units(id) ON DELETE NO ACTION,  -- for 'dimensions'
  updated_at    INTEGER NOT NULL,
  updated_by    INTEGER REFERENCES users(id) ON DELETE NO ACTION
);
```

| Mode | The operator types | The system derives |
|---|---|---|
| `pieces` | number of sheets | square feet = pieces × the variation's `measure` |
| `sqft` | total square feet | sheets = sqft ÷ `measure`, must be whole (D17) |
| `dimensions` | length × width (+ unit) | `measure` from the dimensions, sheets = qty, square feet = qty × `measure` |

The mode is a **default**, not a constraint: the operator can switch modes on any bill. It is
remembered so the common case is one click. A vendor with no stored preference starts in
**pieces** (O12, decided) — the first mode in D18's ordering, and the only one that cannot be
rejected by the whole-unit rule.

### 8.2 The whole-unit rule at inward, and the rejection rule (D17)

Validation is **basis-specific, never generic** (see §5.2): `per_unit` quantity must be an
integer count with no `measure` (validate per-unit count stock); a measured whole-piece line's
piece count must be an integer and its basis quantity is derived as `pieces × measure`;
a metre/kg line's quantity is fractional at the unit's `quantity_precision`. That basis-specific
validation is the whole rule — no generic “additionally a whole multiple of `measure`” on top of
it (D17's sqft rejection is the measured case above). A group with the flag off (a cut-to-length
item, a weighed item) accepts any quantity its unit's precision allows.

**Inward rejects a non-conforming line.** In `sqft` mode, a bill of 1 610 square feet against an
8x4 ft variation (32.000 square feet per sheet) is refused: 1 610 ÷ 32 = 50.3125, not whole.

**What the operator must do before posting (U7, decided).** The line is **not postable** until
the mismatch is **corrected**:

- **Correct the quantity or vendor bill first.** Re-entering a verified quantity in pieces
  is not permission to ignore a mismatch on the vendor bill.
- **The draft is retained.** A rejected line does **not** discard the operator's work. The
  inward draft keeps the entered quantity, the entered unit, the vendor, the bill number and
  every other field, and the operator returns to the **same draft** to make the correction. A
  rejection never silently empties the form and never silently drops a line.
- **Nothing is rounded.** The vendor's figure is never rounded, truncated or absorbed into the
  nearest whole number. The measure precision rule handles numerical tolerance only, not a
  vendor discrepancy.

This is the owner's chosen behaviour — reject, do not round, do not silently truncate the
vendor's bill, and do not lose the operator's draft while they fix it.

The rejection applies to every entry mode, not only `sqft`:

| Mode | What is rejected | What the operator does |
|---|---|---|
| `pieces` | a fractional sheet count (2.5 sheets) | re-enter a whole count |
| `sqft` | a square-foot total that is not a whole multiple of `measure` (1 610 sqft of 32.000 sqft sheets) | correct the quantity or bill before posting; re-enter the verified whole count in pieces where appropriate |
| `dimensions` | a sheet count that is not whole | re-enter a whole count |

The **quick-create path** (section 8.3) is the escape hatch for a size the shop does not stock:
the operator creates the variation first, then enters a whole quantity of it.

Because `measure` is stored to 3 decimals, the whole-unit check needs a tolerance of half a
milli-square-foot rather than an exact comparison; that is implementation detail, recorded in
risk R6.

### 8.3 Quick-create for an odd vendor size (D17)

If a vendor sells a size the shop does not stock (a 5x5 ft sheet, say), the operator can create
the variation inline from the inward screen **without setting a price**. Stocker and cashier may do this.

- The new variation gets its SKU and barcode from the existing sequence rules.
- It starts with a **missing catalogue price**, distinct from an explicit zero and from an
  inherited rate. The stocker or cashier supplies no price or cost (D44, D46).
- Unknown cost stays unknown, not zero.
- Its `measure` comes from the entered dimensions, rounded to 3 decimals, and is computed
  **only here** — never on a match (§6.4).

**A variation with a missing price is visible in the POS and the counter supplies the price
(U11, decided).** It appears in the pop-up like any other variation. When it is added to the
cart, the line carries a visible **"enter price"** prompt, and the bill **cannot be saved** until
a price is entered. A **cashier's** entered price must be **positive**; only the **owner** may
enter an explicit **zero** price (§9.1). This supersedes the earlier rule that hid a
zero-priced variation from the POS and the earlier server-side rejection of a sale line for an
`is_unpriced` variation.

**The owner's "needs price" list is a worklist, not a gate.** It lists variations with a
quick-create pending marker or no resolved catalogue rate, grouped by group and ordered by
creation time. A stocker can finish the inward; a cashier or owner can sell at a
counter-entered price. No owner sale approval is required (§9.1).

**B2 catalogue price application** (`src-tauri/src/commands/item_groups.rs`, `store_group`,
`store_axis_value`, `store_variation`, `cmd_list_needs_price`): applying a concrete retail
rate at group level clears pending markers across that group. Applying one to an axis value
clears markers only on its member variations. Explicit zero is concrete; clearing a group
or axis rate with `null` does not clear markers. On a variation, explicitly setting the
retail override to `null` clears its marker and opts into inheritance. If no inherited rate
resolves, the variation still appears on the worklist. These are owner catalogue operations,
not permission checks on counter-entered prices.

### 8.4 Cost entry (D33, D34)

Cost is entered **per piece or per square foot**. A **bill-total mode is not offered** — the
operator must enter a rate, so that every line's cost is comparable and so that the cost is
attributable to a specific article.

**The entered RATE is authoritative; the server derives the total** (D34). Today's
`purchase_total` already recomputes `round(qty × unit_price)`
(`src-tauri/src/commands/purchases.rs:247-252`); the correction is that the total is **never**
an entered value. There is no bill-total entry mode, so there is no entered total to preserve —
the rate goes in, the server computes the line total once, in the rate's own basis (§5.2).

For a measured group the cost rate is a square-foot rate and the quantity is square feet, so
the line cost is `round(sqft × cost_rate_milli / 1000)` — the same resolver path with the cost
rate.

The two inward rules interact in one place, and the order is fixed:

1. **The quantity is validated first** (section 8.2). A line whose quantity is not a whole
   multiple of `measure` is rejected before any cost arithmetic happens, so a rejected line
   never produces a partial cost figure.
2. **Then the cost rate is resolved and the line total is computed** once, from the entered
   rate and the accepted quantity.

There is no third path: a bill-total entry does not exist, so there is nothing that could
bypass the whole-unit check by arriving as a pre-computed amount.

### 8.5 Two states, one bill (D38, D58)

| State | Meaning | Who writes it |
|---|---|---|
| `received` | Goods physically in the shop; stock posted; **cost and payable not yet entered** | the receiving operator (any signed-in role) |
| `finalized` | Financially complete: costs, economics and payable are real | the owner |
| `cancelled` | Voided, with a mandatory reason | the owner |

The CHECK becomes `IN ('received','finalized','cancelled')` (`schema_final.sql:496-497` today
allows `open`, and the insert never sets a status at all — `purchases.rs:412-417` — so every
bill sits at the `open` default and nothing anywhere reads it).

**Zero payable, qualified.** "No zero-payable finalized purchase" means **no silent zeroing of
paid goods**: a bill for goods that cost money may not be finalized with a zero payable by
omission or by overwriting an existing cost. It does **not** mean every finalized payable must
be non-zero. **Free goods and opening stock are their own receipt classifications** (U9,
decided — §8.5a), so those receipts are not purchases silently priced at zero.

### 8.5a The three receipt classifications (U9, decided)

Every inward record carries one `receipt_kind`, separate from lifecycle status. The kind
determines which economics the owner must complete:

| Classification | What it means | Cost the owner completes | Payable |
|---|---|---|---|
| `purchase` | Ordinary goods bought from a vendor | **Complete.** Every line has an owner-entered cost before the bill may be finalized. | Actual bill economics, never a silent zero from missing costing. |
| `free` | Goods received free of charge | **True zero.** Every line's cost is genuinely `0`. | No vendor payable. |
| `opening` | Stock the shop already had when the books started | **Owner value, or explicitly unknown.** The owner enters a value per line, or marks the line's cost explicitly unknown. | No vendor payable. |

**"Explicitly unknown" is a value, not an absence.** An opening-stock line whose cost the owner
declines to state is recorded as **unknown** — the same `NULL`-means-unknown shape as an
uncosted sale line (§5.8) — and **not** as zero. A zero cost and an unknown cost are different
facts and the schema keeps them different (§11.3).

**Owner completion does not repost stock.** When the owner finalizes a `received` bill, only the
financial columns change (line costs, economics, payable, payment rows). The stock movements
were written at receipt and are never written again — a second posting would double the stock,
and a zeroing pass would be the silent cost wipe D58 forbids. **An existing cost or vendor
payable is never silently zeroed**: a correction to an already-finalized bill is a void and a
re-entry (§8.7), not an in-place zeroing.

**Goods sold before they are costed (U1, decided).** A `received` bill has stock on the shelf, so
it **may be sold**. The rule is decided, not open:

- **The sale is allowed.** Receiving goods and selling them are independent operations; the
  counter is not blocked by an incomplete bill behind the stock.
- **The cost snapshot is `NULL` = unknown, never zero.** The sale line records the cost it knew
  at commit time (§5.8). If the goods were not yet costed, that field is `NULL`. Zero would be
  a cost, and a wrong one.
- **Reports show the missing cost.** A margin report over a period containing such sales
  **shows them as cost-unknown** — the line is present, its revenue counts, and its cost is
  displayed as unknown rather than silently dropped or silently zeroed.
- **Later costing never rewrites the sale's recorded margin.** When the owner later completes
  the costing, the purchase line gains a real cost; the **sale's snapshot does not change** and
  the sale's recorded margin stays as it was recorded. There is **no retroactive join** from a
  sale to a later-finalized purchase line, and no re-attribution of cost to a sale that was made
  before the cost existed. A sale made before its cost existed has **no margin, ever** — and the
  report says so explicitly rather than hiding the sale or inventing a number.

**Mixed stock: determine cost availability from the picked bins.** In the sale write
transaction, before each deduction, replay the existing signed stock ledger for the picked
variation and location. Replay forward in movement-ID order, matching the floating-point
addition order in `stock_movements_ai` (`src-tauri/src/db/schema_final.sql`). The replay must
match both the stored balance and `last_movement_id`; if it
does not, the picked bin's cost is unknown.

The latest **exact** running-balance zero is a potential reset for unknown-cost stock. After
the reset (or from the beginning if there is no reset), a pending or unknown-cost inbound
source makes the bin's cost unknown. Unknown-cost returns, imports and adjustments can
reintroduce that condition. A partial withdrawal cannot prove unknown-cost stock was exhausted.
Do not use an epsilon to infer depletion: a nonzero residue stays conservative. If any
selected bin has unknown cost, the whole sale line snapshots unknown cost. Unpicked bins
do not affect the line.

Completion can resolve a source for **future sales only**; prior sale snapshots do not change.
Even when all picked sources are known, a sale needs the latest finalized, non-cancelled cost
reference. Header discount, freight and tax stay out of that reference. This is not lot
costing. Use the existing ledger; defer a schema watermark unless profiling shows a need.

**Integration cases:** Check single-bin and split-bin picks, exact depletion versus a nonzero
residue, replay mismatch, and unknown inbound sources after depletion. Exercise repeated sale
rows against the same bin in one transaction and verify rollback leaves neither deductions nor
sale snapshots. Cover `free` (known zero), `opening` (owner value or explicit unknown), and
completion that resolves only future sales.

**Current cost and landed cost (U3, decided).** Two rules, both about what the variation's cost
means:

- **The variation's cost updates to the latest finalized line cost.** When the owner completes
  the costing of a purchase line, that line's cost rate becomes the variation's current cost.
  The next sale of that variation snapshots the new cost. The write path is the same one the
  resolver uses (§5.5): the purchase completion writes the cost source, the resolver recomputes
  the affected variation's cache in the same transaction.
- **Header discount, freight and tax are never landed into the unit cost.** The bill's discount,
  freight and tax stay **header economics** (§8.6). The cost of a line is the cost of the goods
  in that line, in that line's basis. There is **no landed-cost allocation** in this design: no
  per-unit share of freight, no per-unit share of tax, no discount amortised into the unit
  cost.

### 8.6 Bill economics (D35, D36, D37)

All of this happens at **financial completion**, by the owner. A physical receipt carries none
of it.

| Element | Rule |
|---|---|
| Bill discount | A plain amount on the header, in paise. |
| Freight | **Its own column** (`purchases.freight_paise`), not folded into the discount. |
| Tax | **A plain amount** (`purchases.tax_paise`). GST is handled outside the app and is **not** computed here (D35). |
| Grand total | **Computed by the server**: `subtotal − discount + freight + tax`. |
| Paid now | Writes a **`vendor_payments` row** carrying `purchase_id` (D36). **Requires a vendor** and a **validated amount and tender** — no vendor, no paid-now. Today `vendor_ledger.rs:213` always writes `purchase_id = NULL`, so this is a new path. |
| One location | The bill has **one** location; lines no longer carry their own (`purchases.rs:151`, `:367`). |
| No similar-bill matcher | None (D43). |

`purchases` gains `freight_paise`, `received_at`, `finalized_at`, `voided_at`, `voided_by` and
`void_reason` (section 11).

### 8.7 Void, header history, line fixes (D39, D40, D41)

| Action | Who | Effect |
|---|---|---|
| **Void** | **Owner only**, with a **mandatory, non-blank reason** | Blocks while payment stands. For an unpaid bill, reverse stock and cancel the bill **atomically**. If stock would go negative, do not change stock, bill or ledger. A cancelled bill is excluded from vendor outstanding. |
| **Header edit** (bill number, bill date, notes) | **Owner only** | Amends the header and writes a **header history row** — old value, new value, user, time — so an amended bill number can always be traced |
| **Line fix** | — | **Void and re-enter.** There is no line-level edit, so a wrong line can never leave a half-corrected ledger behind. |

A void reverses stock with a compensating `stock_movements` row, not by deleting rows — the
ledger is append-only by trigger (`schema_final.sql:467-478`) and must stay that way.

**Duplicate-bill check.** A vendor's bill number may not appear twice on a live bill, but a
**cancelled** bill is excluded from that check — so a voided bill's number can be reused on the
replacement bill without tripping the duplicate guard. Today the check exists
(`purchases.rs:387-398`) but no bill is ever cancelled, so the exclusion has never been
exercised.

**Paid receipts and void (U4, decided).** A bill that has already been **paid** may **not** be
voided until the owner **explicitly reverses the payment**. Void does not itself reverse payment
or choose a payment disposition.

- **The void is blocked, not deferred.** The void command refuses a paid bill and says so. The
  owner first performs an explicit **payment reversal** on that bill, which writes the
  reversing entry against the vendor payment; only then does the void become available.
- **An unpaid void reverses stock atomically.** If reversal would drive a bin negative,
  the whole void fails without changing stock, bill status or ledger.

### 8.8 Roles at inward (D44, D45, D46, D47, D48, D58)

| Operation | Owner | Cashier | Stocker |
|---|---|---|---|
| **Physical receipt** — post stock, no economics | ✅ | ✅ | ✅ |
| **Financial completion** — costs, economics, payable, payment | ✅ | ❌ | ❌ |
| Void a bill | ✅ | ❌ | ❌ |
| Edit a bill header | ✅ | ❌ | ❌ |

**Receive first (D58).** The physical receipt is a stock operation: it posts stock movements
and nothing else, so a stocker can receive goods with no cost, no payable and no payment
anywhere in the request — there is nothing for the server to strip because there is nothing
financial in the payload. The financial completion is a **separate owner operation** that
writes the costs, the economics and the payment rows, and **does not repost stock** (§8.5).

| Role | Physical receipt | Financial completion | Cost / MRP |
|---|---|---|---|
| Owner | yes | yes | entered at completion, per piece or per sqft, MRP through the resolver (D47) |
| Cashier | yes | no | blind to the last cost and to vendor prices (D45, D50); `cmd_last_cost` stays owner-only |
| Stocker | **yes** | no | quantity only — a receipt carries no economics |

Two ACL consequences the implementation must carry:

1. `cmd_create_inward` is currently **cashier**-level (`commands.toml:141`). For D44 to hold it
   must become **stocker**-level in `commands.toml` and in `COMMAND_ACL`
   (`src-tauri/src/security/ipc_auth.rs:546-548`), and the drift test
   (`ipc_auth.rs:1400-1439`) must pass. The physical-receipt command and the
   financial-completion command are **different commands** with different minimum roles.
2. The **server**, not the UI, is what keeps economics out of a receipt. Today's inward gates
   only MRP (`purchases.rs:551-553`) and does not gate cost at all; under receive-first the
   receipt payload simply has no cost or payment field, so a stale frontend has nothing to post.

MRP at financial completion goes **through the resolver** (D47), so an MRP entered per square
foot lands in the right basis and the cache is written by the one writer.

---

## 9. Sale / POS

### 9.1 Search, the exact-barcode path and the variation pop-up (D27)

Three ways to pick, and they must not be confused:

| Path | What happens |
|---|---|
| **Search by group** (name, brand, shade) | Returns **groups**. Picking a group opens the pop-up of its variation cards. |
| **Search by variation** (SKU, variation label) | Returns **variations** directly. Picking one adds it to the cart — no pop-up. |
| **Scan an exact barcode** | Resolves to **one variation** and adds it directly. No pop-up, no group step. |

**Exact scan needs the B2 full item projection.** The cashier `ItemLookup` returned by
`lookup_item` is intentionally compact; its paise display cache cannot distinguish missing
from explicit zero and it does not include the measure. Before adding an exact-scan hit to
the POS cart, load `get_item(id)` or use an equivalent full resolver projection. Use
`rates.has_catalogue_rate`, the resolved rate and the measure, not cache truthiness
(`src-tauri/src/commands/items.rs`, `lookup_item`, `get_item`, `row_to_item`).

Picking a group opens the pop-up of cards, in the existing `InlineDialog`
(`src/components/ui/InlineDialog.tsx`) — no new dialog pattern. The pop-up is **keyboard
operable**: **ArrowUp/ArrowDown** move between cards, **Home/End** jump to the first/last card,
**Enter** picks the focused card, **Escape** closes it, and **focus returns to the search input**
that opened it. The existing keyboard tests for the search input pattern
(`tests/frontend/ItemSearchInput.keyboard.test.tsx`) are the template for the new tests.

Each card shows:

- the **variation name** (`variation_label`),
- the **unit**,
- the **stock**,
- the **price**, **only when the price is a per-variation price** (D28, section 5.6).

Out-of-stock cards are **greyed out and cannot be added** (D29), which matches the existing
negative-stock guard (`schema_final.sql:460-463`) instead of fighting it.

A missing catalogue price does not hide a variation in group search, direct search or barcode
lookup. Show **“Enter price”** for the selected line, even if customer history can suggest a
rate (§9.6). Only the owner can set or change a catalogue price. A counter entry does not
change the catalogue or clear the owner’s needs-price worklist (§8.3).

**Inward does not inherit the POS stock rule.** The inward screen must **not** block a
zero-stock card or a zero-stock variation: receiving goods into an empty bin is the normal
case, and a picker that refuses zero stock would make receiving impossible. The grey-out rule
is a POS rule only. **Insufficient whole-sheet stock blocks the POS card** — a plywood
variation with 1 600 sqft in stock cannot take a 51-sheet (1 632 sqft) sale line, and the card
says so.

**Save requires explicit price entry when catalogue price is missing (U11).** The server
rejects a missing entry rather than defaulting it to zero or accepting a suggestion silently.
A cashier must supply a positive rate; only the owner may sell at an explicit zero rate.
Enforce this on every finalization path, not just in the picker. Record the entered rate as
`counter_edit`, with a missing before-price in the audit if no price existed (§5.7).

A group with a single hidden default variation never opens the pop-up — the item is added
directly, which keeps the simple-item path exactly as fast as it is today.

### 9.2 Price editing by the cashier (D30, D31, D59)

The owner and cashier may edit a price on a cart line. Within the role and price-entry rules
in §9.1, price editing is **log-only**:

- **no floor block** — no minimum rate, no minimum margin, nothing that refuses the edit;
- **no warning** — no toast, no inline caution, no confirmation step;
- **no approval step** — no owner PIN, no hold, no second signature;
- **every edit is logged** (section 5.7) and the log is reviewable by the owner.

This is a deliberate loosening of today's rule, which locks the rate for non-owner users on
final bills (`src/pos/sales/Cart.tsx`, `priceLocked`). For a permitted edit, the audit trail
records original price, edited price, user and time, on the sale line. The
owner can therefore see **what** was changed and **who** changed it, even though the owner
cannot prevent it and the cashier gets no signal that the change was unusual.

**For a measured item the edit has two forms (D59).** The cashier edits either:

- a **per-sheet price** (₹ per piece), or
- a **per-square-foot rate** (₹ per sqft),

each **clearly labelled** so there is no guessing about which number is being typed. The other
form converts through the snapshot `measure`, and the **exact total previews** before the edit
is saved — the cashier sees the paise figure the line will carry, not a rounded hint. The
conversion is the shared `price_line` arithmetic module's arithmetic, not the catalogue
resolver and not a second formula in the UI (§5.4: the frontend stays a mirror). Which form the line carries is what the snapshot records (§5.8).

There is no third form: a bill-total entry does not exist at the counter either (D34, §8.4).

### 9.3 Whole-sheet enforcement (D16)

Validation is **basis-specific, never generic** (see §5.2): `per_unit` quantity must be an
integer count with no `measure` (validate per-unit count stock); a measured whole-piece line's
piece count must be an integer and its basis quantity is derived as `pieces × measure`;
a metre/kg line's quantity is fractional at the unit's `quantity_precision`. That basis-specific
validation is the whole rule — no generic “additionally a whole multiple of `measure`” on top of
it. The check is server-side. For plywood in pieces that means whole sheets; in square feet it
means a whole multiple of the sheet's square footage.

### 9.4 Returns (D16)

Basis-specific validation, same as at sale (§9.3): `per_unit` integer/no `measure`; measured
integer pieces with derived basis; fractional metre/kg per precision. The return path
(`src-tauri/src/commands/sales/return_sale.rs`, by path+function)
currently refuses fractional quantities only for units that are not `mtr` or `kg`,
which is the old unit-string rule. The new rule applies whether the return is expressed in
pieces or in square feet.

**Discounts and cumulative cap (U2).** Preserve the live prefix-difference allocation of bill
discount across lines and the cumulative pro-rata refund logic
(`return_sale.rs`, `load_refund_lines` and `create_sale_return`; `refundable.ts`, `refundQuote`).
Use the original stored net after line and allocated bill discounts, not a recomputed current
rate. The server applies the pro-rata entitlement through the cumulative returned quantity,
less refunds already recorded, and never permits cumulative refunds above the original stored
net. Persist each actual refund with its own snapshot so subsequent returns and receipts agree.

### 9.5 Receipt display

The receipt shows the two forms the shop thinks in. For plywood:

```
Plywood 18mm 8x4ft          2 pcs (64 sqft)     3840.00
```

For paint:

```
Apex 4L 124                3 pcs                2550.00
```

The quantity line shows the sell-unit quantity and, when the basis differs from the sell unit,
the basis quantity in brackets. This is the same two-form display the stock screen uses
("50 pcs = 1600 sqft", section 6.3), so the operator reads one convention everywhere.

The PDF receipt line arithmetic changes with section 5.4 — `src/pos/print.ts:206` and
`src/pos/sales/printReceipt.ts:239` are both in the set.

### 9.6 Customer price remembrance (U10)

For the selected customer and exact variation, default to the **latest eligible finalized
sale’s agreed rate**. If the catalogue lists 100 paise and this customer last agreed to
98 paise, use 98 paise, even if an older sale was higher. Walk-ins, new customers and
variations with no matching history use the catalogue alone. If the catalogue has no price,
history is advisory only: §9.1 still requires explicit entry. Only the owner may enter zero.

Use the stored `rate_milli_paise` and `rate_basis` together. A per-piece rate stays per piece;
a per-basis rate stays per basis unit. Do not derive a new rate from discounts, tax, payment,
refunds or rounded totals. A partial return leaves the agreed rate unchanged. Exclude fully
returned, removed, unverifiable or zero-rate lines, incompatible stock units or measures,
quotations, held bills and FBills. Use the newest sale by creation time, then sale ID, then
the last matching line by line order and ID.

Refresh defaults when the customer or variation changes, including on provisional edits.
Do not carry a previous customer's negotiated price to a new customer. Keep custom lines
and saved prices for an unchanged customer. The cashier or owner may renegotiate the rate
without a floor warning or approval. Preserve that edit for the selected customer and log it
on save. Only finalization establishes a new rate for future sales. Discounts stay bill-specific.

**Read and storage contract.** Derive the suggestion server-side from committed sale and return
snapshots keyed by customer and variation (§11.3). The cashier/owner POS read returns the
current suggestion with its basis and source, not the customer’s full history or cost data.
Do not add a writable customer price catalogue or broaden the owner-only `cmd_customer_history`
ACL. Applying a historical rate commits as `counter_edit` with the source line in
`sale_price_edits.reference_sale_item_id`. Never rewrite finalized snapshots or catalogue prices.

---

## 10. Reports and labels

### 10.1 Group rollup with drill-down (D32)

Reports default to the **group** total. Clicking a group drills into its variations.

Today the "group" in the stock report is a brand-or-category bucket:
`stock_groups_query` selects
`COALESCE(NULLIF(b.name, ''), NULLIF(i.category, ''), '(uncategorised)')`
(`src-tauri/src/commands/reports.rs:174-190`), and the UI calls it "By group"
(`src/pos/salesReport/StockReport.tsx:142`). Under the new model the group is
`item_groups.name`, and the brand and category dimensions remain available as separate rollups
rather than being conflated with the product group. That separation is a genuine improvement —
today a brand and a category compete for the same column — but it means the stock report, the
dashboard group summary (`cmd_stock_group_summary`) and the sales breakdown
(`src-tauri/src/commands/reports.rs:426-461`) all change shape.

### 10.1b Reports read stored totals

**Net sales are the original stored totals of posted sales minus the stored refunds.** A report never
recomputes a historical line's value from its quantity and a current price, and it never
re-derives a refund from a current rate. The analytics aggregates must therefore change shape
in two ways:

- **Refunds are stored, not recomputed.** The refund total on a return is the refund actually
  paid for that return, and the net figure is the stored sale total minus the stored refund
  totals — not a fresh multiplication against today's catalogue. The baseline
  `create_sale_return` (`src-tauri/src/commands/sales/return_sale.rs`, around line 549) reduces
  `sales.total`. B4 must remove that reduction and update readers that assumed it; never
  subtract a refund twice or add it back to reconstruct an already-original total.
- **Cancelled documents are excluded from aggregates.** A cancelled sale or purchase contributes
  nothing to a financial aggregate; a cancelled inward receipt still counts in a **physical
  receipt** report for the period it was received, which is a different report from the
  financial one.
- **Unknown cost is visible in owner margin reports.** Include the sale’s revenue but mark its
  cost and margin unknown. Do not treat missing costs as zero or fill them from later receipts
  (§8.5).

**Physical receipt reports are separate from financial purchase reports.** "What arrived" is a
stock report over every bill with **`received_at IS NOT NULL`** — which includes bills later
`finalized` and bills later `cancelled` (a cancelled receipt still arrived; its reversal is a
separate movement, and the report shows both). Filtering on `status = 'received'` would be
wrong on both sides: it would drop finalized goods from the physical record and drop cancelled
receipts entirely. "What we owe" is a financial report over `finalized` bills only. Conflating
them would show a payable for goods the owner has not costed yet, which is exactly the
zero-payable-finalized state D58 forbids.

### 10.2 Valuation of measured groups (risk R7)

**DECIDED (O3).** Valuation **branches on the price basis**:

| Basis | Valuation |
|---|---|
| measured (`sqft`, `metre`, `kg`) | stock in basis units × the **per-basis-unit rate** — for plywood, square feet × the per-square-foot rate |
| `per_unit` | piece quantity × the authoritative per-unit rate, not the item display cache |

`stock_health_summary` (`src-tauri/src/commands/reports.rs:894`) computes
`SUM(total_qty * i.retail_price_paise)` today, which is correct only for a per-unit group. For
a measured group it would value square feet at a per-sheet price — a factor-of-32 error on an
8x4 ft sheet. The branch is therefore a required change, not an optional refinement, and it is
why `effective_paise` in the resolver is defined per sell unit (the cache) while the valuation
uses the basis rate behind it.

### 10.3 Labels per variation (D25)

Labels print **per variation**. `label_print_log.item_id` already references `items(id)`
(`schema_final.sql:890`), and `items` becomes the variation, so the label flow works unchanged
once the catalogue is re-shaped. The label body shows the variation's `variation_label` — for
paint "124 · 4 L", for plywood "18mm · 8x4 ft" — so the printed label identifies the exact
article.

The label print history (`src-tauri/src/commands/label_log.rs:94`, `:140`) and the barcode
preview (`preview_next_barcode`, `commands.toml:88`) are unchanged in shape.

The barcode printed on a label is the **shop's own minted barcode** (D24). It is the only
barcode the system stores on a variation, so a label never carries a code the shop's own
scanner cannot resolve back to a row.

---

## 11. Schema — final shapes

Greenfield (D54): `schema_final.sql` is rewritten in place, and the whole M-INLINE chain
(`src-tauri/src/db/mod.rs:272-1789`), `migrate_text_timestamps_to_ms` (`:1855`) and the N-section
rebuild blocks (`schema_final.sql:1065-1299`) are deleted.

**Two deviations from the frozen schema sketch** are deliberate and are recorded here so a
reviewer sees them:

1. **Timestamps.** The sketch writes a single `ts` column. These shapes use the repository's
   `created_at` / `updated_at` pair (INTEGER epoch-ms), as every table in this repository does —
   `items` at `schema_final.sql:332-333`, `units` at `:172-173`. One column cannot express
   "created" and "updated" separately, and the audit trail, the stock ledger and the backup
   format all assume two. **O8, decided.**
2. **Barcode.** The variation carries **one** barcode column, the shop's own minted code, with
   one unique index on it. No second barcode is stored (D24, §16.1 A3).

### 11.1 Units (section 4.1)

```sql
CREATE TABLE units (
  id                    INTEGER PRIMARY KEY AUTOINCREMENT,
  code                  TEXT    NOT NULL UNIQUE,
  label                 TEXT    NOT NULL,
  dimension_class       TEXT    NOT NULL
                          CHECK(dimension_class IN ('length','area','volume','mass','count')),
  base_code             TEXT,                -- same dimension class; NULL for packaging
  factor_to_base        REAL    CHECK(factor_to_base IS NULL OR factor_to_base > 0),
  quantity_precision    INTEGER NOT NULL DEFAULT 0 CHECK(quantity_precision IN (0,3)),
  is_sellable           INTEGER NOT NULL DEFAULT 1 CHECK(is_sellable IN (0,1)),
  is_purchase_packaging INTEGER NOT NULL DEFAULT 0 CHECK(is_purchase_packaging IN (0,1)),
  -- paired: packaging implies count class, NULL base/factor, not sellable;
  -- non-packaging implies a non-NULL base and a positive factor.
  CHECK(is_purchase_packaging = 0 OR (dimension_class = 'count' AND base_code IS NULL
        AND factor_to_base IS NULL AND is_sellable = 0)),
  CHECK(is_purchase_packaging = 1 OR (base_code IS NOT NULL AND factor_to_base IS NOT NULL)),
  is_preset             INTEGER NOT NULL DEFAULT 0 CHECK(is_preset IN (0,1)),
  is_active             INTEGER NOT NULL DEFAULT 1 CHECK(is_active IN (0,1)),
  created_at            INTEGER NOT NULL,
  updated_at            INTEGER NOT NULL,
  created_by            INTEGER REFERENCES users(id) ON DELETE NO ACTION,
  updated_by            INTEGER REFERENCES users(id) ON DELETE NO ACTION
);
CREATE INDEX idx_units_class ON units(dimension_class) WHERE is_active = 1;

CREATE TABLE unit_presets (
  id          INTEGER PRIMARY KEY AUTOINCREMENT,
  kind        TEXT    NOT NULL CHECK(kind IN ('sheet_size','thickness','paint_pack','carton')),
  code        TEXT    NOT NULL UNIQUE,
  label       TEXT    NOT NULL,
  dim_length  REAL,
  dim_width   REAL,
  dim_unit_id INTEGER REFERENCES units(id) ON DELETE NO ACTION,
  value       REAL,
  sort_order  INTEGER NOT NULL DEFAULT 0,
  is_active   INTEGER NOT NULL DEFAULT 1 CHECK(is_active IN (0,1)),
  created_at  INTEGER NOT NULL,
  updated_at  INTEGER NOT NULL,
  created_by  INTEGER REFERENCES users(id) ON DELETE NO ACTION,
  updated_by  INTEGER REFERENCES users(id) ON DELETE NO ACTION
);
```

### 11.2 Catalogue

```sql
CREATE TABLE item_groups (
  id                INTEGER PRIMARY KEY AUTOINCREMENT,
  name              TEXT    NOT NULL COLLATE NOCASE,
  brand_id          INTEGER REFERENCES brands(id) ON DELETE NO ACTION,
  category_id       INTEGER REFERENCES categories(id) ON DELETE NO ACTION,
  stock_unit_id     INTEGER NOT NULL REFERENCES units(id) ON DELETE NO ACTION,
  sell_unit_id      INTEGER NOT NULL REFERENCES units(id) ON DELETE NO ACTION,
  price_basis       TEXT    NOT NULL
                      CHECK(price_basis IN ('per_unit','sqft','metre','kg')),
  whole_units_only  INTEGER NOT NULL DEFAULT 0 CHECK(whole_units_only IN (0,1)),
  retail_rate_milli INTEGER CHECK(retail_rate_milli >= 0),
  cost_rate_milli   INTEGER CHECK(cost_rate_milli >= 0),
  is_active         INTEGER NOT NULL DEFAULT 1 CHECK(is_active IN (0,1)),
  created_at        INTEGER NOT NULL,
  updated_at        INTEGER NOT NULL,
  created_by        INTEGER REFERENCES users(id) ON DELETE NO ACTION,
  updated_by        INTEGER REFERENCES users(id) ON DELETE NO ACTION
);
CREATE INDEX idx_item_groups_active ON item_groups(is_active, name COLLATE NOCASE);

CREATE TABLE item_group_axes (
  id         INTEGER PRIMARY KEY AUTOINCREMENT,
  group_id   INTEGER NOT NULL REFERENCES item_groups(id) ON DELETE CASCADE,
  position   INTEGER NOT NULL CHECK(position BETWEEN 1 AND 3),
  name       TEXT    NOT NULL,
  created_at INTEGER NOT NULL,
  updated_at INTEGER NOT NULL,
  created_by INTEGER REFERENCES users(id) ON DELETE NO ACTION,
  updated_by INTEGER REFERENCES users(id) ON DELETE NO ACTION,
  UNIQUE(group_id, position)
);

CREATE TABLE item_group_axis_values (
  id                INTEGER PRIMARY KEY AUTOINCREMENT,
  axis_id           INTEGER NOT NULL REFERENCES item_group_axes(id) ON DELETE CASCADE,
  value             TEXT    NOT NULL,
  position          INTEGER NOT NULL DEFAULT 0,
  retail_rate_milli INTEGER CHECK(retail_rate_milli IS NULL OR retail_rate_milli >= 0),
  created_at        INTEGER NOT NULL,
  updated_at        INTEGER NOT NULL,
  created_by        INTEGER REFERENCES users(id) ON DELETE NO ACTION,
  updated_by        INTEGER REFERENCES users(id) ON DELETE NO ACTION,
  UNIQUE(axis_id, value)
);

CREATE TABLE item_variation_values (
  item_id       INTEGER NOT NULL REFERENCES items(id) ON DELETE CASCADE,
  axis_id       INTEGER NOT NULL REFERENCES item_group_axes(id) ON DELETE CASCADE,
  axis_value_id INTEGER NOT NULL REFERENCES item_group_axis_values(id) ON DELETE CASCADE,
  PRIMARY KEY(item_id, axis_id)
);
```

`combination_key` is the **canonical JSON** form of a variation's axis-value combination:
an array in **position order** of `[axis_id, axis_value_id]` pairs, JSON-encoded (IDs, not
free-text values), so membership is collision-safe (no delimiter ambiguity, e.g. `1|23` vs
`12|3`). It exists so SQLite can enforce uniqueness
declaratively: **one variation per combination per group**, membership (every axis present,
each value belonging to that axis) is validated in the same transaction as the insert (§3.4).

`items` becomes the variation table:

```sql
CREATE TABLE items (
  id                        INTEGER PRIMARY KEY AUTOINCREMENT,
  group_id                  INTEGER NOT NULL REFERENCES item_groups(id) ON DELETE RESTRICT,
  sku_code                  TEXT    NOT NULL UNIQUE,
  barcode                   TEXT,
  variation_label           TEXT    NOT NULL,
  combination_key           TEXT    NOT NULL,   -- canonical JSON axis-value combination ("[]" for no axes)
  is_default_variation      INTEGER NOT NULL DEFAULT 0 CHECK(is_default_variation IN (0,1)),
  is_unpriced               INTEGER NOT NULL DEFAULT 0 CHECK(is_unpriced IN (0,1)),
  dim_length                REAL,
  dim_width                 REAL,
  dim_unit_id               INTEGER REFERENCES units(id) ON DELETE NO ACTION,
  measure                   REAL,              -- NULL for per-unit; frozen once referenced
  retail_rate_override_milli INTEGER CHECK(retail_rate_override_milli IS NULL OR retail_rate_override_milli >= 0),
  cost_rate_override_milli  INTEGER CHECK(cost_rate_override_milli IS NULL OR cost_rate_override_milli >= 0),
  retail_price_paise        INTEGER NOT NULL CHECK(retail_price_paise >= 0),
  cost_paise                INTEGER NOT NULL CHECK(cost_paise >= 0),
  promo_price_paise         INTEGER CHECK(promo_price_paise IS NULL OR promo_price_paise >= 0),
  label_line1               TEXT,
  label_line2               TEXT,
  primary_location_id       INTEGER REFERENCES locations(id) ON DELETE NO ACTION,
  sub_location_id           INTEGER REFERENCES sub_locations(id) ON DELETE NO ACTION,
  position                  TEXT,
  min_stock                 REAL    NOT NULL DEFAULT 0 CHECK(min_stock >= 0),
  barcode_format            TEXT,
  is_active                 INTEGER NOT NULL DEFAULT 1 CHECK(is_active IN (0,1)),
  created_at                INTEGER NOT NULL,
  updated_at                INTEGER NOT NULL,
  created_by                INTEGER REFERENCES users(id) ON DELETE NO ACTION,
  updated_by                INTEGER REFERENCES users(id) ON DELETE NO ACTION
);
CREATE UNIQUE INDEX idx_items_barcode ON items(barcode) WHERE barcode IS NOT NULL;
CREATE INDEX idx_items_group ON items(group_id) WHERE is_active = 1;
-- at most one default variation per group
CREATE UNIQUE INDEX uniq_items_one_default ON items(group_id) WHERE is_default_variation = 1;
-- at most one variation per axis-value combination per group
CREATE UNIQUE INDEX uniq_items_combination ON items(group_id, combination_key);

CREATE TABLE item_group_templates (
  id                INTEGER PRIMARY KEY AUTOINCREMENT,
  code              TEXT    NOT NULL UNIQUE,
  name              TEXT    NOT NULL,
  stock_unit_id     INTEGER REFERENCES units(id) ON DELETE NO ACTION,
  sell_unit_id      INTEGER REFERENCES units(id) ON DELETE NO ACTION,
  price_basis       TEXT    NOT NULL DEFAULT 'per_unit'
                      CHECK(price_basis IN ('per_unit','sqft','metre','kg')),
  whole_units_only  INTEGER NOT NULL DEFAULT 0 CHECK(whole_units_only IN (0,1)),
  rate_placement    TEXT    NOT NULL DEFAULT 'group'
                      CHECK(rate_placement IN ('group','axis','variation')),
  created_at        INTEGER NOT NULL,
  updated_at        INTEGER NOT NULL,
  created_by        INTEGER REFERENCES users(id) ON DELETE NO ACTION,
  updated_by        INTEGER REFERENCES users(id) ON DELETE NO ACTION
);

CREATE TABLE item_group_template_axes (
  id          INTEGER PRIMARY KEY AUTOINCREMENT,
  template_id INTEGER NOT NULL REFERENCES item_group_templates(id) ON DELETE CASCADE,
  position    INTEGER NOT NULL CHECK(position BETWEEN 1 AND 3),
  name        TEXT    NOT NULL,
  preset_kind TEXT,
  UNIQUE(template_id, position)
);
```

`is_unpriced` is the quick-create pending marker (§8.3), not a complete test for missing price
or a sale prohibition. Project resolved catalogue availability explicitly; neither display
cache is a source of truth.

The three seeded templates (Paint with Shade × Pack and a per-variation rate, Plywood with
Thickness × Size and a rate by thickness, Simple item with no axes) are **rows** in
`item_group_templates`, not code. A template is editable — its axes, its price basis and its
rate placement can change — and a template never carries a price or a cost, so editing one can
never publish a number the owner has not looked at.

Note the `items.name` column of today (`schema_final.sql:312`) is replaced by
`variation_label` plus the group's `name`; every place that reads `items.name` for display
(`items.rs:777`, `:975`, `:997`, `:1125` and the frontend `Item` type) reads the joined label
instead. The **JSON wire name stays `name`** — derived by join from the group name and the
variation label — so the frontend types (`src/domain/types.generated.ts:26-33`) change shape but
not the field names the UI reads. The stored column is `variation_label`; the wire field is
computed. **O9, decided.**

### 11.3 Sales, purchases, stock

```sql
-- line snapshots (D60, §5.8): what was true at commit time, frozen forever.
-- sale_items: entered quantity/unit, basis + piece quantities, conversion snapshot,
-- authoritative rate + mode + source, cost snapshot, gross/discount/net totals. NO refund column: a refund is
-- not a property of the sale line (see sale_return_lines below).
sale_items.entered_qty          REAL    NOT NULL CHECK(entered_qty > 0),
sale_items.entered_unit_id      INTEGER NOT NULL REFERENCES units(id) ON DELETE NO ACTION,
sale_items.entered_unit_code    TEXT    NOT NULL,
sale_items.entered_unit_label   TEXT    NOT NULL,
sale_items.basis_unit_id        INTEGER NOT NULL REFERENCES units(id) ON DELETE NO ACTION,
sale_items.basis_unit_code      TEXT    NOT NULL,
sale_items.basis_unit_label     TEXT    NOT NULL,
sale_items.basis_qty            REAL    NOT NULL CHECK(basis_qty > 0),
sale_items.piece_qty            REAL    NOT NULL CHECK(piece_qty > 0),
sale_items.measure              REAL,                       -- NULL for per-unit
sale_items.measure_unit_label   TEXT,
sale_items.rate_milli_paise     INTEGER NOT NULL CHECK(rate_milli_paise >= 0),
sale_items.rate_basis           TEXT    NOT NULL DEFAULT 'per_basis'
                                  CHECK(rate_basis IN ('per_piece','per_basis')),
sale_items.rate_source          TEXT    NOT NULL
                                  CHECK(rate_source IN ('variation','axis','group','counter_edit','formula','custom')),
sale_items.cost_known           INTEGER NOT NULL DEFAULT 0 CHECK(cost_known IN (0,1)),
sale_items.cost_rate_milli      INTEGER CHECK(cost_rate_milli IS NULL OR cost_rate_milli >= 0),
sale_items.cost_basis           TEXT    CHECK(cost_basis IS NULL OR cost_basis IN ('per_piece','per_basis')),
sale_items.cost_total_paise     INTEGER CHECK(cost_total_paise >= 0),
sale_items.gross_paise          INTEGER NOT NULL CHECK(gross_paise >= 0),
sale_items.line_discount_paise  INTEGER NOT NULL DEFAULT 0 CHECK(line_discount_paise >= 0),
sale_items.net_paise            INTEGER NOT NULL CHECK(net_paise >= 0),
-- (replaces: unit_type TEXT NOT NULL DEFAULT 'pcs' CHECK(unit_type IN ('pcs','mtr','kg')),
--            price, line_discount)

-- sale_return_lines: retain the original rate, mode and source for traceability.
-- Refund entitlement uses the original stored net (§9.4).
CREATE TABLE sale_return_lines (
  id                    INTEGER PRIMARY KEY AUTOINCREMENT,
  sale_return_id        INTEGER NOT NULL REFERENCES sale_returns(id) ON DELETE RESTRICT,
  sale_item_id          INTEGER NOT NULL REFERENCES sale_items(id) ON DELETE RESTRICT,
  entered_qty           REAL    NOT NULL CHECK(entered_qty > 0),
  entered_unit_id       INTEGER NOT NULL REFERENCES units(id) ON DELETE NO ACTION,
  entered_unit_code     TEXT    NOT NULL,
  entered_unit_label    TEXT    NOT NULL,
  basis_unit_id         INTEGER NOT NULL REFERENCES units(id) ON DELETE NO ACTION,
  basis_unit_code       TEXT    NOT NULL,
  basis_unit_label      TEXT    NOT NULL,
  basis_qty             REAL    NOT NULL CHECK(basis_qty > 0),
  piece_qty             REAL    NOT NULL CHECK(piece_qty > 0),
  measure               REAL,
  measure_unit_label    TEXT,
  rate_milli_paise      INTEGER NOT NULL CHECK(rate_milli_paise >= 0),
  rate_basis            TEXT    NOT NULL CHECK(rate_basis IN ('per_piece','per_basis')),
  rate_source           TEXT    NOT NULL,
  refund_total_paise    INTEGER NOT NULL CHECK(refund_total_paise >= 0),
  created_at            INTEGER NOT NULL,
  created_by            INTEGER REFERENCES users(id) ON DELETE NO ACTION
);
CREATE INDEX idx_sale_return_lines_sale_item ON sale_return_lines(sale_item_id);

-- purchase_items: the physical snapshot is written at receipt and never edited afterwards;
-- completion adds only the economics (cost rate, line cost, payable contribution).
purchase_items.entered_qty          REAL    NOT NULL CHECK(entered_qty > 0),
purchase_items.entered_unit_id      INTEGER NOT NULL REFERENCES units(id) ON DELETE NO ACTION,
purchase_items.entered_unit_code    TEXT    NOT NULL,
purchase_items.entered_unit_label   TEXT    NOT NULL,
purchase_items.basis_unit_id        INTEGER NOT NULL REFERENCES units(id) ON DELETE NO ACTION,
purchase_items.basis_unit_code      TEXT    NOT NULL,
purchase_items.basis_unit_label     TEXT    NOT NULL,
purchase_items.basis_qty            REAL    NOT NULL CHECK(basis_qty > 0),
purchase_items.piece_qty            REAL    NOT NULL CHECK(piece_qty > 0),
purchase_items.measure              REAL,
purchase_items.measure_unit_label   TEXT,
purchase_items.cost_rate_milli      INTEGER CHECK(cost_rate_milli IS NULL OR cost_rate_milli >= 0),
purchase_items.cost_basis           TEXT    CHECK(cost_basis IS NULL OR cost_basis IN ('per_piece','per_basis')),
purchase_items.cost_known           INTEGER NOT NULL DEFAULT 0 CHECK(cost_known IN (0,1)),
purchase_items.rate_source          TEXT    CHECK(rate_source IN ('vendor','free','opening')),

stock_movements.basis_unit_id INTEGER NOT NULL REFERENCES units(id) ON DELETE NO ACTION,

-- purchases: two states then cancelled (D38, D58). `received` = physically in, not costed.
-- Receipt classification is separate from lifecycle status (U9).
purchases.receipt_kind TEXT NOT NULL CHECK(receipt_kind IN ('purchase','free','opening'))
purchases.freight_paise INTEGER NOT NULL DEFAULT 0 CHECK(freight_paise >= 0)
purchases.received_at   INTEGER
purchases.finalized_at  INTEGER
purchases.voided_at     INTEGER
purchases.voided_by     INTEGER REFERENCES users(id) ON DELETE NO ACTION
purchases.void_reason   TEXT    -- mandatory and non-blank when cancelled
-- status CHECK becomes: IN ('received','finalized','cancelled')

-- header history: every owner header edit is a row (old value, new value, user, time)
CREATE TABLE purchase_header_history (
  id          INTEGER PRIMARY KEY AUTOINCREMENT,
  purchase_id INTEGER NOT NULL REFERENCES purchases(id) ON DELETE CASCADE,
  field       TEXT    NOT NULL,
  old_value   TEXT,
  new_value   TEXT,
  edited_by   INTEGER REFERENCES users(id) ON DELETE NO ACTION,
  edited_at   INTEGER NOT NULL
);
CREATE INDEX idx_purchase_header_history_purchase ON purchase_header_history(purchase_id);

-- purchase packaging: BASIS quantity per package, against the variation's STOCK BASIS.
-- A carton of 12 cans is 12 basis units (pieces); a carton of 8x4 ft sheets is
-- 12 x the sheet's measure in square feet. The column is named for the basis quantity
-- because that is what it is; the piece count is derived, never the other way round.
CREATE TABLE item_purchase_packaging (
  id                      INTEGER PRIMARY KEY AUTOINCREMENT,
  item_id                 INTEGER NOT NULL REFERENCES items(id) ON DELETE CASCADE,
  purchase_unit_id        INTEGER NOT NULL REFERENCES units(id) ON DELETE NO ACTION,
  basis_qty_per_package   REAL    NOT NULL CHECK(basis_qty_per_package > 0),
  created_at              INTEGER NOT NULL,
  updated_at              INTEGER NOT NULL,
  UNIQUE(item_id, purchase_unit_id)
);

-- the price-edit trail: one row per committed saved price change (O4, U8).
-- Milli-paise, with the rate mode and the measure snapshot; restrictive FKs, append-only.
CREATE TABLE sale_price_edits (
  id                      INTEGER PRIMARY KEY AUTOINCREMENT,
  sale_id                 INTEGER NOT NULL REFERENCES sales(id) ON DELETE RESTRICT,
  sale_item_id            INTEGER NOT NULL REFERENCES sale_items(id) ON DELETE RESTRICT,
  item_id                 INTEGER REFERENCES items(id) ON DELETE RESTRICT,
  piece_qty               REAL    NOT NULL CHECK(piece_qty > 0),
  basis_qty               REAL    NOT NULL CHECK(basis_qty > 0),
  measure                 REAL,                       -- NULL for per-unit
  measure_unit_label      TEXT,
  before_rate_milli       INTEGER CHECK(before_rate_milli >= 0),
  before_rate_basis       TEXT    CHECK(before_rate_basis IN ('per_piece','per_basis')),
  after_rate_milli        INTEGER NOT NULL CHECK(after_rate_milli >= 0),
  after_rate_basis        TEXT    NOT NULL CHECK(after_rate_basis IN ('per_piece','per_basis')),
  before_total_paise      INTEGER,
  after_total_paise       INTEGER NOT NULL,
  edited_by               INTEGER REFERENCES users(id) ON DELETE NO ACTION,
  edited_at               INTEGER NOT NULL
);
CREATE INDEX idx_sale_price_edits_sale ON sale_price_edits(sale_id);
CREATE INDEX idx_sale_price_edits_by ON sale_price_edits(edited_by, edited_at DESC);

-- per-vendor inward entry mode
CREATE TABLE vendor_inward_prefs (
  vendor_id   INTEGER PRIMARY KEY REFERENCES vendors(id) ON DELETE CASCADE,
  entry_mode  TEXT    NOT NULL DEFAULT 'pieces'
                CHECK(entry_mode IN ('pieces','sqft','dimensions')),
  dim_unit_id INTEGER REFERENCES units(id) ON DELETE NO ACTION,
  updated_at  INTEGER NOT NULL,
  updated_by  INTEGER REFERENCES users(id) ON DELETE NO ACTION
);
```

### 11.4 Schema marker and open path

Schema compatibility is independent of app releases. The current pair is the
`_schema_meta` ID `schema_final/v3` and SQLite `PRAGMA user_version = 3`. A patch
release does not bump either value unless the supported schema actually changes.
On creation, `created_app_version` and `last_compatible_app_version` both record
Cargo's package version. Later compatible opens update only the latter, and an
open on the same app version does not rewrite it.

The only upgrade sources are `schema_final/v2` with `user_version = 2` (four
metadata columns) or `0` (original two-column marker). The opener validates
the marker, inventory capabilities, integrity and foreign keys before writing.
One transaction adds the missing metadata columns if necessary, creates
`command_idempotency` using the fresh schema's DDL, and advances both markers.
It preserves business rows, `applied_at` and the recorded creator version
(`NULL` when unknown). It never reseeds. A v2 name collision or a missing or
malformed v3 receipt table is a refusal, not permission to start an empty ledger.

Each successful protected command inserts a permanent receipt in the same
immediate transaction as its business writes. The non-nil request UUID is
globally unique within the database. Replay requires the same actor, command
and SHA-256 digest of the typed business inputs (sorted JSON object keys,
ordered arrays). Credentials, PINs and passphrases are not business inputs.
Store only the minimal typed result, not the request or a customer record.
Use integer units or the bit pattern for floating-point results. A mismatch
is a conflict; a failed write or unreadable result is never a new posting.

PKB2 remains the archive format. Verify the original database marker against
the sealed schema ID **before** upgrading the staging copy. Recompute domain
hashes with the original ID even after upgrade. Check the current schema
read-only before installation and again on the hash-bound installed copy.
The archive stays unchanged. Older binaries cannot open v3. Keep a verified
pre-upgrade backup for rollback; restoring it loses subsequent writes and
receipts. Never downgrade by changing the markers.

Unsupported, malformed or unreadable databases are refused, not reset. Use a
compatible app release or backup. There is no automatic production wipe. Any
destructive reset is a separate, authorized operation on the isolated Windows
test server only.

### 11.5 What is deleted from the schema file

- The whole N-section (`schema_final.sql:1065-1299`): `sale_units`, `purchase_units`,
  `item_purchase_packaging` (replaced by the unified table and the new `item_purchase_packaging`
  pointed at `units`), the `unit_conversions` create/drop pair, the `items` rebuilds that
  migrated `sell_unit` from the old code set, and the `stock_balances` / `stock_movements` /
  `sale_items` / `purchase_items` rebuilds.
- `items_fts` and its three triggers (`:1019-1047`).
- The `transfer_in` / `transfer_out` movement kinds (`:919-920`).
- `units` (replaced by the new `units`), `unit_conversions`.
- The `items` columns `name`, `brand`, `category`, `unit_code`, `unit_label`, `unit`,
  `sell_unit`, `sell_unit_id`, `units_per_pack`.
- The `sale_items.unit_type` CHECK.

### 11.6 What survives untouched

- `formulas` and `base_item_id` (`schema_final.sql:358-369`).
- The `stock_movements` append-only triggers `stock_movements_bu` and `stock_movements_bd`
  (`:455-466`) and the negative-stock guard inside `stock_movements_ai` (`:448-451`).
- `label_print_log` (`:876-892`).
- `strip_sensitive_for_role` (`items.rs:53`, `vendors.rs:46`) — the role-based field stripping
  that keeps cost away from cashiers and stockers.
- `QTY_EPSILON` (`helpers.rs:434`, `return_sale.rs:493`).

---

## 12. Legacy deletion list

Each row names the thing to delete, the callers found by reading the tree, and the replacement.
Every caller column was verified by grep across `src-tauri/src` and `src`.

| # | Delete | Verified callers / holders | Replacement |
|---|---|---|---|
| L1 | `base_qty` stub (`src-tauri/src/commands/purchases.rs:222`) | one production caller, `purchases.rs:420`; tests at `:777-788` | the qty is already in the right unit; the basis conversion moves into the inward entry-mode layer |
| L2 | `to_base_units` (`src-tauri/src/commands/items.rs:177`) | **no production caller**; only its own test at `:1148-1151` | nothing — delete outright |
| L3 | the `units_per_box` narrative (`purchases.rs:8`, and the `_units_per_box` parameter names at `:222` and `:247`) | comment and dead parameters | `item_purchase_packaging` (`:1080-1088`) plus the unified units registry |
| L4 | `purchase_total`'s dead `_units_per_box` parameter (`purchases.rs:247`) | `purchases.rs:400` | the one-rounding line total (section 5.3) |
| L5 | `items.units_per_pack` (`schema_final.sql:328`) | writers `items.rs:643`, `:706-707`, `import.rs:283`, `:437`, `:458`, `:498`, `:512`; one reader `purchases.rs:374` | `item_purchase_packaging` per variation (D5) |
| L6 | the denormalized item unit strings `unit`, `unit_code`, `unit_label`, `sell_unit` (`schema_final.sql:316-319`) | writers `items.rs:640-644`, `:703-713`, `import.rs:433-458`, `:497-512`; readers `items.rs:777`, `:931`, `:975`, `:997`, `:1018`, `:1102`, `:1125`; frontend `src/lib/types.ts:259`, `:275-276`, `:339-341`, `src/domain/types.generated.ts:26-33` | a **join** to `units`; the JSON wire names are derived from the join so the frontend field names do not change |
| L7 | `items.category` (free text, `schema_final.sql:315`) | writers `items.rs:639`, `:700`, `import.rs:437`, `:497`; readers `items.rs:777`, `:797`, `:894`, `:932`, `:975`, `:997`, `:1125`, `reports.rs:176`, `analytics.rs:196` | `item_groups.category_id` → `categories(id)`; the `categories` table already exists (`schema_final.sql:179-185`) |
| L8 | `items.brand` (denormalized text, `schema_final.sql:314`) | writers `items.rs:637` (derived from `brand_id` at insert), `items.rs:695` (patch); readers via `COALESCE(b.name, i.brand)` at `items.rs:777`, `:792`, `:890`, `:931`, `:975`, `:997`, `:1125`, `reports.rs:433-457` | `item_groups.brand_id` → `brands(id)`; the `brand_id` FK already exists (`schema_final.sql:313`) |
| L9 | `items_fts` and its three triggers (`schema_final.sql:1019-1047`) | **no reader anywhere** in `src-tauri/src` or `src` | plain `LIKE` search, as today (`items.rs:786`) |
| L10 | the `transfer_in` / `transfer_out` stock-movement kinds (`schema_final.sql:919-920`) | **no reference anywhere** outside the seed | none — godown transfers are a non-goal (section 16) |
| L11 | `fallbackPrecision` (`src/lib/unitPrecision.ts:10`) | the only precision fallback for unknown codes | `units.quantity_precision` |
| L12 | the v1 draft compatibility shim `migrateDraftLine` (`src/pos/purchases/useInwardDraft.ts:79-90`) | `useInwardDraft.ts:99` | the new draft shape; drafts are versioned by the page |
| L13 | the silent draft deletion on parse error (`src/pos/purchases/useInwardDraft.ts:223`, `:231`) | `useInwardDraft.ts:222-232` | the draft survives a parse failure and reports the error instead of deleting the operator's work |
| L14 | the `m039_*` tests (`src-tauri/src/db/migrations.rs:131`, `:197`) | the timestamp-migration tests, whose migration is deleted with the chain | nothing — the timestamps are INTEGER from the start in a greenfield schema |
| L15 | the ~17 duplicated test item inserts | `purchases.rs:882`, `:1000`, `:1088`, `:1177`, `:1256`; `sales/mod.rs:315`, `:347`, `:390`; `sales/held.rs:499`; `day_close.rs:831`; `formulas.rs:649`; `alerts.rs:678`, `:720`; `analytics.rs:392`; `reports.rs:1287`, `:1292`; `item_ledger.rs:159` | one shared `test_seed_item()` helper |

**Note on L15:** the frozen decision said "roughly 12". The verified count of item inserts inside
`#[cfg(test)]` modules is **17**, across 9 files. (Three further inserts are production code
and stay: `items.rs:625` in `create_item`, `import.rs:496` in the CSV importer, and the PDE
decoy seeds at `src-tauri/src/security/pde.rs:116`, `:121` and
`src-tauri/src/security/pde_seed.rs:319` — the last two are re-shaped, not removed.)

**Also note on the `units` table.** The legacy `units` table is *replaced*, not deleted: the
new `units` has the same name and a new shape. Its commands (`src-tauri/src/commands/units.rs`)
and the `sale_purchase_units` commands (`src-tauri/src/commands/sale_purchase_units.rs`) are
replaced by one command set over the new table, and their ACL rows in `commands.toml:63`,
`:90-101` are rewritten. The frontend callers are
`src/domain/units/api.ts`, `src/shell/routes/settings/CatalogSettings.tsx:45-47`, `:400`, `:640`,
`src/components/ui/ItemSearchInput.tsx:163`, `src/pos/sales/SalesPage.tsx:47`,
`src/pos/purchases/InwardPage.tsx:75` and `src/pos/purchases/useInwardDraft.ts:311-313`.

**One more deletion-adjacent item.** `scripts/check-sql-schema.cjs:6-8` says the schema check
"depends on items_fts, so a host sqlite3 without FTS5 must fail here, not in prod". Once
`items_fts` is gone that comment is wrong and the check no longer needs FTS5. The check itself
still works — it validates whatever is in the file.

---

## 13. Phase plan

Five phases. Each phase names its files, tests and verification commands. Run independent
lanes in parallel when their contracts are ready and write scopes do not overlap. Keep shared
contracts and dependent integration ordered. Pricing lane A and schema lane B1 have started;
this start is not an exit-gate pass.

**Atomicity.** Each phase lands as one change across the database, the Rust wire types, the
TypeScript types and every caller that reads them. Money arithmetic, the refund path and the
receipt path change **together** (§5.4) or not at all. **No phase may claim an independently
runnable backend while its callers are broken** — a backend that compiles but whose frontend
still sends the old wire shape is not a usable slice, and its exit condition must not say it is.
The ordering is therefore: **groundwork first** (schema, registry, resolver, ACL — Phase 1,
backend only, *with its tests*), then Phase 2 inventory UI, Phase 3 inward with receive/finalize,
Phase 4 POS and reports. **Phases 1–4 are one cumulative NON-RELEASABLE sequence**: no phase
1–3 exit is a release gate and none may be shipped/demoed as a usable product; the full-app
gate is Phase 4's exit only. Phase 2/3 slice checks are progress checks, not release gates.

The verification commands below are a **command catalogue, not required at every stage**; each
phase row states which of them is its exit gate (`gates.json`, `package.json:9-30`):

```bash
pnpm run check:sql                    # schema compiles under sqlite3
pnpm exec tsc -b                      # TypeScript
( cd src-tauri && cargo check && cargo test )
pnpm test                             # vitest
pnpm pre-push                         # the full gate manifest
```

**Focused gates vs full suite.** Phases 1–3 run only their stated focused gates (schema/resolver/
ACL tests in Phase 1; slice tests in Phases 2–3) — a focused gate passing is **not** a full-suite
green claim. The full suite (`cargo test`, `pnpm test`, `pnpm pre-push`) is required only at
Phase 4 (full-app gate) and Phase 5 (hardening), and no overall-green claim may be made before
Phase 4.

`pnpm pre-push` runs `gates.json`, which also runs clippy with `-D warnings`, the feature-gated
cargo test suites, and the version-sync check. `pnpm run check:sql` requires the `sqlite3` CLI on
PATH and **fails closed** if it is missing (`scripts/check-sql-schema.cjs:24-32`).

### Phase decision coverage

| Phase | Acceptance additions |
|---|---|
| 1–2 | Distinguish missing catalogue rate and explicit zero. Reject a second priced axis. Deny cashier/stocker catalogue pricing; verify owner-only damage adjustment with a reason. |
| 3 | Retain a mismatched vendor draft without posting or rounding. Verify all three receipt kinds, reject receipts into archived stock, and do not repost stock at completion. Check latest finalized line cost without landed header amounts. Verify paid void denial before explicit reversal and unpaid insufficient-stock rollback. |
| 4 | Sell received-but-uncosted stock; preserve `NULL` and report missing cost after later costing. Preserve cumulative discounted refund behavior using snapshots. Verify visible missing-price lines, missing entry denial, cashier positive entry, owner-only zero and archive sell-through. Check history maximum versus catalogue in both directions and catalogue-only fallback, variation/customer isolation, same-basis normalization, ineligible candidates and partial returns. Verify logged saved overrides, no keystroke audit, separate new bill discounts and no floor warning. |

**B2 → B4 acceptance:** Test group-wide and axis-member-only marker clearing on concrete
writes (including zero), marker retention on group/axis `null`, and variation `null` with and
without an inherited rate. Verify a cashier can supply a price while the marker is set.
For cashier exact scans with no matching preloaded search row, distinguish missing from
explicit zero and preserve a measured variation’s measure. B4 backend work on sales and
reports is under way; this dependency and its checks are not a release claim.

### Phase 1 — Schema, units, groups, resolver, ACL (backend only)

| | |
|---|---|
| **Files** | `src-tauri/src/db/schema_final.sql` (rewrite), `src-tauri/src/db/mod.rs` (delete the M-INLINE chain `:272-1789`, delete `migrate_text_timestamps_to_ms` `:1855`, replace the marker `:231`, rewrite `has_final_schema` `:1824`, bump `SCHEMA_ID_CURRENT` `:27`), `src-tauri/src/db/migrations.rs` (expected-table list `:56-108`, drop the `m039_*` tests `:131`, `:197`), new `src-tauri/src/pricing.rs` (the resolver), new `src-tauri/src/commands/item_groups.rs`, `src-tauri/src/commands/items.rs`, `src-tauri/src/commands/units.rs` + `sale_purchase_units.rs` (merged), `src-tauri/src/commands/purchases.rs` (schema-facing fields only; cited by path+function, line numbers unstable), `src-tauri/src/commands/_stock_movements.rs` (schema-facing `basis_unit_id` INSERT plumbing — see T11), `src-tauri/src/security/pde_seed.rs` and `pde.rs` (decoy-seed schema INSERT adaptations — Phase 1, see T10), `src-tauri/src/db/migrations.rs` fixtures (restored to satisfy new `NOT NULL` fields — Phase 1, see T10), `src-tauri/src/security/ipc_auth.rs`, `commands.toml`, `src-tauri/src/lib.rs`. **Phase 1 is schema plumbing only**: money arithmetic (`line_value`, `cmd_preview_cart_total` in `sales/helpers.rs`; refund arithmetic in `sales/return_sale.rs`; sale finalization in `sales/final_sale.rs`; money aggregates in `reports.rs`/`analytics.rs`) is NOT changed here — it changes together in Phase 4 with the FE mirror (`cartMath`) and receipt printers. **Stock-movement COLUMN plumbing is separate**: `_stock_movements.rs` `basis_unit_id` INSERT is Phase 1 shared plumbing (T11), not Phase 4 money arithmetic. The shared `insert_stock_movement` signature stays stable: it derives `basis_unit_id` server-side via `items->group stock_unit_id`, so callers do not compile-break before their slice (T12) |
| **Tests** | Rust unit tests for `resolve_rate` covering every row of the binding test table in section 5.2 (the two square-foot rates, the sub-paise rounding case and the per-unit case); a test that the resolver refuses `measure = None` on a measured basis and refuses a non-positive measure; a test that the axis step is skipped for cost; a **bounds test** (non-finite inputs rejected, intermediates that leave the safe-integer range rejected, half-tie rounding pinned); a schema-load test asserting the new table set (`db/migrations.rs:56-108` rewritten); the ACL drift test (`ipc_auth.rs:1400`); a test that `has_final_schema` refuses a database without the `_schema_meta` marker; the shared `test_seed_item()` helper adopted across the 9 test files |
| **Verification (focused only)** | `pnpm run check:sql`; `( cd src-tauri && cargo check )`; focused Rust tests only: schema-load + `resolve_rate` table/bounds + ACL drift + `_schema_meta` refusal. **Full `cargo test` is NOT claimed green in Phase 1** (see broken-writer boundary below); no Phase 1 execution is required by this document and no failure counts are claimed untested. |
| **Exit condition** | A fresh database opens with the new schema, the focused schema/resolver/ACL tests pass. **NON-RELEASABLE GROUNDWORK (cumulative phases 1–4).** Phase 1 alone is not a usable product and must not be shipped or demoed as one; no phase between 1 and 4 may be claimed independently runnable or integrated. |

**Phase 1 non-releasable boundary (T8–T11, all families owned).** Phase 1 adds `NOT NULL`
sale/return/purchase/`stock_movements` snapshot fields while old writers are unchanged, and this
design uses **no compatibility shims**. Every old family below is labelled *until its assigned
restoration* — none is left unowned: (a) **Phase 1-owned**: `_stock_movements.rs` `basis_unit_id`
INSERT plumbing (T11), `pde_seed`/`pde` schema INSERT adaptations (T10), `db/migrations.rs`
fixtures satisfying new `NOT NULL` (T10); (b) **Phase 3-owned**: `purchases` physical-inward
INSERTs; (c) **Phase 4-owned**: sales writers (`sales/edit`, `held`, `list`, `quotation`,
`final_sale`, `fbill`, `return_sale`) + ALL cargo test targets (T12, §Phase 4 tests), restored
before the full gate. Shared `insert_stock_movement` signature stays stable (derives
`basis_unit_id` via `items->group stock_unit_id`, Phase 1 plumbing, T12). Until its assigned slice, each family is expected **broken / UNVERIFIED**; old-writer
integration tests remain expected-failing/UNVERIFIED until that slice — no overall green claim.
Every schema-facing INSERT change is scheduled in its dependent slice, or in Phase 1 only where
it is pure plumbing (DDL, resolver, ACL, `_stock_movements` column, PDE/fixtures) with no
behavioural/money change. Phase 5 is integrated hardening only — **not** the first repair of PDE
or fixtures (already Phase 1).

### Phase 2 — Inventory UI

| | |
|---|---|
| **Files** | new `src/domain/item_groups/` (api.ts, GroupList, GroupEditor, AxesEditor, VariationGrid), `src/domain/items/ItemForm.tsx`, `ItemList.tsx`, `ItemDetailPage.tsx`, `ArchiveItemDialog.tsx`, `api.ts`, `display.ts`, `src/domain/units/api.ts` (rewritten over the unified table), `src/lib/unitPrecision.ts` (drop `fallbackPrecision`), `src/shell/routes/settings/CatalogSettings.tsx` (unit editor `:395-522`, `:566-640`), `src/domain/types.ts` and `src/domain/types.generated.ts` (regenerated by ts-rs), `src/App.tsx` (RoleGuard), `src/shell/access.ts` and `src/shell/nav.ts` (nav entries and roles) |
| **Tests** | Vitest for the group editor's axis/variation grid generation, the template pre-fill, the quick-create variation form, and the units editor's precision field; the existing `CatalogSettings.test.tsx` and `item-detail-page.test.tsx` updated |
| **Verification (focused only)** | Focused Vitest only: `CatalogSettings.test.tsx`, `item-detail-page.test.tsx` + new group-editor/grid/template/quick-create tests (named files above); `tsc -b`/`lint` on changed files as report-only — whole-tree `tsc`/`lint`/`pnpm test` results are **UNVERIFIED / expected broken, not exit requirements until Phase 4** |
| **Exit condition** | Owner creates and prices groups and variations, with at most one priced axis. Stocker builds catalogue structure without setting prices or costs. **Inventory UI slice check only — NOT a release gate.** POS price entry is verified in Phase 4. |

### Phase 3 — Inward (receive first, costs later)

| | |
|---|---|
| **Files** | `src/pos/purchases/InwardPage.tsx`, `useInwardDraft.ts`, `InwardDetailPage.tsx`, `InwardDialogs.tsx`, `InwardListPage.tsx`, `src/pos/api.ts`, `src-tauri/src/commands/purchases.rs` (three entry modes, `vendor_inward_prefs`, the whole-unit rejection, the physical-receipt command, the financial-completion command, bill economics, void, header history, cancelled-bill duplicate exclusion), `src-tauri/src/commands/vendors.rs`, `src-tauri/src/commands/vendor_ledger.rs` (the `purchase_id`-bearing payment row, vendor outstanding raised to owner per D51), `src-tauri/src/security/ipc_auth.rs` and `commands.toml` (receipt command at stocker, completion command at owner, `cmd_create_inward` down to stocker) |
| **Tests** | Vitest for entry mode, per-vendor memory, retained invalid drafts, quick-create and received/finalized states. Rust tests for all modes, whole-unit rejection before cost arithmetic, stock-only receipt, owner completion without reposting stock, bill economics, paid void denial, unpaid void rollback, cancelled-bill duplicate exclusion, owner gates and physical report continuity. Apply the Phase 3 acceptance additions above. |
| **Verification (focused only)** | Focused Vitest only: inward entry-mode/memory/rejection/quick-create/received-vs-finalized test files; focused inward Rust tests + `cargo check`. Whole-tree `tsc`/`pnpm test`/`cargo test` are **UNVERIFIED / expected broken, not exit requirements until Phase 4**. **Full `cargo test` NOT claimed green** — sales writers remain UNVERIFIED until Phase 4. |
| **Exit condition** | Stocker can receive without economics and quick-create odd sizes. Correct mismatches before posting without losing the draft. Owner completes cost without reposting stock or silently zeroing a purchase. Paid void is blocked until reversal; unpaid void is atomic. **Slice check only — NOT a release gate.** |

### Phase 4 — POS and reports

**B4 required integration: seal sales atomically.** Direct final-sale creation
(`final_sale.rs`, `post_final_bill`), held conversion (`held.rs`, `finalize_held`) and quotation
conversion (`quotation.rs`, `convert_quotation_scoped`) must create a nonfinal target header,
insert the complete line snapshots and post stock and payments in the same write transaction,
then seal the header as `final` before commit. A failure rolls back the target and all posting
effects, including any change to the source document. Do not regress `final` to a provisional
status or reparent a line into or out of a finalized sale. Test all three posting paths, rollback,
status regression and line reparenting, editable provisional FBill, and returns that leave the
original `sales.total` intact while reports read the separate refund records. B1 owns schema and
PDE seed fixes; neither those fixes nor B4 integration are accepted by this document.

| | |
|---|---|
| **Files** | `src/pos/sales/useSaleDraft.ts`, `Cart.tsx`, `SalesPage.tsx`, `ReturnPage.tsx`, `ReturnDetailPage.tsx`, `SaleDetailPage.tsx`, `printReceipt.ts`, `src/pos/print.ts`, `src/pos/salesReport/StockReport.tsx`, `SalesReport.tsx`, `src/lib/cartMath.ts`, `src/pos/sales/refundable.ts`, `src-tauri/src/commands/sales/helpers.rs`, `final_sale.rs`, `return_sale.rs`, `edit.rs`, `held.rs`, `quotation.rs`, `fbill.rs`, `src-tauri/src/commands/reports.rs`, `src-tauri/src/commands/analytics.rs`, POS suggestion read (§9.6), `sale_price_edits` (U8). |
| **Tests** | Vitest for the variation pop-up (card contents, price visibility rule, greyed-out out-of-stock card), **both price-edit forms with their labels and the exact total preview, including the non-integer conversion case** (a per-sheet price with no exact per-sqft milli rate), the cashier price edit with **no floor, no warning and no approval prompt**, its audit record, the whole-unit refusal at the counter, the two-form receipt line, and the group-rollup drill-down; Rust tests for the price-edit audit write, the whole-unit check at sale and at return, the measured-group valuation branch, **Phase 4 owns ALL cargo test targets** before the full gate — not sales-only: every affected Rust/frontend test target is repaired or deliberately removed with coverage justification, including `commands/sales/mod.rs`, `commands/formulas.rs` fixtures, `src-tauri/tests/**` (`tests/rust/returns.rs`, `sale_return_balance_mode.rs`, `tests/rust/db_migration_roundtrip.rs`, `db_migrations_rebuild.rs`), all other integration fixtures updated by Phase 4; legacy rebuild tests are obsolete and deleted in Phase 1 only after caller/equivalent fresh-schema coverage exists, a **catalogue PRICE-change test** (change catalogue price after a sale; historical bill/receipt/refund unchanged) and a **measure structural-edit REJECTED test** (editing `measure`/dimensions of a referenced variation is rejected, not allowed — archive and create new) |
| **Verification (full suite)** | `pnpm exec tsc -b`; `pnpm test`; `( cd src-tauri && cargo check && cargo test )`; `pnpm pre-push` — first phase where full-suite green may be claimed |
| **Exit condition** | Pass the Phase 4 acceptance additions above, whole-sheet validation and report drill-down. **RECEIPT TOTAL EQUALS STORED BILL TOTAL**, including edited-rate (`per_piece`/`per_basis`) lines and refunds. **Full-app gate (cumulative phases 1–4)**: this is the first usable product and the release gate; sales money, refunds and receipts move together. |

### Phase 5 — Hardening

| | |
|---|---|
| **Files** | `src/barcodes/BulkLabelsPage.tsx`, `labelJobs.ts`, `usePrintBatch.ts`, `src/barcodes/seed.ts`, `src-tauri/src/commands/label_log.rs`, `src-tauri/src/commands/import.rs` (spreadsheet import with group, axis and dimension columns), `src/components/SpreadsheetImportDialog.tsx`, `src/domain/items/CsvImportDialog.tsx`, `src-tauri/src/commands/backup.rs` and `src-tauri/src/backup_v2/format.rs` (PKB2 schema binding, §11.4), `src-tauri/src/security/pde.rs` and `pde_seed.rs` (integrated-hardening check only; schema INSERT adaptations already Phase 1, T10) |
| **Tests** | Vitest for the label batch over variations and the spreadsheet import mapping (group, axis values, dimensions, measure); Rust tests for the import's dimension-to-measure derivation and the decoy seed's schema compatibility |
| **Verification** | `pnpm exec tsc -b`; `pnpm test`; `( cd src-tauri && cargo check && cargo test )`; **`pnpm pre-push`** |
| **Exit condition** | Labels print per variation, a spreadsheet with group/axis/dimension columns imports into the new model, the decoy database seeds cleanly against the new schema, and the full gate manifest is green. |

---

## 14. RBAC matrix

**Design principle (owner).** This is a small business where the owner does most of the work,
but **role segregation is required** so a wrong-hands login cannot get all access and all
details. **Roles exist for that, and they must be respected and enforced everywhere** — least
privilege. What follows is the single statement of what each role may do. A role is granted a
capability **explicitly**; everything not granted is denied.

Roles are `owner > cashier > stocker` (`src/lib/security/roleGuard.tsx`,
`src/shell/access.ts:3-8`), an ordered ladder in one enum
(`src-tauri/src/security/roles.rs:14-23`). The "Today" column is the verified current state.

### 14.1 The matrix

| Capability | Owner | Cashier | Stocker | Today | Decision |
|---|---|---|---|---|---|
| List groups / variations / axes | ✅ | ✅ | ✅ | `list_items` stocker (`commands.toml:55`) | unchanged |
| Build the catalogue: create/edit a **group** and its **axes** | ✅ | ✅ | ✅ | new commands; `create_item` already stocker (`commands.toml:82`) | D48 — building does not grant pricing |
| Create a **variation** (quick-create) | ✅ | ✅ | ✅ | new | D17, D48 |
| Set any **price or cost** — group, axis value or variation | ✅ | ❌ | ❌ | `create_item`/`update_item` require owner for a non-zero price or cost (`items.rs:361-365`, `:490-497`) | **D46, D49** — owner only |
| **Archive** a group or a variation | ✅ | ❌ | ❌ | `archive_item` owner-only (`src/lib/security/acl.ts:31`) | D26, D49 |
| See a variation's **cost** | ✅ | ❌ | ❌ | `strip_sensitive_for_role` zeroes `cost_paise` for cashier and stocker (`items.rs:53-64`) | unchanged |
| See a **margin** or a **vendor price** | ✅ | ❌ | ❌ | no such projection exists today | **D50** — not exposed to either other role |
| Read `cmd_last_cost` | ✅ | ❌ | ❌ | owner-only (`commands.toml:142`) | D45 — unchanged |
| **Physically receive** an inward (post stock) | ✅ | ✅ | ✅ | `cmd_create_inward` is **cashier**-level (`commands.toml:141`) | **D58 — receipt is stock-only and drops to stocker**; it carries no cost, payable or payment |
| **Complete financially** an inward (costs, payable, payment) | ✅ | ❌ | ❌ | new, separate command | D58; **owner only**, never reposts stock |
| Inward **cost** entry | ✅ | — | — | not gated today | D44; entered at completion, per piece or per sqft |
| Inward **MRP** entry | ✅ | — | — | owner-only when present (`purchases.rs:551-553`) | D47 |
| **Void** an inward bill (reason required) | ✅ | ❌ | ❌ | new | D39, U4; blocked until payment reversal; unpaid void is atomic |
| Adjust stock for damage (reason required) | ✅ | ❌ | ❌ | `cmd_adjust_stock` is stocker (`commands.toml:147`) | U6; enforce on server and UI |
| Edit an inward **header** | ✅ | ❌ | ❌ | new | D40; header history row written |
| Create/edit/deactivate a **unit** (registry) | ✅ | ❌ | ❌ | `create_unit`/`update_unit`/`deactivate_unit` are **stocker** (`commands.toml:90-92`) | **raised to owner** (§4.1); presets cannot be renamed or deleted even by the owner |
| View **vendor outstanding** | ✅ | ❌ | ❌ | **cashier** (`commands.toml:120-121`) | **D51 — raised to owner** |
| Create a sale / process a return | ✅ | ✅ | ❌ | `cmd_create_sale` cashier (`commands.toml:122`), `cmd_create_sale_return` cashier (`:124`) | unchanged |
| Enter or edit a positive price at the counter | ✅ | ✅ | ❌ | owner-only on final bills (`src/pos/sales/Cart.tsx`, `priceLocked`) | D30, U11 — log saved changes, no floor or warning |
| Sell at an explicit zero rate | ✅ | ❌ | ❌ | redesign rule | U11; missing is not zero |
| Read customer price suggestion at POS | ✅ | ✅ | ❌ | new narrow read | U10; no cost or full history projection |
| Review the **price-edit log** | ✅ | ❌ | ❌ | new | D31 |
| View **sales** reports | ✅ | ✅ | ❌ | `cmd_sales_breakdown` cashier (`commands.toml:158`) | D51 — the cashier keeps these |
| View **financial / cost** reports — margins, cost, valuation, vendor outstanding, price-edit log, void history, "needs price" | ✅ | ❌ | ❌ | `cmd_category_mix` owner (`:217`); `cmd_stock_report`, `cmd_stock_group_summary`, `cmd_top_items_sold`, `cmd_top_items_purchased` cashier (`:156-157`, `:163`, `:165`) | **D51 — all owner-only** |
| View **physical receipt** reports (what arrived, incl. received-but-not-costed) | ✅ | ✅ | ✅ | new | §10.1b — stock, not money; a cashier may see quantities, never the payable |
| View stock quantities (incl. stock-health quantity projection) | ✅ | ✅ | ✅ | stocker | unchanged — minimum stocker; stock-health **quantity** projection is all-role, valuation stays owner-only (§14.3) |
| Print labels | ✅ | ✅ | ✅ | `record_label_print` stocker (`commands.toml:89`) | unchanged, now per variation |
| Import a spreadsheet | ✅ | ❌ | ❌ | owner-only (`src/lib/security/acl.ts:32`) | unchanged |
| Back up / restore | ✅ | ❌ | ❌ | owner-only (`commands.toml`) | PKB2 carries the original database schema ID (§11.4) |

### 14.2 Where this bites

Three rules do the real work, and each of them needs a server-side check, not a UI check:

1. **A stocker can build, never price.** The new group and axis commands are **stocker-level**
   in the ACL, but their price and cost fields are **owner-only**: a stocker or cashier may call
   them without setting those fields. Enforce ownership per field, including explicit zero.
   This does not restrict cashier sale-line pricing (§9.2).
2. **A cashier never sees money behind the price.** Cost is already stripped server-side for
   cashier and stocker (`items.rs:53-64`). Margin and vendor prices must never enter a
   cashier-readable projection in the first place (D50) — hiding a field in the UI after the
   server sent it would not satisfy the rule. The projections that must be redacted or split
   are enumerated in §14.4; no projection may carry `cost_rate_milli`, a purchase payable, or a
   freight/tax figure to a non-owner role.
3. **Financial reports are owner-only end to end.** The report **pages** are already owner-only
   in the nav matrix (`src/shell/access.ts:25-27`), but the commands behind some of them are
   cashier-level (`commands.toml:156-158`, `:163`). D51 closes that gap: those commands move to
   **owner**, and a cashier calling one gets the standard denial. Sales reports stay with the
   cashier.

### 14.3 ACL entries to add and change

Every new command needs a `COMMAND_ACL` row (`ipc_auth.rs:45`) **and** a `commands.toml` row
before it is registered in `lib.rs`, or the drift test (`ipc_auth.rs:1400-1439`) fails and the
build script (`src-tauri/build.rs:18-70`) regenerates a mismatched ACL. The rows this design
needs, with the minimum role each one carries:

| Command | Min role | Why |
|---|---|---|
| `list_item_groups`, `get_item_group` | stocker | catalogue reads |
| `create_item_group`, `update_item_group` | stocker | building is open to any signed-in role (D48) |
| `set_group_price` (retail/cost on the group) | **owner** | pricing is not (D46) |
| `create_item_axis`, `update_item_axis`, `create_item_axis_value`, `update_item_axis_value` | stocker | building axes and values (D48) |
| `set_axis_value_price` | **owner** | the rate on a value is a price (D46) |
| `create_variation`, `update_variation` | stocker | structure only for non-owners (D17, D48) |
| `set_variation_price` | **owner** | D46 |
| `create_item_group_template`, `update_item_group_template`, `create_unit_preset`, `update_unit_preset` | **owner** | template and preset admin — the catalogue's own structure (O11) |
| `archive_item_group`, `archive_variation` | **owner** | archiving is owner-only (D26, D49) |
| `list_units` (unified registry) | stocker | replaces `commands.toml:90-101` |
| `create_unit`, `update_unit`, `deactivate_unit` | **owner** (were stocker, `commands.toml:90-92`) | §4.1 — the registry is owner-administered |
| `cmd_create_inward` (physical receipt) | **stocker** (was cashier, `commands.toml:141`) | D44, D58 |
| `cmd_complete_inward` (financial completion) | **owner** | D58 |
| `cmd_void_inward`, `cmd_update_inward_header` | **owner** | D39, D40 |
| Damage adjustment | **owner** | U6; `cmd_adjust_stock` currently admits stocker. Do not use a generic adjustment to bypass the damage gate or opening-receipt contract. |
| POS customer price suggestion | **cashier** | U10; narrow read, not a grant of history access |
| `cmd_list_needs_price` ("needs price" list) | **owner** | D52 |
| `cmd_list_price_edits` | **owner** | D31 |
| `cmd_stock_report`, `cmd_stock_group_summary`, `cmd_top_items_sold`, `cmd_top_items_purchased`, `cmd_purchase_summary` | **owner** (were cashier, `commands.toml:156-157`, `:163`, `:165`) | D51 |
| `cmd_stock_health_summary` | **owner**, or **split/redacted**: quantities/counts stocker-minimum (all-role), valuation owner-only | D51; the summary carries `SUM(total_qty * retail_price_paise)` (`reports.rs:894`) and must be split, not merely gated |
| `cmd_sales_breakdown`, `cmd_daily_sales`, `cmd_payment_summary` | cashier — **unchanged** | D51 keeps sales reports with the cashier |
| `cmd_create_sale`, `cmd_create_sale_return`, `cmd_last_cost` | cashier / cashier / **owner** — **unchanged** | D30, D45 |

Commands that stay stocker-level for catalogue building must still enforce the owner-only
price fields **inside** the command, the same way `create_item` does today. An ACL row alone
does not stop a stocker from posting a price on a command that accepts one.

### 14.4 Projections: what must be redacted or split

An ACL row denies a command; it does not sanitise a projection a permitted command returns.
Every command a non-owner may call must be checked for money leaking through data it legitimately
returns. The rule: **`cost_rate_milli` and every purchase payable, freight and tax figure never
appear in a non-owner projection.** Concretely:

| Command | Leak to remove |
|---|---|
| `list_item_groups` / `get_item_group` | `cost_rate_milli` on the group, and any axis-value or variation rate that resolves to a cost |
| `list_items` / `get_item` / `lookup_item` | `cost_paise` (already stripped, `items.rs:53-64`) **and** `cost_rate_override_milli`; the strip must cover the resolver fields, not only the cache |
| `cmd_get_purchase` / `cmd_list_purchases_paged` | line `cost_rate_milli`, `line_total` cost-derived totals, `total_paise`, `freight_paise`, `tax_paise`, `balance_paise` — a non-owner sees quantities and item names only |
| `cmd_list_price_edits` | **owner-only command** — no projection to redact |
| `cmd_stock_report` / `cmd_stock_group_summary` | retail value is owner-only under D51; stock quantities remain visible |
| `cmd_stock_health_summary` | **split** (§14.3): quantities and counts stocker-minimum (all-role), valuation to the owner |
| `cmd_sales_breakdown` | stays cashier — sales value only, no cost, no margin, no vendor side |

No list in this document claims to be exhaustive without inspection: each command's projection
is checked in its own phase, and the phase test asserts the redaction, not just the denial.

### 14.5 Leaving room for a future manager role

The role model is a **four-value ordered ladder** (`src-tauri/src/security/roles.rs:14-23`),
the ACL is **one table keyed by command name** (`commands.toml`, generated into
`acl_generated.rs` by `src-tauri/build.rs:18-70`), and the drift test compares the two
(`ipc_auth.rs:1400-1439`). Adding a **manager** role later is **not** an enum-plus-ACL change
only. It also requires:

- a **database CHECK** change: `users.role` currently accepts the stored role strings, and any
  new value must be admitted there and in the seed data;
- the **frontend role union and maps**: `Role` in `src/lib/security/roleGuard.tsx`,
  `ROLE_RANK` in `src/shell/access.ts:3-8`, `RANK` in `src/lib/security/acl.ts`, and the
  generated `Role` type in `acl.generated.ts`;
- **projection checks**: every command above must be re-examined for what the new role may see,
  because a role check that reads "owner or above" silently includes or excludes the new role
  depending on where it is inserted in the ladder;
- **owner gates re-stated as capabilities**: `require_role(&user, &[Role::Owner])` names a role,
  not a capability, so a manager who should price cannot be granted pricing without editing
  every such gate. The matrix in §14.1 is what gets re-read, not the call sites one by one.

None of that is redesigned here. The constraint this spec imposes is the one in §1.4: permissions
are expressed as **minimum role**, never as an exclusion, so the new role is granted by the
ladder rather than denied by a list.

That is a property of how this spec is written, and it is worth stating the constraint it
imposes on implementation: **no permission may be hardcoded as a role name** where the matrix
can express it. A check that says "only the owner" where §14.1 says the owner has the
capability is fine; a check that says "not the stocker" is not, because it would silently deny
the future manager a capability the matrix grants. Permissions are always expressed as
**minimum role** (`require_role`, `src-tauri/src/session.rs:54`) or as an ACL row, never as an
exclusion.

---

## 15. Risks

| # | Risk | Why it matters | Mitigation |
|---|---|---|---|
| R1 | **Unsupported dev databases stop opening.** | A previous inventory shape cannot be opened safely. | Refuse and preserve files; use a compatible app release or backup. Never reset production data (§11.4). |
| R2 | **A schema change can strand existing databases.** | Removing M-INLINE (D55) removed catch-up for arbitrary old schemas. | Register explicit, tested upgrade sources. Only the two recognized v2 shapes can upgrade to v3 (§11.4). |
| R3 | **The milli-paise 1000× bug.** | One misplaced `/1000` produces a price that is wrong by a factor of a thousand, and it looks plausible on screen. | `src-tauri/src/pricing.rs` is **the only conversion site** in the codebase. No other module divides or multiplies by 1000 against a rate. The resolver's own tests pin every row of the binding table in §5.2. A lint-style review rule should forbid a literal `/ 1000` outside that file. |
| R4 | **The line-total rule touches thirteen expression sites, not four.** | The frozen list names four sites, holding five expressions of the formula. Reading the code finds **eight** more (§5.4): the frontend mirror, the thermal receipt (twice), the return cap helper, and four detail pages. Missing one produces a bill that does not match its receipt or its refund. | All of §5.4 is in the Phase 4 file list, and the phase exit condition includes the receipt agreeing with the bill. |
| R5 | **Unit factor correctness.** | A wrong `factor_to_base` silently mis-sizes every sheet of a product. The `sqm` factor is truncated (§4.2). | One seeded table, one place to change it, and a test that converts a known sheet (8 ft = 2 438.4 mm, 32.000 sqft) and a known area. |
| R6 | **Dimension tolerance consistency.** | The 0.5 mm tolerance (D14), the 3-decimal `measure` rounding (D14), and the whole-sheet check against a rounded measure must agree, or the same physical sheet is matched by one operator and rejected by another. | All three live in one module and share one epsilon constant. The tolerance and the measure rounding are stated here so they cannot drift between the match step and the whole-sheet check. |
| R7 | **Measured-group valuation is wrong if the per-sheet cache is used.** | `stock_health_summary` multiplies stock quantity by `retail_price_paise` (`reports.rs`, baseline). For plywood, quantity is square feet and the cache is per sheet. | Match authoritative rates to their quantities (§10.2); do not use display caches. |
| R8 | **Cashier price edits weaken price control.** | D30 lets any cashier change any price with **no floor, no warning and no approval step** (D12). | The audit trail (D31) makes every change attributable, one row per edit in `sale_price_edits` (O4, decided), and the owner reviews it. It does not prevent the change, and the cashier gets no signal that it was unusual — the owner has accepted that trade (A1). |
| R9 | **`min_stock` must be converted before it can be compared.** | The reorder threshold is compared against stock in the group's unit (`reports.rs:879-884`). For plywood stock is square feet but the owner thinks in sheets, so a threshold stored as sheets would be off by the sheet factor. | The threshold is **entered in sell units (sheets) and converted to basis units with `measure` for the comparison** (O5, decided; §3.2). Measured groups without a threshold ship at 0, meaning no reorder warning. |
| R10 | **A missing price can be mistaken for zero.** | A stocker-created variation may have no catalogue price. | Keep it visible; require explicit entry before saving. Only the owner may sell at explicit zero. |
| R11 | **The unit registry replaces three tables that three command sets and five frontend call sites depend on.** | `units`, `sale_units` and `purchase_units` are read by the item form, the search box, the inward page, the sales page and the settings page. A partial migration leaves two sources of truth for a unit's precision. | The registry lands in Phase 1 as one atomic change, with its frontend mirror in Phase 2. No phase may leave both tables live. |
| R12 | **Catalogue pricing can leak through structural commands.** | Stocker-level commands build the catalogue but do not grant pricing. | Test that cashier and stocker cannot write catalogue rates or costs, including explicit zero. |
| R13 | **Raising report commands to owner breaks the cashier's screens if a page still calls them.** | `cmd_stock_report`, `cmd_stock_group_summary`, `cmd_top_items_sold` and the vendor-outstanding commands move to owner (D51); the reports pages that call them are already owner-only in the nav matrix, but a page or widget that calls a report command outside that matrix would break for the cashier. | The ACL raise and the UI gate ship **in the same phase** (Phase 4), and the phase tests assert both directions: a cashier is denied a financial report and still reaches a sales report. |
| R14 | **Receive-first can double stock or conflate unknown and zero.** | Completion and receipt are separate operations. | Do not repost stock, finalize incomplete purchases or rewrite unknown sale cost after later costing. Keep `purchase`, `free` and `opening` distinct. |
| R15 | **Void can leave stock and ledger inconsistent.** | Paid and unpaid bills require different guards. | Block paid void until explicit reversal. Insufficient stock rejects an unpaid void without changing stock, bill status or ledger. |

---

## 16. Decided points

§16.1 records the superseded plan, §16.2 records the O-items, and §16.2a records scope deltas.
§16.3 records the resolved U-items and the latest POS decisions.

### 16.1 The measurement-pricing plan is superseded

**A1 — The floor and the approval handshake are gone (was flag F8).** *Resolved.* `docs/measurement-pricing/PLAN.md`
is **replaced** by this specification (see the supersession note at the top). The floor, the
owner-approval handshake, the one-time approval token and the minimum-rate rules are **not**
part of this design. Price editing is **log-only**: no floor block, **no warning**, no approval
step (D12, D30, §5.7, §9.2). The owner-only explicit zero rule is separate (§9.1).

**A2 — The units design, the money model and the measured-line columns are replaced (was flags
F9 and F10).** *Resolved.* This specification governs the units registry (§4), the pricing math
(§5) and the `sale_items` shape (§11.3). The `Rat` module
(`src-tauri/src/units/rat.rs`, registered at `src-tauri/src/lib.rs:13`) is not used by this
design and gains no caller. It is **not deleted by this document**, which has no write scope over
code — it simply is not used, and no phase in §13 touches it.

**A3 — Only the shop's own barcode is stored (was flag F5).** *Resolved.* The shop's minted
barcode is the **only** barcode a variation carries (D24). No second barcode is captured at
inward and no second barcode column exists. §10.3 states the rule; the schema in §11.2 has one
barcode column and one unique index on it.

**A4 — The pinned pricing examples are stated in canonical milli-paise form (was flag F1).**
*Resolved.* The binding test table in **§5.2** restates every pinned example in the one
canonical unit — the rate in **milli-paise**, the results in **paise** — so no row can be read
two ways. The three owner-pinned cases map onto it as: the ₹60.00/sqft group rate
(`6_000_000` milli-paise) over a 32.000 sqft sheet, the ₹75.00/sqft axis rate
(`7_500_000` milli-paise), and the sub-paise rounding case (`1_235` milli-paise → 40 paise).

### 16.2 Decided points — the O-items and the design

The owner's final answers decided every point that had been left open. The IDs are kept so the
decision log, the body and this section stay traceable to one another.

| ID | Point | **Decided** | Where |
|---|---|---|---|
| **O1** | Marking `docs/measurement-pricing/PLAN.md` superseded | **The plan file stays untouched.** This document states that it is superseded (top of this document, §16.1 **A1/A2**); the owner marks the plan file itself separately. | top of the document |
| **O2** | Base unit per dimension class and the factor table | **Area `sqft`, length `m`, volume `L`, mass `kg`, count `pc`.** The seeded factors are the exact standard conversions to those bases, with `sqm` the one truncated value. | §4.2 |
| **O3** | What `effective_paise` means, and the valuation rule | **Valuation branches on the price basis:** measured groups are valued as square feet × the per-square-foot rate, other groups as quantity × price. | §5.2, §5.5, §10.2 |
| **O4** | Price-edit log shape: last edit or every edit | **A separate table, `sale_price_edits`, one row per edit.** | §5.7, §11.3 |
| **O5** | `min_stock` for a measured group | **Entered in sheets, converted to square feet for the comparison.** | §3.2 |
| **O6** | Visibility of a variation without catalogue price | **Superseded by U11:** visible, manual price required; owner needs-price worklist remains. | §8.3, §9.1, §14 |
| **O7** | Who may build the catalogue (groups, axes, variations) | **Any signed-in role may build the catalogue; only the owner may price, cost or archive it.** Cashier counter pricing is separate. | §14, D46–D53 |
| **O8** | Timestamp column naming | **Repository convention: `created_at` / `updated_at`**, both INTEGER epoch-ms. | §11.1, §11.2 |
| **O9** | Item wire name | **The wire name stays `name`, derived by join; the stored column is `variation_label`.** | §11.2 |
| **O10** | `quantity_precision` range | **Stays 0 or 3.** The wider 0..=9 range came from the superseded plan and is not adopted. | §4.1 |
| **O11** | Group templates: rows or code | **Database rows** in `item_group_templates`, editable later. | §3.6, §11.2 |
| **O12** | Default inward entry mode | **Pieces.** | §8.1 |

### 16.2a Scope deltas carried into the plan

These were found in the code while drafting and are **decided by this document**. They are listed
so a reviewer can see them, but they need no owner answer.

| Point | Decision | Where |
|---|---|---|
| The line-total rule reaches **thirteen** expression sites, not the four named in D11 | The eight additional sites are in the same change | §5.4, §15 R4 |
| `cmd_create_inward` is cashier-level today; stockers must be able to do inward (D44, D58) | The ACL row drops to **stocker**, with the drift test updated | §8.8, §13 Phase 3 |
| The duplicated test item inserts are **17**, not "roughly 12" | One shared `test_seed_item()` helper | §12 L15 |
| The `items.category` / `items.brand` strings need real FK targets, not just deletion | `item_groups.category_id` and `item_groups.brand_id` | §12 L7, L8 |
| The `Rat` module gains no caller under this design | Left in the tree; **deletion is not part of this document** | §16.1 A2 |

### 16.3 Owner decisions — U1–U11

| ID | Decided | Contract |
|---|---|---|
| U1 | Allow sales before costing. Snapshot unknown cost as `NULL`; report missing costs, and never rewrite recorded sale margin on later costing. | §5.8, §8.5 |
| U2 | Preserve pro-rata discount allocation and cap cumulative refunds at the original stored net. | §9.4 |
| U3 | Current variation cost comes from the latest finalized line cost. Do not land header discount, freight or tax in that cost. | §8.5 |
| U4 | Block paid purchase void until explicit payment reversal. Unpaid void fails atomically on insufficient stock. | §8.7 |
| U5 | At most one priced axis per group. | §3.3 |
| U6 | Owner-only damage adjustment with reason. Archive permits sell-through but no new receipts. | §3.2, §6.3, §14 |
| U7 | Correct quantity or vendor bill before posting a mismatch. Keep the draft; do not round. | §8.2 |
| U8 | Audit committed saved price changes, not keystrokes. | §5.7 |
| U9 | Receipt kinds are `purchase`, `free`, `opening`: complete owner cost, true zero, and owner value or explicit unknown, respectively. | §8.5a, §11.3 |
| U10 | Default to the latest eligible finalized rate and its original basis for this customer and variation, even below catalogue. Never fold discounts or refunds into the rate. Fall back to catalogue without matching history. Allow logged renegotiation. | §9.6 |
| U11 | Missing price is distinct from zero. Show “Enter price” and require explicit counter entry before saving. Cashiers supply a positive rate; only owners may sell at explicit zero. Only owners price the catalogue. | §8.3, §9.1, §14 |

### 16.4 Non-goals

Explicitly **out of scope** for this redesign:

| Non-goal | Note |
|---|---|
| **GST** | Handled outside the app. Inward tax is a plain amount (D35). |
| **Purchase orders** | No reorder workflow, no suggested-order generation. |
| **Per-customer price catalogues** | No maintained price lists; history-derived POS suggestions are in scope (§9.6). |
| **Vendor price lists** | No per-vendor price books. A vendor's rate arrives on the bill. |
| **Godown transfers** | The `transfer_in` / `transfer_out` movement kinds stay deleted (L10). No multi-location transfer flow. |
| **Quotation changes** | Quotations keep today's behaviour; they are not re-modelled onto the variation structure in this project. |
| **Price floor and below-floor owner approval** | Superseded with the measurement-pricing plan (A1). Price edits are log-only (D12, D30). |
| **Exact rational arithmetic** | Superseded with the measurement-pricing plan (A2). This spec uses milli-paise with `f64` and one rounding. |

### 16.5 What this document does not claim

- It does not claim a completed slice. Pricing A and schema B1 have started; implementation
  was approved in tested and verified slices with maximal safe parallelism.
- It does not claim the superseded plan's file has been edited. `docs/measurement-pricing/PLAN.md`
  is unchanged; marking it superseded is the owner's separate action (§16.2, **O1**).
- It does not claim the legacy `units` table is dead. It is live, writable and has registered
  stocker-level commands (`src-tauri/src/commands/units.rs:28-168`,
  `commands.toml:63`, `:90-92`). It is replaced by the new registry, not by nothing.
- It does not claim a green run. The commands in §13 are acceptance checks, not results.
- It does not claim the `Rat` module is removed. `src-tauri/src/units/rat.rs` is unchanged by
  this document and simply gains no caller under this design (A2).
- It does not claim that the planned implementation or cumulative verification gates have passed.
