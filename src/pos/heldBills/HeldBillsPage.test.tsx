import { QueryClient, QueryClientProvider } from "@tanstack/react-query";
import { fireEvent, render, screen, waitFor } from "@testing-library/react";
import { beforeEach, describe, expect, it, vi } from "vitest";
import { mockWriteIntents } from "../../../tests/frontend/write-intent-fixture";

const api = vi.hoisted(() => ({
  listHeldBills: vi.fn(),
  deleteHeldBill: vi.fn(),
}));

vi.mock("../api", () => api);
// jsdom has no layout, so render every row.
vi.mock("@tanstack/react-virtual", () => ({
  useVirtualizer: ({ count }: { count: number }) => ({
    getTotalSize: () => count * 36,
    getVirtualItems: () => Array.from({ length: count }, (_, index) => ({ index, key: index, start: index * 36, size: 36 })),
    scrollToIndex: vi.fn(),
    measure: vi.fn(),
  }),
}));

import { HeldBillsPage } from "./HeldBillsPage";

function renderPage() {
  const queryClient = new QueryClient({ defaultOptions: { queries: { retry: false, gcTime: 0 } } });
  render(
    <QueryClientProvider client={queryClient}>
      <HeldBillsPage />
    </QueryClientProvider>,
  );
}

describe("HeldBillsPage", () => {
  beforeEach(() => {
    window.location.hash = "#/sales/held";
    vi.clearAllMocks();
    api.listHeldBills.mockResolvedValue([
      { id: 5, no: "HB-5", customer_id: null, customer_name: null, updated_at: 0, total: 50000, line_count: 2 },
    ]);
  });

  it("Resume opens the held bill on the counter", async () => {
    renderPage();
    fireEvent.click(await screen.findByRole("button", { name: "Resume HB-5" }));
    expect(window.location.hash).toBe("#/sales/held/5");
  });

  it("Delete asks first, then removes the held bill", async () => {
    mockWriteIntents("cmd_delete_held_bill");
    api.deleteHeldBill.mockImplementation(async () => { api.listHeldBills.mockResolvedValue([]); });
    renderPage();
    fireEvent.click(await screen.findByRole("button", { name: "Delete HB-5" }));
    expect(api.deleteHeldBill).not.toHaveBeenCalled();
    fireEvent.click(await screen.findByRole("button", { name: "Delete" }));
    await waitFor(() => expect(api.deleteHeldBill).toHaveBeenCalledWith(5, expect.any(String)));
    expect(await screen.findByText("No held bills")).toBeInTheDocument();
  });

  it("shows an empty state when nothing is held", async () => {
    api.listHeldBills.mockResolvedValue([]);
    renderPage();
    expect(await screen.findByText("No held bills")).toBeInTheDocument();
  });
});
