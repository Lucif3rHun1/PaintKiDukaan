import type { Role } from "../lib/security/state";
import { parseHash } from "./routing";

const ROLE_RANK: Readonly<Record<Role, number>> = {
  stocker: 0,
  cashier: 1,
  owner: 2,
};

const SHELL_TARGET_MIN_ROLE: Readonly<Record<string, Role>> = {
  // Catalogue/dashboard tabs every signed-in role opens. Listed explicitly so
  // the default below can deny: a future sensitive tab added without a matrix
  // entry is invisible until it is classified here (fail-closed, ISSUE-01).
  dashboard: "stocker",
  items: "stocker",
  formulas: "stocker",
  barcodes: "stocker",
  "barcode-labels": "stocker", // NAV id for routes.labels (#/barcodes)
  "not-found": "stocker", // Unknown hashes carry no data; still render them.
  sales: "cashier",
  "sales-return": "cashier",
  inward: "cashier",
  customers: "cashier",
  vendors: "cashier",
  "sales-report": "owner",
  "reports-stock": "owner",
  "reports-outstanding": "owner",
  "day-close": "owner",
  settings: "owner",
  health: "owner",
  logs: "owner",
};

export function roleCanAccessShellTarget(role: Role, targetId: string): boolean {
  const minimumRole = SHELL_TARGET_MIN_ROLE[targetId];
  if (minimumRole == null) return false; // Unknown target: default-deny.
  return ROLE_RANK[role] >= ROLE_RANK[minimumRole];
}

/** Whether `href` opens for this role: App bounces a denied route back to the
 *  dashboard, so a link or action the role can't open would do nothing. */
export function roleCanOpenHref(role: Role, href: string): boolean {
  return roleCanAccessShellTarget(role, parseHash(href).tab);
}
