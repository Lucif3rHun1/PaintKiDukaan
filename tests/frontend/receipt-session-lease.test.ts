import { act, renderHook } from "@testing-library/react";
import { beforeEach, expect, it } from "vitest";
import type { Sale, SaleReturn } from "../../src/domain/types";
import { useToasts } from "../../src/lib/feedback/toast";
import { useSecurity } from "../../src/lib/security/state";
import {
  safeDownloadSalePdfById,
  safePrintReturnById,
  safePrintSaleById,
  safeShareSalePdfById,
} from "../../src/pos/sales/printOrDownload";

const sale: Sale = {
  id: 1, no: "INV-1", customer_id: 4, customer_name: "Customer", date: "2026-11-07", status: "final",
  subtotal: 1000, bill_discount: 0, total: 1000, paid_amount: 1000, effective_paid: 1000,
  payment_modes: [], validity_days: null, converted_from_id: null, user_id: 1, created_at: 1, items: [],
};
const ret: SaleReturn = {
  id: 2, no: "RET-2", sale_id: sale.id, date: sale.date, reason: null, refund_total: 1000,
  payment_modes: [], lines: [], created_at: 2, created_by: 1, created_by_name: null,
  sale_no: sale.no, sale_date: sale.date, customer_id: sale.customer_id, customer_name: sale.customer_name,
  customer_phone: null,
};

function unlock(generation: string) {
  useSecurity.getState().acceptUnlock({
    user: { id: 1, name: "Cashier", role: "cashier" }, locked: false, pin_role: "real", generation,
  });
}

function replaceSession() {
  useSecurity.getState().setLocked();
  unlock("2");
}

function deferred<T>() {
  let resolve!: (value: T) => void;
  let reject!: (error: Error) => void;
  const promise = new Promise<T>((ok, fail) => { resolve = ok; reject = fail; });
  return { promise, resolve, reject };
}

beforeEach(() => unlock("1"));

const actions = [
  ["sale print", safePrintSaleById, "cmd_get_sale", sale],
  ["sale download", safeDownloadSalePdfById, "cmd_get_sale", sale],
  ["sale share", safeShareSalePdfById, "cmd_get_sale", sale],
  ["return print", safePrintReturnById, "cmd_get_sale_return", ret],
] as const;

it.each(actions)("stops %s after a deferred source read crosses sessions", async (_, action, command, record) => {
  const source = deferred<Sale | SaleReturn>();
  __tauriInvokeMock.mockReturnValueOnce(source.promise).mockResolvedValue(null);
  const { result } = renderHook(useToasts);
  const receipt = action(record.id);
  expect(__tauriInvokeMock.mock.calls.map(([name]) => name)).toEqual([command]);

  await act(async () => {
    replaceSession();
    source.resolve(record);
    await receipt;
  });

  expect(__tauriInvokeMock.mock.calls.map(([name]) => name)).toEqual([command]);
  expect(result.current).toEqual([]);
});

it.each(actions)("does not show %s errors from the previous session", async (_, action, command, record) => {
  const source = deferred<never>();
  __tauriInvokeMock.mockReturnValueOnce(source.promise);
  const { result } = renderHook(useToasts);
  const receipt = action(record.id);

  await act(async () => {
    replaceSession();
    source.reject(new Error("Private record unavailable"));
    await receipt;
  });

  expect(__tauriInvokeMock.mock.calls.map(([name]) => name)).toEqual([command]);
  expect(result.current).toEqual([]);
});

it("does not fetch a customer when receipt settings finish in the replacement session", async () => {
  const settingsStarted = deferred<void>();
  const printer = deferred<null>();
  __tauriInvokeMock.mockImplementation(async (command) => {
    if (command === "cmd_get_sale") return sale;
    if (command === "cmd_get_default_printer") {
      settingsStarted.resolve();
      return printer.promise;
    }
    return null;
  });
  const { result } = renderHook(useToasts);
  const receipt = safeShareSalePdfById(sale.id);
  await settingsStarted.promise;
  const callsAtLock = __tauriInvokeMock.mock.calls.length;

  await act(async () => {
    replaceSession();
    printer.resolve(null);
    await receipt;
  });

  expect(__tauriInvokeMock).toHaveBeenCalledTimes(callsAtLock);
  expect(result.current).toEqual([]);
});

it("still warns about a missing return in the session that requested it", async () => {
  __tauriInvokeMock.mockResolvedValueOnce(null);
  const { result } = renderHook(useToasts);
  await act(() => safePrintReturnById(ret.id));
  expect(result.current).toMatchObject([{ variant: "warning", message: `Return #${ret.id} not found.` }]);
});
