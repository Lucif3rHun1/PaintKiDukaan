# Local test DB reset receipt (native-tauri lane)

Status: reset and fresh owner setup DONE. Native unlocked view NOT achieved. Seeding NOT done. Final Verifier pending.

## Identified active DB (source and runtime, not assumed)
- `src-tauri/src/security/app_paths.rs`: DB, keystore, `.tm`, log names are derived hashes (`db_name()`).
- Runtime: `4b0cb3724dbf.db` + `-wal` + `-shm`, `4b0cb3724dbf.keystore`, `4b0cb3724dbf.tm` in `~/Library/Application Support/in.paintkiduakan.master/`. Log `95b06c9e4c5a.log`.
- Other DBs untouched (hash-verified after reset): `a30aeae9f1eb.db` → `f7a2f41baf65f896`, `a7225cf184cb.db` → `57501bf858e37d62` (first 16 hex of SHA-256; full values in the backup run). Their keystores and `pkb_cache_v2.db*` also untouched.

## Backup (before any destructive step)
- Path: `$TMPDIR/opencode/pkb-runtime/reset-backup-20261130-020429/` (mode 700; files 600).
- Files: `4b0cb3724dbf.db`, `-wal`, `-shm`, `.keystore`, `.tm`, `95b06c9e4c5a.log`, `.log.1`, `SHA256SUMS.txt`.
- Hash prefixes: db `19a2a5d4272bb5e2`, wal `728fae57a9b6357e`, shm `719cebd7a4004653`, keystore `d4343ac38c6f5821`, tm `c0efd05a495df854`.

## Reset action (supported path)
- `wipe_and_reset` over dev bridge (`src-tauri/src/commands/auth/commands.rs`: denied if session exists; runs `wipe_existing_setup`). Log: `[WIPE_AND_RESET] User-confirmed explicit wipe`.
- Removed: `4b0cb3724dbf.db`, `-wal`, `-shm`, `.keystore`. Not present (no-op): `.al`, `pkb_cache_v2.db`.
- Kept: `4b0cb3724dbf.tm` (clock high-water mark; not in wipe list; mark earlier than now, so no rollback alarm). Not deleted by design.
- Post-wipe `app_bootstrap`: `{"kind":"first_launch"}`.

## New owner setup (supported `first_launch_setup`, via bridge)
- New random 6-digit PIN and 24-char recovery password written to `pkb-runtime/local-test-creds.env` (mode 600). Values not printed or logged. Old PIN not reused.
- Setup args passed through a mode-600 temp JSON file, deleted after use. Response: owner session created, `app_bootstrap` → `unlocked`.
- New keystore hash `c4777184b2608ad1` differs from backup `d4343ac38c6f5821`. Old keystore is gone, so old PIN cannot unlock the new keystore by construction. I did not test the old PIN, to avoid another failed attempt.

## Lockout/unlock events (honest)
- Unlock with the new PIN succeeded twice (fresh DB, `pin_role: real`).
- One `wrong_pin` at `02:16:29` local, during a poll loop that retried `unlock` against the webview. Keystore mtime matches that instant (lockout counter write). Cause not established. The PIN file did not change after setup. Treat as one counted failure. Do not run more unlock loops.

## Runtime and processes (owned by this lane)
- Vite: pid 71150 (`pnpm dev`, 127.0.0.1:1420).
- Tauri debug binary: pid 71169 (`target/debug/paintkiduakan-master`, `PKB_BROWSER_BRIDGE=1`, bridge 127.0.0.1:1422). Locked, no session.
- Earlier `pnpm tauri:dev` / `tauri:dev:browser` trees (61689, 61711, 61808, 61984, 62020, 62026, 62057, 66238, 66277, 67656) ended. Two exits had no action from me: 02:06:27 AppKit terminate (no quit sent by me), and 02:12 relaunch under the tauri dev runner. Cause unestablished.
- Peekaboo MCP host processes (many `peekaboo mcp` pids) remain. Not mine to stop without a decision.

## Native status (blocker)
- Peekaboo MCP tools are not in the current Code Mode catalog. Peekaboo CLI works (`window list`, `see --window-id`, `press`, `set-value`). Window id changes per launch (9907, 10119, 10182, 10229 seen).
- Window `1280×800` captured after reset, still on lock screen: `r0-unlocked-1280-w10119.png` and `r2-after-unlock.png` (viewed). Backend is unlocked, webview is not.
- Blocked routes (exact):
  1. Secure PIN field: CLI `type` refused ("exact target window reports no focused element"). `set-value` refused ("Direct value setting is not allowed for secure text fields").
  2. Webview reload: `press cmd+r` background to exact window refused (same focus reason). No Reload menu item (menu list shows File/Edit/View/Window/Help only; View has Toggle Full Screen).
  3. Early-unlock race: bridge IPC returns `Plugin not found` until page load; race attempts did not produce a clean pre-boot unlock.
- Not done: seeding fixtures, item/sales list, customer payment dialog, catalog brands bottom, focus ring, dark toggle.

## Remaining (needs user decision)
- Option A (recommended): in the native window, user types the owner PIN once (foreground, user's own input). Then Peekaboo CLI can capture populated views without typing.
- Option B: approve a reload method (e.g. one Vite full-reload trigger), or accept Peekaboo foreground consent for one reload.
- Then: seed fixtures via bridge (supported commands; not started), capture native views, FinalVerifier.
