import { render, screen, waitFor } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { beforeEach, describe, expect, it, vi } from "vitest";

import { loadString } from "../../src/lib/settings";
import { ShopInfoSettings } from "../../src/shell/routes/settings/ShopSettings";
import { ipc } from "../../src/shell/lib/ipc";

// Contract under test: backend get_setting returns serde_json::to_string(value), so a
// string setting arrives as a JSON-quoted string (e.g. "\"Paint House\""). set_setting
// stores the raw frontend value. Mock at the ipc boundary only; components are real.
vi.mock("../../src/shell/lib/ipc", () => ({
  ipc: {
    getSetting: vi.fn(),
    setSetting: vi.fn(),
  },
}));
vi.mock("../../src/lib/feedback/toast", () => ({
  toast: { success: vi.fn(), error: vi.fn() },
}));

const getSetting = vi.mocked(ipc.getSetting);
const setSetting = vi.mocked(ipc.setSetting);

function storedSettings(values: Record<string, string | null>) {
  getSetting.mockImplementation(async (key: string) => values[key] ?? null);
}

describe("loadString decodes the JSON-encoded setting contract", () => {
  it("returns the plain string for a JSON-quoted backend value", async () => {
    // Given: backend returns the serde JSON encoding of "Paint House".
    const read = vi.fn().mockResolvedValue('"Paint House"');

    // When / Then: the shared helper decodes it.
    await expect(loadString(read, "shop_name")).resolves.toBe("Paint House");
    expect(read).toHaveBeenCalledWith("shop_name");
  });

  it("falls back when the setting is missing", async () => {
    const read = vi.fn().mockResolvedValue(null);

    await expect(loadString(read, "shop_name", "PaintKiDukaan")).resolves.toBe("PaintKiDukaan");
  });

  it("keeps whitespace inside the decoded JSON string (current behavior; trim policy has no spec)", async () => {
    // Current behavior pin. Whether leading whitespace should be trimmed is an unresolved product question.
    const read = vi.fn().mockResolvedValue('"  Paint House"');

    await expect(loadString(read, "shop_name")).resolves.toBe("  Paint House");
  });
});

describe("Shop info form reads shop_name (quote regression fixed)", () => {
  beforeEach(() => {
    vi.clearAllMocks();
    setSetting.mockResolvedValue(undefined);
  });

  // The read path decodes the backend JSON encoding via loadString
  // (ShopSettings.tsx), and the backend strips legacy quote layers on
  // write/read (settings.rs), so no quote characters reach the input.
  it("shows the decoded shop name without JSON quote characters", async () => {
    storedSettings({ shop_name: '"Paint House"' });

    render(<ShopInfoSettings />);

    expect((await screen.findByLabelText<HTMLInputElement>("Shop name")).value).toBe("Paint House");
  });

  // The displayed value carries no quotes, so a save writes the plain
  // edited name through set_setting.
  it("an edit then save writes the plain edited name", async () => {
    const user = userEvent.setup({ delay: null });
    storedSettings({ shop_name: '"Paint House"', phone: '"9999"' });

    render(<ShopInfoSettings />);
    const name = await screen.findByLabelText("Shop name");
    await user.type(name, " Ltd");
    await user.click(screen.getByRole("button", { name: /^Save/ }));

    await waitFor(() => expect(setSetting).toHaveBeenCalledTimes(4));
    expect(setSetting).toHaveBeenCalledWith("shop_name", "Paint House Ltd");
  });
});
