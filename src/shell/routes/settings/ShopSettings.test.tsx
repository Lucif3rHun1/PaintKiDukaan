import { render, screen, waitFor } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { beforeEach, describe, expect, it, vi } from "vitest";

import { isAnyFormDirty } from "../../../pos/hooks/useDirtyForm";
import { ShopInfoSettings } from "./ShopSettings";
import { ipc } from "../../lib/ipc";
import { toast } from "../../../lib/feedback/toast";

vi.mock("../../lib/ipc", () => ({
  ipc: {
    getSetting: vi.fn(),
    setSetting: vi.fn(),
  },
}));
vi.mock("../../../lib/feedback/toast", () => ({
  toast: { success: vi.fn(), error: vi.fn() },
}));

const getSetting = vi.mocked(ipc.getSetting);
const setSetting = vi.mocked(ipc.setSetting);
const toastSuccess = vi.mocked(toast.success);

describe("Shop settings state", () => {
  beforeEach(() => {
    vi.clearAllMocks();
    getSetting.mockResolvedValue(null);
    setSetting.mockResolvedValue(undefined);
  });

  it("registers edits as dirty and resets after a successful sequential save", async () => {
    // Given: an unloaded Shop profile becomes ready.
    const user = userEvent.setup({ delay: null });
    render(<ShopInfoSettings />);
    const name = await screen.findByLabelText("Shop name");

    // When: the name changes and the form is saved.
    await user.type(name, "Paint House");
    expect(isAnyFormDirty()).toBe(true);
    await user.click(screen.getByRole("button", { name: /^Save/ }));

    // Then: the user-visible save confirmation arrives; all four keys
    // persist in order and the saved baseline is clean.
    await waitFor(() => expect(toastSuccess).toHaveBeenCalledWith("Shop info saved"));
    expect(setSetting.mock.calls.map(([key]) => key)).toEqual(["shop_name", "phone", "gstin", "address"]);
    expect(isAnyFormDirty()).toBe(false);
  });

  it("rejects an invalid GSTIN before saving", async () => {
    // Given: Shop settings are loaded with no saved GSTIN.
    const user = userEvent.setup({ delay: null });
    render(<ShopInfoSettings />);
    const gstin = await screen.findByLabelText("GSTIN");

    // When: an invalid GSTIN is entered and Save is pressed.
    await user.type(gstin, "invalid");
    await user.click(screen.getByRole("button", { name: /^Save/ }));

    // Then: inline validation blocks persistence.
    expect(screen.getByText("Enter a valid 15-character GSTIN or leave it blank.")).toBeInTheDocument();
    expect(setSetting).not.toHaveBeenCalled();
  });

  it("shows the load error and no form when shop info can't be read, so blanks can't be saved", async () => {
    // Given: the settings read fails.
    const user = userEvent.setup({ delay: null });
    getSetting.mockRejectedValue(new Error("session expired"));
    render(<ShopInfoSettings />);

    // Then: an error with Retry replaces the form, and Ctrl+S writes nothing.
    expect(await screen.findByText("Couldn't load shop info")).toBeInTheDocument();
    expect(screen.queryByLabelText("Shop name")).toBeNull();
    await user.keyboard("{Control>}s{/Control}");
    expect(setSetting).not.toHaveBeenCalled();

    // When: the read works on Retry, the saved values fill the form.
    getSetting.mockImplementation(async (key: string) => (key === "shop_name" ? "Paint House" : null));
    await user.click(screen.getByRole("button", { name: "Retry" }));
    expect(await screen.findByDisplayValue("Paint House")).toBeInTheDocument();
  });

  it("strips legacy JSON quotes when loading shop values", async () => {
    getSetting.mockImplementation(async (key: string) => {
      if (key === "shop_name") return '"Paint House"';
      if (key === "address") return '"Main Road"';
      return null;
    });
    render(<ShopInfoSettings />);
    expect(await screen.findByDisplayValue("Paint House")).toBeInTheDocument();
    expect(await screen.findByDisplayValue("Main Road")).toBeInTheDocument();
  });

  it("stores the GSTIN uppercased", async () => {
    const user = userEvent.setup({ delay: null });
    render(<ShopInfoSettings />);
    await user.type(await screen.findByLabelText("GSTIN"), "27aapfu0939f1zv");
    await user.click(screen.getByRole("button", { name: /^Save/ }));
    await waitFor(() => expect(setSetting).toHaveBeenCalledWith("gstin", "27AAPFU0939F1ZV"));
  });
});
