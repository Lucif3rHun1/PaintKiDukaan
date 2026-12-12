import { fireEvent, render } from "@testing-library/react";
import { afterEach, describe, expect, it, vi } from "vitest";

import { AppShell } from "../../src/shell/AppShell";
import { parseHash } from "../../src/shell/routing";
import { popModalScope, pushModalScope } from "../../src/lib/shortcuts";
import { registerNewOpener, resolveNewAction } from "../../src/lib/shortcuts/newActions";
import type { Role } from "../../src/lib/security/state";

vi.mock("@tanstack/react-query", () => ({ useQuery: () => ({ data: null }) }));
vi.mock("../../src/lib/hooks/useMediaQuery", () => ({ useMediaQuery: () => true }));
vi.mock("../../src/shell/components/AlertBell", () => ({ AlertBell: () => null }));
vi.mock("../../src/shell/lib/ipc", () => ({ ipc: { getSetting: vi.fn(), backupStatus: vi.fn() } }));

const at = (hash: string, role: Role) => resolveNewAction(parseHash(hash), role);

describe("resolveNewAction", () => {
  it.each([
    ["#/", "cashier", "#/sales/new"],
    ["#/sales", "cashier", "#/sales/new"],
    ["#/sales/12", "owner", "#/sales/new"],
    ["#/sales/return", "cashier", "#/sales/return/new"],
    ["#/inward", "cashier", "#/inward/new"],
    ["#/inward/5", "owner", "#/inward/new"],
    ["#/items", "stocker", "#/items/groups/new"],
    ["#/items", "cashier", "#/items/groups/new"],
    ["#/items/3", "owner", "#/items/groups/new"],
    ["#/formulas", "owner", "#/formulas/new"],
    ["#/day-close", "owner", "#/day-close/new"],
  ] as const)("%s as %s opens %s", (hash, role, href) => {
    expect(at(hash, role)?.href).toBe(href);
  });

  it("uses openers for customer and vendor lists", () => {
    expect(at("#/customers", "cashier")?.opener).toBe("customers");
    expect(at("#/vendors", "owner")?.opener).toBe("vendors");
  });

  it.each([
    ["#/", "stocker"],
    ["#/sales", "stocker"],
    ["#/customers", "stocker"],
    ["#/customers/4", "owner"],
    ["#/vendors", "cashier"],
    ["#/formulas", "cashier"],
    ["#/day-close", "cashier"],
    ["#/barcodes", "owner"],
    ["#/settings/system/backup", "owner"],
    ["#/health", "owner"],
    ["#/logs", "owner"],
    ["#/reports/sales", "owner"],
    ["#/nope", "owner"],
  ] as const)("%s as %s has no action", (hash, role) => {
    expect(at(hash, role)).toBeNull();
  });
});

describe("Ctrl+N in the shell", () => {
  afterEach(() => vi.clearAllMocks());

  function mount(hash: string, role: Role = "owner") {
    const onNavigate = vi.fn();
    const view = render(
      <AppShell
        route={parseHash(hash)}
        hash={hash}
        user={{ name: "U", role }}
        onNavigate={onNavigate}
        onLock={vi.fn()}
        updater={{
          pending: { kind: "upToDate" }, currentVersion: "0", check: vi.fn(),
          armed: false, dismissed: false, operation: null, failure: null,
          updateNow: vi.fn(), arm: vi.fn(), later: vi.fn(), cancel: vi.fn(), retry: vi.fn(), quitWithoutUpdating: vi.fn(),
        }}
      >
        <input aria-label="field" />
      </AppShell>,
    );
    return { onNavigate, ...view };
  }

  it("on Inwards starts a new inward, not a sale", () => {
    const { onNavigate } = mount("#/inward");
    fireEvent.keyDown(window, { key: "n", ctrlKey: true });
    expect(onNavigate).toHaveBeenCalledExactlyOnceWith("#/inward/new");
  });

  it("on inventory opens grouped creation for a cashier and keeps the legacy draft route", () => {
    const { onNavigate } = mount("#/items", "cashier");
    fireEvent.keyDown(window, { key: "n", ctrlKey: true });
    expect(onNavigate).toHaveBeenCalledExactlyOnceWith("#/items/groups/new");
    expect(parseHash("#/items/new")).toEqual({ tab: "items", view: "new" });
  });

  it("does nothing on a page without a new action", () => {
    const { onNavigate } = mount("#/health");
    fireEvent.keyDown(window, { key: "n", ctrlKey: true });
    expect(onNavigate).not.toHaveBeenCalled();
  });

  it("runs the registered opener on the customers list", () => {
    const open = vi.fn();
    const unregister = registerNewOpener("customers", open);
    const { onNavigate } = mount("#/customers");
    fireEvent.keyDown(window, { key: "n", ctrlKey: true });
    expect(open).toHaveBeenCalledOnce();
    expect(onNavigate).not.toHaveBeenCalled();
    unregister();
  });

  it("is ignored while typing in an input", () => {
    const { onNavigate, getByLabelText } = mount("#/inward");
    fireEvent.keyDown(getByLabelText("field"), { key: "n", ctrlKey: true });
    expect(onNavigate).not.toHaveBeenCalled();
  });

  it("is ignored while a modal is open", () => {
    const { onNavigate } = mount("#/inward");
    pushModalScope();
    fireEvent.keyDown(window, { key: "n", ctrlKey: true });
    popModalScope();
    expect(onNavigate).not.toHaveBeenCalled();
  });

  it("labels the header button from the active page", () => {
    const { getByRole } = mount("#/inward");
    expect(getByRole("button", { name: /New inward/ })).toBeTruthy();
  });
});
