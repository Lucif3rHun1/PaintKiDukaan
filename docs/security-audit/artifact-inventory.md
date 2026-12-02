# Artifact inventory

Status: COMPLETED scoped source audit with runtime gaps. Lists where shop data and auth material can persist.
Locations come from the code that creates them, plus lane metadata (names,
sizes, modes, mtimes). No file contents were read or copied in this package.
Sensitive values are never recorded here.

Content status column:
- **Not read**: no content examined.
- **Category only**: a pattern scan reported counts or categories. No values reviewed.
- **Code read**: the writer or reader was read. The file contents were not.

Do not read "inventoried" as "inspected". See the last section.

Retention and reset columns:
- **Lock**: what lock or logout does to the artifact.
- **Reset**: what `wipe_existing_setup` or the uninstall hook removes.
- **Retention**: how long it stays without a manual action.

## Database and auth (app data directory, `~/Library/Application Support/in.paintkiduakan.master/` on macOS)

| Artifact | Location (by code or metadata) | Contents | Lock | Reset | Retention | Content status | Findings |
|---|---|---|---|---|---|---|---|
| Encrypted DB `paintkiduakan.db` | App data dir (`app_paths::db_name`) | SQLCipher shop data. Key is the DEK | Handle dropped; file unchanged | Removed (`recovery.rs:22-33`, code read) | Until reset | Not read | F-01, F-10 |
| WAL and SHM `*.db-wal`, `*.db-shm` | Same as DB | Encrypted pages | Unchanged | Removed for the active generation | Until reset | Not read | F-10 |
| Keystore sidecar `*.keystore` | Next to the DB | Wrapped keys, salts, lockout state. Sealed with a keyring key (non-Windows) or DPAPI (Windows) | Unchanged | Removed (active generation) | Until reset | Code read | F-01, F-05, F-06, F-07 |
| Audit log `*.al` | Next to the DB | Hash-chained, AES-GCM audit events | Unchanged | Removed | Until reset | Not read | F-08 |
| Decoy DB `pkb_cache_v2.db` | Same directory (fixed name, not derived) | Decoy data for the duress layer | Unchanged | Removed by reset. ALSO removed by the public first-launch restore BEFORE decrypt, even on a wrong passphrase (F-32) | Until reset or restore | Not read | F-18, F-21, F-32 |
| Legacy-name family `paintkiduakan.db`, `-wal`, `-shm`, `paintkiduakan.keystore`, `paintkiduakan.al` | Same directory (legacy names; migrated to derived names at startup when the derived name is absent) | Pre-migration shop DB and auth family | Unchanged | Removed by the public first-launch restore BEFORE decrypt (F-32). A second DB may be written at the legacy name when the derived DB exists | Until migration or restore | Not read | F-32, F-10 |
| **Orphan** `pkb_cache_v2.db-wal`, `pkb_cache_v2.db-shm` | Same directory, no matching `pkb_cache_v2.db` (lane B metadata) | Possibly encrypted pages of the decoy | Unchanged | **Not removed** (`recovery.rs:31-32` lists only the DB) | Indefinite | Not read | F-10 |
| Three DB generations | Same directory. Three keystores with three generation names (lane B metadata: `4b0cb3724dbf`, `a30aeae9f1eb`, `a7225cf184cb`) | Older generations of the DB family | Unchanged | **Only the active generation is removed** | Indefinite | Not read | F-10 |
| `.prev` rollback copy | Live DB path, from `atomic_swap` (`backup.rs:427-455`, lane A/B) | Full prior DB copy | Unchanged | **Not removed** | Indefinite. No prune code (lane B grep) | Code read | F-10 |
| Pre-wipe backup `*.pre-wipe-<epoch>.bak` | Next to the DB (`db/mod.rs:1535-1560`, lane B) | Encrypted DB copy taken before wipe | Unchanged | **Not removed** | Indefinite | Code read | F-10 |
| Backup envelopes `*.pkb1` | `data_local_dir/paintkiduakan/backups` and the snapshot directory (`backup.rs:196-199`, lane B) | Encrypted snapshots from scheduled and manual backup. Current build: `do_backup` fails before producing one (F-02a) | Unchanged | **Not removed by reset** | Indefinite | Not read | F-02a, F-10, F-25 |
| Clock high-water marker `*.tm` | Beside the DB (`clock_guard.rs:33`, lane B) | Clock marker, not shop data | Unchanged | Not listed | Indefinite | Code read | F-06 (anchor is not used for lockout) |
| Wipe-on-uninstall marker `pkb-wipe-on-uninstall.marker` | App data directory (`commands/updater.rs:236-259`, lane B) | Flag file, written only after `cmd_request_data_wipe` | Unchanged | n/a | Until uninstall | Code read | F-25 |
| Orphan `session.prev.log` | Data directory (lane B metadata) | Unknown. No writer in code (grep). Possibly from an older build | Unchanged | Not listed | Indefinite | **Not read** (inference only) | F-08, F-10 |
| Session log `session.log` | App data directory (`app_paths.rs:118`, lane B) | Plaintext mirror of audit events at warn level for SECURITY and AUDIT (`obs/mod.rs:112-125`, lane B) | **Not scrubbed**. `scrub_now` has no caller on the lock path (verified grep) | Not listed | Until rotated | Code read | F-08 |

## Logs (outside the app data directory)

| Artifact | Location | Contents | Lock | Reset | Retention | Content status | Findings |
|---|---|---|---|---|---|---|---|
| Plugin log file `PaintKiDukaan.log` | `~/Library/Logs/in.paintkiduakan.master/` (lane B metadata: 8,253 bytes, mtime 2026-11-30) | Every `log::` line, via the plugin's default log-directory target. Warn and error only in release at runtime (`lib.rs:181`); debug lines are compiled in | **Not cleared** | Not listed | Plugin cap is 40,000 bytes with `KeepOne`; the app does not set a size. Whether rotation runs is unverified | **Not read** | F-24, F-08 |
| Windows log directory | `dirs::data_local_dir()` (`lib.rs:146`), i.e. `%LOCALAPPDATA%\in.paintkiduakan.master` | Same log family | Not cleared | **Not covered** by the uninstall hook (`hooks.nsh` removes `%APPDATA%`) | Until removed by user | Code read; runtime not checked | F-24, F-25 |

## Temporary files

| Artifact | Location (by code) | Contents | Lock | Reset | Retention | Content status | Findings |
|---|---|---|---|---|---|---|---|
| Decrypted keystore `pkb-ks-*/keystore.sqlite` | `std::env::temp_dir()` (`keystore.rs:26`, `:163-192` lane A) | **Plaintext** wrapped keys and salts | Dropped on normal exit (`keystore.rs:146`) | Not listed | Survives a hard kill until the next sweep. The sweep skips directories younger than 5 minutes (`keystore.rs:37-64`, code read) | Code read | F-04, F-07 |
| Receipt PDF `paintkiduakan/pkb-receipt-<sale_id>.pdf` | `std::env::temp_dir()` (`printing.rs:514-519`, code read) | **Plaintext** receipt. Sale ID in the name | Not cleared | Not cleared | Indefinite (no delete) | Code read | F-09 |
| Backup or restore snapshot | OS temp via `NamedTempFile` (`commands/backup.rs:231-235`, code read) | Keyed backup helper fails with an empty destination (canary DONE). Plaintext copy in temp NOT reproduced on the production path | Unlinked after use on success; on failure the destination stays 0 bytes | Not applicable | Depends on unlink | Code read; helper-tested | F-02a |
| Restore temp decrypt | `commands/backup.rs:366-371`, `:434-441` (code read) | Decrypted copy before the gate. `restore` runs an unkeyed `quick_check` (`:377-387`); `restore_into_first_launch` runs none | Unknown | Not applicable | Depends on rename | Code read; helper-tested | F-02b, F-02c |
| Windows spool copies | `System32\spool\PRINTERS` (lane B) | Print jobs. Outside app control | Outside app | Outside app | Per spooler | **Not checked** | Platform gap |
| Windows thumbnail cache `thumbcache_*.db` | Windows profile (`anti_forensic.rs:177-200`, lane B) | Thumbnails. The app clears it only in the duress path | n/a | n/a | Until OS clears | Code read | F-18 |

## Keychain and OS stores

| Artifact | Location | Contents | Lock | Reset | Retention | Content status | Findings |
|---|---|---|---|---|---|---|---|
| macOS Keychain item, service `paintkiduakan-master`, account `keystore-aes-key-v1-<hash>` | Login keychain (`dpapi_keystore.rs:234`, code read) | AES key for the keystore sidecar | Unchanged | **Not deleted** (no delete path, lane A and B) | Indefinite | Keychain ACL **not checked** (out of scope) | F-16 |
| Windows DPAPI-protected keystore | With the sidecar | Keystore protected by the user profile | Unchanged | Removed with the sidecar | Until reset | Code read; runtime not checked | F-01, F-07 |
| Legacy derived-key blobs | In sidecars created before migration (`dpapi_keystore.rs:355-364`, lane A) | Blobs openable with public inputs | Unchanged | Removed with the sidecar | Until migrated | Code read; prevalence **unknown** | F-22 |

## WebKit and cache (macOS, lane B metadata only; contents not read)

| Artifact | Location | Notes | Findings |
|---|---|---|---|
| WebKit data, identifier `in.paintkiduakan.master` | `~/Library/WebKit/in.paintkiduakan.master/` (created 2026-06-22) | `WebsiteData/LocalStorage`, `IndexedDB`, `ResourceLoadStatistics/*.db`, `EnhancedSecurity`. No app code uses IndexedDB (grep) | F-10 (residue, not reset) |
| WebKit data, identifier `paintkiduakan-master` | `~/Library/WebKit/paintkiduakan-master/` (created 2026-06-19, active 2026-11-30) | Same kinds of files. Two identifiers exist because of a rename | F-10 |
| Network and cache | `~/Library/Caches/paintkiduakan-master/WebKit/` (`NetworkCache`, `CacheStorage`, `AlternativeServices`; salts are mode 0600) | Contents not read | Gap |
| Preferences | `~/Library/Preferences` | No matching plist (lane B) | n/a |
| `localStorage` `pkb:` keys | WebKit storage above | Preferences only (`src/lib/storage.ts`, lane B) | n/a |

## Repository and local files (not app data)

| Artifact | Location | Status | Contents (as far as known) | Findings |
|---|---|---|---|---|
| Updater key `minisign.key` | Repo root, **tracked** (verified `git ls-files`) | Tracked in HEAD per lanes (blob `c313e5d`, commit `c443dad`) | Encrypted minisign secret key (header only, boolean check) | F-03 |
| Untracked key copies | `src-tauri/updater.key.bak`, `src-tauri/tests/keypair/minisign.key`, `tests/keypair/` (lane B) | Presence per lane. Not checked here | Key material. Not read | F-03 |
| Test keypairs `06E8…`, `9C84…` | Within test directories (lane B) | Test material | Not read beyond key IDs | F-03 |
| `installer/hooks.nsh` | Repo `installer/` | Tracked per lane B (earlier draft wrongly said gitignored) | NSIS uninstall hook | F-25 |
| Agent state `.omc/`, `.omo/` | Repo root (gitignored) | About 15 MB. Category scan only | Agent session JSON, plans, notes. Opaque IDs. Includes `.omo/notepads/security-audit-2026-07-17/security-findings.md` (an older audit note, not read) | Gap; an older audit note may conflict with this package |
| Agent state inside source tree `src-tauri/src/.omc/state/sessions/*` | `src-tauri/src/` (three files, gitignored, not tracked) | Co-location exposure only | Not read | Gap |
| Playwright artifacts `.playwright-mcp/` | Repo root (gitignored, about 70 files) | Page snapshots and console logs | Category scan: no GST or phone-shaped hits in the scanned sets (lane B). Not read | Gap |
| Audit documents `PRODUCTION-READINESS-AUDIT.md` (tracked), `AUDIT-REPORT.md` (gitignored), `security_recheck_poc_engineer_a.json` (gitignored), `.commitshow/audit.json` (tracked) | Repo | Lane B read the recheck JSON (9 items) and the readiness file's key claim. Others not read | May contain exploit detail. Used only as leads | F-03, F-20 |
| Temporary lane exports | `/private/var/folders/0z/w045n5q55416kc7_zpn172yw0000gn/T/opencode/` (outside repo) | Raw session exports from the two lanes, including the old test PIN | **Not deleted**: blocked by policy | See `verification-matrix.md` |

## macOS system state at snapshot (lane B, read-only command outputs)

| Check | Result | Meaning |
|---|---|---|
| `fdesetup status` | `FileVault is On.` | At-rest protection is on for the dev host. Other machines unchecked |
| `tmutil destinationinfo` | `No destinations configured.` | No Time Machine destination on this host |
| `tmutil isexcluded` on the data dir | `[Included]` | The data dir would be backed up if a destination were added |
| `mdutil -s /` | `Indexing enabled.` | Spotlight indexes the volume. Per-folder exclusion not checked |
| `tmutil listlocalsnapshots /` | Three `com.apple.os.update-*` entries (output truncated at three lines) | OS update snapshots exist. No user snapshots appear in the listing. The listing does not prove none exist |

## Limits of removal

- **Overwrite is not erasure.** `anti_forensic::secure_delete` overwrites in place
  (`anti_forensic.rs:18-60`, code read). Whether old blocks survive on APFS or SSD
  is **not established** here. Apple primary sources returned HTTP 429. Do not
  claim erasure from overwrite (F-15).
- **Crypto-erase is a design intent, not a verified guarantee.** Destroying the key
  would make ciphertext unreadable. Keys live in the keystore, the Keychain, and
  some temporary files. Reset does not clear every key location (F-16, F-04).
  Do not claim crypto-erase as a guarantee.
- **Backups and envelopes outlive the key they protect** only if the key remains
  elsewhere. Confirm per family before deciding what reset removes (F-10).
- **Lock does not clear** the session log, the plugin log file, receipts, or the temp
  keystore (F-04, F-08, F-09, F-24).

## Platform notes

- macOS: FileVault is ON on the dev host. Keychain ACL prompts were not tested
  (out of scope). Spotlight is enabled.
- Windows: `%TEMP%` ACL, spool files, NSIS residue, `%LOCALAPPDATA%` contents, and
  Windows Search were **not checked**. No Windows runtime was run.
- Linux: not in scope.

## What "inventoried" does not mean

- No artifact content was read by this package except the code and metadata
  named above.
- The lanes classified artifacts by category, count, and mtime. They did not read
  DB content, logs, session files, WebKit storage, or cache contents.
- Pattern scans reported synthetic seed data, test fixtures, and placeholder words.
  No credential-looking literal was confirmed in the runtime payload (lane B,
  category scan of `api_key`, phone, GST, and key-header patterns). That scan does
  not prove the absence of real data in unread artifacts.

## Envelope census (header-only, point-in-time, scoped)

| Location | Top-level files | PKB1 magic | Other |
|---|---|---|---|
| Default backup target `~/Library/Application Support/paintkiduakan/backups` (`backup.rs:195`) | 0 | 0 | 0 |
| App data `~/Library/Application Support/in.paintkiduakan.master` | 11 | 0 | 11 non-PKB1 |
| Legacy product dir `~/Library/Application Support/paintkiduakan` | 0 | 0 | 0 |
| Repo fixtures `src-tauri/tests/**/*.pkb1` | 0 | 0 | 0 |

Method: first 8 bytes of each top-level file only. No content retained or reported. Not
scanned: Windows and `%LOCALAPPDATA%` targets, other folders, cloud or home-wide paths. Zero
PKB1 in the scanned locations is not a guarantee elsewhere. Details: `evidence/lockout-reader-review.md` section 4.
