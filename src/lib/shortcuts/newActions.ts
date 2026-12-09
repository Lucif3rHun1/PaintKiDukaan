import { useEffect } from "react";

import type { Route } from "../../shell/routing";
import type { Role } from "../security/state";
import { routes } from "../routes";

export interface NewAction {
  label: string;
  href?: string;
  /** Key into the opener registry: a page-owned dialog instead of a route. */
  opener?: string;
  minRole: Role;
  /** The page shows its own filled button for this action; the shell header hides its copy. */
  ownsButton?: boolean;
}

const RANK: Readonly<Record<Role, number>> = { stocker: 0, cashier: 1, owner: 2 };

/** Registry key for a route; detail views share their tab's key. */
export function routeKey(route: Route): string {
  if (route.tab === "sales") return route.view.startsWith("return") ? "sales-return" : "sales";
  return route.tab;
}

export const NEW_ACTIONS: Readonly<Record<string, NewAction>> = {
  dashboard: { label: "New sale", href: routes.newSale, minRole: "cashier" },
  sales: { label: "New sale", href: routes.newSale, minRole: "cashier", ownsButton: true },
  "sales-return": { label: "New return", href: routes.newReturn, minRole: "cashier" },
  inward: { label: "New inward", href: routes.newInward, minRole: "cashier" },
  items: { label: "New item", href: routes.newItem, minRole: "stocker" },
  customers: { label: "New customer", opener: "customers", minRole: "cashier", ownsButton: true },
  vendors: { label: "New vendor", opener: "vendors", minRole: "owner", ownsButton: true },
  formulas: { label: "New formula", href: routes.newFormula, minRole: "owner" },
  "day-close": { label: "Close a day", href: routes.newDayClose(), minRole: "owner" },
};

/** The route's canonical new-entity action for this role, or null when none applies. */
export function resolveNewAction(route: Route, role: Role): NewAction | null {
  const action = NEW_ACTIONS[routeKey(route)];
  if (!action || RANK[role] < RANK[action.minRole]) return null;
  // Items: cashiers cannot create; stockers can.
  if (route.tab === "items" && role === "cashier") return null;
  // Openers are registered by list pages only.
  if (action.opener && !("view" in route && route.view === "list")) return null;
  return action;
}

const openers = new Map<string, () => void>();

export function registerNewOpener(key: string, fn: () => void): () => void {
  openers.set(key, fn);
  return () => {
    if (openers.get(key) === fn) openers.delete(key);
  };
}

export function runNewOpener(key: string): boolean {
  const fn = openers.get(key);
  fn?.();
  return fn !== undefined;
}

/** Page hook: register `open` for the lifetime of the page. */
export function useNewOpener(key: string, open: () => void): void {
  useEffect(() => registerNewOpener(key, open));
}
