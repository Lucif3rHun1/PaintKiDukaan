import { StrictMode } from "react";
import { QueryClientProvider } from "@tanstack/react-query";
import { act, fireEvent, render, screen, waitFor } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import App from "../../src/App";
import type { Unit } from "../../src/domain/units/api";
import { toast } from "../../src/lib/feedback/toast";
import { queryClient } from "../../src/lib/query/queryClient";
import { requestAppLock } from "../../src/lib/security/appLock";
import { LOCKED_SESSION, useSecurity } from "../../src/lib/security/state";
import { ThemeProvider } from "../../src/lib/theme";
import type { AuthSessionResponse, PinRole } from "../../src/lib/types";
import type { CashSalesSummary, HeldBillDetail, Sale } from "../../src/pos/types";
import type { SaleWireLine } from "../../src/pos/sales/rates";

const listeners = vi.hoisted(() => new Map<string, (event: { payload: unknown }) => void>());

vi.mock("@tauri-apps/api/event", () => ({
  emit: vi.fn(),
  listen: async (event: string, callback: (event: { payload: unknown }) => void) => {
    listeners.set(event, callback);
    return () => { if (listeners.get(event) === callback) listeners.delete(event); };
  },
}));

type UnlockReply = AuthSessionResponse & { resume_from_generation?: string };
const source = "9007199254740993";
const next = "9007199254740994";
const owner = { id: 1, name: "Owner", role: "owner" } as const;
const staff = { id: 2, name: "Private staff name", role: "cashier" } as const;
const calls = (cmd: string) => __tauriInvokeMock.mock.calls.filter(([name]) => name === cmd);
const piece: Unit = {
  id: 1, code: "pc", label: "Piece", dimension: "count", dimension_class: "count",
  base_code: "pc", factor_to_base: 1, quantity_precision: 0, is_sellable: true,
  is_purchase_packaging: false, is_preset: true, is_active: true, created_at: 0, updated_at: 0,
};
const units: Unit[] = [
  piece,
  { ...piece, id: 2, code: "m", label: "Metre", dimension: "length", dimension_class: "length", base_code: "m", quantity_precision: 3 },
  { ...piece, id: 3, code: "kg", label: "Kilogram", dimension: "mass", dimension_class: "mass", base_code: "kg", quantity_precision: 3 },
];
const sale: Sale = {
  id: 7, no: "INV-0007", date: "2026-01-15", status: "final", customer_id: null, customer_name: null,
  subtotal: 50000, bill_discount: 0, total: 50000, paid_amount: 50000, effective_paid: 50000,
  payment_modes: [{ mode: "cash", amount: 50000 }], validity_days: null, converted_from_id: null,
  user_id: 1, created_at: 0,
  items: [{
    id: 11, kind: "item", item_id: 101, formula_id: null, display_name: "Tractor Emulsion", sku_code: null,
    qty: 2, price: 25000, unit_type: "pcs", line_discount: 0, shade_note: null, line_order: 0, returned_qty: 0,
  }],
};

function wire({
  user = owner as typeof owner | typeof staff, proof = source as string | null,
  pinRole = "real" as PinRole, responses = {} as Record<string, unknown>,
} = {}) {
  const unlock = vi.fn(async (): Promise<UnlockReply> => ({
    user, locked: false, pin_role: pinRole, generation: next,
    ...(proof !== null ? { resume_from_generation: proof } : {}),
  }));
  const create = vi.fn(async () => 88);
  __tauriInvokeMock.mockImplementation(async (command, args) => {
    if (Object.hasOwn(responses, command)) return responses[command];
    switch (command) {
      case "get_lockout_status": return { locked_until: null, server_now: Date.now() };
      case "cmd_usb_gate_status": return { state: "unsupported", revision: "unsupported", fault: null, incident_review_required: false, pending: [] };
      case "app_bootstrap": return { kind: "unlocked", user_id: user.id, user: user.name, role: user.role, generation: source, pin_role: pinRole };
      case "lock": return { source_generation: source };
      case "unlock": return unlock();
      case "cmd_create_sale": return create();
      case "cmd_preview_cart_total": {
        const lines = (args?.lines as SaleWireLine[]).map((line) => {
          const rate = line.rate_milli_paise ?? 25_000_000;
          const gross = Math.round(line.qty * rate / 1000);
          return {
            entered_qty: line.qty, entered_unit_id: piece.id, entered_unit_code: piece.code, entered_unit_label: piece.label,
            basis_qty: line.qty, basis_unit_id: piece.id, basis_unit_code: piece.code, basis_unit_label: piece.label,
            piece_qty: line.qty, measure: null, measure_unit_label: null, rate_milli_paise: rate,
            rate_basis: line.rate_basis ?? "per_basis", rate_source: line.explicit_rate ? "custom" : "variation",
            gross_paise: gross, line_discount_paise: 0, bill_discount_paise: 0, net_paise: gross,
            line_value_paise: gross, line_subtotal_paise: gross, unknown_cost: false,
          };
        });
        const total = lines.reduce((sum, line) => sum + line.net_paise, 0);
        return { lines, cart_subtotal_paise: total, cart_total_paise: total, bill_discount_paise: 0 };
      }
      case "cmd_resolve_sale_line_rate": return {
        has_catalogue_rate: true, catalogue_rate_milli: 25_000_000, rate_milli_paise: 25_000_000,
        rate_basis: "per_basis", rate_source: "variation", reference_sale_item_id: null,
        basis_unit_id: piece.id, basis_unit_code: piece.code, basis_unit_label: piece.label, measure: null,
      };
      case "list_vendors":
      case "list_brands":
      case "list_categories":
      case "list_locations": return [];
      case "list_units": return units;
      case "cmd_update_check": return { kind: "upToDate" };
      case "plugin:app|version": return "0.5.2";
      default: return null;
    }
  });
  return { unlock, create };
}

function nativeAck(payload: unknown) {
  listeners.get("app://session-locked")!({ payload });
}

function open() {
  render(
    <StrictMode>
      <QueryClientProvider client={queryClient}><ThemeProvider><App /></ThemeProvider></QueryClientProvider>
    </StrictMode>,
  );
}

async function makeBill(user: ReturnType<typeof userEvent.setup>) {
  await act(async () => { await import("../../src/pos/sales/SalesPage"); });
  await user.click(await screen.findByRole("tab", { name: "FBill" }));
  await user.click(screen.getByRole("button", { name: "Custom line" }));
  await user.type(screen.getByRole("textbox", { name: "Line 1 name" }), "Private tint");
  return screen.getByRole("textbox", { name: "Rate for line 1" });
}

async function lock() {
  await act(async () => requestAppLock());
  expect(screen.queryByRole("tab", { name: "FBill" })).not.toBeInTheDocument();
  expect(screen.queryByDisplayValue("Private tint")).not.toBeInTheDocument();
}

async function enterOwner(user: ReturnType<typeof userEvent.setup>) {
  await user.type(screen.getByLabelText("Six digit PIN"), "123456{Enter}");
}

beforeEach(() => {
  window.history.replaceState(null, "", "#/sales/new");
  useSecurity.getState().reset();
});
afterEach(() => {
  queryClient.clear();
  vi.useRealTimers();
});

describe("renderer idle checkpoint", () => {
  it("keeps raw uncommitted money through wrong PIN and restores only after the same proof", async () => {
    const { unlock, create } = wire();
    unlock.mockRejectedValueOnce({ code: "wrong_pin", message: "Incorrect PIN", user_message: "Incorrect PIN" });
    const user = userEvent.setup();
    open();
    const rate = await makeBill(user);
    await user.click(rate);
    await user.clear(rate);
    await user.type(rate, "12.3");
    const before = calls("cmd_save_draft").length;
    await lock();
    await enterOwner(user);
    expect(await screen.findByText("Incorrect PIN")).toBeInTheDocument();
    expect(screen.queryByDisplayValue("12.3")).not.toBeInTheDocument();
    await enterOwner(user);
    expect(await screen.findByDisplayValue("Private tint")).toBeInTheDocument();
    const raw = screen.getByDisplayValue("12.3");
    expect(raw).toHaveAttribute("data-money-pending");
    expect(screen.queryByDisplayValue("12.30")).not.toBeInTheDocument();
    expect(create).not.toHaveBeenCalled();
    expect(calls("cmd_save_draft")).toHaveLength(before);
    expect(calls("cmd_delete_draft")).toHaveLength(0);
  });

  it.each(["9007199254740992", null])("discards edits on nonmatching unlock proof %s", async (proof) => {
    wire({ proof });
    const user = userEvent.setup();
    open();
    await makeBill(user);
    await lock();
    await enterOwner(user);
    expect(await screen.findByRole("heading", { name: "New Bill" })).toBeInTheDocument();
    expect(screen.queryByDisplayValue("Private tint")).not.toBeInTheDocument();
  });

  it.each([
    { user: { ...owner, id: 2 }, pin_role: "real" },
    { user: owner, pin_role: "decoy" },
  ] as const)("discards edits on a different principal or PIN mode even with the same proof", async ({ user: principal, pin_role }) => {
    const { unlock } = wire();
    unlock.mockResolvedValueOnce({ user: principal, locked: false, pin_role, generation: next, resume_from_generation: source });
    const user = userEvent.setup();
    open();
    await makeBill(user);
    await lock();
    await enterOwner(user);
    expect(await screen.findByRole("heading", { name: "New Bill" })).toBeInTheDocument();
    expect(screen.queryByDisplayValue("Private tint")).not.toBeInTheDocument();
  });

  it.each([owner, staff])("rejects an early native teardown for $role and accepts only the later session", async (principal) => {
    const tornDown = "9007199254740995";
    const later = "9007199254740996";
    const { unlock } = wire({ user: principal });
    let resolve!: (reply: UnlockReply) => void;
    unlock.mockReturnValueOnce(new Promise<UnlockReply>((ok) => { resolve = ok; }));
    unlock.mockResolvedValueOnce({
      user: principal, locked: false, pin_role: "real", generation: later, resume_from_generation: source,
    });
    const user = userEvent.setup();
    const enter = async () => {
      if (principal.role === "owner") await enterOwner(user);
      else {
        await user.type(screen.getByLabelText("Shop PIN"), "123456");
        await user.type(screen.getByLabelText("Staff PIN"), "654321{Enter}");
      }
    };
    open();
    await makeBill(user);
    await lock();

    await enter();
    await waitFor(() => expect(unlock).toHaveBeenCalledOnce());
    const publications: string[] = [];
    const unsubscribe = useSecurity.subscribe(({ session, phase }) => {
      if (phase === "unlocked" && session.generation) publications.push(session.generation);
    });
    try {
      await act(async () => {
        nativeAck({ source_generation: tornDown });
        nativeAck({ source_generation: tornDown });
        nativeAck({ source_generation: source });
        toast.error("Protected shop toast while locked");
        resolve({ user: principal, locked: false, pin_role: "real", generation: tornDown, resume_from_generation: source });
      });
      expect(publications).toEqual([]);
    } finally {
      unsubscribe();
    }
    expect(await screen.findByText("The app locked during sign-in. Enter your PIN again.")).toBeInTheDocument();
    expect(useSecurity.getState().session).toEqual(LOCKED_SESSION);
    if (principal.role === "owner") expect(screen.getByLabelText("Six digit PIN")).toHaveValue("");
    else {
      expect(screen.getByLabelText("Shop PIN")).toHaveValue("");
      expect(screen.getByLabelText("Staff PIN")).toHaveValue("");
      expect(screen.queryByText(staff.name)).not.toBeInTheDocument();
    }
    expect(screen.queryByRole("tab", { name: "FBill" })).not.toBeInTheDocument();
    expect(screen.queryByDisplayValue("Private tint")).not.toBeInTheDocument();
    expect(screen.queryByText(/protected shop toast/i)).not.toBeInTheDocument();

    await act(async () => {
      for (const malformed of [null, [], {}, { source_generation: "0" }, { source_generation: 9007199254740996 },
        { source_generation: `0${later}` }, { source_generation: `${later}\n` }, { source_generation: "18446744073709551616" }]) {
        nativeAck(malformed);
      }
    });
    await enter();
    expect(await screen.findByRole("heading", { name: "New Bill" })).toBeInTheDocument();
    expect(useSecurity.getState().session.generation).toBe(later);
    await act(async () => nativeAck({ source_generation: tornDown }));
    expect(screen.getByRole("heading", { name: "New Bill" })).toBeInTheDocument();
    expect(screen.queryByDisplayValue("Private tint")).not.toBeInTheDocument();
    expect(screen.queryByText(/protected shop toast/i)).not.toBeInTheDocument();
  });

  it("rejects native teardown for bootstrap generation 3 and admits a later generation 4", async () => {
    const boot = { kind: "unlocked", user: owner.name, user_id: owner.id, role: owner.role, pin_role: "real", generation: "3" };
    let resolve!: (reply: typeof boot) => void;
    const { unlock } = wire({ responses: { app_bootstrap: new Promise<typeof boot>((ok) => { resolve = ok; }) } });
    unlock.mockResolvedValueOnce({ user: owner, locked: false, pin_role: "real", generation: "4" });
    const user = userEvent.setup();
    open();
    await act(async () => {
      nativeAck({ source_generation: "3" });
      resolve(boot);
    });
    expect(screen.getByRole("button", { name: "Unlock" })).toBeVisible();
    expect(screen.queryByRole("heading", { name: "New Bill" })).not.toBeInTheDocument();
    await enterOwner(user);
    expect(await screen.findByRole("heading", { name: "New Bill" })).toBeVisible();
    expect(useSecurity.getState().session.generation).toBe("4");
  });

  it("does not let an older rejected auth request clear a newer session", async () => {
    const { unlock } = wire();
    let reject!: (error: unknown) => void;
    unlock.mockReturnValueOnce(new Promise<UnlockReply>((_, fail) => { reject = fail; }));
    const user = userEvent.setup();
    open();
    await makeBill(user);
    await lock();
    await enterOwner(user);
    await waitFor(() => expect(unlock).toHaveBeenCalledOnce());
    await act(async () => {
      useSecurity.getState().acceptUnlock({ user: owner, locked: false, pin_role: "real", generation: next }, source);
      reject(new Error("Old auth failure"));
    });
    expect(await screen.findByDisplayValue("Private tint")).toBeVisible();
    expect(screen.queryByText("Old auth failure")).not.toBeInTheDocument();
    expect(useSecurity.getState().session.generation).toBe(next);
  });

  it("does not treat a locked generation-zero reply as a sign-in", async () => {
    const { unlock } = wire();
    unlock.mockResolvedValueOnce({ user: null, locked: true, pin_role: null, generation: "0" });
    const user = userEvent.setup();
    open();
    await makeBill(user);
    await lock();
    await enterOwner(user);
    expect(await screen.findByText("Could not verify the unlocked session. Quit and reopen the app.")).toBeVisible();
    expect(screen.queryByDisplayValue("Private tint")).not.toBeInTheDocument();
    expect(useSecurity.getState().session).toEqual(LOCKED_SESSION);
  });

  it("resumes the linked return with its edited quantity and reason", async () => {
    wire({ responses: { cmd_get_sale: sale } });
    window.history.replaceState(null, "", "#/sales/return/new?preLink=7");
    const user = userEvent.setup();
    open();
    const qty = await screen.findByLabelText("Return qty for Tractor Emulsion");
    await user.clear(qty);
    await user.type(qty, "1");
    await user.type(screen.getByRole("textbox", { name: "Reason (optional)" }), "Damaged tin");
    await lock();
    expect(screen.queryByDisplayValue("Damaged tin")).not.toBeInTheDocument();
    await enterOwner(user);
    expect(await screen.findByRole("link", { name: sale.no })).toBeVisible();
    expect(await screen.findByDisplayValue("Damaged tin")).toBeVisible();
    expect(screen.getByLabelText("Return qty for Tractor Emulsion")).toHaveDisplayValue("1");
    expect(calls("cmd_create_sale_return")).toHaveLength(0);
  });

  it("resumes the day close note without submitting the close", async () => {
    const cash: CashSalesSummary = {
      date: "2026-01-15", cash_sales_paise: 0, cash_from_sales_paise: 0, khata_cash_paise: 0,
      cash_refunds_paise: 0, card_sales_paise: 0, upi_sales_paise: 0, non_cash_sales_paise: 0, total_sales_paise: 0,
    };
    wire({ responses: {
      cmd_cash_sales_for: cash, cmd_last_opening_for: 0, cmd_list_day_close_paged: { rows: [], total: 0 },
      cmd_backup_gate_check: { needs_prompt: false, age_hours: null, reason: "", last_backup_unix_ms: null },
    } });
    window.history.replaceState(null, "", "#/day-close/new?date=2026-01-15");
    const user = userEvent.setup();
    open();
    await user.type(await screen.findByPlaceholderText("Any remarks about this close"), "Counted twice");
    await lock();
    expect(screen.queryByDisplayValue("Counted twice")).not.toBeInTheDocument();
    await enterOwner(user);
    expect(await screen.findByDisplayValue("Counted twice")).toBeVisible();
    expect(calls("cmd_trigger_day_close")).toHaveLength(0);
  });

  it.each([
    { hash: "#/sales/held/7", title: "Resume held bill", write: "cmd_convert_held_to_final" },
    { hash: "#/sales/edit/7", title: "Edit FBill", write: "cmd_edit_sale" },
  ])("restores raw money on $title without saving the bill", async ({ hash, title, write }) => {
    const held: HeldBillDetail = {
      id: sale.id, no: sale.no, customer_id: null, customer_name: null, created_at: sale.created_at,
      total: sale.total, payment_modes_json: "[]", bill_discount: 0, validity_days: null, lines: sale.items,
    };
    wire({ responses: {
      cmd_get_held_bill: held, cmd_get_sale: { ...sale, status: "fbill" },
      get_item: { id: 101, current_qty: 25, min_stock: 1, is_active: true },
    } });
    window.history.replaceState(null, "", hash);
    const user = userEvent.setup();
    open();
    const rate = await screen.findByRole("textbox", { name: "Rate for line 1" });
    await user.clear(rate);
    await user.type(rate, "12.3");
    await lock();
    expect(screen.queryByDisplayValue("12.3")).not.toBeInTheDocument();
    await enterOwner(user);
    expect(await screen.findByRole("heading", { name: title })).toBeVisible();
    expect(await screen.findByDisplayValue("12.3")).toHaveAttribute("data-money-pending");
    expect(calls(write)).toHaveLength(0);
    expect(calls("cmd_save_draft")).toHaveLength(0);
  });

  it.each(["success", "failure"])("never replays an interrupted sale or runs its stale %s continuation", async (outcome) => {
    const { create } = wire();
    let resolve!: (id: number) => void;
    let reject!: (error: Error) => void;
    create.mockReturnValueOnce(new Promise<number>((ok, fail) => { resolve = ok; reject = fail; }));
    const user = userEvent.setup();
    open();
    const rate = await makeBill(user);
    await user.click(rate);
    await user.clear(rate);
    await user.type(rate, "25");
    await user.tab();
    await user.click(screen.getByRole("button", { name: "Cash" }));
    const save = screen.getByRole("button", { name: "Save & print" });
    await waitFor(() => expect(save).toBeEnabled());
    expect(calls("cmd_preview_cart_total").at(-1)?.[1]).toMatchObject({
      lines: [expect.objectContaining({ explicit_rate: true, rate_milli_paise: 2_500_000 })],
    });
    await user.click(save);
    await waitFor(() => expect(create).toHaveBeenCalledOnce());
    await lock();
    await enterOwner(user);
    expect(await screen.findByText("Check whether the last submission saved")).toBeInTheDocument();
    await act(async () => {
      if (outcome === "success") resolve(88);
      else reject(new Error("Old submit failed"));
    });
    expect(screen.getByRole("button", { name: "Save & print" })).toBeDisabled();
    fireEvent.keyDown(document.body, { key: "F9" });
    expect(create).toHaveBeenCalledOnce();
    expect(calls("cmd_get_sale")).toHaveLength(0);
    expect(calls("cmd_print_receipt_dev")).toHaveLength(0);
    expect(screen.queryByText("Old submit failed")).not.toBeInTheDocument();
    expect(window.location.hash).toBe("#/sales/new");
  });

  it("uses two credentials to resume staff and restores an inward header before lines exist", async () => {
    wire({ user: staff, responses: { list_item_groups: [], cmd_list_inward_vendors: [] } });
    window.history.replaceState(null, "", "#/inward/new");
    const user = userEvent.setup();
    open();
    const billNumber = await screen.findByLabelText("Vendor bill no");
    await user.type(billNumber, "PRIVATE-BILL");
    await lock();
    expect(screen.queryByText(staff.name)).not.toBeInTheDocument();
    expect(screen.queryByDisplayValue("PRIVATE-BILL")).not.toBeInTheDocument();
    expect(screen.getByRole("button", { name: "Unlock as owner instead" })).toBeEnabled();
    await user.type(screen.getByLabelText("Shop PIN"), "123456");
    expect(screen.getByRole("button", { name: "Unlock" })).toBeDisabled();
    await user.type(screen.getByLabelText("Staff PIN"), "654321{Enter}");
    expect(await screen.findByDisplayValue("PRIVATE-BILL")).toBeInTheDocument();
    expect(calls("unlock")[0][1]).toMatchObject({ pin: "123456", staff_pin: "654321" });
    expect(calls("login_user")).toHaveLength(0);
    expect(useSecurity.getState().session.user).toEqual(staff);
  });
});
