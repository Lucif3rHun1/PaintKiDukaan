import { QueryClient, QueryClientProvider } from "@tanstack/react-query";
import { fireEvent, render, screen, waitFor, within } from "@testing-library/react";
import { expect, it, vi } from "vitest";
import { recordCustomerPayment } from "../../src/domain/customers/api";
import { PaymentForm } from "../../src/domain/customers/PaymentForm";
import { createSalesReturn, editSale } from "../../src/domain/ipc";
import { adjustStock } from "../../src/domain/items/api";
import { recordVendorPayment } from "../../src/domain/vendors/api";
import { useSecurity } from "../../src/lib/security/state";
import {
  completeInward, convertHeldToFinal, convertQuotation, convertToFbill, createSale,
  deleteHeldBill, parkSale, reopenDay, reverseInwardPayment, triggerDayClose,
  updateInwardHeader, voidInward,
} from "../../src/pos/api";

const date = "2026-05-10";
const payment = { mode: "cash", amount: 200 };
const tender = { paid_amount: 200, payment_modes: [payment], acknowledge_flag: false };
const lines = [{ kind: "item" as const, item_id: 3, formula_id: null, qty: 2, unit_type: "pc", price: 100, line_discount: 0 }];
const sale = { kind: "final" as const, customer_id: 1, bill_discount: 0, lines, ...tender };
const held = { ...sale, kind: "held" as const, paid_amount: 0, payment_modes: [] };
const resume = { held_id: 8, sale };
const quotation = { quotation_id: 9, ...tender };
const edit = { sale_id: 10, lines, bill_discount: 0 };
const refund = { sale_id: 11, owner_pin: "", payment_modes: [payment], lines: [{ sale_item_id: 12, qty: 2, refund_paise: 100 }] };
const customer = { ...payment, date, customer_id: 1, sale_id: 11, note: null, reference: null };
const vendor = { ...payment, date, vendor_id: 2 };
const adjustment = { itemId: 3, qty: -2, locationId: 4, notes: "Count" };
const costing = { purchase_id: 7, lines: [{ line_id: 8, entered_qty: 1, cost: null }] };
const patch = { bill_number: "A-14" };
const close = { date, opening_cash: 100, cash_in: 0, cash_out: 0, counted_cash: 100, backup_decision: "fresh" as const };

const writes: [string, (id: string) => Promise<unknown>, object][] = [
  ["cmd_create_sale", id => createSale(sale, id), { sale }],
  ["cmd_create_sale_return", id => createSalesReturn(refund, id), { payload: refund }],
  ["cmd_park_sale", id => parkSale(held, id), { sale: held }],
  ["cmd_edit_sale", id => editSale(edit, id), { payload: edit }],
  ["cmd_convert_held_to_final", id => convertHeldToFinal(resume, id), { req: resume }],
  ["cmd_convert_quotation", id => convertQuotation(quotation, id), { req: quotation }],
  ["cmd_convert_to_fbill", id => convertToFbill(11, id), { source_id: 11 }],
  ["cmd_delete_held_bill", id => deleteHeldBill(8, id), { id: 8 }],
  ["record_customer_payment", id => recordCustomerPayment(customer, id), { args: customer }],
  ["record_vendor_payment", id => recordVendorPayment(vendor, id), { payload: vendor }],
  ["cmd_reverse_vendor_payment", id => reverseInwardPayment(6, "Duplicate", id), { payment_id: 6, reason: "Duplicate" }],
  ["cmd_adjust_stock", id => adjustStock(adjustment, id), { req: { item_id: 3, qty: -2, location_id: 4, notes: "Count" } }],
  ["cmd_complete_inward", id => completeInward(costing, id), { req: costing }],
  ["cmd_update_inward_header", id => updateInwardHeader(7, patch, id), { id: 7, patch }],
  ["cmd_void_inward", id => voidInward(7, "Duplicate", id), { id: 7, reason: "Duplicate" }],
  ["cmd_trigger_day_close", id => triggerDayClose(close, id), { req: close }],
  ["cmd_admin_reopen_day", id => reopenDay(5, "Recount", id), { id: 5, reason: "Recount" }],
];

it.each(writes)("%s forwards the caller's UUID alongside the original command arguments", async (command, submit, args) => {
  const invoke = globalThis.__tauriInvokeMock.mockResolvedValue(1);
  const requestId = crypto.randomUUID();
  const expected = structuredClone(args);
  await submit(requestId);
  expect(invoke).toHaveBeenCalledExactlyOnceWith(command, {
    ...expected, request_id: requestId, _cid: expect.any(String),
  }, undefined);
});

function mountPayment() {
  useSecurity.getState().setSession({ user: { id: 1, name: "Owner", role: "owner" }, locked: false, pinRole: "real" });
  const saved = vi.fn();
  const { unmount } = render(
    <QueryClientProvider client={new QueryClient({ defaultOptions: { queries: { retry: false, gcTime: 0 } } })}>
      <PaymentForm customer={{ id: 5, name: "Lee" }} defaultAmount={10000} onSaved={saved} onCancel={vi.fn()} />
    </QueryClientProvider>,
  );
  const submit = screen.getByRole("button", { name: /Record payment/i });
  return { saved, submit, form: submit.closest("form")!, unmount };
}

it("blocks overlapping payments, retries a lost reply with the same UUID and gives the next identical payment a new UUID", async () => {
  let rejectFirst!: (reason: Error) => void;
  const pending = new Promise<never>((_, reject) => { rejectFirst = reject; });
  const record = vi.fn().mockReturnValueOnce(pending).mockResolvedValue({ outstanding: 50000 });
  let outstandingId: string | undefined;
  globalThis.__tauriInvokeMock.mockImplementation(async (cmd, args) => {
    if (cmd === "customer_outstanding") return { outstanding: 70000 };
    if (cmd === "cmd_write_intent") {
      if (args.action === "ack" && args.request_id === outstandingId) {
        outstandingId = undefined;
        return { request_id: args.request_id, status: "committed" };
      }
      if (outstandingId) return { request_id: outstandingId, status: "unconfirmed" };
      outstandingId = crypto.randomUUID();
      return { request_id: outstandingId, status: "new" };
    }
    if (cmd === "record_customer_payment") return record(args);
    return null;
  });
  const { saved, submit, form } = mountPayment();
  fireEvent.submit(form);
  await waitFor(() => expect(record).toHaveBeenCalledTimes(1));
  expect(submit).toBeDisabled();
  fireEvent.submit(form);
  expect(record).toHaveBeenCalledTimes(1);

  rejectFirst(new Error("Payment reply lost"));
  expect(await screen.findByText("Payment reply lost")).toBeInTheDocument();
  expect(saved).not.toHaveBeenCalled();
  fireEvent.submit(form);
  await waitFor(() => expect(saved).toHaveBeenCalledTimes(1));
  fireEvent.submit(form);
  await waitFor(() => expect(saved).toHaveBeenCalledTimes(2));
  expect(record).toHaveBeenCalledTimes(3);
  const [first, retry, next] = record.mock.calls.map(([args]) => args);
  const uuid = /^[0-9a-f]{8}-[0-9a-f]{4}-4[0-9a-f]{3}-[89ab][0-9a-f]{3}-[0-9a-f]{12}$/i;
  expect(first.args).toMatchObject({ customer_id: 5, amount: 10000 });
  expect(retry.args).toEqual(first.args);
  expect(next.args).toEqual(first.args);
  expect(first.request_id).toMatch(uuid);
  expect(retry.request_id).toBe(first.request_id);
  expect(next.request_id).toMatch(uuid);
  expect(next.request_id).not.toBe(first.request_id);
});

it.each(["committed", "unconfirmed"] as const)("reviews a payment marked %s after remount before sending anything else", async (status) => {
  const requestId = crypto.randomUUID();
  const nextId = crypto.randomUUID();
  const record = vi.fn().mockRejectedValueOnce(new Error("Payment reply lost")).mockResolvedValue({ outstanding: 50000 });
  const ack = vi.fn(async ({ request_id }) => ({ request_id, status: "committed" }));
  const claim = vi.fn()
    .mockResolvedValueOnce({ request_id: requestId, status: "new" })
    .mockImplementation(async () => ack.mock.calls.length
      ? { request_id: nextId, status: "new" }
      : { request_id: requestId, status });
  globalThis.__tauriInvokeMock.mockImplementation(async (cmd, args) => {
    if (cmd === "customer_outstanding") return { outstanding: 70000 };
    if (cmd === "cmd_write_intent" && args?.action === "claim") return claim(args);
    if (cmd === "cmd_write_intent" && args?.action === "ack") return ack(args);
    if (cmd === "record_customer_payment") return record(args);
    return null;
  });
  const first = mountPayment();
  fireEvent.click(first.submit);
  expect(await screen.findByText("Payment reply lost")).toBeInTheDocument();
  expect(record).toHaveBeenCalledTimes(1);
  expect(ack).not.toHaveBeenCalled();
  first.unmount();

  const reopened = mountPayment();
  const action = status === "committed" ? "Acknowledge" : "Retry";
  fireEvent.click(reopened.submit);
  fireEvent.submit(reopened.form);
  const dialog = within(await screen.findByRole("dialog"));
  expect(dialog.getByRole("button", { name: action })).toBeEnabled();
  fireEvent.click(dialog.getByRole("button", { name: "Cancel" }));
  await waitFor(() => expect(reopened.submit).toBeEnabled());
  const target = { command: "record_customer_payment", target_id: 5 };
  expect(claim).toHaveBeenCalledTimes(2);
  for (const [args] of claim.mock.calls) {
    expect(args).toEqual({ ...target, action: "claim", _cid: expect.any(String) });
  }
  expect(record).toHaveBeenCalledExactlyOnceWith(expect.objectContaining({ request_id: requestId }));
  expect(ack).not.toHaveBeenCalled();
  expect(reopened.saved).not.toHaveBeenCalled();

  fireEvent.click(reopened.submit);
  const review = await screen.findByRole("button", { name: action });
  expect(record).toHaveBeenCalledTimes(1);
  expect(ack).not.toHaveBeenCalled();
  expect(reopened.saved).not.toHaveBeenCalled();
  fireEvent.click(review);
  if (status === "committed") {
    await waitFor(() => expect(ack).toHaveBeenCalledExactlyOnceWith({
      ...target, action: "ack", request_id: requestId, _cid: expect.any(String),
    }));
    expect(record).toHaveBeenCalledTimes(1);
    await waitFor(() => expect(reopened.submit).toBeEnabled());
    fireEvent.click(reopened.submit);
  }
  await waitFor(() => expect(reopened.saved).toHaveBeenCalledTimes(1));
  expect(record).toHaveBeenCalledTimes(2);
  const [previous, next] = record.mock.calls.map(([args]) => args);
  expect(next.args).toEqual(previous.args);
  expect(next.request_id).toBe(status === "committed" ? nextId : requestId);
  expect(ack).toHaveBeenCalledTimes(status === "committed" ? 2 : 1);
  expect(ack).toHaveBeenLastCalledWith({
    ...target, action: "ack", request_id: next.request_id, _cid: expect.any(String),
  });
});
