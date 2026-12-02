# Measurement-based pricing and customer rate memory — business requirements

**Status: business requirements CONFIRMED by the shop owner on 2026-12-01. The technical plan is APPROVED WITH CONDITIONS by the Critic, but nothing is implemented.** The approved plan is [`PLAN.md`](PLAN.md) (Architect `ses_dd25fe7f2ffep6fQTfaTHFao69`; Critic `ses_dd2532a32ffesxT62s3ZIAAU03` approved the final revision after clearing 11 blockers, subject to six implementation conditions recorded there). Approval of a plan is not approval of a feature: **no measurement-pricing feature is implemented** — there is no database metadata, no migration, no command and no UI wiring for it in this repository. The only measurement-pricing source present is the pure-math module scaffold under `src-tauri/src/units/`, which carries no database, command or interface surface. Nothing here confers implementation, release, or production approval.

This document states **what the business must do**. It deliberately does not state **how** — table shapes, column names, where a remembered rate lives, which command carries it, and the exact approval handshake are the technical design lane's decision, and are now recorded in the approved [`PLAN.md`](PLAN.md). Requirements are numbered (`R1`, `R2`, …) so the plan, its implementation and its verification can cite them precisely.

Owner confirmation for this requirement set: **"yup correct"**, following the worked example in §2.1.

## 1. Scope of this document

In scope: per-line measurement-based pricing driven by the item's sale unit, effective-rate derivation and display, stock movement for measured items, remembered rates per customer and item variant, minimum-rate enforcement with owner intervention, and the customer/category reporting the owner asked for.

The unit model stays **generic and compatible across unit families** — count, length, area, volume and mass all remain expressible as unit metadata. Measurement pricing is not an area-or-length-only feature and must not hardcode square feet or inches; area and running length are simply the two families this shop's measurement items happen to use today. No new liquid-dispensing workflow is part of this scope (§7).

Explicitly out of scope, with the owner's own words where the owner gave them: §7.

Adjacent but separate tracks, referenced here only so nobody mistakes them for part of this feature:

- **Fail-closed production policy** (disable automatic destructive wipes, reject unauthorised reset/restore, preserve recovery data and logs) is an active Backend + Frontend work item. It is not a measurement-pricing requirement and is not gated by this document.
- **Backup format and key rotation are a separate track.** The new encrypted **v2 backup format and its owner-verified restore are approved by the owner**; the format design is in progress with Architect session `ses_dd2274d1effe3ixw69HD2GK0qP`. That approval is a requirement decision, **not** evidence that a backup works: the execution-verification gate **F-02a** still stands open, and no working backup or verified restore has been demonstrated. Key rotation and backup history are **not** approved. Neither is a measurement-pricing requirement.
- **Release approval is separate.** The current release is **not** approved for production; production security checks are still in progress. This document confers no release approval.
- The last recorded green frontend baseline (595 tests / 70 files, 2026-11-30, `docs/security-audit/verification-matrix.md:11`) **predates the currently active writers** and must not be reported as the current state of the tree.

## 2. Source quotations (verbatim)

### 2.1 The confirmed worked example (parent's example, confirmed by the owner)

> billing can start from the agreed total, then calculate the effective square-foot rate ... 100sqft gate 1piece₹1000=>₹10/sqft;1piece₹1050=>₹10.50/sqft;2pieces₹2100=>₹10.50/sqft. Enterratecalculatetotalorenteragreedtotalcalculaterate;lasteditedfieldcontrols;preserveenteredtotalexactly. Remembereffectiveratecustomer+matchingitemvariantafterfinalsale. Itemdims/areaprefilledactualsalemeasurementsallowedwithoutitemmasterchange.

### 2.2 Owner's direct answers

| Topic | Owner's words |
|---|---|
| Sale unit drives pricing | "see we define sale unit, if it's defined as pcs, then it's that, and if sqft then it's that and prices accordingly." |
| Gate inventory movement | "So it leaves as 1 unit, not seperate." |
| Cut units | "currently don't go for cut units since we aren't very complex app, keep it simple atm." |
| Remembered pricing | "if same gate same customer, old pricing and even edit at that time, and latest is remembered ... ensure if customer is entered it remembers, if not it doesn't ... remembers when, what, which shade/size ... Prices could be varaible at the sale. it's not 100% fixed." |
| Discounts | "we have no discount system as of now" |
| Loose-liquid example | answered "not required" |
| Reports | "which customer spent how much, and category ... build further personal relations ... improve sales" — confirmed with "yeh" |

## 3. Vocabulary

- **Sale unit** — the unit an item is priced in. Per the owner's answer above: a sale unit defined as *pcs* prices as pieces; defined as *sqft* prices as square feet.
- **Stock unit** — the unit stock is counted in. May differ from the billing measure (§4.4).
- **Area measure** — the square-foot area of a line, either entered directly or derived from dimensions.
- **Length measure** — a running length in feet, where an item calls for it.
- **Effective rate** — the rate per unit of measure implied by the line, e.g. ₹10.50 per sqft.
- **Agreed total** — the amount the customer and shop agreed for the line.
- **Item variant** — the shade and/or size a line is for. Shade and size are kept separate from each other.
- **Final sale** — a sale in its final, issued state. Drafts and quotations are not final sales.

## 4. Confirmed requirements

### 4.1 Line entry: quantity, rate, total

- **R1 — Either end of the calculation may be entered.** The cashier may enter an effective rate and have the total computed, or enter an agreed total and have the effective rate computed. Billing may therefore start from the agreed total and derive the square-foot rate (§2.1).
- **R2 — The last edited field controls.** Whichever of rate or total the cashier edits last is the authoritative input for that line; the other is derived from it. The two never fight each other.
- **R3 — The entered total is preserved exactly.** When an agreed total is entered, the bill total is that total, exactly as typed. Recomputing the rate for display or for memory must not perturb the total by a rounding step.
- **R4 — Labels are unambiguous.** The quantity, the rate and the total must be distinguishable on screen, and the rate must state its unit explicitly (₹/sqft, ₹/pcs, ₹/running ft), never a bare number.
- **R5 — Receipts agree with the screen.** A printed receipt must show the same quantity, measure, rate and total the cashier saw and approved.

### 4.2 Worked numeric requirements

These are the acceptance numbers. The gate in the example is 100 sqft per piece.

| Case | Pieces on the line | Area | Agreed total | Effective rate |
|---|---|---|---|---|
| A | 1 | 100 sqft | ₹1000 | ₹10.00 per sqft |
| B | 1 | 100 sqft | ₹1050 | ₹10.50 per sqft |
| C | 2 | 200 sqft | ₹2100 | ₹10.50 per sqft |

- **R6 — Cases A, B and C must reproduce exactly the rates in the table.** Cases B and C agree on ₹10.50 per sqft: the rate is a property of the area, not of the line total, and it does not change when the quantity changes.
- **R7 — What gets remembered is the rate, not the total.** After case B, the remembered effective rate for that customer and that item variant is **₹10.50 per sqft**. It is **not** ₹1050, and it is not ₹2100 for case C.
- **R8 — Entering a rate and entering a total reach the same line.** Entering ₹10.50 per sqft over 100 sqft yields a total of ₹1050; entering ₹1050 over 100 sqft yields ₹10.50 per sqft. Rounding on the way to a paise-exact total is the design lane's problem; the agreed total from R3 is never the thing that moves.

### 4.3 Measures, dimensions and prefilled values

- **R9 — Item dimensions and area prefill the sale line.** An item that carries dimensions or a known area shows them on the line when it is added, so the common case is a confirmation rather than a re-type.
- **R10 — The actual measurement at the sale wins.** The prefilled dimension or area is a default. The cashier may enter the real measurement for this sale (a gate that is not exactly standard, an odd size), and doing so must not require editing the item master. The item master stays as it was; the sale keeps what was actually measured. There is no offcut or wastage flow here — the owner explicitly ruled cut units out (R18), and this is only "measure this particular piece", not a new business behaviour.
- **R11 — Direct area entry is allowed.** For an item whose area is already known, the cashier may type the area straight in instead of supplying dimensions.
- **R12 — Area can also be derived from dimensions.** Supplying dimensions yields the area for the line.
- **R13 — Dimensions are compatible in inches and feet.** A dimension given in inches and the same dimension given in feet are the same dimension; the system converts between them so that a rate per sqft is comparable across entries.
- **R14 — There is no universal length-to-area factor.** A length alone does not become an area. Area comes either from a direct area entry (R11) or from two dimensions (R12). The design must not bake in any assumed width, height, or "one dimension equals so much area" rule.
- **R15 — "Running sqft" is not a term to use.** The owner flagged it as ambiguous. Use **Area (sqft)** and **Length (running ft)** where a length genuinely applies, and do not introduce a length concept for items that do not need one.

### 4.4 Stock movement and units

- **R16 — Stock leaves as whole units, one unit per piece sold.** Selling one gate leaves one unit of stock; selling two gates (case C) leaves two units. The owner's answer for the gate is verbatim: "So it leaves as 1 unit, not seperate."
- **R17 — The stock unit is not the billing measure.** An item may be stocked in pieces and billed in square feet; the two counts are separate and both must be right. "see we define sale unit, if it's defined as pcs, then it's that, and if sqft then it's that and prices accordingly" governs the *price*, not the stock decrement.
- **R18 — No cut units.** A gate is not cut into fractional or partial units for stock purposes: "currently don't go for cut units since we aren't very complex app, keep it simple atm." Area measured for pricing never becomes a fractional stock quantity.

### 4.5 Remembered rates

- **R19 — The rate is remembered per customer and per item variant.** The key is the customer plus the item, with the shade and the size carried separately. The owner accepted this shape explicitly.
- **R20 — A remembered rate applies only to the exact customer-plus-variant it was recorded for.** No price may cross from one variant to another — a rate learned for shade A is never offered for shade B of the same item.
- **R21 — Custom pricing for a named customer never reaches a walk-in sale.** Walk-in (no customer) sales neither read nor write a remembered rate.
- **R22 — Only final sales write memory.** A draft, a quotation, or any other working state is not a final sale and must not create, refresh or overwrite a remembered rate.
- **R23 — What is remembered is when, what, and which variant.** A remembered rate carries the occasion (when it was set), the item, and the shade and size it applies to.
- **R24 — The latest final sale wins.** If the same customer buys the same gate at a different price later, that later rate is the one remembered — including when the earlier bill was edited in the meantime. Editing an old bill does not rewind the memory to the old price.
- **R25 — A remembered rate is a default, not a lock.** Prices "could be varaible at the sale. it's not 100% fixed." The cashier may sell above it, below it (subject to R27–R30), or at it, on the spot.
- **R26 — Historical bills are immutable.** Writing a new remembered rate must not rewrite, reprice, or otherwise alter bills already issued.

### 4.6 Minimum rate and owner intervention

- **R27 — A minimum rate is optional and owner-configured per item.** The owner may set a minimum rate for an item; there is no minimum by default if the owner sets none.
- **R28 — Below the minimum, the owner intervenes.** A line priced under the owner's minimum cannot be completed by a cashier alone; it requires owner intervention before it goes through. At or above the minimum, the cashier proceeds freely.
- **R29 — The check must also fire when the total was entered.** If the cashier enters an agreed total instead of a rate, the implied effective rate must be checked against the minimum as well. Otherwise the check is trivially bypassed.
- **R30 — The approval step stores no secret material.** Whatever the owner's intervention looks like, the remembered-rate store and the sale record must not accumulate secrets (no PIN copies, no derived credentials). The mechanism itself is deferred to the technical design.

### 4.7 Reports and customer history

The owner asked for "which customer spent how much, and category ... build further personal relations ... improve sales" and confirmed it with "yeh".

- **R31 — Customer spend is net of returns.** Money returned to a customer reduces what that customer is shown as having spent.
- **R32 — Payments received are reported separately from outstanding.** A customer who has paid is not the same figure as a customer who still owes; the two must not be blended.
- **R33 — The owner gets shop-wide customer and category analytics.** Across the whole shop: who spent how much, by category, with rankings and a date filter.
- **R34 — The owner gets customer history.** For a customer: when each purchase happened, what was bought, which shade and size, the quantities, and the rates charged.
- **R35 — A cashier gets any individual customer's history and that customer's remembered rates.** The cashier may open **any** customer (not only one they served themselves) and see that person's history and remembered rates, but not shop-wide financial analytics.
- **R36 — A stocker gets no customer financial reports.** Neither shop-wide analytics nor a customer's spend history nor their remembered rates.

## 5. Current code versus what is required

Facts, with pointers to the canonical code. These are observations about today's tree, not a design.

### 5.1 What exists today

- Money is paise integers; a line's value is `round(qty × price)` less the line discount, and the Rust side is the authority with a TypeScript mirror: `src-tauri/src/commands/sales/helpers.rs:190-201`, `src/lib/cartMath.ts`.
- A sale line carries `qty` (REAL), `price` (paise per unit), `unit_type`, `line_discount`, `shade_note`: `src-tauri/src/db/schema_final.sql:592-607`.
- Sale kinds are `quotation`, `final`, `fbill`: `src-tauri/src/db/schema_final.sql:562-563`.
- Sale units are seeded `pcs`, `mtr`, `kg` only, and the sale-line `unit_type` has a `CHECK` limited to those three: `src-tauri/src/db/schema_final.sql:1059-1062` and `:600`. A `sqft` sale unit therefore does not exist yet at either level.
- The item master has no dimension, length or area column: `src-tauri/src/db/schema_final.sql:296-324`.
- A legacy `units` table with a `dimension` column (`volume | mass | area | count`) is **live and writable**: it is created in the schema, asserted present by the migration test (`src-tauri/src/db/schema_final.sql:154-164`, `src-tauri/src/db/migrations.rs:65`), and still has registered, Stocker-ACL'd commands `list_units`/`create_unit`/`update_unit`/`deactivate_unit` (`src-tauri/src/commands/units.rs`, registered at `src-tauri/src/lib.rs:471-474`). The live item path does not use it — items resolve `sell_unit_id` against `sale_units` — so those commands are unused by the measurement work and must be left untouched.
- `unit_conversions` is **not live**: `schema_final.sql` creates it (`:176`) and seeds `sqft`↔`sqm` and other factors (`:908-945`), then drops it in the same file at `:1253` (`-- N16. Drop unit_conversions table`). It exists in no shipped database, and no Rust command reads it. The design must not revive those legacy conversion factors. The design must decide which unit store it builds on — this document does not.
- The cart already lets the cashier edit a line's rate directly (`src/pos/sales/Cart.tsx:125-152`), and for `mtr`/`kg` lines the amount field is editable and recomputes the quantity (`src/pos/sales/useSaleDraft.ts:20-29`, `:299-307`). There is no agreed-total-entered path today.
- **Two different return-attribution rules are in use today.** A return shrinks `sales.total` in place (`src-tauri/src/commands/sales/return_sale.rs:473-479`). `cmd_daily_sales`, `cmd_sales_breakdown` and `customer_ledger` then *restore* the bill to its original value on the bill's own date and carry the refund as a separate negative on the return's date (`src-tauri/src/commands/reports.rs:470-486`, `:68-76`; `src-tauri/src/commands/customer_ledger.rs:135`). `cmd_top_customers` instead sums the already-shrunk `sales.total` and emits no return line at all, so the whole net amount lands on the bill's date (`src-tauri/src/commands/reports.rs:713-741`). Both are "net of returns" in total, but they disagree on *which period* a refund lands in. R31 needs one rule chosen deliberately, not inherited by accident.
- `customer_ledger` returns bill-level rows only (sale / return / payment, with an item count as particulars), not per-line shade, size, quantity or rate: `src-tauri/src/commands/customer_ledger.rs:119-233`.
- Sales reporting currently groups by brand and by customer type; stock reporting groups by brand/category. There is no customer × category revenue report: `src-tauri/src/commands/reports.rs:420-512`, `:174-266`.
- The reports page is owner-gated in the shell (`src/App.tsx:517-518`, `<RoleGuard minRole="owner">`) and the sidebar entries for it are owner-gated in the nav access map (`src/shell/access.ts:16-18`), while the underlying report commands sit at Cashier+ in the ACL (`src-tauri/src/security/ipc_auth.rs:592`, `:596`, `:616`, `:415`). Note that the nav's three report links all point at the same `sales-report` route with different sections (`src/shell/nav.ts:48-50`), and the route parser maps every `#/reports/...` hash to that one tab (`src/shell/routing.ts:102`).
- The dashboard's Business tab is readable by any non-stocker (`src/shell/routes/dashboard/access.ts:28-30`, `roleCanReadBusiness`) and already shows a **shop-wide** "Top customers" list to a cashier, via `cmd_top_customers` (`src/shell/routes/dashboard/BusinessTab.tsx:69`, `:206-225`). That is a customer-spend surface at cashier level today, which R33/R35 must account for explicitly rather than assume it does not exist.

### 5.2 Gaps this requirement set implies

- Square-foot pricing is not expressible today: neither a `sqft` sale unit nor a `sqft` line `unit_type` exists (R1, R6).
- No item dimensions or area exist to prefill from, and nothing records a per-line measurement (R9, R10, R11, R12).
- The stock decrement is driven by the sale line's own `qty` — `deduct_stock_for_line` passes `line.qty` straight through to the pick planner (`src-tauri/src/commands/sales/helpers.rs:532-540`, `deduct_item_stock` at `:499-530`). So once a line's quantity becomes an area, stock would decrement by square feet, not by whole units (R16, R17, R18). The stock quantity and the billing measure have to be separated somewhere, and that separation does not exist today.
- No customer+variant rate memory exists in any form (R19–R26).
- No agreed-total entry path, no last-edited-field authority, no minimum-rate check, and no owner-approval step for below-minimum lines exist (R1–R3, R27–R30).
- No owner-level customer × category report and no per-line customer history exist (R31–R36). The closest thing to a customer-spend figure today is `cmd_top_customers` (shop-wide, total-value-and-bill-count only: no rate, shade or size detail), surfaced on the owner-gated reports page and on the cashier-readable dashboard Business tab.
- The two return-attribution rules noted above (§5.1) have not been reconciled into one, so "customer spend net of returns" is not currently a single well-defined number (R31).

### 5.3 What the approved plan decides

These were not decided here. They are now decided in [`PLAN.md`](PLAN.md), and that plan is the authority for them: table and column shape; where a line's area, length and effective rate are stored; how the measured value relates to the stock movement; how the variant key is expressed; how the minimum rate and the owner-approval handshake are implemented; rounding of an effective rate to paise; the treatment of the legacy `units` table and the dropped `unit_conversions` table; how the "no cut units" rule is enforced in the stock ledger; and the report queries behind R31–R36. This document remains the authority for *what* the business requires.

## 6. Acceptance checklist for implementation and its verification

The plan is approved; implementation has not started. Against R1–R36, a build is acceptable only when it can show:

1. Case A, B and C of §4.2 reproduced exactly, in both directions of entry (rate entered, total entered), with the entered total unchanged (R6, R8).
2. A rate-entered line and a total-entered line resolving to the same bill total when they describe the same sale (R1, R2, R3).
3. One gate sold leaves one unit of stock; two gates sold leave two units; a measured area never produces a fractional stock movement (R16, R18).
4. A walk-in sale writing no memory, and a named customer's rate never surfacing for another customer, another variant, or a walk-in (R20, R21).
5. A draft or quotation writing no memory, and a later final sale at a different price becoming the remembered rate even after the earlier bill is edited (R22, R24).
6. An old bill unchanged after a new remembered rate is stored (R26).
7. A below-minimum line blocked for a cashier whether the rate or the total was typed, and passable with owner intervention (R28, R29, R30).
8. Customer spend net of returns, with payments received and outstanding shown as separate figures (R31, R32).
9. Role behaviour: owner sees shop-wide customer and category analytics with rankings and date filter; a cashier sees **any** individual customer's history and that customer's remembered rates; a stocker sees no customer financial report (R33–R36).
10. A line measured differently from the item master, with the item master unchanged (R10).
11. An area entered directly, and an area derived from two dimensions, with no length-to-area factor anywhere (R11, R12, R14).

## 7. Out of scope

- **CRM, campaigns, marketing automation.** Not requested, not in this work.
- **Cutting off, cutting, nesting.** Not requested, not in this work.
- **A separate loose-liquid / paint-by-measure workflow.** The owner answered "not required" to the 10 ml example clarification. The unit model must stay generic — it must not become an inch-and-sqft-only model (R15, §5.1) — but no dedicated liquid workflow is built.
- **Discounts as a feature of this work.** The owner says "we have no discount system as of now". Note for accuracy: the codebase already carries line-level and bill-level discount columns (`src-tauri/src/db/schema_final.sql:601`, `:565`) and an editable discount cell in the cart (`src/pos/sales/Cart.tsx:128-136`). This document does not rely on them, does not extend them, and adds no discount scope here; changing that behaviour is a separate decision.

## 8. Provenance

Owner-confirmed on 2026-12-01 ("yup correct") after the worked example in §2.1. Quotations in §2 are verbatim. Any change to a numbered requirement in §4 needs fresh owner confirmation; the technical design lane must not alter §4 to suit its own shape.
