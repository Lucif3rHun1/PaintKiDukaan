// CloseDayPage: invalid MoneyInput text must block the confirm dialog and
// cmd_trigger_day_close — even when the last committed count was valid 0.
import "@testing-library/jest-dom/vitest";
import { describe, it, expect, vi, beforeEach } from "vitest";
import { fireEvent, render, screen, waitFor, within } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { QueryClient, QueryClientProvider } from "@tanstack/react-query";

vi.mock("../../src/pos/api", () => ({
  backupGateCheck: vi.fn(),
  cashSalesFor: vi.fn(),
  lastOpeningFor: vi.fn(),
  triggerDayClose: vi.fn(),
  listDayClosePaged: vi.fn(),
  getDraft: vi.fn(),
  saveDraft: vi.fn(),
  deleteDraft: vi.fn(),
}));

import { CloseDayPage } from "../../src/pos/dayClose/CloseDayPage";
import {
  backupGateCheck,
  cashSalesFor,
  lastOpeningFor,
  triggerDayClose,
  listDayClosePaged,
  getDraft,
} from "../../src/pos/api";

function wrapper() {
  const qc = new QueryClient({ defaultOptions: { queries: { retry: false, gcTime: 0 } } });
  return ({ children }: { children: React.ReactNode }) => (
    <QueryClientProvider client={qc}>{children}</QueryClientProvider>
  );
}

function countedInput() {
  return within(screen.getByTestId("counted-cash")).getByRole("textbox");
}

function closeDayButton() {
  return screen.getByTestId("close-day");
}

/** InlineDialog keeps its title in the DOM even when closed — only `open` means shown. */
function confirmDialog(): HTMLDialogElement | null {
  return screen.queryByRole("dialog", { name: /confirm day close/i }) as HTMLDialogElement | null;
}

beforeEach(() => {
  window.location.hash = "#/day-close/new?date=2020-01-15";
  vi.mocked(triggerDayClose).mockClear();
  vi.mocked(backupGateCheck).mockResolvedValue({
    needs_prompt: false,
    age_hours: null,
    reason: "",
    last_backup_unix_ms: null,
  } as never);
  vi.mocked(cashSalesFor).mockResolvedValue({
    cash_sales_paise: 100000,
    cash_from_sales_paise: 100000,
    khata_cash_paise: 0,
    cash_refunds_paise: 0,
    card_sales_paise: 0,
    upi_sales_paise: 0,
    total_sales_paise: 100000,
  } as never);
  vi.mocked(listDayClosePaged).mockResolvedValue({ rows: [], total: 0 } as never);
  vi.mocked(getDraft).mockResolvedValue(null);
  vi.mocked(lastOpeningFor).mockResolvedValue(10000);
  vi.mocked(triggerDayClose).mockResolvedValue(7);
});

describe("CloseDayPage money validation before confirm", () => {
  it("F9 on invalid counted text (12o0) opens no dialog and never triggers day close", async () => {
    const ue = userEvent.setup();
    render(<CloseDayPage />, { wrapper: wrapper() });
    await waitFor(() => expect(countedInput()).toBeEnabled());

    await ue.click(countedInput());
    await ue.clear(countedInput());
    await ue.type(countedInput(), "12o0");

    fireEvent.keyDown(countedInput(), { key: "F9" });

    await waitFor(() => expect(countedInput()).toHaveAttribute("aria-invalid", "true"));
    expect(confirmDialog()?.open ?? false).toBe(false);
    expect(screen.getByRole("alert")).toHaveTextContent(/enter a valid amount/i);
    expect(triggerDayClose).not.toHaveBeenCalled();
  });

  it("Close Day button with invalid counted text (12o0) opens no dialog and never triggers day close", async () => {
    const ue = userEvent.setup();
    render(<CloseDayPage />, { wrapper: wrapper() });
    await waitFor(() => expect(countedInput()).toBeEnabled());

    await ue.click(countedInput());
    await ue.clear(countedInput());
    await ue.type(countedInput(), "12o0");
    await ue.click(closeDayButton());

    await waitFor(() => expect(countedInput()).toHaveAttribute("aria-invalid", "true"));
    expect(confirmDialog()?.open ?? false).toBe(false);
    expect(triggerDayClose).not.toHaveBeenCalled();
  });

  it("valid typed 2500 confirms with counted_cash 250000 paise", async () => {
    const ue = userEvent.setup();
    render(<CloseDayPage />, { wrapper: wrapper() });
    await waitFor(() => expect(countedInput()).toBeEnabled());

    await ue.click(countedInput());
    await ue.clear(countedInput());
    await ue.type(countedInput(), "2500");

    fireEvent.keyDown(countedInput(), { key: "F9" });
    const dialog = await waitFor(() => {
      const el = confirmDialog();
      expect(el?.open).toBe(true);
      return el as HTMLDialogElement;
    });
    expect(dialog).toHaveTextContent(/₹\s*2,500\.00/);

    await ue.click(within(dialog).getByRole("button", { name: /confirm close/i }));
    await waitFor(() =>
      expect(triggerDayClose).toHaveBeenCalledWith(
        expect.objectContaining({ counted_cash: 250000, backup_decision: "fresh" }),
        expect.any(String),
      ),
    );
  });

  it("legitimate counted 0 still confirms with counted_cash 0", async () => {
    const ue = userEvent.setup();
    render(<CloseDayPage />, { wrapper: wrapper() });
    await waitFor(() => expect(countedInput()).toBeEnabled());

    await ue.click(countedInput());
    await ue.clear(countedInput());
    await ue.type(countedInput(), "0");
    await ue.tab();

    await ue.click(closeDayButton());
    const dialog = await waitFor(() => {
      const el = confirmDialog();
      expect(el?.open).toBe(true);
      return el as HTMLDialogElement;
    });
    await ue.click(within(dialog).getByRole("button", { name: /confirm close/i }));
    await waitFor(() =>
      expect(triggerDayClose).toHaveBeenCalledWith(
        expect.objectContaining({ counted_cash: 0, backup_decision: "fresh" }),
        expect.any(String),
      ),
    );
  });

  it("a corrected amount closes the day normally after the invalid text was rejected", async () => {
    const ue = userEvent.setup();
    render(<CloseDayPage />, { wrapper: wrapper() });
    await waitFor(() => expect(countedInput()).toBeEnabled());

    await ue.click(countedInput());
    await ue.clear(countedInput());
    await ue.type(countedInput(), "12o0");
    fireEvent.keyDown(countedInput(), { key: "F9" });
    await waitFor(() => expect(countedInput()).toHaveAttribute("aria-invalid", "true"));
    expect(confirmDialog()?.open ?? false).toBe(false);

    // The cashier fixes the typo; the close then goes through with the new amount.
    await ue.click(countedInput());
    await ue.clear(countedInput());
    await ue.type(countedInput(), "2500");
    await ue.tab();

    await ue.click(closeDayButton());
    const dialog = await waitFor(() => {
      const el = confirmDialog();
      expect(el?.open).toBe(true);
      return el as HTMLDialogElement;
    });
    await ue.click(within(dialog).getByRole("button", { name: /confirm close/i }));
    await waitFor(() =>
      expect(triggerDayClose).toHaveBeenCalledWith(
        expect.objectContaining({ counted_cash: 250000, backup_decision: "fresh" }),
        expect.any(String),
      ),
    );
  });

  it("backup-skip path still works when the gate prompts", async () => {
    vi.mocked(backupGateCheck).mockResolvedValue({
      needs_prompt: true,
      age_hours: 48,
      reason: "stale",
      last_backup_unix_ms: null,
    } as never);
    const ue = userEvent.setup();
    render(<CloseDayPage />, { wrapper: wrapper() });
    await waitFor(() => expect(countedInput()).toBeEnabled());

    await ue.click(countedInput());
    await ue.clear(countedInput());
    await ue.type(countedInput(), "100");
    await ue.tab();

    await ue.click(closeDayButton());
    const dialog = await waitFor(() => {
      const el = confirmDialog();
      expect(el?.open).toBe(true);
      return el as HTMLDialogElement;
    });
    await ue.click(within(dialog).getByRole("button", { name: /skip backup & close/i }));
    await waitFor(() =>
      expect(triggerDayClose).toHaveBeenCalledWith(
        expect.objectContaining({ counted_cash: 10000, backup_decision: "skip" }),
        expect.any(String),
      ),
    );
  });
});
