import { QueryClient, QueryClientProvider } from "@tanstack/react-query";
import { render, screen } from "@testing-library/react";
import { expect, it } from "vitest";
import type { MasterHealth } from "../../src/lib/types";
import { MasterHealthPage } from "../../src/shell/health/MasterHealthPage";

function renderHealth(ops: MasterHealth["ops"]) {
  const response: MasterHealth = {
    checked_at: "2026-01-01T00:00:00Z",
    overall: "warn",
    app: {
      version: "1.0.0", webview2: "unknown", sqlcipher: "SQLCipher", last_backup: "never",
      last_test_restore: "never", tray_status: "ok",
    },
    system: { bitlocker_c_drive: "unknown", disk_free_gb: 10, sleep_prevented: false, auto_lock_policy: "off" },
    data: { db_integrity: "ok", rows_count: { sales: 0, items: 0, customers: 0 }, backup_age_hours: -1 },
    network: { mdns_active: false, lan_ip: "", connected_devices: 0 },
    ops,
  };
  __tauriInvokeMock.mockResolvedValueOnce(response);
  const client = new QueryClient({ defaultOptions: { queries: { retry: false, gcTime: 0 } } });
  render(
    <QueryClientProvider client={client}>
      <MasterHealthPage />
    </QueryClientProvider>,
  );
}

it("omits Operations when all values are unknown", async () => {
  renderHealth({ day_close_age_hours: null, low_stock_count: null, pending_sales: null });
  await screen.findByRole("heading", { name: "Application" });
  expect(screen.queryByRole("heading", { name: "Operations" })).not.toBeInTheDocument();
});

it("shows a known zero in Operations and hides unknown rows", async () => {
  renderHealth({ day_close_age_hours: null, low_stock_count: 0, pending_sales: null });
  await screen.findByRole("heading", { name: "Operations" });
  expect(screen.getByText("0 items")).toBeInTheDocument();
  expect(screen.queryByText("Day close")).not.toBeInTheDocument();
  expect(screen.queryByText("Pending sales")).not.toBeInTheDocument();
});
