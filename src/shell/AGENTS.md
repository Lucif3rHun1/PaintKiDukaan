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
├── routes/              Page components
│   ├── App.tsx            Separate ShellApp (not used by root)
│   ├── Dashboard.tsx      Dashboard page
│   ├── Settings.tsx       Settings page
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
| `#/settings`| `SettingsPage`     | Settings  | App configuration          |
| `#/health`  | `MasterHealthPage` | Health    | System health checks       |
| `#/logs`    | `AdminLogs`        | —         | Admin log viewer (hidden)  |

## Two App Shells

**Important**: `src/shell/routes/App.tsx` exists as a separate `ShellApp` component with its own routing. It is **NOT imported** by the root `src/App.tsx`. The root app uses inline tab rendering instead.

This is a known deviation — the ShellApp appears to be an earlier or alternative implementation.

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
2. Add to `NAV_ITEMS` array in `src/App.tsx`
3. Add to `readTab()` parser in `App.tsx`
4. Add tab type to `AppTab` union in `App.tsx`
5. Add backend command if needed in `src-tauri/src/commands/`
6. **Import shared components** — never rebuild UI patterns

## Verification Checklist (Before Commit)

- [ ] `pnpm exec tsc -b` passes
- [ ] All UI uses shared components from `src/components/ui/`
- [ ] No new inline button/card/metric patterns
- [ ] No direct `tauriInvoke` usage — use `domain/ipc.ts`
- [ ] Auth state not modified from this slice
