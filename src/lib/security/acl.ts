/**
 * Frontend view of the command ACL.
 *
 * The command map itself is generated from `/commands.toml` (the project's
 * single source of truth) by `src-tauri/build.rs` into `acl.generated.ts`.
 * Do not hand-copy command rows back into this file — that mirror had
 * already drifted by a command before it was removed. This file adds only
 * the frontend-only operation keys, which have no backend command of their
 * own and so cannot be generated.
 */
import { ACL, type Role as AclRole } from "./acl.generated";

/** Roles a signed-in user can hold. `public` is a command tier, not a user role. */
export type Role = "owner" | "cashier" | "stocker";

/** Role hierarchy — higher number = more privileged. */
export const RANK: Record<AclRole, number> = {
  public: 0,
  stocker: 1,
  cashier: 2,
  owner: 3,
};

/**
 * Operation keys that gate a UI affordance needing more privilege than the
 * command behind it:
 *   - `archive_item`: the `is_active` patch inside `update_item` (Stocker)
 *   - `import_items`: `cmd_import_items_csv`
 */
const FRONTEND_OPS: Record<string, AclRole | undefined> = {
  archive_item: "owner",
  import_items: "owner",
};

/**
 * Check whether `role` has sufficient privilege for `op` — either a generated
 * command name or one of the frontend-only keys above.
 *
 * Returns `false` for null/undefined roles and for unknown ops (default-deny,
 * matching `authorize` in ipc_auth.rs).
 *
 * Naming seam (ISSUE-02): op keys are the exact generated ACL names. A bare
 * name without its `cmd_` prefix is a *different, unknown* key and denies
 * even for owner — safe direction, but confusing at the call site. Callers
 * must pass the full command name (e.g. `cmd_list_day_close_paged`, not
 * `list_day_close_paged`); no alias map is kept, so a typo fails closed
 * instead of silently granting.
 */
export function canDo(role: Role | null | undefined, op: string): boolean {
  // `op` is a runtime string, so the lookup really can miss even though the
  // indexed type says otherwise — hence the explicit null check.
  const required: AclRole | undefined =
    FRONTEND_OPS[op] ?? ACL[op as keyof typeof ACL];
  return role != null && required != null && RANK[role] >= RANK[required];
}
