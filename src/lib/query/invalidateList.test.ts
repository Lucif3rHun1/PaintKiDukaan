import { QueryClient } from "@tanstack/react-query";
import { describe, expect, it } from "vitest";

import { invalidateCustomerViews, invalidateVendorViews } from "./invalidateList";

describe("party views", () => {
  it.each([
    ["customer", invalidateCustomerViews],
    ["vendor", invalidateVendorViews],
  ] as const)("a %s payment refreshes the dashboard's dues", async (_, invalidate) => {
    const qc = new QueryClient();
    qc.setQueryData(["dashboard", "outstanding"], {});
    await invalidate(qc);
    expect(qc.getQueryState(["dashboard", "outstanding"])?.isInvalidated).toBe(true);
  });
});
