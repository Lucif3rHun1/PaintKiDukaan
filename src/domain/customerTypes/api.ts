/**
 * Customer-types domain API.
 */
import { invoke } from "../../lib/ipc";
import type { CustomerType } from "../types";

export async function listCustomerTypes(
  includeInactive = false,
): Promise<CustomerType[]> {
  return invoke<CustomerType[]>("list_customer_types", { include_inactive: includeInactive });
}
