import { QueryClient, QueryClientProvider } from "@tanstack/react-query";
import { fireEvent, render, screen } from "@testing-library/react";
import { beforeEach, describe, expect, it, vi } from "vitest";

import { CustomerList } from "../../src/domain/customers/CustomerList";
import { VendorList } from "../../src/domain/vendors/VendorList";

beforeEach(() => {
  const height = vi.spyOn(Element.prototype, "clientHeight", "get").mockReturnValue(420);
  return () => height.mockRestore();
});

describe.each([
  {
    name: "Customers",
    List: CustomerList,
    listCommand: "cmd_list_customers_paged",
    metricsCommand: "cmd_customer_metrics",
    totals: { receivable_total: 98765, flagged: 0 },
  },
  {
    name: "Vendors",
    List: VendorList,
    listCommand: "cmd_list_vendors_paged",
    metricsCommand: "cmd_vendor_metrics",
    totals: { payable_total: 98765 },
  },
])("$name list metrics", ({ name, List, listCommand, metricsCommand, totals }) => {
  function mount(role: "owner" | "cashier", metricsAllowed: boolean) {
    __tauriInvokeMock.mockImplementation(async (command: string) => {
      if (command === listCommand) {
        return {
          total: 1,
          rows: [{ id: 1, name: "Local Trades", is_active: true, outstanding_paise: 12345 }],
        };
      }
      if (command === metricsCommand && metricsAllowed) {
        return { active: 7, inactive: 4, total: 11, with_dues_count: 3, ...totals };
      }
      if (command === "log_frontend") return;
      throw { code: "FORBIDDEN", message: "Owner access required" };
    });
    const client = new QueryClient({ defaultOptions: { queries: { retry: false } } });
    const page = (currentRole: typeof role) => (
      <QueryClientProvider client={client}>
        <List role={currentRole} />
      </QueryClientProvider>
    );
    const view = render(page(role));
    const callCount = (command: string) =>
      __tauriInvokeMock.mock.calls.filter(([cmd]) => cmd === command).length;
    return { setRole: (nextRole: typeof role) => view.rerender(page(nextRole)), callCount };
  }

  it("shows cashier row balances and refreshes the list without requesting totals", async () => {
    const { callCount } = mount("cashier", false);

    expect(await screen.findByText("Local Trades")).toBeVisible();
    expect(screen.getByText("₹123.45")).toBeVisible();
    if (name === "Customers") expect(screen.getByRole("button", { name: "Pay" })).toBeEnabled();

    fireEvent.keyDown(window, { key: "F5" });
    expect(callCount(listCommand)).toBe(2);
    expect(callCount(metricsCommand)).toBe(0);
    expect(screen.queryByText("Totals unavailable")).not.toBeInTheDocument();
  });

  it("shows owner totals but hides cached values after switching to cashier", async () => {
    const { setRole, callCount } = mount("owner", true);

    expect(await screen.findByText("₹987.65")).toBeVisible();
    expect(screen.getByRole("button", { name: "Show archived (4)" })).toBeVisible();
    expect(callCount(metricsCommand)).toBe(1);

    setRole("cashier");
    expect(screen.queryByText("₹987.65")).not.toBeInTheDocument();
    expect(screen.queryByText("With dues")).not.toBeInTheDocument();
    expect(screen.getByRole("button", { name: "Show archived" })).toBeVisible();
    expect(await screen.findByText("₹123.45")).toBeVisible();

    fireEvent.keyDown(window, { key: "F5" });
    expect(callCount(metricsCommand)).toBe(1);
  });

  it("hides a cached owner totals error after switching to cashier", async () => {
    const { setRole, callCount } = mount("owner", false);

    expect(await screen.findByText("Totals unavailable")).toBeVisible();
    setRole("cashier");
    expect(screen.queryByText("Totals unavailable")).not.toBeInTheDocument();
    expect(callCount(metricsCommand)).toBe(1);
  });
});
