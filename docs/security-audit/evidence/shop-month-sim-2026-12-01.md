# Shop month simulation — evidence (2026-12-01)

Scope: ~30 fake days across setup, sales/returns/inward, day-closes with
skips/refunds, stock flow, outstanding/payments, backup/restore + updates
path, devices/users config, multi-user permission attempts (incl. denied).
Harness: `tests/frontend/shop-month-sim.test.ts` (9 tests, green).
Pure frontend contracts only. No backend, no Keychain, no GUI writes.

Isolation: HOME redirected to `mkdtemp` `pkb-month-sim-*`; in-memory
keyring fake (`Map`); `ipc.getSetting`/`setSetting` spied at IPC boundary;
real logic under test unmodified. Final test asserts isolated HOME empty.
Fake fixtures only (items 101/102/103, customer 7, deterministic modulo
pattern — no sleeps, no randomness).

Runner: `pnpm vitest run tests/frontend/shop-month-sim.test.ts` → 9/9 pass.
Only the new suite ran. No source files changed.

## Verified (green in sim)

- V-01 money math: `computeLineValue` floors discount overflow to 0;
  `cartTotal = max(0, subtotal − bill_discount)`; 30-day ledger totals
  non-negative; `format → parse` roundtrips exactly.
- V-02 stock/outstanding: stock never negative; dues never negative;
  `returnableQty`/`netUnitRate`/`autoRefundSplits`/`returnBlockReason`
  fail closed (walk-in over-refund stays unassigned and blocks save).
- V-03 day-close: closes append-only, skips explicit (days 10/20/30);
  `varianceStatus` ±500 tolerance; `laterChanges` names post-close mode
  moves; `previousPeriod` equal-length; `cashierName` fallback.
- V-04 reports: `dayLine` modes + credit = total every day incl. refund
  day; `totalsLine` sums columns.
- V-05 RBAC (sampled): owner passes; cashier trade-ok/owner-denied;
  stocker trade-denied/catalogue-ok; `canDo` default-denies unknown ops
  and null roles.
- V-06 backup/restore fail-closed: 12-char floor enforced before IPC;
  v1 refused before IPC; RAM passphrase drops on lock; missing-credential
  regex does not match wrong-passphrase; `sanitizeBackupError` strips path.
- V-07 policy/config: absent keys → safe defaults (never 0 min, never
  armed); legacy armed `wipe_on_duress` not honoured; destructive /
  out-of-range saves reject before write; `loadBool`/`loadNumber`/
  `saveSetting` round-trip.

## Issues / observations (no source fixes; severity owner-decided)

- ISSUE-01 LOW (fail-open note, already pinned in
  `tests/frontend/shell-role-gates.test.tsx:82-89`): unknown tab ids
  default to stocker in `roleCanAccessShellTarget` (`?? "stocker"`).
  Repro: `roleCanAccessShellTarget("stocker", "new-secret-tab") === true`.
  A future sensitive tab added without a matrix entry is visible to
  stocker until the pin test notices. Suggest default-deny or a
  build-time exhaustiveness check.
- ISSUE-02 INFO (fail-closed naming seam): `canDo` keys are the exact
  generated ACL names. Repro: `canDo("owner","list_day_close_paged")`
  is `false`; `canDo("owner","cmd_list_day_close_paged")` is `true`.
  A missing `cmd_` prefix silently denies even owner — safe direction,
  but confusing. Found when the sim first used bare names. Suggest a
  dev-time warning or alias map (owner decision).
- OBS-03 LOW (dust): `netUnitRate` uses `Math.floor`, so qty × rate can
  sit 1 paise under the line value (e.g. qty 3 × ₹10 − ₹0.01 → 999).
  Respects the backend per-line cap; customer refund short by dust.
  Repro: `netUnitRate(item({qty:3,price:1000,line_discount:1})) === 999`.
- OBS-04 cosmetic: `formatRupeesFromPaise(-100) === "₹-1.00"` (sign after
  the symbol). Repro in `tests/frontend/money.test.ts:39-42`.
- OBS-05 contract note: `parseRupeesToPaise` collapses all bad input to
  0; only `tryParseRupeesToPaise` distinguishes bad vs zero and enforces
  the ₹1B cap. Callers needing the distinction must use the strict form.
- OBS-06 design note: `varianceStatus` labels ±500 as "Matched" (Q21).
  By design, but a systematic small shortage hides behind the label;
  `laterChanges` still surfaces post-close edits.

## Red-run history (harness sensitivity, not product defects)

- R-1 reports fixture: first draft set `grand_total` independent of
  modes, so `cash+upi+card+other+credit === total` failed (10100 vs
  10000). Corrected fixture computes `grand_total` as the mode sum.
- R-2 RBAC fixture: first draft used bare op names
  (`list_day_close_paged`, `create_sale`, `close_day`), so owner day-close
  attempt returned false. Corrected to generated names
  (`cmd_list_day_close_paged`, `cmd_create_sale`, `cmd_trigger_day_close`).
  Both reds broke only the new assertions (runner check), then passed
  after fixture fixes — the seam is recorded above as ISSUE-02.

## UNVERIFIED (backend/Rust — not exercisable from this frontend sim)

No red or green claimed; needs owner-authorized backend harness:
lockout escalation across windows (F-05), monotonic anchor/rollback
(F-06), keyed backup snapshot + legacy/derived path mismatch (F-02a),
keyed-envelope restore gate/swap (F-02b), first-launch restore
pre-decrypt wipe + second-DB write (F-32), duress/hostile paths (F-33),
master-health aggregate vs measured checks (F-34), receipt-temp and
DB-residue cleanup (F-09/F-10). Existing audit findings stand as written
in `docs/security-audit/findings.md`.

## Files

- Suite: `tests/frontend/shop-month-sim.test.ts` (new, only file added
  besides this evidence note).
- This note: `docs/security-audit/evidence/shop-month-sim-2026-12-01.md`.
- No source files modified. No profile/Keychain/GUI writes made.
