import { QueryClient, QueryClientProvider } from "@tanstack/react-query";
import { act, fireEvent, render, screen, waitFor } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { beforeEach, expect, it, vi } from "vitest";
import { shiftDaysLocal, todayLocalYyyymmdd } from "../../src/lib/date";
import { routes } from "../../src/lib/routes";
import { useSecurity, type Role } from "../../src/lib/security/state";
import type { SalesPeriodSummary } from "../../src/pos/api";
import { Dashboard } from "../../src/shell/routes/Dashboard";

const summary = { count: 3, total_paise: 12_345, avg_paise: 4_115, paid_paise: 11_111 } satisfies SalesPeriodSummary;

function renderDashboard(role: Role) {
  useSecurity.getState().setSession({ user: { id: 1, name: role, role }, locked: false, pinRole: "real" });
  const queryClient = new QueryClient({ defaultOptions: { queries: { retry: false } } });
  return render(<QueryClientProvider client={queryClient}><Dashboard /></QueryClientProvider>);
}

function calledCommands() {
  return __tauriInvokeMock.mock.calls.map(([command]) => command).sort();
}

beforeEach(() => {
  useSecurity.getState().reset();
  const delta = { current: 7500, previous: 5000, change_pct: 50 };
  const responses: Record<string, unknown> = {
    cmd_list_alerts: [],
    cmd_list_day_close: [],
    list_brands: [],
    list_items: [],
    cmd_sales_period_summary: summary,
    cmd_daily_sales: { rows: [], grand_total: 7500, total_discount: 0, credit_total: 2500, bill_count: 2 },
    cmd_purchase_summary: { rows: [], grand_total: 1000 },
    cmd_expense_summary: { grand_total: 0 },
    cmd_payment_summary: { received_paise: 0, paid_paise: 0 },
    cmd_comparison_metrics: { sales: delta, bills: delta, avg_bill_value: delta },
    cmd_top_customers: [],
    cmd_outstanding_report: { customers: [], vendors: [], customer_total: 0, vendor_total: 0 },
    cmd_receivable_aging: { bucket_0_30: 0, bucket_31_60: 0, bucket_61_90: 0, bucket_91_plus: 0, bucket_opening: 0 },
    cmd_stock_health_summary: { total_active_items: 5, healthy_count: 5, low_count: 0, zero_count: 0, negative_count: 0, retail_value_paise: 1000 },
    cmd_inventory_aging: { bucket_0_30: 5, bucket_31_60: 0, bucket_61_90: 0, bucket_91_plus: 0 },
    cmd_inventory_turnover: { stock_value_paise: 5000 },
    cmd_dead_stock: [],
    cmd_top_items_sold: [],
    cmd_top_items_purchased: [],
    cmd_stock_group_summary: [],
  };
  __tauriInvokeMock.mockImplementation(async (command: string) => {
    if (!(command in responses)) throw new Error(`Unexpected IPC: ${command}`);
    return responses[command];
  });
});

it("limits cashier Dashboard to today's bill summary and quantity-only reorder", async () => {
  const user = userEvent.setup();
  renderDashboard("cashier");

  expect(screen.getByRole("tab", { name: "Today", selected: true })).toBeVisible();
  expect(screen.getByRole("heading", { name: "Today's sales" })).toBeVisible();
  expect(await screen.findByText("₹123.45")).toBeVisible();
  expect(screen.getByText("3")).toBeVisible();
  expect(screen.getByText("₹41.15")).toBeVisible();
  expect(screen.queryByText("₹111.11")).not.toBeInTheDocument();
  expect(screen.queryByText(/Counter collected/)).not.toBeInTheDocument();
  expect(screen.queryByRole("combobox", { name: "Select period" })).not.toBeInTheDocument();
  expect(screen.queryByRole("heading", { name: /Sales vs Purchases|Top customers|Receivable aging/ })).not.toBeInTheDocument();
  expect(screen.queryAllByRole("link").map((link) => link.getAttribute("href"))).not.toContain(routes.reports("customers"));
  const today = todayLocalYyyymmdd();
  expect(__tauriInvokeMock).toHaveBeenCalledWith(
    "cmd_sales_period_summary", expect.objectContaining({ from_date: today, to_date: today }), undefined,
  );
  expect(calledCommands()).toEqual(["cmd_list_alerts", "cmd_sales_period_summary"]);

  await user.tab();
  expect(screen.getByRole("tab", { name: "Today" })).toHaveFocus();
  await user.keyboard("{ArrowRight}");
  expect(screen.getByRole("tab", { name: "Stock" })).toHaveFocus();
  await user.keyboard("{Enter}");
  expect(await screen.findByRole("heading", { name: "Inventory attention" })).toBeVisible();
  expect(await screen.findByText("All items are above minimum")).toBeVisible();
  expect(screen.queryByRole("combobox", { name: "Select period" })).not.toBeInTheDocument();
  expect(screen.queryByText("Stock value (retail)")).not.toBeInTheDocument();
  expect(calledCommands()).toEqual(["cmd_list_alerts", "cmd_sales_period_summary", "list_brands", "list_items"]);
});

it("shows loading, retry, and empty states without inventing cashier figures", async () => {
  const fallback = __tauriInvokeMock.getMockImplementation()!;
  let rejectSales!: (reason: Error) => void;
  const pending = new Promise<never>((_, reject) => { rejectSales = reject; });
  __tauriInvokeMock.mockImplementation((command: string) => {
    if (command === "cmd_sales_period_summary") return pending;
    if (command === "log_frontend") return Promise.resolve();
    return fallback(command);
  });
  renderDashboard("cashier");

  expect(screen.getByRole("status")).toHaveTextContent("Loading today's sales");
  rejectSales(new Error("Sales summary unavailable"));
  expect(await screen.findByText("Couldn't load today's sales")).toBeVisible();
  expect(screen.queryByText("Final bill total")).not.toBeInTheDocument();
  __tauriInvokeMock.mockImplementation(async (command: string) => command === "cmd_sales_period_summary"
    ? { count: 0, total_paise: 0, avg_paise: 0, paid_paise: 0 }
    : fallback(command));
  await userEvent.click(screen.getByRole("button", { name: "Retry" }));
  expect(await screen.findByRole("heading", { name: "No final bills today" })).toBeVisible();
});

it("drops the previous day from a cashier dashboard left open at midnight", async () => {
  vi.useFakeTimers();
  vi.setSystemTime(new Date(2026, 11, 9, 23, 59, 59, 500));
  const fallback = __tauriInvokeMock.getMockImplementation()!;
  __tauriInvokeMock.mockImplementation((command: string, args: { from_date?: string }) => {
    if (command === "cmd_sales_period_summary" && args.from_date === "2026-12-10") {
      return Promise.resolve({ count: 0, total_paise: 0, avg_paise: 0, paid_paise: 0 });
    }
    return fallback(command);
  });
  try {
    renderDashboard("cashier");
    await act(async () => { await vi.advanceTimersByTimeAsync(100); });
    expect(screen.getByText("₹123.45")).toBeVisible();

    await act(async () => { await vi.advanceTimersByTimeAsync(400); });
    expect(screen.queryByText("₹123.45")).not.toBeInTheDocument();
    await act(async () => { await vi.advanceTimersByTimeAsync(100); });
    expect(screen.getByRole("heading", { name: "No final bills today" })).toBeVisible();
    expect(__tauriInvokeMock).toHaveBeenCalledWith(
      "cmd_sales_period_summary", expect.objectContaining({ from_date: "2026-12-10", to_date: "2026-12-10" }), undefined,
    );
  } finally {
    vi.useRealTimers();
  }
});

it("keeps the owner's Business reports, trends, and historical period selection", async () => {
  renderDashboard("owner");
  expect(screen.getByRole("tab", { name: "Business", selected: true })).toBeVisible();
  expect(await screen.findByRole("heading", { name: "Sales vs Purchases — last 7 days" })).toBeVisible();
  expect(screen.getByText("Counter collected · today")).toBeVisible();
  expect(await screen.findByText("▲ 50% vs yesterday")).toBeVisible();
  expect(screen.getAllByRole("link", { name: "All" }).map((link) => link.getAttribute("href"))).toContain(routes.reports("customers"));
  expect(__tauriInvokeMock).toHaveBeenCalledWith(
    "cmd_daily_sales", expect.objectContaining({ from_date: shiftDaysLocal(6), to_date: todayLocalYyyymmdd() }), undefined,
  );

  fireEvent.change(screen.getByRole("combobox", { name: "Select period" }), { target: { value: "All time" } });
  await waitFor(() => expect(__tauriInvokeMock).toHaveBeenCalledWith(
    "cmd_daily_sales", expect.objectContaining({ from_date: "1900-01-01", to_date: "9999-12-31" }), undefined,
  ));

  await userEvent.click(screen.getByRole("tab", { name: "Stock" }));
  expect(await screen.findByRole("region", { name: "Stock metrics" })).toBeVisible();
  expect(await screen.findByText("1.5×")).toBeVisible();
  expect(screen.getByRole("combobox", { name: "Select period" })).toHaveValue("Last 7 days");
  expect(calledCommands()).not.toContain("cmd_sales_period_summary");
});

it("keeps stocker on the quantity-only reorder dashboard", async () => {
  renderDashboard("stocker");
  expect(await screen.findByRole("heading", { name: "Inventory attention" })).toBeVisible();
  expect(await screen.findByText("All items are above minimum")).toBeVisible();
  expect(screen.queryByRole("tablist")).not.toBeInTheDocument();
  expect(screen.getByRole("button", { name: "Barcodes" })).toBeVisible();
  expect(calledCommands()).toEqual(["list_brands", "list_items"]);
});
