/**
 * Vendors domain API.
 */
import { invoke } from "../../lib/ipc";
import type {
  ListPage,
  ListQuery,
  NewVendor,
  Vendor,
  VendorLedger,
  VendorOutstanding,
  VendorPayment,
  VendorUpdate,
} from "../types";

export interface VendorMetrics {
  total: number;
  active: number;
  inactive: number;
  /** Sum owed to active vendors with dues (advances excluded). */
  payable_total: number;
  with_dues_count: number;
}

/** A list row: the vendor plus what the shop owes them now. */
export type VendorListRow = Vendor & { outstanding_paise: number };

export async function createVendor(payload: NewVendor): Promise<Vendor> {
  return invoke<Vendor>("create_vendor", { payload });
}

export async function listVendors(
  query?: string,
  includeInactive = false,
): Promise<Vendor[]> {
  return invoke<Vendor[]>("list_vendors", {
    query: query ?? null,
    include_inactive: includeInactive,
  });
}

export async function listVendorsPaged(query: ListQuery): Promise<ListPage<VendorListRow>> {
  return invoke<ListPage<VendorListRow>>("cmd_list_vendors_paged", { query });
}

/** `null` when no vendor has this id. */
export async function getVendor(id: number): Promise<Vendor | null> {
  return invoke<Vendor | null>("get_vendor", { id });
}

/** Empty from/to mean unbounded. */
export async function fetchVendorLedger(id: number, from: string, to: string): Promise<VendorLedger> {
  return invoke<VendorLedger>("cmd_vendor_ledger", { vendor_id: id, from_date: from || null, to_date: to || null });
}

export async function listVendorMetrics(): Promise<VendorMetrics> {
  return invoke<VendorMetrics>("cmd_vendor_metrics");
}

export async function updateVendor(
  id: number,
  patch: VendorUpdate,
): Promise<Vendor> {
  return invoke<Vendor>("update_vendor", { id, patch });
}

export async function recordVendorPayment(
  payload: VendorPayment,
): Promise<VendorOutstanding> {
  return invoke<VendorOutstanding>("record_vendor_payment", { payload });
}

export async function vendorOutstanding(
  id: number,
): Promise<VendorOutstanding> {
  return invoke<VendorOutstanding>("vendor_outstanding", { id });
}
