// CloseDayPage: day-close backup passphrase wiring (PLAN D1).
// back_up sends the typed phrase; short phrase blocks before IPC;
// skip/fresh send no phrase and stay explicit.
import "@testing-library/jest-dom/vitest";
import { describe, it, expect, vi, beforeEach } from "vitest";
import { render, screen, waitFor, within } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { QueryClient, QueryClientProvider } from "@tanstack/react-query";
import type { Draft } from "../../src/domain/types";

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
  saveDraft,
} from "../../src/pos/api";

const staleBackup = {
  needs_prompt: true,
  age_hours: 48,
  reason: "stale",
  last_backup_unix_ms: null,
};

function wrapper() {
  const qc = new QueryClient({ defaultOptions: { queries: { retry: false, gcTime: 0 } } });
  return ({ children }: { children: React.ReactNode }) => (
    <QueryClientProvider client={qc}>{children}</QueryClientProvider>
  );
}

function countedInput() {
  return within(screen.getByTestId("counted-cash")).getByRole("textbox");
}

function confirmDialog(): HTMLDialogElement | null {
  return screen.queryByRole("dialog", { name: /confirm day close/i }) as HTMLDialogElement | null;
}

async function openConfirmWithCount(ue: ReturnType<typeof userEvent.setup>, amount: string) {
  await ue.click(countedInput());
  await ue.clear(countedInput());
  await ue.type(countedInput(), amount);
  await ue.tab();
  const closeDay = screen.getByRole("button", { name: "Close Day" });
  await waitFor(() => expect(closeDay).toBeEnabled());
  await ue.click(closeDay);
  return waitFor(() => {
    const el = confirmDialog();
    expect(el?.open).toBe(true);
    return el as HTMLDialogElement;
  });
}

beforeEach(() => {
  window.location.hash = "#/day-close/new?date=2020-01-15";
  vi.mocked(triggerDayClose).mockClear();
  vi.mocked(backupGateCheck).mockResolvedValue(staleBackup);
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
  vi.mocked(saveDraft).mockImplementation(async (formType, dataJson): Promise<Draft> => ({
    id: 1,
    user_id: 1,
    form_type: formType,
    data_json: dataJson,
    created_at: 1_579_046_400_000,
    updated_at: 1_579_046_400_000,
  }));
  vi.mocked(lastOpeningFor).mockResolvedValue(10000);
  vi.mocked(triggerDayClose).mockResolvedValue(7);
});

describe("CloseDayPage backup passphrase", () => {
  it("keeps Close Day disabled until the backup check resolves", async () => {
    let resolveGate!: (gate: typeof staleBackup) => void;
    vi.mocked(backupGateCheck).mockReturnValue(new Promise((resolve) => {
      resolveGate = resolve;
    }));
    render(<CloseDayPage />, { wrapper: wrapper() });

    // The expected cash includes both loaded sales and the opening carry-forward.
    await screen.findAllByText("₹1,100.00");
    expect(countedInput()).toBeEnabled();
    const closeDay = screen.getByRole("button", { name: "Close Day" });
    expect(closeDay).toBeDisabled();

    resolveGate(staleBackup);
    await waitFor(() => expect(closeDay).toBeEnabled());
  });

  it("back_up sends the typed phrase and never a silent skip", async () => {
    const ue = userEvent.setup();
    render(<CloseDayPage />, { wrapper: wrapper() });
    await waitFor(() => expect(countedInput()).toBeEnabled());

    const dialog = await openConfirmWithCount(ue, "100");
    await ue.type(within(dialog).getByLabelText(/recovery password/i), "correct horse battery staple");
    await ue.click(within(dialog).getByRole("button", { name: /back up & close/i }));

    await waitFor(() =>
      expect(triggerDayClose).toHaveBeenCalledWith(
        expect.objectContaining({
          backup_decision: "back_up",
          backup_passphrase: "correct horse battery staple",
        }),
        expect.any(String),
      ),
    );
  });

  it("short phrase blocks before IPC with an explicit error", async () => {
    const ue = userEvent.setup();
    render(<CloseDayPage />, { wrapper: wrapper() });
    await waitFor(() => expect(countedInput()).toBeEnabled());

    const dialog = await openConfirmWithCount(ue, "100");
    await ue.type(within(dialog).getByLabelText(/recovery password/i), "short");
    await ue.click(within(dialog).getByRole("button", { name: /back up & close/i }));

    await waitFor(() =>
      expect(within(dialog).getByRole("alert")).toHaveTextContent(/at least 12 characters/i),
    );
    expect(triggerDayClose).not.toHaveBeenCalled();
  });

  it("skip stays explicit and sends no phrase", async () => {
    const ue = userEvent.setup();
    render(<CloseDayPage />, { wrapper: wrapper() });
    await waitFor(() => expect(countedInput()).toBeEnabled());

    const dialog = await openConfirmWithCount(ue, "100");
    await ue.click(within(dialog).getByRole("button", { name: /skip backup & close/i }));

    await waitFor(() =>
      expect(triggerDayClose).toHaveBeenCalledWith(
        expect.objectContaining({ backup_decision: "skip" }),
        expect.any(String),
      ),
    );
    const sent = vi.mocked(triggerDayClose).mock.calls[0][0] as unknown as Record<string, unknown>;
    expect(sent["backup_passphrase"]).toBeUndefined();
  });
});
