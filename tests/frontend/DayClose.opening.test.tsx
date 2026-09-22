import { describe, it, expect, vi, beforeEach } from "vitest";
import { render, screen, waitFor, within } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { QueryClient, QueryClientProvider } from "@tanstack/react-query";
import DayClosePage from "../../src/pos/dayClose/DayClosePage";

vi.mock("../../src/pos/api", () => ({
  backupGateCheck: vi.fn(),
  cashSalesFor: vi.fn(),
  countActiveCashiers: vi.fn(),
  lastOpeningFor: vi.fn(),
  triggerDayClose: vi.fn(),
  listDayClose: vi.fn(),
  listDayClosePaged: vi.fn(),
  getDraft: vi.fn(),
  saveDraft: vi.fn(),
  deleteDraft: vi.fn(),
}));

// DataList does its own server paging; the list table is irrelevant here.
vi.mock("../../src/components/ui", async (importOriginal) => {
  const actual = await importOriginal<typeof import("../../src/components/ui")>();
  return { ...actual, DataList: () => null };
});

import {
  backupGateCheck,
  cashSalesFor,
  countActiveCashiers,
  lastOpeningFor,
  listDayClose,
  getDraft,
  saveDraft,
} from "../../src/pos/api";

const mockedLastOpening = vi.mocked(lastOpeningFor);

function wrapper() {
  const qc = new QueryClient({ defaultOptions: { queries: { retry: false, gcTime: 0 } } });
  return ({ children }: { children: React.ReactNode }) => (
    <QueryClientProvider client={qc}>{children}</QueryClientProvider>
  );
}

const user = { id: 1, name: "Owner", role: "owner" as const };

beforeEach(() => {
  vi.mocked(backupGateCheck).mockResolvedValue(null as never);
  vi.mocked(cashSalesFor).mockResolvedValue({
    cash_sales_paise: 0,
    card_sales_paise: 0,
    upi_sales_paise: 0,
  } as never);
  vi.mocked(countActiveCashiers).mockResolvedValue(1);
  vi.mocked(listDayClose).mockResolvedValue([]);
  vi.mocked(getDraft).mockResolvedValue(null);
  vi.mocked(saveDraft).mockResolvedValue(undefined as never);
  mockedLastOpening.mockReset();
  mockedLastOpening.mockResolvedValue(10000);
});

async function openForm(ue: ReturnType<typeof userEvent.setup>) {
  await waitFor(() => expect(screen.getByRole("button", { name: /close day/i })).toBeEnabled());
  await ue.click(screen.getByRole("button", { name: /close day/i }));
  await waitFor(() => expect(screen.getByTestId("opening-cash")).toBeInTheDocument());
}

function openingInput() {
  return within(screen.getByTestId("opening-cash")).getByRole("textbox");
}

describe("DayClosePage opening cash", () => {
  it("keeps a user-typed opening balance when the date changes", async () => {
    const ue = userEvent.setup();
    render(<DayClosePage user={user} />, { wrapper: wrapper() });
    await openForm(ue);

    await waitFor(() => expect(openingInput()).toHaveValue("100.00"));

    await ue.clear(openingInput());
    await ue.type(openingInput(), "777");
    await ue.tab();
    await waitFor(() => expect(openingInput()).toHaveValue("777.00"));

    // A different date would previously refetch and overwrite the typed value.
    mockedLastOpening.mockResolvedValue(999900);
    const callsBefore = mockedLastOpening.mock.calls.length;

    const dateTrigger = document.querySelector<HTMLButtonElement>('button[aria-haspopup="dialog"]');
    expect(dateTrigger).not.toBeNull();
    await ue.click(dateTrigger as HTMLButtonElement);
    const dialog = await screen.findByRole("dialog", { name: /choose date/i });
    const todayDay = new Date().getDate();
    const targetDay = todayDay === 1 ? "2" : "1";
    // Day buttons are labelled with the full date ("1 Sep 2026") for screen
    // readers, so anchor on the day number followed by a space.
    await ue.click(within(dialog).getByRole("button", { name: new RegExp(`^${targetDay} `) }));

    await waitFor(() =>
      expect(mockedLastOpening.mock.calls.length).toBeGreaterThan(callsBefore),
    );
    expect(openingInput()).toHaveValue("777.00");
  });

  it("still seeds the opening balance from the server before the user types", async () => {
    const ue = userEvent.setup();
    render(<DayClosePage user={user} />, { wrapper: wrapper() });
    await openForm(ue);

    await waitFor(() => expect(openingInput()).toHaveValue("100.00"));
  });
});
