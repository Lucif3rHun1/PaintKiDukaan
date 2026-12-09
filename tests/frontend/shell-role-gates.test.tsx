/**
 * Shell role gates + auth lifecycle (first-time user, designer flows, bypasses).
 *
 * Pure-function coverage of the two real gates between a role and a page:
 * `roleCanAccessShellTarget` (the matrix `App` bounces denied routes with) and
 * `roleCanOpenHref` (link/action enablement: a denied href would do nothing).
 * Plus the `useSecurity` phase lifecycle (fresh setup → unlock → lock →
 * recovery) and `RoleGuard` rendering — the UI half of the direct-IPC gates
 * pinned in `src-tauri/tests/rust/rbac_gates.rs`.
 *
 * No IPC mocks: these are the real store, the real matrix, the real guard.
 */
import { render, screen } from "@testing-library/react";
import { beforeEach, describe, expect, it } from "vitest";
import { roleCanAccessShellTarget, roleCanOpenHref } from "../../src/shell/access";
import { routes } from "../../src/lib/routes";
import { RoleGuard } from "../../src/lib/security/roleGuard";
import { LOCKED_SESSION, useSecurity } from "../../src/lib/security/state";
import type { Role } from "../../src/lib/security/state";

const ALL_TARGETS = [
  "sales",
  "sales-return",
  "inward",
  "customers",
  "vendors",
  "sales-report",
  "reports-stock",
  "reports-outstanding",
  "day-close",
  "settings",
  "health",
  "logs",
] as const;

const CASHIER_TARGETS = ["sales", "sales-return", "customers", "vendors"] as const;
const OWNER_ONLY_TARGETS = [
  "sales-report",
  "reports-stock",
  "reports-outstanding",
  "day-close",
  "settings",
  "health",
  "logs",
] as const;

function unlockAs(role: Role) {
  useSecurity.setState({
    phase: "unlocked",
    session: { user: { id: 1, name: `${role}-user`, role }, locked: false, pinRole: "real" },
  });
}

beforeEach(() => {
  useSecurity.getState().reset();
});

// ---- Matrix: every target × every role --------------------------------------

describe("roleCanAccessShellTarget matrix", () => {
  it("owner opens every shell target", () => {
    for (const target of ALL_TARGETS) {
      expect(roleCanAccessShellTarget("owner", target), target).toBe(true);
    }
  });

  it("cashier opens operational targets, not owner-only ones", () => {
    for (const target of CASHIER_TARGETS) {
      expect(roleCanAccessShellTarget("cashier", target), target).toBe(true);
    }
    for (const target of OWNER_ONLY_TARGETS) {
      expect(roleCanAccessShellTarget("cashier", target), target).toBe(false);
    }
  });

  it("stocker opens none of the gated targets", () => {
    for (const target of [...CASHIER_TARGETS, ...OWNER_ONLY_TARGETS]) {
      expect(roleCanAccessShellTarget("stocker", target), target).toBe(false);
    }
    expect(roleCanAccessShellTarget("stocker", "inward")).toBe(true);
  });

  it("default-denies unknown tabs for every role (fail-closed)", () => {
    // A future sensitive tab added without a matrix entry is invisible until
    // classified in SHELL_TARGET_MIN_ROLE — never stocker-visible by default.
    for (const tab of ["new-secret-tab", "reports-payroll", "settings-super"]) {
      expect(roleCanAccessShellTarget("owner", tab), tab).toBe(false);
      expect(roleCanAccessShellTarget("cashier", tab), tab).toBe(false);
      expect(roleCanAccessShellTarget("stocker", tab), tab).toBe(false);
    }
  });

  it("keeps the catalogue/dashboard tabs explicitly stocker-visible", () => {
    // Gaps the matrix used to cover via the stocker fallback (dashboard,
    // items, formulas, barcodes): now named entries, pinned so a regression
    // removing one fails here. "barcode-labels" is the NAV id, "barcodes" the
    // router tab behind routes.labels.
    for (const tab of ["dashboard", "items", "formulas", "barcodes", "barcode-labels", "not-found"]) {
      expect(roleCanAccessShellTarget("stocker", tab), tab).toBe(true);
    }
  });
});

// ---- Href flow: denied links must do nothing ---------------------------------

describe("roleCanOpenHref bypass flow", () => {
  it("stocker cannot open sales, returns, customers, vendors, or day-close", () => {
    for (const href of [
      routes.sales,
      routes.returns,
      routes.newReturn,
      routes.customers,
      routes.vendors,
      routes.dayClose,
      routes.health,
      routes.logs,
    ]) {
      expect(roleCanOpenHref("stocker", href), href).toBe(false);
    }
  });

  it("stocker can open catalogue, dashboard, and physical inward hrefs", () => {
    for (const href of [routes.dashboard, routes.items, routes.labels, routes.inward, routes.newInward, routes.inwardEntry(7)]) {
      expect(roleCanOpenHref("stocker", href), href).toBe(true);
    }
  });

  it("return pages resolve to the cashier-level sales tab, not a public one", () => {
    // "sales-return" exists in the matrix but no route parses to that tab —
    // hrefs land on tab "sales". Both layers must agree: cashier in, stocker out.
    expect(roleCanOpenHref("cashier", routes.returns)).toBe(true);
    expect(roleCanOpenHref("cashier", routes.newReturn)).toBe(true);
    expect(roleCanOpenHref("stocker", routes.returns)).toBe(false);
    expect(roleCanOpenHref("stocker", routes.newReturn)).toBe(false);
  });

  it("cashier cannot open owner-only hrefs", () => {
    for (const href of [
      routes.dayClose,
      routes.newDayClose(),
      routes.reports("sales"),
      routes.settings("shop/shop-info"),
      routes.health,
      routes.logs,
    ]) {
      expect(roleCanOpenHref("cashier", href), href).toBe(false);
    }
  });

  it("owner opens every sampled href", () => {
    for (const href of [
      routes.dashboard,
      routes.sales,
      routes.returns,
      routes.inward,
      routes.customers,
      routes.vendors,
      routes.dayClose,
      routes.reports("sales"),
      routes.settings("shop/shop-info"),
      routes.health,
      routes.logs,
    ]) {
      expect(roleCanOpenHref("owner", href), href).toBe(true);
    }
  });
});

// ---- Auth lifecycle: fresh setup → unlock → lock → recovery -------------------

describe("useSecurity phase lifecycle", () => {
  it("fresh setup walks loading → first-launch → unlocked", () => {
    const store = useSecurity.getState();
    expect(store.phase).toBe("loading");
    store.setPhase("first-launch");
    unlockAs("owner");
    expect(useSecurity.getState().phase).toBe("unlocked");
    expect(useSecurity.getState().isUnlocked()).toBe(true);
    expect(useSecurity.getState().isOwner()).toBe(true);
  });

  it("lock returns to the locked phase with no user, unlock restores it", () => {
    unlockAs("cashier");
    useSecurity.getState().setSession(LOCKED_SESSION);
    useSecurity.getState().setPhase("locked");
    expect(useSecurity.getState().isUnlocked()).toBe(false);
    expect(useSecurity.getState().isOwner()).toBe(false);
    // Same user unlocks again.
    unlockAs("cashier");
    expect(useSecurity.getState().isUnlocked()).toBe(true);
    expect(useSecurity.getState().isOwner()).toBe(false);
  });

  it("recovery phase carries no session until restore completes", () => {
    useSecurity.getState().setPhase("restore-recovery");
    expect(useSecurity.getState().session.user).toBeNull();
    expect(useSecurity.getState().isUnlocked()).toBe(false);
  });

  it("reset returns to a clean loading state (multi-user switch)", () => {
    unlockAs("owner");
    useSecurity.getState().reset();
    const store = useSecurity.getState();
    expect(store.phase).toBe("loading");
    expect(store.session.user).toBeNull();
    expect(store.loginUsers).toEqual([]);
  });
});

// ---- RoleGuard: the UI half of the IPC gate -----------------------------------

describe("RoleGuard rendering", () => {
  it("renders children only at or above the minimum role", () => {
    unlockAs("cashier");
    const { unmount } = render(
      <RoleGuard minRole="cashier">
        <span>pos-content</span>
      </RoleGuard>,
    );
    expect(screen.getByText("pos-content")).toBeTruthy();
    unmount();

    unlockAs("stocker");
    render(
      <RoleGuard minRole="cashier" fallback={<span>denied</span>}>
        <span>pos-content-hidden</span>
      </RoleGuard>,
    );
    expect(screen.queryByText("pos-content-hidden")).toBeNull();
    expect(screen.getByText("denied")).toBeTruthy();
  });

  it("owner-only content stays hidden from cashier and stocker", () => {
    for (const role of ["cashier", "stocker"] as const) {
      unlockAs(role);
      const { unmount } = render(
        <RoleGuard minRole="owner">
          <span>owner-content</span>
        </RoleGuard>,
      );
      expect(screen.queryByText("owner-content"), role).toBeNull();
      unmount();
    }
    unlockAs("owner");
    render(
      <RoleGuard minRole="owner">
        <span>owner-content</span>
      </RoleGuard>,
    );
    expect(screen.getByText("owner-content")).toBeTruthy();
  });

  it("locked session (no user) sees no gated content", () => {
    useSecurity.getState().setPhase("locked");
    render(
      <RoleGuard minRole="cashier">
        <span>gated</span>
      </RoleGuard>,
    );
    expect(screen.queryByText("gated")).toBeNull();
  });
});
