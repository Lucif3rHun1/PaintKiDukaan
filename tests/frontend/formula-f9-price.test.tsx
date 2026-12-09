// F9 on the formula form must save the amount the cashier is still typing.
// MoneyInput keeps the typed text local and commits it on blur; F9 submits
// the form without blurring, so the shortcut used to save the previous price
// (0 for a new formula) while the field still showed the typed amount.
// Tab-then-save was always correct — only the shortcut path was stale.
import { beforeEach, describe, expect, it, vi } from "vitest";
import { QueryClient, QueryClientProvider } from "@tanstack/react-query";
import { fireEvent, render, screen, waitFor } from "@testing-library/react";
import userEvent from "@testing-library/user-event";

vi.mock("../../src/lib/feedback/toast", () => ({
  toast: {
    promise: (p: Promise<unknown>) => p,
    success: vi.fn(),
    error: vi.fn(),
    warning: vi.fn(),
    info: vi.fn(),
  },
}));

import { FormulaForm } from "../../src/domain/formulas/FormulaForm";

const invoke = globalThis.__tauriInvokeMock;

const SAVED_FORMULA = {
  id: 1,
  id_code: "9001",
  name: null,
  with_base: false,
  base_item_id: null,
  base_item_name: null,
  retail_price_paise: 250000,
  is_active: true,
  created_at: 0,
  created_by_user_id: null,
  sales_count: 0,
  last_sold_at: null,
};

/** The formula as it was stored when the bug was seen: price 0.00. */
const STORED_FORMULA = { ...SAVED_FORMULA, retail_price_paise: 0 };

function renderForm() {
  return render(<FormulaForm onSaved={vi.fn()} onCancel={vi.fn()} />, { wrapper: QueryWrapper });
}

/** The edit dialog: Shade ID is read-only, so only the price can be wrong. */
function renderEditForm() {
  return render(
    <FormulaForm initial={STORED_FORMULA} onSaved={vi.fn()} onCancel={vi.fn()} />, { wrapper: QueryWrapper },
  );
}

function QueryWrapper({ children }: { children: React.ReactNode }) {
  const queryClient = new QueryClient({ defaultOptions: { queries: { retry: false } } });
  return <QueryClientProvider client={queryClient}>{children}</QueryClientProvider>;
}

function createCall(): [string, Record<string, unknown>] | undefined {
  return invoke.mock.calls.find(([cmd]) => cmd === "cmd_create_formula") as
    | [string, Record<string, unknown>]
    | undefined;
}

function updateCall(): [string, Record<string, unknown>] | undefined {
  return invoke.mock.calls.find(([cmd]) => cmd === "cmd_update_formula") as
    | [string, Record<string, unknown>]
    | undefined;
}

/** Shade ID is required on a new formula, so every test fills it first. */
async function fillShadeId(user: ReturnType<typeof userEvent.setup>) {
  await user.type(screen.getByLabelText(/Shade ID/), "9001");
}

/** Type a price the way a cashier does: clear the field, then type the amount. */
async function typePrice(
  user: ReturnType<typeof userEvent.setup>,
  text: string,
): Promise<HTMLElement> {
  const price = screen.getByLabelText(/Retail price/);
  await user.click(price);
  await user.clear(price);
  if (text) await user.type(price, text);
  return price;
}

describe("formula F9 price commit", () => {
  beforeEach(() => {
    invoke.mockReset();
    invoke.mockImplementation(async (cmd: string) =>
      cmd === "cmd_create_formula" || cmd === "cmd_update_formula" ? SAVED_FORMULA : null,
    );
  });

  it("saves the price still being typed when F9 is pressed in the price field", async () => {
    const user = userEvent.setup();
    renderForm();
    await fillShadeId(user);
    const price = await typePrice(user, "2500");

    fireEvent.keyDown(price, { key: "F9" });

    await waitFor(() => expect(createCall()).toBeTruthy());
    expect(createCall()?.[1]).toMatchObject({ payload: { retail_price_paise: 250000 } });
  });

  it("saves the edited price from the edit dialog when F9 is pressed in the price field", async () => {
    const user = userEvent.setup();
    renderEditForm();
    const price = await typePrice(user, "2500");

    fireEvent.keyDown(price, { key: "F9" });

    await waitFor(() => expect(updateCall()).toBeTruthy());
    expect(updateCall()?.[1]).toMatchObject({ payload: { retail_price_paise: 250000 } });
  });

  it("saves the same price after Tab commits the field", async () => {
    const user = userEvent.setup();
    renderForm();
    await fillShadeId(user);
    await typePrice(user, "2500");
    await user.tab();

    fireEvent.keyDown(document.activeElement ?? window, { key: "F9" });

    await waitFor(() => expect(createCall()).toBeTruthy());
    expect(createCall()?.[1]).toMatchObject({ payload: { retail_price_paise: 250000 } });
  });

  it("does not save while the price field holds text the money input rejected", async () => {
    const user = userEvent.setup();
    renderForm();
    await fillShadeId(user);
    const price = await typePrice(user, "12o0");

    fireEvent.keyDown(price, { key: "F9" });

    await waitFor(() => expect(screen.getByText("Enter a valid amount")).toBeInTheDocument());
    expect(createCall()).toBeFalsy();
  });
});
