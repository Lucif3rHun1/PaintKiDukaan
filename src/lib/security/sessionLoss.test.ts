import { beforeEach, describe, expect, it } from "vitest";

import { useSecurity } from "./state";
import { tauriInvoke } from "./tauri";

/** Every call but the error forwarding to log_frontend fails with `error`. */
function failWith(error: unknown) {
  globalThis.__tauriInvokeMock.mockImplementation(async (cmd: string) => {
    if (cmd !== "log_frontend") throw error;
  });
}

describe("backend session loss under an unlocked UI", () => {
  beforeEach(() => {
    const security = useSecurity.getState();
    security.reset();
    security.setSession({ user: { id: 1, name: "Owner", role: "owner" }, locked: false, pinRole: "real" });
    security.setPhase("unlocked");
  });

  it.each([
    // require_auth → authorize_err, then map_err(to_string): get_setting rejects with a plain string.
    ["an idle-expired session (String error)", "unauthorized: session expired due to inactivity"],
    ["a later call with no session (String error)", "unauthorized: command 'get_setting' denied: no session"],
    ["no session on an AppError command", { code: "unauthorized", message: "unauthorized: command 'list_items' denied: no session" }],
    ["no signed-in user", "unauthorized: no user signed in"],
    ["a locked database", { code: "not_unlocked", message: "database is locked — please unlock first" }],
  ])("shows the lock screen on %s", async (_, error) => {
    failWith(error);
    await expect(tauriInvoke("get_setting", { key: "shop_name" })).rejects.toBe(error);
    expect(useSecurity.getState().phase).toBe("locked");
    expect(useSecurity.getState().session.user).toBeNull();
  });

  it("stays unlocked on a role denial", async () => {
    failWith("unauthorized: command 'get_setting' denied: insufficient role");
    await expect(tauriInvoke("get_setting", { key: "gstin" })).rejects.toBeDefined();
    expect(useSecurity.getState().phase).toBe("unlocked");
  });
});
