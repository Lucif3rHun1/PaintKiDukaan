import { describe, it, expect, vi, beforeEach } from "vitest";
import { render, screen, waitFor, within } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { QueryClient, QueryClientProvider } from "@tanstack/react-query";
import { CloseDayPage } from "../../src/pos/dayClose/CloseDayPage";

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

import {
  backupGateCheck,
  cashSalesFor,
  lastOpeningFor,
  listDayClosePaged,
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

beforeEach(() => {
  // A past day, so the picker's other days are all selectable (maxDate is today).
  window.location.hash = "#/day-close/new?date=2020-01-15";
  vi.mocked(backupGateCheck).mockResolvedValue(null as never);
  vi.mocked(cashSalesFor).mockReset();
  vi.mocked(cashSalesFor).mockResolvedValue({
    cash_sales_paise: 0,
    cash_from_sales_paise: 0,
    khata_cash_paise: 0,
    cash_refunds_paise: 0,
    card_sales_paise: 0,
    upi_sales_paise: 0,
  } as never);
  vi.mocked(listDayClosePaged).mockResolvedValue({ rows: [], total: 0 } as never);
  vi.mocked(getDraft).mockResolvedValue(null);
  vi.mocked(saveDraft).mockResolvedValue(undefined as never);
  mockedLastOpening.mockReset();
  mockedLastOpening.mockResolvedValue(10000);
});

function openingInput() {
  return within(screen.getByTestId("opening-cash")).getByRole("textbox");
}

describe("CloseDayPage", () => {
  it("keeps a user-typed opening balance when the date changes", async () => {
    const ue = userEvent.setup();
    render(<CloseDayPage />, { wrapper: wrapper() });

    await waitFor(() => expect(openingInput()).toHaveValue("100.00"));

    await ue.clear(openingInput());
    await ue.type(openingInput(), "777");
    await ue.tab();
    await waitFor(() => expect(openingInput()).toHaveValue("777.00"));

    // A different date refetches the carry-forward; it must not overwrite the typed value.
    mockedLastOpening.mockResolvedValue(999900);
    const callsBefore = mockedLastOpening.mock.calls.length;

    const dateTrigger = document.querySelector<HTMLButtonElement>('button[aria-haspopup="dialog"]');
    expect(dateTrigger).not.toBeNull();
    await ue.click(dateTrigger as HTMLButtonElement);
    const dialog = await screen.findByRole("dialog", { name: /choose date/i });
    // Day buttons are labelled with the full date ("1 Jan 2020").
    await ue.click(within(dialog).getByRole("button", { name: /^1 / }));

    await waitFor(() => expect(mockedLastOpening).toHaveBeenCalledWith("2020-01-01"));
    expect(mockedLastOpening.mock.calls.length).toBeGreaterThan(callsBefore);
    expect(openingInput()).toHaveValue("777.00");
  });

  it("seeds the opening balance from the last close before the user types", async () => {
    render(<CloseDayPage />, { wrapper: wrapper() });
    await waitFor(() => expect(openingInput()).toHaveValue("100.00"));
    await waitFor(() => expect(screen.getByTestId("close-day")).toBeEnabled());
  });

  it("blocks the close while the day's sales failed to load (never closes on ₹0)", async () => {
    vi.mocked(cashSalesFor).mockRejectedValue(new Error("db locked"));
    render(<CloseDayPage />, { wrapper: wrapper() });

    expect(await screen.findByText(/couldn’t load the day’s sales/i)).toBeInTheDocument();
    expect(screen.getByTestId("close-day")).toBeDisabled();
    expect(screen.getByText(/sales didn’t load/i)).toBeInTheDocument();
  });

  it("blocks the close until the opening carry-forward loads or is typed (never closes on ₹0)", async () => {
    mockedLastOpening.mockRejectedValue(new Error("db locked"));
    const ue = userEvent.setup();
    render(<CloseDayPage />, { wrapper: wrapper() });

    expect(await screen.findByText(/opening cash didn’t load/i)).toBeInTheDocument();
    expect(screen.getByTestId("close-day")).toBeDisabled();
    await ue.type(openingInput(), "500");
    await ue.tab();
    await waitFor(() => expect(screen.getByTestId("close-day")).toBeEnabled());
  });

  it("Save as Draft writes this day's draft before leaving", async () => {
    const ue = userEvent.setup();
    render(<CloseDayPage />, { wrapper: wrapper() });
    await waitFor(() => expect(openingInput()).toHaveValue("100.00"));

    await ue.type(within(screen.getByTestId("counted-cash")).getByRole("textbox"), "50");
    await ue.tab();
    await ue.click(screen.getByRole("button", { name: /^day close/i }));
    await ue.click(await screen.findByRole("button", { name: "Save as Draft" }));

    await waitFor(() => expect(window.location.hash).toBe("#/day-close"));
    expect(saveDraft).toHaveBeenCalledWith("day_close:2020-01-15", expect.stringContaining('"date":"2020-01-15"'));
  });

  it("Esc closes the date picker without leaving the page", async () => {
    const ue = userEvent.setup();
    render(<CloseDayPage />, { wrapper: wrapper() });
    const trigger = document.querySelector<HTMLButtonElement>('button[aria-haspopup="dialog"]') as HTMLButtonElement;
    await ue.click(trigger);
    await screen.findByRole("dialog", { name: /choose date/i });

    await ue.keyboard("{Escape}");
    await waitFor(() => expect(trigger).toHaveAttribute("aria-expanded", "false"));
    expect(window.location.hash).toBe("#/day-close/new?date=2020-01-15");
  });
});
