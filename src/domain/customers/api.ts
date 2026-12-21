/**
 * Customers domain API.
 */
import { invoke } from "../../lib/ipc";
import type {
  Customer,
  CustomerLedger,
  CustomerOutstanding,
  CustomerUpdate,
  ListPage,
  ListQuery,
  NewCustomer,
  RecordCustomerPaymentArgs,
} from "../types";

export interface CustomerMetrics {
  total: number;
  active: number;
  inactive: number;
  flagged: number;
  /** Sum owed by customers with dues (advances excluded). */
  receivable_total: number;
  with_dues_count: number;
}

/** A list row: the customer plus what they owe now. */
export type CustomerListRow = Customer & { outstanding_paise: number };

export async function createCustomer(
  payload: NewCustomer,
): Promise<Customer> {
  return invoke<Customer>("create_customer", { payload });
}

export async function updateCustomer(
  id: number,
  patch: CustomerUpdate,
): Promise<Customer> {
  return invoke<Customer>("update_customer", { id, patch });
}

export async function listCustomers(
  query?: string,
  includeInactive = false,
): Promise<Customer[]> {
  return invoke<Customer[]>("list_customers", {
    query: query ?? null,
    include_inactive: includeInactive,
  });
}

export async function listCustomersPaged(query: ListQuery): Promise<ListPage<CustomerListRow>> {
  return invoke<ListPage<CustomerListRow>>("cmd_list_customers_paged", { query });
}

export async function listCustomerMetrics(): Promise<CustomerMetrics> {
  return invoke<CustomerMetrics>("cmd_customer_metrics");
}

export async function customerOutstanding(
  id: number,
): Promise<CustomerOutstanding> {
  return invoke<CustomerOutstanding>("customer_outstanding", { id });
}

/** `from` / `to` are inclusive local YYYY-MM-DD; empty is unbounded. */
export async function fetchCustomerLedger(
  customerId: number,
  from: string,
  to: string,
): Promise<CustomerLedger> {
  return invoke<CustomerLedger>("customer_ledger", {
    customer_id: customerId,
    from_date: from || null,
    to_date: to || null,
  });
}

export async function recordCustomerPayment(
  args: RecordCustomerPaymentArgs,
  request_id: string,
): Promise<CustomerOutstanding> {
  return invoke<CustomerOutstanding>("record_customer_payment", { args, request_id });
}
