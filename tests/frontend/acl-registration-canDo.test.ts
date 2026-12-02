// Findings 42/170: `acl.ts` used to carry a hand-copied mirror of the command
// ACL that had already drifted — a cashier command was missing, so `canDo`
// denied it for every role including owner, silently. It now reads the
// build.rs-generated map, and these assertions fail if the mirror comes back.

import { describe, it, expect } from "vitest";
import { canDo } from "../../src/lib/security/acl";
import { ACL } from "../../src/lib/security/acl.generated";

describe("canDo", () => {
  it("resolves commands the old hand-copied mirror had dropped", () => {
    expect(canDo("cashier", "create_customer_inline")).toBe(true);
    expect(canDo("owner", "create_customer_inline")).toBe(true);
    expect(canDo("stocker", "create_customer_inline")).toBe(false);
  });

  it("agrees with the generated role for every command", () => {
    for (const [cmd, role] of Object.entries(ACL)) {
      expect(canDo("owner", cmd)).toBe(true);
      if (role === "owner") expect(canDo("cashier", cmd)).toBe(false);
      if (role === "public") expect(canDo("stocker", cmd)).toBe(true);
    }
  });

  it("keeps the frontend-only keys the generator cannot produce", () => {
    expect(canDo("owner", "archive_item")).toBe(true);
    expect(canDo("stocker", "archive_item")).toBe(false);
    expect(canDo("owner", "import_items")).toBe(true);
  });

  it("default-denies unknown ops and absent roles", () => {
    expect(canDo("owner", "no_such_command")).toBe(false);
    expect(canDo(null, "list_items")).toBe(false);
    expect(canDo(undefined, "list_items")).toBe(false);
  });

  it("denies a bare name missing its cmd_ prefix even for owner (fail-closed seam)", () => {
    // ISSUE-02: op keys are the exact generated ACL names. A missing `cmd_`
    // prefix is an unknown key, not an alias — it denies, never grants.
    expect(canDo("owner", "cmd_list_day_close_paged")).toBe(true);
    expect(canDo("owner", "list_day_close_paged")).toBe(false);
    expect(canDo("owner", "cmd_create_sale")).toBe(true);
    expect(canDo("owner", "create_sale")).toBe(false);
  });
});
