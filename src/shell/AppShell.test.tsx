import { fireEvent, render, screen } from "@testing-library/react";
import { describe, expect, it, vi } from "vitest";

import { AppShell } from "./AppShell";

vi.mock("@tanstack/react-query", () => ({
  useQuery: () => ({ data: null }),
}));
vi.mock("../lib/hooks/useMediaQuery", () => ({ useMediaQuery: () => true }));
vi.mock("../lib/shortcuts", () => ({ useShortcut: () => undefined, pushModalScope: vi.fn(), popModalScope: vi.fn() }));
vi.mock("../lib/shortcuts/useGlobalShortcuts", () => ({ useGlobalShortcuts: () => undefined }));
vi.mock("./components/AlertBell", () => ({ AlertBell: () => null }));
vi.mock("./lib/ipc", () => ({
  ipc: {
    getSetting: vi.fn(),
    backupStatus: vi.fn(),
  },
}));

function shell(hash: string) {
  return (
    <AppShell
      route={{ tab: "settings" }}
      hash={hash}
      user={{ name: "Owner", role: "owner" }}
      onNavigate={vi.fn()}
      onLock={vi.fn()}
      updater={{
        pending: { kind: "upToDate" },
        currentVersion: "0.3.2",
        check: vi.fn(),
        armed: false, dismissed: false, operation: null, failure: null,
        updateNow: vi.fn(), arm: vi.fn(), later: vi.fn(), cancel: vi.fn(), retry: vi.fn(), quitWithoutUpdating: vi.fn(),
      }}
    >
      <div>Settings content</div>
    </AppShell>
  );
}

function expectActive(label: string) {
  expect(screen.getByRole("button", { name: label })).toHaveClass("bg-sidebar-primary");
}

describe("AppShell Settings navigation", () => {
  it("keeps the one Settings entry active on every settings page", () => {
    const { rerender } = render(shell("#/settings/shop/shop-info"));
    expectActive("Settings");

    rerender(shell("#/settings/system/backup"));
    expectActive("Settings");
    expect(screen.getByRole("button", { name: "Logs" })).not.toHaveClass("bg-sidebar-primary");
  });
});

describe("AppShell menus", () => {
  it("keeps the Esc that closes the account menu from reaching page shortcuts (Esc = back)", () => {
    render(shell("#/settings/shop/shop-info"));
    const trigger = screen.getByRole("button", { name: /Owner/, expanded: false });
    fireEvent.click(trigger);
    expect(trigger).toHaveAttribute("aria-expanded", "true");

    // Page shortcuts listen on window; in a real browser the menu's scope may
    // already be popped by the time the event gets there.
    const pageShortcut = vi.fn();
    window.addEventListener("keydown", pageShortcut);
    fireEvent.keyDown(document, { key: "Escape" });
    window.removeEventListener("keydown", pageShortcut);

    expect(pageShortcut).not.toHaveBeenCalled();
    expect(trigger).toHaveAttribute("aria-expanded", "false");
  });
});
