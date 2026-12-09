// Save-path regressions on the New inward page. The first two booked a whole
// delivery the operator did not ask for:
//  - a second Save press while the first IPC was in flight created a second
//    purchase (double stock, double vendor payable)
//  - Enter, which the entry pad tells the operator adds a line, finalized the
//    purchase instead because useFormShortcuts defaults submitOnEnter to true
// and Esc, which used to clear every line, now only asks before leaving.
// The draft comes back only through the list's "Draft · Open" (?restore=1).
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import { act, fireEvent, render, screen, waitFor, within } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { QueryClient, QueryClientProvider } from "@tanstack/react-query";
import type { ReactNode } from "react";
import type { Unit } from "../../src/domain/units/api";

const api = vi.hoisted(() => ({
  createInward: vi.fn(),
  deleteDraft: vi.fn(),
  listInwardVendors: vi.fn(),
  listPurchasesPaged: vi.fn(),
  vendorInwardPreference: vi.fn(),
  getDraft: vi.fn(),
  saveDraft: vi.fn(),
}));

vi.mock("../../src/pos/api", () => api);
vi.mock("../../src/domain/locations/api", () => ({
  listLocations: vi.fn().mockResolvedValue([
    { id: 1, name: "Shop", rack: null, zone: null, is_active: true, created_at: 0 },
  ]),
  listSubLocations: vi.fn().mockResolvedValue([]),
}));
vi.mock("../../src/lib/feedback/toast", () => ({
  toast: {
    promise: (p: Promise<unknown>) => p,
    success: vi.fn(),
    error: vi.fn(),
    warning: vi.fn(),
    info: vi.fn(),
    clear: vi.fn(),
  },
}));
vi.mock("../../src/barcodes/seed", () => ({ seedLabels: vi.fn() }));
vi.mock("@tauri-apps/api/event", () => ({
  listen: vi.fn().mockResolvedValue(() => {}),
}));

import { todayLocalYyyymmdd } from "../../src/lib/date";
import { clearIdleCheckpoint } from "../../src/lib/security/idleCheckpoint";
import { useSecurity } from "../../src/lib/security/state";
import InwardPage from "../../src/pos/purchases/InwardPage";
import { InwardListPage } from "../../src/pos/purchases/InwardListPage";

const units: Unit[] = [{
  id: 1, code: "pc", label: "Piece", dimension: "count", dimension_class: "count",
  base_code: "pc", factor_to_base: 1, quantity_precision: 0, is_sellable: true,
  is_purchase_packaging: false, is_active: true, is_preset: true, created_at: 0, updated_at: 0,
}];

// One committed line, restored through the autosave draft so the page mounts
// with Save already enabled without driving the entry pad.
const DRAFT_LINE = {
  rowId: "r1", itemId: 1, groupId: 7, name: "Asian · Royale 4L", mode: "pieces", qty: 20,
};
const group = {
  id: 7, name: "Royale", is_active: true, price_basis: "per_unit", whole_units_only: true, sell_unit_id: 1, stock_unit_id: 1,
  axes: [], variations: [{ id: 1, is_active: true, name: DRAFT_LINE.name, measure: null }],
};

function renderPage(screen: ReactNode = <InwardPage />) {
  const qc = new QueryClient({ defaultOptions: { queries: { retry: false, gcTime: 0 } } });
  return render(
    <QueryClientProvider client={qc}>
      {screen}
    </QueryClientProvider>,
  );
}

/** Wait until the restored draft line has rendered and Save is live. */
async function saveButton(): Promise<HTMLElement> {
  const btn = await screen.findByRole("button", { name: /^Receive stock/ });
  await waitFor(() => expect(btn).not.toBeDisabled());
  return btn;
}

describe("InwardPage save guard", () => {
  beforeEach(() => {
    vi.clearAllMocks();
    api.createInward.mockReset();
    localStorage.clear();
    globalThis.__tauriInvokeMock.mockImplementation(async (command: string) => {
      if (command === "list_categories" || command === "list_brands") return [];
      if (command === "list_units") return units;
      if (command === "list_item_groups") return [group];
      if (command === "get_item_group") return group;
    });
    useSecurity.getState().setSession({
      user: { id: 1, name: "Cashier", role: "cashier" },
      locked: false,
      pinRole: "real",
      generation: "901",
    });
    api.saveDraft.mockImplementation(async (form_type: string, data_json: string) => ({ id: 1, form_type, data_json }));
    api.deleteDraft.mockResolvedValue(undefined);
    api.vendorInwardPreference.mockResolvedValue({ entry_mode: "pieces", dim_unit_id: null });
    api.listPurchasesPaged.mockResolvedValue({ rows: [], total: 0, filtered_total: 0 });
    api.getDraft.mockResolvedValue({
      id: 1,
      form_type: "purchase",
      data_json: JSON.stringify({
        draftLines: [DRAFT_LINE], kind: "purchase", vendorId: 3, billNumber: "AP/7", billDate: "2020-01-10", notes: "",
      }),
      updated_at: 0,
    });
    // Never settles: keeps the first save in flight for the whole test.
    api.createInward.mockReturnValue(new Promise(() => {}));
    api.listInwardVendors.mockResolvedValue([]);
    window.location.hash = "#/inward/new?restore=1";
  });

  afterEach(() => {
    vi.useRealTimers();
    clearIdleCheckpoint();
    useSecurity.getState().reset();
  });

  it("ignores a second Save press while the first is still in flight", async () => {
    renderPage();
    const btn = await saveButton();

    fireEvent.click(btn);
    fireEvent.click(btn);
    fireEvent.click(btn);

    await waitFor(() => expect(api.createInward).toHaveBeenCalledTimes(1));
    expect(api.saveDraft).toHaveBeenCalledTimes(1);
    expect(btn).toBeDisabled();
  });

  it("does not finalize the purchase when Enter is pressed", async () => {
    renderPage();
    await saveButton();

    fireEvent.keyDown(window, { key: "Enter" });

    expect(api.createInward).not.toHaveBeenCalled();
  });

  it("keeps every line when Esc is pressed, and asks before leaving", async () => {
    renderPage();
    await saveButton();

    fireEvent.keyDown(window, { key: "Escape" });

    expect(screen.getByRole("row", { name: /Asian · Royale 4L/ })).toBeInTheDocument();
    expect(await screen.findByRole("dialog")).toBeInTheDocument();
    expect(window.location.hash).toBe("#/inward/new");
  });

  it("ignores a cashier's restored bill date and opens the new inward after saving", async () => {
    api.createInward.mockResolvedValue({ id: 42, purchase_number: "PINV-0042" });
    renderPage();
    const btn = await saveButton();
    const date = screen.getByRole("textbox", { name: "Bill date" });
    expect(date).toHaveAttribute("readonly");
    expect(date).toHaveValue(todayLocalYyyymmdd());
    fireEvent.click(btn);

    await waitFor(() => expect(window.location.hash).toBe("#/inward/42"));
    expect(api.createInward).toHaveBeenCalledWith(
      expect.objectContaining({
         vendor_id: 3,
         location_id: 1,
        bill_number: "AP/7",
         lines: [{ item_id: 1, qty: 20, entered_unit_id: 1 }],
       }), 1,
    );
    expect(api.createInward.mock.calls[0][0]).not.toHaveProperty("date");
  });

  it("sends the date an owner picks when saving with F9", async () => {
    useSecurity.getState().setSession({
      user: { id: 1, name: "Owner", role: "owner" },
      locked: false,
      pinRole: "real",
    });
    api.createInward.mockResolvedValue({ id: 42, purchase_number: "PINV-0042" });
    renderPage();
    await saveButton();

    const picker = screen.getByRole("button", { name: "Bill date" });
    expect(picker).toHaveTextContent("Jan 10, 2020");
    fireEvent.click(picker);
    const calendar = screen.getByRole("dialog", { name: "Choose date" });
    fireEvent.click(within(calendar).getByRole("button", { name: "9 Jan 2020" }));
    expect(picker).toHaveTextContent("Jan 9, 2020");
    fireEvent.keyDown(window, { key: "F9" });

    await waitFor(() => expect(window.location.hash).toBe("#/inward/42"));
    expect(api.createInward).toHaveBeenCalledWith(expect.objectContaining({ date: "2020-01-09" }), 1);
  });

  it("updates the cashier's read-only bill date at local midnight", async () => {
    vi.useFakeTimers();
    vi.setSystemTime(new Date(2026, 0, 10, 23, 59, 59));
    renderPage();
    const date = screen.getByRole("textbox", { name: "Bill date" });
    expect(date).toHaveValue("2026-01-10");

    await act(() => vi.advanceTimersByTimeAsync(1000));

    expect(date).toHaveValue("2026-01-11");
  });

  it("keeps the cashier's draft and allows retry when saving fails", async () => {
    api.createInward.mockRejectedValue({ code: "validation", message: "Could not record inward" });
    renderPage();
    fireEvent.click(await saveButton());

    expect(await screen.findByText("Could not record inward")).toBeInTheDocument();
    expect(screen.getByRole("row", { name: /Asian · Royale 4L/ })).toBeInTheDocument();
    expect(window.location.hash).toBe("#/inward/new");
    expect(await saveButton()).toBeEnabled();
    expect(api.deleteDraft).not.toHaveBeenCalled();
  });

  it("edits and removes a committed line from the keyboard", async () => {
    const user = userEvent.setup();
    renderPage();
    await saveButton();
    screen.getByRole("button", { name: "Edit Asian · Royale 4L" }).focus();
    await user.keyboard("{Enter}");
    expect(screen.getByRole("form", { name: "Receipt line" })).toBeInTheDocument();
    expect(screen.getByRole("spinbutton", { name: "Quantity" })).toHaveFocus();
    await user.keyboard("{Escape}");
    screen.getByRole("button", { name: "Remove Asian · Royale 4L" }).focus();
    await user.keyboard("{Enter}");
    expect(screen.queryByRole("row", { name: /Asian · Royale 4L/ })).toBeNull();
  });

  it("starts empty on plain New inward, and Enter on a typed vendor picks the match", async () => {
    window.location.hash = "#/inward/new";
    api.listInwardVendors.mockResolvedValue([{ id: 7, name: "Asian Paints" }]);
    renderPage();

    const input = await screen.findByRole("combobox", { name: "Search vendors" });
    fireEvent.change(input, { target: { value: "asian" } });
    await screen.findByRole("option", { name: /Asian Paints/ });
    fireEvent.keyDown(input, { key: "Enter" });

    expect(await screen.findByRole("button", { name: "Clear vendor" })).toBeInTheDocument();
    expect(screen.getByText("Asian Paints")).toBeInTheDocument();
    expect(api.getDraft).toHaveBeenCalled();
    expect(screen.queryByRole("row", { name: /Asian · Royale 4L/ })).toBeNull();
  });

  it("holds until queued persistence finishes with the newest draft rather than leaving early", async () => {
    const user = userEvent.setup();
    window.location.hash = "#/inward/new";
    let releaseOld: (value: unknown) => void = () => {};
    let releaseLatest: (value: unknown) => void = () => {};
    const old = new Promise((resolve) => { releaseOld = resolve; });
    const latest = new Promise((resolve) => { releaseLatest = resolve; });
    api.saveDraft.mockReturnValueOnce(old).mockReturnValueOnce(latest);
    renderPage();
    const bill = screen.getByRole("textbox", { name: "Vendor bill no" });
    await waitFor(() => expect(bill).toBeEnabled());
    await user.type(bill, "OLD");
    await waitFor(() => expect(api.saveDraft).toHaveBeenCalledOnce(), { timeout: 3000 });
    fireEvent.change(bill, { target: { value: "LATEST" } });
    fireEvent.click(screen.getByRole("button", { name: "Hold draft" }));
    expect(api.saveDraft).toHaveBeenCalledTimes(1);
    expect(window.location.hash).toBe("#/inward/new");
    await act(async () => { releaseOld(undefined); });
    expect(api.saveDraft).toHaveBeenCalledTimes(2);
    expect(JSON.parse(api.saveDraft.mock.calls[1][1]).billNumber).toBe("LATEST");
    expect(window.location.hash).toBe("#/inward/new");
    await act(async () => { releaseLatest(undefined); });
    expect(window.location.hash).toBe("#/inward");
  });

  it("shows a delete failure and keeps the receipt draft until explicit discard succeeds", async () => {
    api.deleteDraft.mockRejectedValueOnce(new Error("Storage unavailable"));
    renderPage();
    await saveButton();
    fireEvent.click(screen.getByRole("button", { name: "Discard draft" }));
    fireEvent.click(within(screen.getByRole("dialog")).getByRole("button", { name: "Discard" }));
    expect(await screen.findByText("Could not delete draft: Storage unavailable")).toBeInTheDocument();
    expect(screen.getByRole("row", { name: /Asian · Royale 4L/ })).toBeInTheDocument();
    expect(window.location.hash).toBe("#/inward/new");
    fireEvent.click(screen.getByRole("button", { name: "Discard draft" }));
    fireEvent.click(within(screen.getByRole("dialog")).getByRole("button", { name: "Discard" }));
    await waitFor(() => expect(screen.queryByRole("row", { name: /Asian · Royale 4L/ })).toBeNull());
    expect(api.deleteDraft).toHaveBeenCalledTimes(2);
  });

  it("preserves an unreadable saved draft until the operator explicitly discards it", async () => {
    api.getDraft.mockResolvedValue({ data_json: "{unreadable json" });
    renderPage();
    expect(await screen.findByText(/The saved draft was not deleted/)).toBeInTheDocument();
    expect(api.saveDraft).not.toHaveBeenCalled();
    expect(api.deleteDraft).not.toHaveBeenCalled();
    expect(screen.getByRole("textbox", { name: "Vendor bill no" })).toBeDisabled();
    fireEvent.click(screen.getByRole("button", { name: "Discard draft" }));
    expect(api.deleteDraft).not.toHaveBeenCalled();
    fireEvent.click(within(screen.getByRole("dialog")).getByRole("button", { name: "Discard" }));
    await waitFor(() => expect(screen.getByRole("textbox", { name: "Vendor bill no" })).toBeEnabled());
    expect(api.deleteDraft).toHaveBeenCalledExactlyOnceWith("purchase");
  });

  it("atomically consumes a blank-bill draft so a broken delete or stale reopen cannot repost", async () => {
    let persisted: { id: number; data_json: string } | null = { id: 1, data_json: JSON.stringify({ draftLines: [DRAFT_LINE], kind: "free", billNumber: "" }) };
    api.getDraft.mockImplementation(async () => persisted);
    api.saveDraft.mockImplementation(async (_, data_json) => persisted = { id: 1, data_json });
    api.createInward.mockImplementation(async (_req, id) => {
      expect(id).toBe(persisted?.id);
      persisted = null;
      return { id: 42, purchase_number: "PINV-0042" };
    });
    api.deleteDraft.mockRejectedValue(new Error("Storage unavailable"));
    const first = renderPage();
    fireEvent.click(await saveButton());
    await waitFor(() => expect(window.location.hash).toBe("#/inward/42"));
    expect(api.deleteDraft).not.toHaveBeenCalled();
    first.unmount();

    window.location.hash = "#/inward";
    const list = renderPage(<InwardListPage onCreate={() => {}} />);
    await screen.findByText("No inwards in this period");
    expect(screen.queryByRole("button", { name: /Open inward draft/ })).not.toBeInTheDocument();
    list.unmount();
    window.location.hash = "#/inward/new?restore=1";
    renderPage();
    await waitFor(() => expect(screen.getByRole("textbox", { name: "Vendor bill no" })).toBeEnabled());
    fireEvent.keyDown(window, { key: "F9" });
    fireEvent.click(screen.getByRole("button", { name: /^Receive stock/ }));
    expect(api.createInward).toHaveBeenCalledTimes(1);
  });

  it("does not autosave during an ambiguous attempt and retries the consumed draft ID on remount", async () => {
    api.createInward.mockImplementationOnce(async () => {
      api.getDraft.mockResolvedValue(null);
      throw new Error("Connection closed after submit");
    }).mockResolvedValueOnce({ id: 42, purchase_number: "PINV-0042" });
    const first = renderPage();
    fireEvent.click(await saveButton());
    expect(await screen.findByText("Connection closed after submit")).toBeInTheDocument();
    expect(screen.getByRole("textbox", { name: "Vendor bill no" })).toBeDisabled();
    await act(async () => { await new Promise((resolve) => setTimeout(resolve, 2100)); });
    expect(api.saveDraft).toHaveBeenCalledTimes(1);
    first.unmount();

    renderPage();
    const retry = await screen.findByRole("button", { name: "Retry same receipt" });
    await waitFor(() => expect(retry).toBeEnabled());
    fireEvent.keyDown(window, { key: "F9" });
    await waitFor(() => expect(window.location.hash).toBe("#/inward/42"));
    expect(api.createInward).toHaveBeenCalledTimes(2);
    expect(api.createInward.mock.calls[1]).toEqual(api.createInward.mock.calls[0]);
    expect(api.saveDraft).toHaveBeenCalledTimes(1);
    expect(api.deleteDraft).not.toHaveBeenCalled();
  });

  it("drains an in-flight autosave before posting and does not resurrect the consumed draft", async () => {
    let release: () => void = () => {};
    const oldSave = new Promise<void>((resolve) => { release = resolve; });
    api.saveDraft.mockImplementationOnce(async (form_type, data_json) => {
      await oldSave;
      return { id: 1, form_type, data_json };
    });
    api.createInward.mockResolvedValue({ id: 42, purchase_number: "PINV-0042" });
    renderPage();
    await saveButton();
    const bill = screen.getByRole("textbox", { name: "Vendor bill no" });
    fireEvent.change(bill, { target: { value: "Changed during autosave" } });
    await waitFor(() => expect(api.saveDraft).toHaveBeenCalledTimes(1), { timeout: 3000 });
    fireEvent.change(bill, { target: { value: "" } });
    fireEvent.click(await saveButton());
    expect(api.createInward).not.toHaveBeenCalled();
    await act(async () => { release(); });
    await waitFor(() => expect(window.location.hash).toBe("#/inward/42"));
    expect(api.saveDraft).toHaveBeenCalledTimes(2);
    expect(JSON.parse(api.saveDraft.mock.calls[1][1]).pendingReceipt.request.bill_number).toBeNull();
    expect(api.createInward).toHaveBeenCalledExactlyOnceWith(expect.objectContaining({ bill_number: null }), 1);
    expect(api.deleteDraft).not.toHaveBeenCalled();
  });

  it("recovers a pending draft from storage after the renderer lease changes", async () => {
    api.saveDraft.mockImplementation(async (form_type, data_json) => {
      const saved = { id: 55, form_type, data_json };
      api.getDraft.mockResolvedValue(saved);
      return saved;
    });
    api.createInward.mockRejectedValueOnce(new Error("Connection reset"))
      .mockResolvedValueOnce({ id: 42, purchase_number: "PINV-0042" });
    const first = renderPage();
    fireEvent.click(await saveButton());
    await screen.findByText("Connection reset");
    first.unmount();
    const session = useSecurity.getState().session;
    useSecurity.getState().setSession({ ...session, generation: "902" });
    renderPage();
    const retry = await screen.findByRole("button", { name: "Retry same receipt" });
    await waitFor(() => expect(retry).toBeEnabled());
    fireEvent.click(retry);
    await waitFor(() => expect(window.location.hash).toBe("#/inward/42"));
    expect(api.createInward).toHaveBeenNthCalledWith(2, api.createInward.mock.calls[0][0], 55);
    expect(api.saveDraft).toHaveBeenCalledTimes(1);
  });

  it.each([
    "Variation not found",
    "Archived groups or variations cannot receive stock",
  ])("durably returns '%s' to editing and posts corrected lines", async (message) => {
    api.saveDraft.mockImplementation(async (form_type, data_json) => {
      const saved = { id: 1, form_type, data_json };
      api.getDraft.mockResolvedValue(saved);
      return saved;
    });
    api.createInward.mockRejectedValueOnce({ code: "validation", message })
      .mockResolvedValueOnce({ id: 42, purchase_number: "PINV-0042" });
    const first = renderPage();
    fireEvent.click(await saveButton());
    expect(await screen.findByText(message)).toBeInTheDocument();
    await waitFor(() => expect(screen.getByRole("button", { name: "Discard draft" })).toBeEnabled());
    const cleared = JSON.parse(api.saveDraft.mock.calls.at(-1)![1]);
    expect(cleared).not.toHaveProperty("pendingReceipt");
    expect(cleared.draftLines).toEqual([DRAFT_LINE]);
    expect(api.deleteDraft).not.toHaveBeenCalled();
    first.unmount();

    const replacement = { ...group.variations[0], id: 2, variation_label: "Replacement paint" };
    globalThis.__tauriInvokeMock.mockImplementation(async (command: string) => {
      if (command === "list_units") return units;
      if (command === "list_item_groups") return [group];
      if (command === "get_item_group") return { ...group, variations: [replacement] };
    });
    window.location.hash = "#/inward/new?restore=1";
    renderPage();
    await screen.findByText("Draft restored. Review quantities before receiving stock.");
    expect(screen.queryByRole("button", { name: "Retry same receipt" })).not.toBeInTheDocument();
    fireEvent.click(screen.getByRole("button", { name: "Remove Asian · Royale 4L" }));
    fireEvent.focus(screen.getByRole("combobox", { name: "Search product group" }));
    fireEvent.click(await screen.findByRole("option", { name: "Royale" }));
    fireEvent.click(await screen.findByRole("button", { name: "Replacement paint" }));
    fireEvent.click(screen.getByRole("button", { name: "Add to inward" }));
    fireEvent.click(await saveButton());
    await waitFor(() => expect(window.location.hash).toBe("#/inward/42"));
    expect(api.createInward).toHaveBeenNthCalledWith(2, expect.objectContaining({
      lines: [{ item_id: 2, qty: 1, entered_unit_id: 1 }],
    }), 1);
  });

  it("keeps failed rejection cleanup frozen and retries only the same draft cleanup after remount", async () => {
    let writes = 0;
    api.saveDraft.mockImplementation(async (form_type, data_json) => {
      if (++writes === 2) throw new Error("Draft store unavailable");
      const saved = { id: 1, form_type, data_json };
      api.getDraft.mockResolvedValue(saved);
      return saved;
    });
    api.createInward.mockRejectedValueOnce({ code: "conflict", existing_id: 42, message: "That vendor bill is already recorded" });
    const first = renderPage();
    fireEvent.click(await saveButton());
    expect(await screen.findByText("Could not save draft: Draft store unavailable")).toBeInTheDocument();
    expect(screen.getByRole("textbox", { name: "Vendor bill no" })).toBeDisabled();
    expect(screen.queryByRole("button", { name: "Discard draft" })).not.toBeInTheDocument();
    expect(await screen.findByRole("button", { name: "Retry restoring draft" })).toBeEnabled();
    first.unmount();

    renderPage();
    const cleanup = await screen.findByRole("button", { name: "Retry restoring draft" });
    await waitFor(() => expect(cleanup).toBeEnabled());
    fireEvent.keyDown(window, { key: "F9" });
    await waitFor(() => expect(screen.getByRole("textbox", { name: "Vendor bill no" })).toBeEnabled());
    expect(screen.getByRole("button", { name: "Discard draft" })).toBeEnabled();
    expect(api.createInward).toHaveBeenCalledTimes(1);
    expect(api.saveDraft).toHaveBeenCalledTimes(3);
    expect(JSON.parse(api.saveDraft.mock.calls[2][1])).not.toHaveProperty("pendingReceipt");
    expect(api.deleteDraft).not.toHaveBeenCalled();
  });

  it.each([
    { code: "not_found" }, { code: "conflict" }, { code: "conflict", existing_id: "42" }, { code: "internal" },
  ])("does not unlock editing for unconfirmed error $code", async (error) => {
    api.createInward.mockRejectedValueOnce({ ...error, message: "Receipt result unknown" });
    renderPage();
    fireEvent.click(await saveButton());
    expect(await screen.findByText("Receipt result unknown")).toBeInTheDocument();
    expect(screen.getByRole("textbox", { name: "Vendor bill no" })).toBeDisabled();
    expect(screen.getByRole("button", { name: "Retry same receipt" })).toBeEnabled();
    expect(api.saveDraft).toHaveBeenCalledTimes(1);
  });

  it.each([true, false])("replays a consumed attempt only after same actor proof: %s", async (sameActor) => {
    api.createInward.mockImplementationOnce(async () => {
      api.getDraft.mockResolvedValue(null);
      throw new Error("Lost posted receipt response");
    }).mockResolvedValueOnce({ id: 42, purchase_number: "PINV-0042" });
    const first = renderPage();
    fireEvent.click(await saveButton());
    await screen.findByText("Lost posted receipt response");
    const session = useSecurity.getState().session;
    useSecurity.getState().setLocked(true);
    first.unmount();
    const unlocked = { ...session, generation: "902", user: sameActor ? session.user : { id: 7, name: "Other cashier", role: "cashier" as const } };
    expect(useSecurity.getState().acceptSession(unlocked, session.generation)).toBe(true);
    renderPage();
    if (sameActor) {
      fireEvent.click(await screen.findByRole("button", { name: "Retry same receipt" }));
      await waitFor(() => expect(window.location.hash).toBe("#/inward/42"));
      expect(api.createInward.mock.calls[1]).toEqual(api.createInward.mock.calls[0]);
    } else {
      await waitFor(() => expect(screen.getByRole("textbox", { name: "Vendor bill no" })).toBeEnabled());
      expect(screen.queryByRole("button", { name: "Retry same receipt" })).not.toBeInTheDocument();
      fireEvent.keyDown(window, { key: "F9" });
      expect(api.createInward).toHaveBeenCalledTimes(1);
    }
    expect(api.saveDraft).toHaveBeenCalledTimes(1);
  });
});
