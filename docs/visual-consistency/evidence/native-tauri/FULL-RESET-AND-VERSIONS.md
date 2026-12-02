# Full local reset + versions + native first-launch (no secrets in this file)

Status: reset DONE. Fresh first-launch renders natively. Populated views still need one user action.

## Why backend-unlocked showed lock screen (root cause, verified in source)
- `src/App.tsx` bootstrap effect runs `appBootstrap()` once at mount and sets phase. No listener updates phase when the backend session changes later.
- So `unlock` over the dev bridge after mount changes backend state only. Webview never follows. Not an auth bypass issue. Fix would be source change (out of scope; proposal only if asked).

## Reset scope (local app test state only)
- Archived then removed from `~/Library/Application Support/in.paintkiduakan.master/`:
  `4b0cb3724dbf.*` (active test DB set), `a30aeae9f1eb.*` and `a7225cf184cb.*` (prior generations), `pkb_cache_v2.db-*`. Logs kept in place.
- Backup: `$TMPDIR/opencode/pkb-runtime/full-reset-backup-20261130-022651/` with `SHA256SUMS.txt`, mode 700/600. Earlier backup `reset-backup-20261130-020429` untouched.
- Untouched: system keychain, signing keys, git history, other projects, macOS configs.

## Credentials (locations only, no values)
- Previous fresh PIN file renamed to `pkb-runtime/local-test-creds.env.superseded-20261130` (mode 600). Stale: its DB is archived. Do not reuse.
- New PIN does not exist yet. Whoever completes the wizard creates it.

## Versions (read-only checks, no code changes)
- App: `0.4.0` in `package.json`, `src-tauri/Cargo.toml`, `src-tauri/tauri.conf.json` (synced).
- Remote `origin/master` HEAD `eb5640f` ("fix(backup,recovery)") is an ancestor of local HEAD `8073ac1`. Local is AHEAD. Tags on remote are stale `v0.1.x`. Nothing newer to take.
- Worktree dirty (24 files incl. test rewrites) plus 3 stashes. Any pull/rebase would risk work. Update SKIPPED.
- OpenCode host `2.2.0`; tap stable `2.4.3` exists. Skipped: host running, no unattended upgrade mid-work.
- Peekaboo `4.9.10` equals npm latest `4.9.10`. Current.

## Native state after restart
- PIDs: Vite `76282`, Tauri binary `76294` (direct binary + `pnpm dev`, bridge `PKB_BROWSER_BRIDGE=1`). Window ID `10297`, bounds 1280x800.
- `firstlaunch-fresh-dark-1280-native.png` (viewed): dark first-launch wizard, step 1, "Set up a new shop" + "Restore from a backup" cards, no clipping, stepper 1-6 legible.
- AX tree of the WRY webview exposes window chrome only (7 elements). Card text not actionable. No background AX click path into wizard. Blind coordinate clicks not attempted.
- Bridge currently answers `app_bootstrap not allowed. Plugin not found` even with page loaded. Cause not established. Seeding not started.

## Remaining (one user action)
- In the native window, click "Set up a new shop" and complete the wizard with your own input (PIN + recovery password). Then tell parent to resume: seed fixtures via bridge, capture items/sales/dialog/brands/focus/dark.
- Alternative if user prefers: approve one foreground reload/click consent. No auth bypass performed.

## Owned PIDs still running
- Vite `76282`, Tauri `76294`. Bridge 1422 (unverified this boot), Vite 1420 OK.
