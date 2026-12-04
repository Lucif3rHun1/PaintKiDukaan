# PaintKiDukaan Master — Project Knowledge Base

Paint shop inventory + billing system. Desktop app built with Tauri 2.

**Child AGENTS.md files**: `src-tauri/AGENTS.md`, `src/domain/AGENTS.md`, `src/pos/AGENTS.md`, `src/shell/AGENTS.md`, `src/lib/security/AGENTS.md`, `tests/AGENTS.md`

## Stack

- **Frontend**: React 19, TypeScript 5.7, Vite 5.4, Tailwind CSS 3.4, Zustand 5, TanStack Query 5, TanStack Router (unused), React Hook Form 7, Zod 3
- **Backend**: Rust (Tauri 2), rusqlite + SQLCipher (encrypted SQLite), argon2 + aes-gcm (crypto)
- **Package manager**: pnpm (ESM modules, `"type": "module"`)
- **App ID**: `in.paintkiduakan.master`

## Architecture

```
src-tauri/           Rust backend (crypto, DB, commands, hardening)
src/                 React frontend
  components/ui/     Shared UI components (IMPORT FROM HERE — NEVER duplicate)
  domain/            Domain entities (items, customers, vendors, locations, types)
  pos/               POS slice (sales, purchases, dayClose, reports, heldBills)
  shell/             App shell (backup, health, hooks, routes, store)
  lib/security/      Security module (phases, Tauri bridge, session)
  lib/               Shared utilities (money, date, query, hooks, feedback)
  assets/            Static assets (logos)
```

### Slices (Backend → Frontend Mapping)

| Slice | Backend (`src-tauri/src/commands/`) | Frontend              | Purpose                    |
| ----- | ----------------------------------- | --------------------- | -------------------------- |
| A     | `auth`, `recovery`                    | `lib/security/`         | Auth, PIN, recovery, users |
| B     | `items`, `customers`, `vendors`, etc | `domain/`               | CRUD entities              |
| C     | `sales`, `purchases`, `day_close`    | `pos/`                  | Transactions, reports      |
| D     | `settings`, `backup`, `hardening`    | `shell/`                | System, backup, health     |

### Cross-Slice Dependencies (CRITICAL)

```
Slice A (security) → NO dependencies (standalone)
Slice B (domain)   → depends on Slice A (auth check for CRUD)
Slice C (pos)      → depends on Slice A (auth) + Slice B (items, customers)
Slice D (shell)    → depends on Slice A (auth) + Slice B (settings entities)
```

**Rule**: Changing a shared type in Slice B (`types.ts`) or shared API (`domain/ipc.ts`) can break Slices C and D. Always check downstream consumers before modifying shared interfaces.

## Entry Points

- **Frontend**: `index.html` → `src/main.tsx` → `src/App.tsx` → Tauri invoke `app_bootstrap`
- **Backend**: `src-tauri/src/main.rs` → `paintkiduakan_lib::run()` → `src-tauri/src/lib.rs`

## Conventions

### TypeScript

- Strict mode enabled
- `noUnusedLocals` / `noUnusedParameters` disabled
- Path alias: `@/* → ./src/*`
- ESLint via `pnpm lint` (`.eslintrc.cjs`, eslintrc format, eslint 8.x). Single guard rule:
  no raw `.invalidateQueries()` — use the helpers in `src/lib/query/invalidateList.ts`.
  Reports only in CI today (pre-existing violations). No Prettier.
- Build: `tsc -b && vite build`

### Rust

- Edition 2021, MSRV 1.77
- Errors: `thiserror` + custom `AppError` enum (Db, NotFound, Validation, Conflict, Unauthorized, Forbidden, Internal, NotUnlocked)
- `AppResult<T> = Result<T, AppError>`
- Commands return `Result<T, AppError>` serialized via serde

### Frontend Patterns

- **Single app shell**: `src/App.tsx`. `src/shell/routes/` holds route components
  (`Dashboard.tsx`, `Settings.tsx`, `AdminLogs.tsx`), not a second shell.
- **Custom hash routing** (not TanStack Router): `window.location.hash` parsed by `parseHash` (src/shell/routing.ts); build links with `routes` (src/lib/routes.ts)
- **Security phases**: loading → first-launch | locked | restore-recovery | user-management → unlocked
- **Tauri invoke**: `src/lib/security/tauri.ts` wraps `__TAURI_INTERNALS__` with error normalization
- **Domain invoke**: `src/domain/ipc.ts` wraps `tauriInvoke` with `AppError` typing
- **State**: Zustand stores (`useSecurity` for auth state)
- **Styling**: Tailwind utility classes, dark zinc theme for shell, light slate theme for POS

### RBAC Conventions (CRITICAL)

**Every new command MUST:**
1. Call `require_auth("cmd_name", state.inner())?;` — NOT raw `current_user()`
2. Use `fetch_item_stripped(tx, id, &user.role)?;` — NOT raw `fetch_item_tx`
3. Add a `COMMAND_ACL` entry in `ipc_auth.rs` BEFORE adding the command to `lib.rs`
4. If the command handles sensitive fields (cost, opening_balance, is_active), add `require_role` gates

**Every new frontend page/tab MUST:**
1. Be wrapped in `<RoleGuard minRole="...">` in `App.tsx`
2. Add nav ID to `STOCKER_HIDDEN_IDS` or `OWNER_ONLY_IDS` in `AppShell.tsx`
3. Gate keyboard shortcuts by role in `AppShell.tsx`

**Role hierarchy:** `owner > cashier > stocker`

| Operation | Owner | Cashier | Stocker |
|-----------|-------|---------|---------|
| View items (no cost) | ✅ | ✅ | ✅ |
| View items (with cost) | ✅ | ❌ | ❌ |
| Create/update items | ✅ | ❌ | ✅ (no cost fields) |
| Set cost/prices | ✅ | ❌ | ❌ |
| Archive items | ✅ | ❌ | ❌ |
| Sales/customers/vendors | ✅ | ✅ | ❌ |
| Day close | ✅ | ❌ | ❌ |
| Inventory (qty only) | ✅ | ✅ | ✅ |
| Reports (financial) | ✅ | ✅ | ❌ |

---

## ⛔ SHARED COMPONENTS RULE (CRITICAL — READ THIS FIRST)

**The #1 source of bugs is duplicating UI patterns instead of importing shared components.**

### Before Creating ANY UI Element

1. **Check `src/components/ui/` first.** If it exists, import it. Do NOT rebuild it.
2. **Check if 2+ pages use the same pattern.** If yes, extract to `src/components/ui/` before using it in pages.
3. **Pages pass values/props** to shared components — they do NOT redefine the component.

### Shared Components Inventory

| Component | File | Use For |
|-----------|------|---------|
| `cn` | `lib/utils.ts` | Class name merging |
| `Money` | `Money.tsx` | Formatted ₹ display (editable) |
| `MoneyStatic` | `MoneyStatic.tsx` | Formatted ₹ display (read-only) |
| `MoneyInput` | `MoneyInput.tsx` | Paise-aware currency input |
| `QtyInput` | `QtyInput.tsx` | Quantity input with unit |
| `Select` | `Select.tsx` | Dropdown select |
| `Alert` | `Alert.tsx` | Alert banners |
| `Badge` | `Badge.tsx` | Status badges |
| `Button` | `Button.tsx` | Styled button |
| `Card` | `Card.tsx` | Card container |
| `EmptyState` | `EmptyState.tsx` | Empty state placeholder |
| `ErrorBoundary` | `ErrorBoundary.tsx` | Error boundary |
| `ActionMenu` | `ActionMenu.tsx` | Action dropdown menu |
| `InlineDialog` | `InlineDialog.tsx` | Inline dialog/modal |
| `Section` | `Section.tsx` | Section wrapper |
| `ShortcutsHint` | `ShortcutsHint.tsx` | Keyboard shortcut hints |
| `Skeleton` | `Skeleton.tsx` | Loading skeleton |
| `SkeletonRow` | `SkeletonRow.tsx` | Loading skeleton row |
| `Toaster` | `Toaster.tsx` | Toast notifications |
| `PaginationControls` | `PaginationControls.tsx` | Pagination |
| `SearchInput` | `SearchInput.tsx` | Search input with debounce |
| `DataTable` | `DataTable.tsx` | Table with sorting/pagination |
| `KbdHint` | `KbdHint.tsx` | Keyboard shortcut hint |
| `DatePicker` | `DatePicker.tsx` | Date picker |
| `Radio` | `Radio.tsx` | Radio button |
| `PeriodDropdown` | `PeriodDropdown.tsx` | Period selector |
| `MetricCard` | `MetricCard.tsx` | Metric display card |
| `StockStatusBadge` | `StockStatusBadge.tsx` | Stock status badge |
| `DownloadMenu` | `DownloadMenu.tsx` | Download/export menu |
| `Field` | `Field.tsx` | Form field wrapper |

### Additional UI (not in barrel)

| Component | File | Use For |
|-----------|------|---------|
| `DraftBadge` | `DraftBadge.tsx` | Draft status badge |
| `UnsavedChangesModal` | `UnsavedChangesModal.tsx` | Unsaved changes warning |
| `BarcodeThumb` | `BarcodeThumb.tsx` | Barcode thumbnail |
| `AppErrorBoundary` | `AppErrorBoundary.tsx` | App-level error boundary |
| `SpreadsheetImportDialog` | `SpreadsheetImportDialog.tsx` | Spreadsheet import |

### Updating Shared Components

**When updating a shared component, verify ALL importers still work:**
1. Run `pnpm exec tsc -b` to catch type errors
2. Search for all imports: `grep -r "from.*components/ui/{ComponentName}" src/`
3. The component's API must be backward-compatible OR all consumers must be updated in the same change

---

## Data Conventions

- Money in **paise** (integer): `retail_price_paise`, `cost_paise`, etc.
- `formatINR()` utility for display
- Roles: `"owner" | "cashier" | "stocker"`

### Unit Model

Every item has exactly **two independent unit FKs** — no conversion system between them:

| Field | FK target | Purpose |
|-------|-----------|--------|
| `sell_unit_id` | `sale_units` table | What the item is sold as ("unit", "mtr", "kg") |
| `purchase_unit_id` | `purchase_units` table | What the item is purchased as (via `item_purchase_packaging`) |

The denormalized string fields (`unit_code`, `unit_label`, `unit`, `sell_unit`) are returned by the Rust backend for display. **Never use them for mutations** — always use `sell_unit_id`.

When adding item-related features, check `src/domain/types.ts` for the canonical field names.

## Startup Order

The app startup sequence:

1. **Rust `run()` starts** → `src-tauri/src/lib.rs`
2. **Dev builds** (`cfg!(debug_assertions)`): skip update check, show main window immediately
3. **Release builds**: main window opens; the bundled Tauri updater plugin checks for updates asynchronously against the configured `tauri.conf.json` updater endpoint

Notes:
- Update flow uses the bundled Tauri updater plugin (minisign-signed bundles), not a custom SHA-256+Ed25519 implementation
- `cmd_quit_app` (invoke handler in `commands/updater.rs`) calls `graceful_shutdown` — the single choke-point for every quit path
- See `## Roadmap` for the planned custom SHA-256+Ed25519 self-update work

## Dev Server

- Vite on `127.0.0.1:1420` (strictPort), HMR on `1421`
- `pnpm dev` → Vite only
- `pnpm tauri:dev` → Tauri + Vite

## Build

- GitHub Actions release workflow (`.github/workflows/release.yml`); no Makefile or Docker
- Pure Tauri desktop bundling via `pnpm tauri:build`
- CSP is null (not configured)

## Key Files

| File                               | Purpose                                 |
| ---------------------------------- | --------------------------------------- |
| `src-tauri/src/lib.rs`               | Backend entry, plugin setup, commands   |
| `src-tauri/src/error.rs`             | `AppError` enum + serde impl           |
| `src-tauri/src/commands/updater.rs`  | Updater commands wrapping the bundled plugin |
| `src-tauri/src/splash.html`          | (planned; not yet present — see Roadmap)     |
| `src/App.tsx`                        | Root app shell, security phases, nav    |
| `src/domain/types.ts`                | Shared TypeScript types (mirrors Rust)  |
| `src/domain/ipc.ts`                  | Typed Tauri invoke wrapper              |
| `src/lib/security/tauri.ts`          | Low-level Tauri IPC bridge              |
| `src/lib/security/state.ts`          | Zustand auth store                      |
| `src/pos/PosLayout.tsx`              | POS sub-tab layout                      |
| `src/pos/types.ts`                   | POS-specific types                      |

**Updater signing:** release builds sign with Minisign via the CI secrets
`TAURI_SIGNING_PRIVATE_KEY`, `TAURI_SIGNING_PRIVATE_KEY_PASSWORD`, and
`TAURI_UPDATER_PUBKEY` (see `.github/workflows/ci.yml`). The key material must
never exist in the working tree — `minisign.key` is gitignored.
`updater.key` / `updater.pubkey` are legacy; do not reintroduce.

**Bundled Tauri updater:** the Rust side imports the official Tauri updater plugin (declared in `Cargo.toml`) for the release-build update flow. The commands in `src-tauri/src/commands/updater.rs` are thin wrappers around it.

## Common Tasks

- **Add new Tauri command**: Rust fn in `src-tauri/src/commands/`, register in `lib.rs` invoke_handler, add TS type in `src/domain/types.ts`, call via `domain/ipc.ts`. **RBAC**: Add ACL entry in `ipc_auth.rs` FIRST, use `require_auth()` in command, use `fetch_item_stripped()` for item responses.
- **Add new domain entity**: Create `src/domain/{name}/`, add types, add Rust commands in `src-tauri/src/commands/{name}.rs`
- **Add new POS feature**: Create sub-tab in `src/pos/{name}/`, add to `PosLayout.tsx` tab list
- **Add security phase**: Update `AppPhase` type in `state.ts`, add phase check in `App.tsx`, create component in `lib/security/`

## Testing Strategy — Print, Label, Scanner

Fast inner loop (Mac dev, no printer/scanner hardware required):
- `pnpm exec tsc -b` — TypeScript type errors.
- `cd src-tauri && cargo check` — Rust type errors (full rebuild ~30s; offline faster).
- `pnpm tauri:dev` — full Tauri window opens on :1420.
  - Receipt print falls back to `cmd_print_receipt_dev` → writes PDF to `os.temp_dir()/paintkiduakan/pkb-receipt-{saleId}.pdf` and the path is shown in the toast.
  - Scanner hardware hook is disabled on macOS (rdev + TSM exception). Use the **Scanner tab → Fire scan** button in `/settings/hardware` to test the full ItemSearchInput → lookupItem → handlePick flow.

Full QA loop (Windows production target):
- `pnpm tauri:dev` on Windows.
- Hardware page → Printers tab → "Discover printers" pulls printers via PowerShell Get-Printer.
- Add a default receipt printer (e.g. Xprinter XP-80 thermal-80mm) and a default label printer (e.g. TSC TE210 50×25mm).
- Barcode Label page → print a batch → confirm stock size matches configured mapping.
- Sales flow: scan item → auto-pick → submit → Print receipt → verify ESC/POS on thermal hardware (check Windows print spooler).
- Backup before applying migration 008; verify it backfills any `printers` JSON from settings.

Manual smoke-test sequence (no committed script — run commands directly):
```bash
pnpm exec tsc -b
( cd src-tauri && cargo check )
```
Local pre-push gate (replicates the CI blocking jobs in one command — run before every push): `pnpm pre-push` (`scripts/pre-push.cjs`; audits report only, everything else fails fast).
On macOS dev, the receipt PDF path is printed in the toast after `cmd_print_receipt_dev`.

## Versioning & Releases

Version must be synced across three files before any commit:
- `Cargo.toml` (line: `version = "X.Y.Z"`)
- `src-tauri/tauri.conf.json` (line: `"version": "X.Y.Z"`)
- `package.json` (line: `"version": "X.Y.Z"`)

### Release process

1. Bump version in all three files above
2. Commit: `git commit -am "release: vX.Y.Z"`
3. Tag: `git tag vX.Y.Z`
4. Push tag: `git push origin vX.Y.Z`
5. GitHub Actions builds platform artifacts and uploads them to a GitHub Release (NSIS installer + signed zip)
6. CI generates `latest.json` with per-platform download URLs and the minisign signature of each update artifact

### Updater

The release-build updater uses the bundled Tauri updater plugin. See `## Roadmap` for the planned custom SHA-256+Ed25519 self-update work (replaces the bundled plugin, adds Ed25519-signed bundles, atomic swap, first-install via SignPath).

### Secrets

| Secret | Status |
|--------|--------|
| `TAURI_SIGNING_PRIVATE_KEY` | **Required** for `pnpm tauri:build` (release). The bundled Tauri updater plugin uses minisign to sign the bundle; this key signs it. Never commit. Set via repo or workflow secret. |
| `TAURI_SIGNING_PRIVATE_KEY_PASSWORD` | **Required** for `pnpm tauri:build` when the minisign key is passphrase-protected. Never commit. |
| `TAURI_UPDATER_PUBKEY` | **Required** at build time. The minisign public key embedded into the binary so the updater can verify downloaded bundles. The CI workflow injects a dummy value for `cargo check`; release builds use the real pubkey paired with `TAURI_SIGNING_PRIVATE_KEY`. |
| `UPDATER_SIGNING_KEY` | **Not used** (custom updater is on the roadmap; bundled plugin uses minisign) |
| `updater.key` / `updater.pubkey` | **Not used** (legacy minisign on disk; the bundled plugin reads env vars, not files. Do not commit or regenerate) |

See also: `docs/SELF_UPDATE.md` for the updater pipeline, minisign key generation and rotation.

## Data wipe on uninstall

The shop data can be erased together with the app. Two halves have to stay in sync:

| Half | Where | What it does |
| ---- | ----- | ------------ |
| App | `src-tauri/src/commands/updater.rs` (`cmd_request_data_wipe`, owner-only via `ipc_auth`) | Writes `pkb-wipe-on-uninstall.marker` into the app data dir when the user opts in |
| Installer | `src-tauri/installer/hooks.nsh` (`NSIS_HOOK_PREUNINSTALL`) | Reads the marker and `RMDir /r` the app data dir |

Rules:

- The marker filename (`WIPE_MARKER_FILENAME` in Rust, `${FileExists}` in the NSH) must match.
- The wipe only runs in the **standalone uninstaller**: the hook compares `$EXEPATH` against
  `uninstall.exe`, so an upgrade (which runs the old uninstaller from the installer) keeps the data.
- Tauri already inserts `CheckIfAppIsRunning` in both the install and the uninstall section. A hook
  must never `Abort`: the installer runs the old uninstaller and treats a non-zero exit as a failed
  upgrade, so an abort turns every silent install into a failed one (exit code 2).
- Functions used from the uninstall section must be named `un.*`.

## Roadmap

Aspirational features documented for future implementation. Moved here to keep the body of this file aligned with current code reality.

### Custom SHA-256 + Ed25519 self-update (no minisign)

Replace the bundled Tauri updater plugin with a custom module in `src-tauri/src/commands/updater.rs`:

Self-update path (signed bundle in `latest.json`):
1. On launch, `apply_pending_update_for_running_process` runs first — if a
   pending staged update exists, the new version is spawned detached and
   the old process exits.
2. Otherwise the splash → `run_update_gate` fetches `latest.json` (30s timeout)
3. Newer version with signed bundle → `stage_update` downloads the zip,
   verifies SHA-256, verifies Ed25519 against the embedded pubkey,
   writes `pending_update.json` marker.
4. Splash shows "vX.Y.Z ready — Restart to apply?" with [Restart Now] button.
5. User clicks → `cmd_quit_after_update` → `apply_pending_update` performs
   atomic swap (rename current → .bak, extract zip, spawn new detached) →
   exit.
6. Crash recovery: orphaned `<exe>.bak` with missing `<exe>` is restored
   on next launch.

Legacy NSIS path (used only when `latest.json` lacks `bundle_url`):
1. Download NSIS installer (or `.app.tar.gz` on macOS)
2. Compute local SHA-256 → compare to hash in `latest.json`
3. Match → install (`/S` Windows, tar extract macOS) and exit/restart
4. Mismatch → hard error with Retry / Quit (tamper protection)

No user skip. Dev builds (`cfg!(debug_assertions)`) skip the gate.

### Release-build splash window

`src-tauri/splash.html` (480×320, undecorated, always-on-top) for the update gate UI between process start and main window visibility.

### WebView2 child process tracking

Process-tree monitoring for graceful child termination (requires `PsSetCreateProcessNotifyRoutine` or WMI watcher).

### Custom SHA-256 + Ed25519 key ceremony

Document the keypair generation and rotation in `docs/SELF_UPDATE.md`.

### Reorganize child AGENTS.md files into slice order

The 6 child AGENTS.md files (`src-tauri/AGENTS.md`, `src/domain/AGENTS.md`, `src/pos/AGENTS.md`, `src/shell/AGENTS.md`, `src/lib/security/AGENTS.md`, `tests/AGENTS.md`) currently do not follow the slice-ordering template [Overview · Slice A · Slice B · Slice C · Slice D · RBAC · Conventions · Child-specific · Roadmap]. Restructure each in place; see R11 acceptance criteria.
