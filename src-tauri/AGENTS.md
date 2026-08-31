<!-- Parent: /AGENTS.md -->
# src-tauri — Rust Backend

Tauri 2 backend for PaintKiDukaan. Handles database, crypto, authentication, and business logic.

## ⛔ CRITICAL RULES

1. **NEVER modify `src/domain/types.ts` without checking this crate's structs.** Types must stay in sync.
2. **NEVER change command signatures without updating `src/domain/ipc.ts` and all callers.**
3. **NEVER add new dependencies without checking `cargo tree` for duplicates/conflicts.**
4. **ALWAYS return `Result<T, AppError>` — never panic, never unwrap in production code.**
5. **ALWAYS use `rename_all = "snake_case"` on commands for JS-compatible field names.**
6. **NEVER expose raw SQL errors to frontend — map to AppError variants.**

## Structure

```
src/
├── main.rs              Binary entry → calls paintkiduakan_lib::run()
├── lib.rs               Library entry → plugin setup, command registration
├── error.rs             AppError enum + serde serialization
├── session.rs           Session management
├── commands/            Tauri command handlers (one file per domain)
│   ├── auth.rs          Auth commands + AppState (Slice A)
│   ├── recovery.rs      Recovery passphrase commands (Slice A)
│   ├── items.rs         Item CRUD (Slice B)
│   ├── customers.rs     Customer CRUD (Slice B)
│   ├── vendors.rs       Vendor CRUD (Slice B)
│   ├── customer_types.rs  Customer type management (Slice B)
│   ├── locations.rs     Location management (Slice B)
│   ├── sales.rs         Sale creation, hold, convert (Slice C)
│   ├── purchases.rs     Inward/purchase commands (Slice C)
│   ├── day_close.rs     Day close + cash sales (Slice C)
│   ├── reports.rs       Daily sales, stock, outstanding (Slice C)
│   ├── sequences.rs     Sale number minting (Slice C)
│   ├── settings.rs      App settings + device management (Slice D)
│   └── backup.rs        Backup/restore commands (Slice D)
├── db/                  Database layer
│   ├── mod.rs           Connection setup, migrations
│   └── queries/         SQL query functions
├── crypto/              Encryption (argon2, aes-gcm, sha2)
├── hardening/           Desktop hardening
│   ├── tray.rs          System tray setup
│   ├── prevent_sleep.rs Prevent sleep on Windows
│   └── mod.rs           Health checks, autostart
├── backup/              Backup logic
└── scan.rs              Barcode scanner (rdev global hook)
```

## Cross-Slice Impact

| This Slice Changes | May Break |
|---------------------|-----------|
| `auth.rs`, `recovery.rs` (Slice A) | Nothing (standalone) |
| `items.rs`, `customers.rs`, `vendors.rs` (Slice B) | `src/pos/`, `src/domain/`, `src/shell/` |
| `sales.rs`, `purchases.rs`, `day_close.rs` (Slice C) | `src/pos/` |
| `settings.rs`, `backup.rs` (Slice D) | `src/shell/` |

**Before modifying any command**: Search frontend for all callers:
```bash
grep -r "command_name" src/ --include="*.ts" --include="*.tsx"
```

## Patterns

### Commands

- Each command is a `#[tauri::command]` function returning `Result<T, AppError>`
- Commands are registered in `lib.rs` via `tauri::generate_handler![]`
- Naming: `cmd_` prefix for transactional commands (e.g., `cmd_create_sale`), plain names for CRUD (e.g., `create_item`)
- All commands use `rename_all = "snake_case"` for JS-compatible field names

### Error Handling

```rust
// error.rs — always return AppResult<T>
pub type AppResult<T> = std::result::Result<T, AppError>;

// AppError variants: Db, NotFound, Validation, Conflict, Unauthorized, Forbidden, Internal, NotUnlocked
// Each variant maps to a string code for the frontend
```

### Database

- SQLCipher (encrypted SQLite) via `rusqlite` with `sqlcipher` feature
- Migrations via `rusqlite_migration`
- Connection managed by Tauri `AppState`
- All queries live in `src-tauri/src/commands/<domain>.rs` (no separate `queries/` module)

### Crypto

- **PIN hashing**: argon2 with zeroize
- **Data encryption**: aes-gcm (AES-256-GCM)
- **Integrity**: sha2
- **Key storage**: platform keyring via `tauri-plugin-keyring-store`

## Plugins

| Plugin                  | Purpose                              |
| ----------------------- | ------------------------------------ |
| `tauri-plugin-log`        | Session logging to file              |
| `tauri-plugin-autostart`  | Launch on system startup             |
| `tauri-plugin-single-instance` | Prevent multiple instances       |
| `tauri-plugin-global-shortcut` | Global keyboard shortcuts       |
| `tauri-plugin-oauth`      | OAuth flow                           |
| `tauri-plugin-keyring-store` | Secure key storage                |

## Desktop Hardening

- **System tray**: `hardening::tray::init()`
- **Prevent sleep**: `hardening::prevent_sleep::apply_on_launch()` (Windows only)
- **Barcode scanner**: `scan::init()` using `rdev` global keyboard hook (disabled on macOS due to TSMGetInputSourceProperty crash)

## Adding a New Command

1. Create handler in `src/commands/{domain}.rs`:
   ```rust
   #[tauri::command(rename_all = "snake_case")]
   pub fn my_command(state: tauri::State<'_, AppState>, ...) -> Result<MyType, AppError> {
       // ...
   }
   ```
2. Register in `lib.rs` `invoke_handler`:
   ```rust
   commands::domain::my_command,
   ```
3. Add TS type in `src/domain/types.ts`
4. Call via `domain/ipc.ts` invoke wrapper
5. **Verify frontend imports**: `grep -r "my_command" src/ --include="*.ts" --include="*.tsx"`

## Verification Checklist (Before Commit)

- [ ] `cargo check` passes
- [ ] `cargo test` passes
- [ ] All command signatures match TS types in `src/domain/types.ts`
- [ ] No breaking changes to existing command interfaces
