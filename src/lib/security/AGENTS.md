<!-- Parent: /AGENTS.md -->
# src/lib/security — Security Module

Authentication, PIN management, session handling, and Tauri IPC bridge.

## ⛔ CRITICAL RULES

1. **NEVER expose raw errors to frontend — always normalize via `tauriInvoke` error handling.**
2. **NEVER store PIN in plaintext — always use argon2 hashing.**
3. **NEVER bypass security phases — every screen must respect the phase gate.**
4. **NEVER modify `state.ts` from outside this module — it's the auth source of truth.**
5. **NEVER use `tauriInvoke` for domain commands — use `domain/ipc.ts` instead.**

## ⛔ NEVER Do These

- Log PINs or recovery passphrases
- Store secrets in localStorage (use platform keyring via `tauri-plugin-keyring-store`)
- Skip auth checks for convenience
- Add new security phases without updating `AppPhase` type and `App.tsx` phase gate
- Create UI components here that belong in `src/components/ui/`

## Structure

```
├── state.ts             Zustand auth store (phase, session)
├── tauri.ts             Low-level Tauri IPC bridge
├── sessionLog.ts        Frontend → backend log routing
├── pin.ts               PIN input component
├── firstLaunch.tsx      First-launch setup wizard
├── firstLaunchRestore.tsx  First-launch with restore
├── lockScreen.tsx       Lock screen (PIN entry)
├── restoreFromRecovery.tsx  Recovery passphrase flow
└── userManagement.tsx   Owner user management
```

## Security Phases

```typescript
type AppPhase =
  | "loading"           // Bootstrap in progress
  | "first-launch"      // No DB, setup wizard
  | "locked"            // DB encrypted, PIN entry
  | "unlocked"          // Full access
  | "restore-recovery"  // Recovery passphrase
  | "user-management";  // Owner managing users
```

State managed by `useSecurity` Zustand store.

## Tauri IPC Bridge (`tauri.ts`)

```typescript
// Low-level — wraps __TAURI_INTERNALS__
export async function tauriInvoke<T>(cmd: string, args?: Record<string, unknown>): Promise<T>
```

- Checks for Tauri IPC bridge availability
- Normalizes rejected values into `Error` instances
- Handles two backend error shapes: `{ code, message }` and `{ kind, message }`
- **Always use `domain/ipc.ts` for domain commands** — use this only for auth/security

## Session Log (`sessionLog.ts`)

Routes frontend `console.log`/`error`/`warn` to Rust logger via `log_frontend` command.
Called once in `App.tsx` via `initSessionLog()`.

## Auth Flow

1. **First Launch**: `app_bootstrap` returns `{ kind: "first_launch" }` → `FirstLaunch` wizard
2. **Setup**: User creates PIN → `first_launch_setup` command → DB created
3. **Lock**: App idle 15min or manual lock → `LockScreen`
4. **Unlock**: User enters PIN → `unlock` command → `phase: "unlocked"`
5. **Recovery**: `RestoreFromRecovery` → passphrase → `restore_from_recovery`

## Cross-Slice Impact

| This Slice Changes | May Break |
|---------------------|-----------|
| `state.ts` (phase changes) | All frontend slices |
| `tauri.ts` (error handling) | All frontend slices |
| `AppPhase` type | `src/App.tsx`, all phase-gated components |

**This is the most critical slice.** Changes here affect the entire app's security posture.

## Adding a New Security Phase

1. Add variant to `AppPhase` type in `state.ts`
2. Add phase check in `App.tsx` (before unlocked render)
3. Create component in `lib/security/`
4. Add backend command if needed in `commands/auth.rs` or `commands/recovery.rs`
5. **Verify all phase transitions** — test first-launch → unlock → lock → unlock flow

## Shared Components Checklist (MANDATORY)

Before creating ANY UI element in this slice:

- [ ] Check `src/components/ui/` for existing component
- [ ] Use `Button` for PIN entry submit/cancel
- [ ] Use `Card` for lock screen container
- [ ] Use `Section` for setup wizard sections
- [ ] Use `Skeleton` for loading states
- [ ] **Never create UI here that belongs in `src/components/ui/`**

## Verification Checklist (Before Commit)

- [ ] `pnpm exec tsc -b` passes
- [ ] No plaintext PIN/passphrase storage
- [ ] All security phases tested (first-launch → unlock → lock → unlock)
- [ ] `tauriInvoke` only used for auth commands (not domain)
- [ ] No secrets in localStorage
