# Backup & recovery — technical plan (PKB2 envelope, crash contract, path authority)

**Status: contract APPROVED WITH MANDATORY CONDITIONS by the Critic. Implementation NOT started. Not released. Not production-ready.**

- **Requirements of record:** user-approved backup requirements D1, D3, D4 (below, §1). This plan implements them; it does not restate or alter them.
- **Provenance:** Architect `ses_dd2274d1effe3ixw69HD2GK0qP` produced the design (v2.1, then v2.2 replacing the bad journal); Critic `ses_dd1cd257fffeHTldRACvwD0Nsz` gave **FINAL APPROVE_WITH_CHANGES (802)**. Approval is of the contract, subject to the **mandatory conditions** in §10 — it is not approval of an implementation, a release, or production readiness.
- **What exists today:** the v1 backup path is broken (F-02a: `backup_now` fails; no envelope is produced — `docs/security-audit/findings.md` F-02a); the auto-wipe of unknown-schema databases is **still in code** (`src-tauri/src/db/mod.rs:85-88`) and must be removed by lane B; there is **no restore journal** anywhere in the tree. Nothing in this plan is implemented.
- **DB activation for measurement P2+ stays BLOCKED** until the approved format is implemented **and** rollback is verified (§9). The owner **approved** the v2 format and owner-verified restore — approval is granted and is not the blocker. The blocker is execution. **Key rotation and backup history are not approved** and are excluded from this plan.
- This plan authorises no commits, releases, version bumps, key rotation, data wipes, Keychain writes, or production-credential tests.

Path proposals are marked as such. Every cited source path below was verified present at the time of writing.

---

## 1. User-approved requirements (D1, D3, D4)

These are the owner's decisions. The plan satisfies them; it invents no new business behaviour.

- **D1 — RAM-only secrets; scheduled backups pause visibly; day-close keeps its choices.**
  - The recovery phrase (and any derived credential) lives in **RAM only, until Lock**. After restart or lock, the app **asks again** — it never silently reuses a secret it no longer holds.
  - A scheduled backup that cannot run without the owner is **PAUSED and VISIBLE**, not failed silently and not bypassed. The paused state names what it is waiting for (owner + RAM credential).
  - Day-close keeps its existing `back_up | skip | fresh` choice. A backup taken there requires the **phrase**, or an **explicit, recorded Skip**. There is no automatic bypass and no fatal dead-end without a choice.
- **D3 — restore disables non-owner accounts, preserves everything else.**
  - After restore, **all non-owner accounts are DISABLED**. Identities, history and foreign-key rows are **preserved** — nobody is deleted. The owner resets passwords / reactivates.
  - **Existing-install restore preserves the local owner PIN, DEK, keywrap and audit key.** The local lock stays exactly as it was.
  - **Fresh-install restore takes a NEW owner PIN and the SOURCE DEK**, and carries the **source's original recovery wrap** — so the **original recovery phrase stays valid** for the restored copy while the **old owner PIN is not valid** there.
- **D4 — v1 archives are retained, never silently consumed.**
  - **All v1 archive files are retained.** A normal restore **REFUSES v1** and says so plainly, with a clear legacy label. Legacy recovery is a separate, labelled path — it is **not** a shipping gate for this work.
  - **Excluded:** signing-key rotation and rotation history; storing the phrase at rest; any consent flow beyond what D1 states.

---

## 2. PKB2 envelope contract (binding)

Wire name **`PKB2`**. Layout: **`PKB2` + u16BE header-len (≤ 8192) + JSON HEADER (raw bytes, used as AAD) + chunked AES-256-GCM body.**

### 2.1 Header (JSON, raw bytes are the AAD)

| Field | Value / constraint |
|---|---|
| `format` | `"pkb2"`, exact |
| `version` | `3` — v3 breaks v2 compat by design |
| `app_id` | exact `in.paintkiduakan.master` |
| `created_ms` | creation time, ms |
| `gen` | UUID for this archive generation |
| `min_reader` | `3` |
| `schema_id` | schema identity of the payload DB |
| KDF | **argon2id, m = 262144 KiB (256 MiB), t = 3, p = 1**; **salt 16 bytes, random per archive** |
| AEAD | chunk plaintext **65536 bytes**; nonce = **4-byte random PREFIX + u64BE chunk index** |
| `payload_plain_len` | exact plaintext length |
| `ciphertext_len` | exact ciphertext length |

### 2.2 Body (25-byte framing)

`u8 section-count = 3` + three `u64BE` section lengths (`CONTAINER_PREFIX = 25`), then exactly three sections in order:

1. **DEK, 32 bytes** (encrypted — there is **no DEK-hex secret fallback** anywhere in v2/v3);
2. **keyed SQLCipher DB, ≤ 32 GiB artifact cap** (cipher compat 4, page size 4096) — enforced on the trusted seal input and post-AEAD, never as a pre-auth gate on untrusted bytes;
3. **META, ≤ 1 MiB** (post-AEAD).

Framing sum must be exact: **no trailing zeros, no extra bytes, no truncation, no reordering, no chunk-order drift.**

### 2.3 META contents

- Owner and shop identity; item / sale / customer / vendor / user **counts**; `schema_id`.
- **Source real recovery-wrap subset**: recovery salt, KDF params, wrapped DEK, backup salt, wrap version and creation. **Omit PIN salt, PIN wrap and PIN verifier** — META never carries PIN material.
- **Owner binding (`domain_hash`) is a splice check, not third-party auth.** It detects a META/DB mismatch; it authenticates nothing by itself. On a **fresh** install there is no local owner to compare against — the **source owner DB must match META** instead. On an **existing** install, the restore dialog shows an explicit **LOCAL vs ARCHIVE shop/owner preview** and requires explicit **Confirm**.

### 2.4 Key hygiene

- **Per-archive new random salt**, always — including a fresh, independent `backup_salt` for the keystore side.
- An **old recovery phrase still decrypts old archives after any rotation** of current secrets. Losing an old secret can strand its archives; rotation does not cryptographically kill files — archive readability follows the secret each archive was sealed with.

---

## 3. Exact caps and validation order (binding, Critic-verified)

```
MAX_PLAIN  = 34_360_787_001  = 25 + 32 + 34_359_738_368 + 1_048_576
CHUNK_PLAIN = 65_536  →  ceil chunks = 524_305
MAX_CIPHER = 34_369_175_881  = MAX_PLAIN + 16 × 524_305
MAX_FILE   = 34_369_184_079  = 6 + 8_192 + MAX_CIPHER
```

(Check: 524 304 × 65 536 = 34 360 786 944 < plain ≤ 524 305 × 65 536; 34 360 787 001 + 16 × 524 305 = 34 369 175 881; + 8 198 = 34 369 184 079. Source: `src-tauri/src/backup_v2/format.rs` consts + `caps_math_exact` test.)

v3 breaks v2 compat by design (`VERSION = 3`, `MIN_READER = 3`; u64BE section lengths vs old u32BE).

### 3.1 Pre-authentication caps (before KDF, before any allocation)

Validate, in this order, **before** spending KDF cost or allocating for untrusted lengths:

1. Plaintext length is **positive** and **≤ MAX_PLAIN**.
2. Chunk size is exactly the fixed 65 536; KDF params are exactly the fixed triple (256 MiB, t=3, p=1) — **no attacker-chosen 512 MiB / t=16**.
3. Header length ≤ 8 KiB.
4. File length from metadata **equals `6 + header_len + ciphertext_len`** and is **≤ MAX_FILE**; ciphertext length matches the **cipher formula** (`plain + 16 × ceil(plain / 65_536)`).

The 32 GiB DB cap is **not** a pre-auth gate — pre-auth covers only plain/cipher/file caps plus the fixed KDF/chunk profile; DB and META section caps enforce post-AEAD (§3.2).

### 3.2 Post-AEAD checks

After decryption: component caps (DB ≤ 32 GiB artifact cap, META ≤ 1 MiB), **DEK length exactly 32**, and the **exact framing sum** (§2.2). Reject trailing zeros, extras, truncation and reordering.

### 3.3 Streaming and naming

- **Stream in 64 KiB units. Never `read_to_end` the body.**
- Archive filename carries a **UUID suffix** and is created with **`create_new`** — never overwrite.

### 3.4 Errors and concurrency

- **Stable typed errors.** No raw SQL text, no I/O internals, no argon2 internals, and no secret material cross the IPC boundary.
- Async commands run CPU/KDF work in **`spawn_blocking`** behind a **SINGLE private `AtomicBool` with `compare_exchange`** and an **RAII permit**, acquired **before** any untrusted-cost work. No queue, no new tokio dependency. Session / install / auth gates run **before** any cost is spent.

---

## 4. Commands

### 4.1 Fresh restore (`CREATE`)

- Owner ACL check runs **before** path resolution and **before** any cost.
- Uses the existing **counter-aware** `verify_owner_pin(state, pin) -> Result<(), AppError>` (`src-tauri/src/commands/auth/session.rs:31`), which shares the session lockout budget and requires the private owner entry path.
- The recovery phrase must be **≥ 12 characters**; anything shorter (or absent) means **RAM holds no credential** — clear and refuse, do not proceed.
- `state.db_path` is required and the **existing-only** rule applies: a fresh restore writes to the designated path, never to an arbitrary caller-supplied location.
- **Keyed source → keyed destination with the SAME DEK** (cipher compat 4, page size 4096). WAL snapshots follow the proven 10-canary pattern.
- The v2 body DEK travels **encrypted only** — no DEK-hex fallback.

### 4.2 Backup API and rekey

- The backup API uses an **independent destination key** (per-archive salt, §2.4).
- The **proven existing-restore path rekeys**: the source artifact's DEK is rewrapped to the **local DEK** on install, and the **local keywrap is retained** (not replaced by the archive's wrap).
- A fresh install takes the **source DEK plus the new PIN wrap** and carries the **source recovery wrap** (§1, D3).
- Snapshot and user-row changes from staff-disable (D3) keep counts **consistent** — the META counts must match what is actually installed.

### 4.3 Test boundaries

- **No production OS-credential test on macOS** unless consent is explicitly given. The preferred seam is a **private dependency-injected test sealer** — never a production bypass.
- Any test harness that must differ by build **MUST `compile_error!` in release**, plus a CI assertion that it cannot ship.
- Command tests use **REAL SQLCipher and the real commands** — not helper-only coverage and not caller-supplied DEKs.
- Keychain-safe CI runs on Ubuntu with an injected sealer; a macOS `HOME` sandbox alone is **not** OS-credential isolation.

---

## 5. Strict schema rule (HARD RULE)

- **REMOVE the automatic wipe from `Db::open`** for unknown schemas and for non-empty databases missing the marker (`src-tauri/src/db/mod.rs:85-88`). Replace it with **reject-and-preserve**: keep every byte, return a **stable error**.
- A **brand-new EMPTY database** is allowed **only** on the explicit new-install path — emptiness is proven first, then the schema is applied.
- **Staged open** for anything else: open with the key and pragmas against a **known PKB2 baseline** (`SCHEMA_FINAL` hash registry); future known schema IDs are **registered**, never inferred. Run `run_inline_migrations` **only** there, then the marker, then `quick_check`, then counts. An **unkeyed open must fail**.
- **Never** feed an unsupported old, future, or corrupt schema into the normal `Db::open` path. The baseline rule covers the baseline; it does not invent historic migrations.

---

## 6. Path authority

- **Live paths:** the Tauri `app_data_dir` and `dirs::data_local_dir()` joined with the app id — **both Windows-proven** (`src-tauri/src/session.rs:74`, `src-tauri/src/security/app_paths.rs:126-151`). These two roots are the authority; nothing else is scanned.
- **Metadata must enumerate ALL app-owned, hashed generations**: the DB, `.keystore`, `.ks_ext`, `.al`, WAL/SHM, `prev`/`bak` copies, legacy DB + keywraps, the `pkb_cache_v2` decoy, journals, and the stage directory.
- **Journal recovery runs BEFORE any empty-proof.** No arbitrary home-directory scans, no deletes outside the owned set.
- Keystore resolution: the runtime `<hash>.keystore` is **canonical**; `.ks_ext` is a **READONLY fallback used only if the canonical file is absent**. If **both** exist and **conflict**, **FAIL and preserve both** — never pick one silently.
- Migration aligns paths **without overwriting the original**.
- **All v1 files are preserved.** A v1 local census may record counts in metadata — **optionally, and never via a passphrase dump.**

---

## 7. Crash contract (MANDATORY, approved v2.2)

### 7.1 Stage before any live move

The staged DB and the **SEALED keywrap are VERIFIED BEFORE any live byte moves**:
- existing install: the stage holds an **exact local sealed copy + the DEK**;
- fresh install: the stage holds the **new PIN wrap + the old recovery wrap**.

### 7.2 The root journal

- Path: **`<db>.restore-journal.json`**, written **UPFRONT** with **fsync of file + directory BEFORE any mutation**.
- Contents: mode; generation; **STABLE once assigned**; previous paths; old family hashes; staged hashes; destination; stage directory.
- Stage directory **0700**, stage files **0600**.

### 7.3 Fencing and ordering

1. Owner verification runs **OUTSIDE the db mutex**.
2. Reacquire: authorize → session → epoch → live-token.
3. **Fence all writers** with the `state.db` guard plus an operation epoch / in-progress flag.
4. Close audit / Db / Windows handles; **capture the post-close actual family** (the WAL may already be gone); then write the journal.
5. **Never blind-timestamp `Prev` per retry** — generations are stable once assigned.
6. **No awaited-mutex deadlock**: the mutex is never held across an await.

### 7.4 Commit

**COMMIT is identical for fresh and existing**: a fsynced **COMMITTED** marker written **only after ALL required DB/keystore installs complete**, plus a **directory fsync after EACH rename**.
- Existing install: the **keywrap is UNCHANGED** by the restore.
- Fresh install: the DB and the new keystore (2 files) are both covered by the journal.

### 7.5 Startup reconciliation (BEFORE bootstrap / empty-proof)

Startup reconciles **PRESENCE + EXPECTED HASH, never phase alone**:

| Journal state | Action |
|---|---|
| No journal | Normal old boot |
| Prepared, live untouched | Roll back or discard the owned stage only |
| Prepared, live MISSING, prev OLD | Restore prev after hash verify |
| Prepared, live NEW, prev OLD, pre-commit (existing) | Roll back |
| Fresh: DB new + KEY missing, stage KEY valid | Complete the keywrap, verify both, COMMITTED |
| Fresh: KEY new + DB missing, stage DB valid | Complete the DB, verify both, COMMITTED |
| Committed, new verified | Roll forward: clear epoch/sessions, **keep Prev** |
| Source gone, DST at expected hash | Already done — no-op |
| Split WAL/SHM vs component manifest | Existing pre-commit → ROLLBACK; fresh → complete |
| Corrupt / torn journal / hash mismatch / uncertain | **FAIL CLOSED**: preserve ALL, return a recoverable error, **NEVER** fall through to normal bootstrap |

### 7.6 Rollback quarantine (Critic mandatory condition)

Rollback **NEVER overwrites unknown or new LIVE bytes**:

1. Move the NEW live family to an **OWNED quarantine FIRST**.
2. Verify the PREV hash.
3. Restore PREV.
4. Preserve BOTH families.
5. Return a recoverable error.

Consequences: **no auto-delete of previous generations**; no discard that copies only the key or only the DB; **no journal removal before the verified generation lands plus a directory fsync**. After COMMITTED, **roll forward only** — no silent fallback to the old generation. Retain the previous DB + keywrap + logs + backups (this is retention, not a new broad cleanup). An interrupted journal is **fail-closed**, never an irrecoverable DB-without-key.

---

## 8. Lanes

| Lane | Owns | Rules |
|---|---|---|
| **F — pure byte codec** | The wire format: parsing, framing, caps, streaming | **3 modules are enough — no 6-layer stack.** The crate root exposes **ONE `pub mod`**. Owned by F. **No callers until DB activation.** |
| **B — backend** | Strict `Db` (no-wipe), keyed snapshot, journal, startup reconciliation, fallback, backup/restore commands, scheduler, day-close wiring, auth gates | Starts **after the F interface and its contract land**. **Owns Rust — not the frontend and not the `lib.rs` declaration surface.** Must fix the `Db::open` wipe still in code. |
| **U — frontend** | IPC backup panel (`src/shell/backup/BackupPanel.tsx`), restore dialog, first-launch restore: explicit Confirm, owner-PIN (existing) / new-PIN (fresh), phrase minimum 12, paused statuses, v1 legacy labels, no async blocking | **No Rust.** |
| **Docs** | As-built documentation (separate lane) | This plan is the contract; the as-built record follows implementation. |

### Activation gate (all must hold)

Actual commands exercised end-to-end: **fresh round-trip with a NEW PIN**; **source-recovery proof**; **old staff accounts disabled**; existing-install re-auth with **wrong-PIN counting against the gate** and **no local owner change**; **independent key rekey**; **DB+WAL snapshot**; every crash cut (rollback, fsync, sharing failure, malformed-cap cancel, concurrency, unknown-schema bytes preserved, no secrets in logs, files 0600). Tests use **REAL SQLCipher and the real commands** — helper-only coverage and caller-supplied DEKs do not count.

CI runs keychain-safe on Ubuntu with an injected sealer; a macOS `HOME` sandbox alone is **not** OS-credential isolation. Measurement P1 (`Rat`) is done; **measurement P2+ stays gated on a working backup plus verified rollback — not on design approval alone.**

---

## 9. Status today (2026-12-01)

- **Contract:** APPROVED WITH MANDATORY CONDITIONS. Critic gate **F: ACCEPT**; lanes **B/U: ACCEPT WITH conditions**. Review verdict **APPROVE_WITH_CHANGES** stands; the required quarantine / fail-closed writer condition (§7.6) is unchanged.
- **Lane status:**
  - **F — COMPLETE, scoped.** Pure byte codec implemented and hardened: `src-tauri/src/backup_v2/mod.rs` + `format.rs`, exposed as `pub mod backup_v2` (`src-tauri/src/lib.rs:16`). Writer-reported: **15 focused tests pass**; `cargo check` (lib) and scoped clippy clean with **zero codec warnings**. An Adversary pass found **four fixes, all fixed**, focused 15 green (KEK/source-DEK scratch zeroize; 1024-byte max pre-scan before KDF; canonical UUID filename; deny unknown JSON fields). **Pure byte codec — NO callers, NO DB activation.**
  - **U — COMPLETE, UI-only.** Frontend implemented: **34 tests / 5 suites**, `tsc`/`lint` clean. Tests and UI only — **no Rust wire integration**. The wrappers **expect** `verify_owner_pin` and `restore_into_first_launch.new_pin` **from lane B**. The API boundary rejects v1 **before** PIN/IPC; session lock epoch is not reheld.
  - **B (B0+B1) — IN PROGRESS.** Backend child `ses_dd25e477cffen43BVaEYXR1bsu` still running, no completion yet. **No working backup/restore. F-02a remains. Schema no-wipe and current key paths pending.** No backend status is asserted beyond this.
- **Staging rule (unchanged, now load-bearing):** `open` emits DB chunks incrementally **before** whole-archive validation completes, so the backend staging rule **MUST remain quarantined** until `open_archive` returns `Ok`. **No live mount or promote on partial error.**
- **Current interim behaviour:** reset/restore entry points refuse; no automatic PIN wipes can fire; **F-02a backup creation is BROKEN**; the **Db unknown-schema WIPE is STILL IN CODE** and must be fixed by lane B; the legacy keystore mismatch path is open; **nothing is production-ready. No product-readiness or production-activation claim.**
- **Baselines:** the 595-test / 70-file frontend baseline is **historic**. The prior integrated 635/74 run predates the F/U changes and is therefore **HISTORICAL, not current**. A broader new Verifier is **active** and current counts are **unknown**. No claim is made that all HIGH findings are fixed, and no claim is made about any other SQL delete path.

---

## 10. Provenance

- Requirements: user-approved D1, D3, D4 (reproduced in §1), plus portable encrypted backup with the **DEK inside the AEAD** and owner credentials required **before** restore; all archives preserved.
- Design: Architect `ses_dd2274d1effe3ixw69HD2GK0qP` (v2.1, then **v2.2 replacing the bad journal**).
- Review: Critic `ses_dd1cd257fffeHTldRACvwD0Nsz` — **FINAL APPROVE_WITH_CHANGES (802)**. The mandatory conditions are §7.6 (rollback quarantine), §3 (caps and order), §5 (no-wipe), and the §8 activation gate.
- Related: F-02a (`docs/security-audit/findings.md`), envelope v2 and owner gates O1–O10 (`docs/security-audit/REMEDIATION-PLAN.md` §§4, 9).

**No runtime proof is claimed for anything in this plan, and no implementation is claimed.** No raw session exports were needed — the full authoritative contract was supplied with the assignment. Where this document cites an existing path, that path was verified present; where it proposes one, it is marked as a proposal.
