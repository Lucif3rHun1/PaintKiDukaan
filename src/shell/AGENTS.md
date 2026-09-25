<!-- Parent: /AGENTS.md -->
# src/shell — App Shell

System-level features: backup, health monitoring, settings, admin logs, and app infrastructure.

## ⛔ CRITICAL RULES

1. **NEVER rebuild shared components — import from `src/components/ui/`.**
2. **NEVER modify `src/domain/types.ts` without checking this slice's imports.**
3. **NEVER use `tauriInvoke` directly — use `domain/ipc.ts` for domain commands.**
4. **NEVER create inline UI patterns — use shared components.**
5. **NEVER modify auth state in `src/lib/security/state.ts` from here — that's Slice A territory.**

## ⛔ NEVER Do These

- Create a new button — use `Button` from `src/components/ui/`
- Create a new card — use `Card` from `src/components/ui/`
- Create a new metric display — use `MetricCard` from `src/components/ui/`
- Create a new download/export menu — use `DownloadMenu` from `src/components/ui/`
- Create a new section wrapper — use `Section` from `src/components/ui/`
- Create a new skeleton loader — use `Skeleton`/`SkeletonRow` from `src/components/ui/`
- Create a new empty state — use `EmptyState` from `src/components/ui/`
- Use `window.alert()` — use `toast` from `src/lib/feedback/`
- Use `console.log()` in production — use `sessionLog` from `src/lib/security/`

## Structure

```
├── backup/              Backup/restore UI
├── components/          Shared shell components
├── health/              Master health page
├── hooks/               Shared React hooks
├── lib/                 Shell utilities
├── nav.ts               NAV array: sidebar, rail, mobile nav, Alt shortcuts, cheatsheet
├── routing.ts           parseHash(): the one hash router (tested in tests/frontend/routing.test.ts)
├── routes/              Page components
│   ├── Dashboard.tsx      Dashboard page
│   ├── Settings.tsx       Settings two-pane: rail + page (SETTINGS_PAGES, settingsRedirect in routing.ts)
│   └── AdminLogs.tsx      Admin log viewer
└── store/               Zustand stores (non-auth)
```

## Cross-Slice Dependencies

| This Slice Depends On | Source |
|------------------------|--------|
| Settings types | `src/domain/types.ts` |
| Auth state | `src/lib/security/state.ts` |
| Money formatting | `src/lib/money.ts` |
| Toast feedback | `src/lib/feedback/` |
| Backup commands | `src-tauri/src/commands/backup.rs` |
| Settings commands | `src-tauri/src/commands/settings.rs` |

**If `src/domain/types.ts` changes, this slice may break.** Always check after domain modifications.

## Pages

| Route     | Component          | Nav Label | Purpose                    |
| --------- | ------------------ | --------- | -------------------------- |
| `#/`        | `Dashboard`        | Dashboard | Overview/stats             |
| `#/settings/<category>/<item>`| `SettingsPage` | Settings | App configuration (two-pane) |
| `#/health`  | `MasterHealthPage` | Health    | System health checks       |
| `#/logs`    | `AdminLogs`        | Logs      | Admin log viewer           |

## Routing

`src/App.tsx` keeps the raw hash in state and renders from `parseHash(hash)` (`src/shell/routing.ts`). Unknown hashes render Not found. Build links with `routes` from `src/lib/routes.ts`, not string literals.

## Backup

- UI for backup targets, backup now, restore, test restore
- Backend commands: `list_targets`, `backup_now`, `restore`, `restore_into_first_launch`, `test_restore`, `backup_status`
- Backup gate check before day close

## Health

- `MasterHealthPage` shows system health status
- Backend: `hardening::master_health` command
- Checks: DB integrity, encryption status, tray, autostart, prevent-sleep

## Hooks

Shared React hooks for cross-cutting concerns (in `hooks/` directory).

## Store

Zustand stores for non-auth state (in `store/` directory). Auth state lives in `lib/security/state.ts`.

## Shared Components Checklist (MANDATORY)

Before creating ANY UI element in this slice:

- [ ] Check `src/components/ui/` for existing component
- [ ] Use `MetricCard` for dashboard metrics
- [ ] Use `DownloadMenu` for export/download actions
- [ ] Use `Section` for page section wrappers
- [ ] Use `Skeleton`/`SkeletonRow` for loading states
- [ ] Use `EmptyState` for no-data states
- [ ] Use `Button` for all action buttons
- [ ] Use `Card` for card containers
- [ ] Use `Badge` for status indicators

## Adding a New Shell Page

1. Create `src/shell/routes/{Name}.tsx`
2. Add a pattern and `Route` variant in `src/shell/routing.ts` (and a case in its test)
3. Add a builder to `routes` in `src/lib/routes.ts` and an entry to `NAV` in `src/shell/nav.ts`
4. Render it in `src/App.tsx`; set its minimum role in `src/shell/access.ts`
5. Add backend command if needed in `src-tauri/src/commands/`
6. **Import shared components** — never rebuild UI patterns

## Verification Checklist (Before Commit)

- [ ] `pnpm exec tsc -b` passes
- [ ] All UI uses shared components from `src/components/ui/`
- [ ] No new inline button/card/metric patterns
- [ ] No direct `tauriInvoke` usage — use `domain/ipc.ts`
- [ ] Auth state not modified from this slice
