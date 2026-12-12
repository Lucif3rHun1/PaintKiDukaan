import { QueryClient, QueryClientProvider } from "@tanstack/react-query";
import { act, fireEvent, render, screen, waitFor, within } from "@testing-library/react";
import { createElement } from "react";
import type { Channel } from "@tauri-apps/api/core";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import App from "./App";
import type { Unit } from "./domain/units/api";
import type { UpdateProgress } from "./domain/types";
import { routes } from "./lib/routes";
import { useSecurity } from "./lib/security/state";
import { ThemeProvider } from "./lib/theme";

const { emit, listeners } = vi.hoisted(() => ({
  emit: vi.fn<(event: string, payload: unknown) => Promise<void>>().mockResolvedValue(undefined),
  listeners: new Map<string, (event: { payload: unknown }) => void>(),
}));

vi.mock("@tauri-apps/api/event", () => ({
  emit,
  listen: async (event: string, callback: (event: { payload: unknown }) => void) => {
    listeners.set(event, callback);
    return () => { if (listeners.get(event) === callback) listeners.delete(event); };
  },
}));

const quit = vi.fn();
const saveDraft = vi.fn();
const deleteDraft = vi.fn();
const check = vi.fn();
const apply = vi.fn();
const cancelUpdate = vi.fn();
const offer = { kind: "updateAvailable", offerId: "cached-offer", version: "0.5.4", notes: "Release notes" };
const piece: Unit = {
  id: 1, code: "pc", label: "Piece", dimension: "count", dimension_class: "count",
  base_code: "pc", factor_to_base: 1, quantity_precision: 0, is_sellable: true,
  is_purchase_packaging: false, is_preset: true, is_active: true, created_at: 0, updated_at: 0,
};
const units: Unit[] = [
  piece,
  { ...piece, id: 2, code: "m", label: "Metre", dimension: "length", dimension_class: "length", base_code: "m", quantity_precision: 3 },
  { ...piece, id: 3, code: "kg", label: "Kilogram", dimension: "mass", dimension_class: "mass", base_code: "kg", quantity_precision: 3 },
];

beforeEach(() => {
  vi.clearAllMocks();
  window.history.replaceState(null, "", routes.newSale);
  useSecurity.getState().reset();
  Object.assign((window as unknown as { __TAURI_INTERNALS__: object }).__TAURI_INTERNALS__, { transformCallback: vi.fn(() => 991) });
  check.mockReset().mockResolvedValue({ kind: "upToDate" });
  apply.mockReset().mockResolvedValue({ kind: "cancelled" });
  cancelUpdate.mockReset().mockResolvedValue(undefined);
  saveDraft.mockResolvedValue(null);
  deleteDraft.mockResolvedValue(undefined);
  __tauriInvokeMock.mockImplementation(async (command, args) => {
    switch (command) {
      case "cmd_usb_gate_status": return { state: "unsupported", revision: "unsupported", fault: null, incident_review_required: false, pending: [] };
      case "app_bootstrap": return { kind: "unlocked", user_id: 7, user: "Cashier", role: "cashier" };
      case "plugin:app|version": return "0.5.2";
      case "cmd_update_check": return check();
      case "cmd_update_apply": return apply(args);
      case "cmd_update_cancel": return cancelUpdate(args.operation_id);
      case "list_units": return units;
      case "cmd_quit_app": return quit(args.quit_generation);
      case "cmd_save_draft": return saveDraft(args.payload);
      case "cmd_delete_draft": return deleteDraft();
      default: return null;
    }
  });
});

afterEach(() => {
  expect(__tauriInvokeMock.mock.calls.map(([command]) => command)).not.toContain("plugin:window|close");
});

async function openSale(dirty = false) {
  await import("./pos/sales/SalesPage");
  const client = new QueryClient({ defaultOptions: { queries: { retry: false, gcTime: 0 } } });
  render(createElement(QueryClientProvider, { client },
    createElement(ThemeProvider, { children: createElement(App) })));
  const tab = await screen.findByRole("tab", { name: "FBill" });
  if (dirty) {
    fireEvent.click(tab);
    fireEvent.click(screen.getByRole("button", { name: "Custom line" }));
    fireEvent.change(screen.getByRole("textbox", { name: "Line 1 name" }), { target: { value: "Tint sample" } });
  }
}

async function requestQuit(generation: string, hold: boolean, source: "user" | "maintenance" = "user") {
  await act(async () => listeners.get("app://graceful-quit-requested")!({ payload: { generation, source } }));
  expect(emit).toHaveBeenCalledWith("app://graceful-quit-acknowledged", {
    generation,
    needs_confirmation: hold,
  });
}

const confirmation = () => screen.getByRole("dialog", { name: "Unsaved changes" });

describe("native quit requests", () => {
  it("acknowledges a clean plain close without duplicating native quit", async () => {
    await openSale();
    await requestQuit("clean-user", false);
    expect(quit).not.toHaveBeenCalled();
    expect(apply).not.toHaveBeenCalled();
    expect(screen.queryByRole("dialog", { name: "Unsaved changes" })).not.toBeInTheDocument();
  });

  it("acknowledges before showing the decision and does not quit on Cancel", async () => {
    await openSale(true);
    let finishAck!: () => void;
    emit.mockReturnValueOnce(new Promise<void>((resolve) => { finishAck = resolve; }));
    await requestQuit("dirty-first", true);
    expect(quit).not.toHaveBeenCalled();
    expect(screen.queryByRole("dialog", { name: "Unsaved changes" })).not.toBeInTheDocument();
    await act(async () => finishAck());
    fireEvent.click(within(confirmation()).getByRole("button", { name: "Cancel" }));
    await waitFor(() => expect(screen.queryByRole("dialog", { name: "Unsaved changes" })).not.toBeInTheDocument());
    expect(emit).toHaveBeenCalledWith("app://graceful-quit-cancelled", { generation: "dirty-first" });
    expect(quit).not.toHaveBeenCalled();
    expect(screen.getByRole("textbox", { name: "Line 1 name" })).toHaveValue("Tint sample");
    await requestQuit("dirty-next", true);
    expect(confirmation()).toBeInTheDocument();
  });

  it.each(["Save as Draft", "Discard", "Cancel"])(
    "invalidates the old %s control before a replacement maintenance acknowledgement resolves",
    async (label) => {
      await openSale(true);
      await requestQuit("old-user", true);
      const oldControl = within(confirmation()).getByRole("button", { name: label });
      let finishAck!: () => void;
      const replacementAck = new Promise<void>((resolve) => { finishAck = resolve; });
      emit.mockImplementationOnce(() => {
        fireEvent.click(oldControl);
        return replacementAck;
      });
      await requestQuit("maintenance-replacement", true, "maintenance");
      expect(saveDraft).not.toHaveBeenCalled();
      expect(deleteDraft).not.toHaveBeenCalled();
      expect(quit).not.toHaveBeenCalled();
      expect(emit.mock.calls.some(([event]) => event === "app://graceful-quit-cancelled")).toBe(false);
      expect(screen.queryByRole("dialog", { name: "Unsaved changes" })).not.toBeInTheDocument();
      expect(screen.getByRole("textbox", { name: "Line 1 name" })).toHaveValue("Tint sample");

      await act(async () => finishAck());
      fireEvent.click(within(confirmation()).getByRole("button", { name: "Discard" }));
      await waitFor(() => expect(quit).toHaveBeenCalledExactlyOnceWith("maintenance-replacement"));
      expect(deleteDraft).toHaveBeenCalledOnce();
    },
  );

  it("does not complete either quit or clear the new guard when an authorized old save finishes", async () => {
    await openSale(true);
    await requestQuit("old-saving-user", true);
    let finishSave!: () => void;
    saveDraft.mockReturnValueOnce(new Promise<void>((resolve) => { finishSave = resolve; }));
    fireEvent.click(within(confirmation()).getByRole("button", { name: "Save as Draft" }));
    expect(saveDraft).toHaveBeenCalledOnce();
    await requestQuit("maintenance-during-save", true, "maintenance");
    await act(async () => finishSave());
    expect(quit).not.toHaveBeenCalled();
    fireEvent.click(within(confirmation()).getByRole("button", { name: "Cancel" }));
    expect(emit).toHaveBeenCalledWith("app://graceful-quit-cancelled", { generation: "maintenance-during-save" });
    expect(deleteDraft).not.toHaveBeenCalled();
  });

  it("waits for the draft write before quitting", async () => {
    await openSale(true);
    await requestQuit("save-exit", true);
    let resolveWrite!: () => void;
    saveDraft.mockReturnValueOnce(new Promise<void>((resolve) => { resolveWrite = resolve; }));
    fireEvent.click(within(confirmation()).getByRole("button", { name: "Save as Draft" }));
    expect(saveDraft).toHaveBeenCalledWith(expect.objectContaining({ form_type: "sale" }));
    expect(JSON.parse(saveDraft.mock.calls[0][0].data_json).lines[0].item_name).toBe("Tint sample");
    expect(quit).not.toHaveBeenCalled();
    await act(async () => resolveWrite());
    expect(quit).toHaveBeenCalledExactlyOnceWith("save-exit");
  });

  it("discards the draft before quitting", async () => {
    await openSale(true);
    await requestQuit("discard-exit", true);
    fireEvent.click(within(confirmation()).getByRole("button", { name: "Discard" }));
    await waitFor(() => expect(quit).toHaveBeenCalledExactlyOnceWith("discard-exit"));
    expect(deleteDraft).toHaveBeenCalledBefore(quit);
    expect(saveDraft).not.toHaveBeenCalled();
  });

  it("keeps a failed save dirty and leaves quit pending for another decision", async () => {
    await openSale(true);
    await requestQuit("failed-save", true);
    saveDraft.mockRejectedValueOnce(new Error("Cannot write draft"));
    fireEvent.click(within(confirmation()).getByRole("button", { name: "Save as Draft" }));
    expect(await screen.findByText("Cannot write draft")).toBeInTheDocument();
    expect(quit).not.toHaveBeenCalled();
    fireEvent.click(within(confirmation()).getByRole("button", { name: "Cancel" }));
    await waitFor(() => expect(screen.queryByRole("dialog", { name: "Unsaved changes" })).not.toBeInTheDocument());
    expect(screen.getByRole("textbox", { name: "Line 1 name" })).toHaveValue("Tint sample");
    await requestQuit("dirty-next", true);
    expect(confirmation()).toBeInTheDocument();
    expect(quit).not.toHaveBeenCalled();
  });
});

async function offerUpdate(dirty = false) {
  check.mockResolvedValue(offer);
  await openSale(dirty);
  return within(await screen.findByRole("region", { name: "Update available" }));
}

describe("update consent and protected work", () => {
  it("arms without downloading, and Later disarms without closing the sale", async () => {
    const banner = await offerUpdate(true);
    fireEvent.click(banner.getByRole("button", { name: "Update on exit" }));
    expect(banner.getByText(/Nothing has downloaded yet/)).toBeInTheDocument();
    expect(apply).not.toHaveBeenCalled();
    fireEvent.click(banner.getByRole("button", { name: "Later" }));
    expect(screen.queryByRole("region", { name: "Update available" })).not.toBeInTheDocument();
    expect(screen.getByRole("textbox", { name: "Line 1 name" })).toHaveValue("Tint sample");
    await requestQuit("after-later", true);
    fireEvent.click(within(confirmation()).getByRole("button", { name: "Discard" }));
    await waitFor(() => expect(quit).toHaveBeenCalledExactlyOnceWith("after-later"));
    expect(apply).not.toHaveBeenCalled();
  });

  it("acknowledges and holds a clean user exit before applying the cached offer", async () => {
    const banner = await offerUpdate();
    fireEvent.click(banner.getByRole("button", { name: "Update on exit" }));
    expect(apply).not.toHaveBeenCalled();
    await requestQuit("clean-armed", true);
    await waitFor(() => expect(apply).toHaveBeenCalledOnce());
    expect(emit).toHaveBeenCalledBefore(apply);
    expect(apply).toHaveBeenCalledWith(expect.objectContaining({
      offer_id: "cached-offer", operation_id: expect.any(String), mode: "installOnExit", quit_generation: "clean-armed",
    }));
    expect(quit).not.toHaveBeenCalled();
    expect(screen.queryByRole("dialog", { name: "Unsaved changes" })).not.toBeInTheDocument();
  });

  it("waits for the draft and unmounts editing, shortcuts and scanner before restart IPC", async () => {
    const banner = await offerUpdate(true);
    let finishSave!: () => void;
    saveDraft.mockReturnValueOnce(new Promise<void>((resolve) => { finishSave = resolve; }));
    let finishApply!: (result: { kind: "cancelled" }) => void;
    const transfer = new Promise<{ kind: "cancelled" }>((resolve) => { finishApply = resolve; });
    await waitFor(() => expect(listeners.has("barcode:scan")).toBe(true));
    const queuedScan = listeners.get("barcode:scan")!;
    const editor = screen.getByRole("textbox", { name: "Line 1 name" });
    apply.mockImplementationOnce((args) => {
      expect(screen.getByRole("heading", { name: "Updating PaintKiDukaan" })).toBeInTheDocument();
      expect(editor).not.toBeInTheDocument();
      expect(listeners.has("barcode:scan")).toBe(false);
      expect((args.progress as Channel<UpdateProgress>).toJSON()).toMatch(/^__CHANNEL__:/);
      return transfer;
    });
    fireEvent.click(banner.getByRole("button", { name: "Update now" }));
    fireEvent.click(within(confirmation()).getByRole("button", { name: "Save as Draft" }));
    expect(apply).not.toHaveBeenCalled();
    await act(async () => finishSave());
    expect(apply).toHaveBeenCalledExactlyOnceWith(expect.objectContaining({
      offer_id: "cached-offer", mode: "restartNow", quit_generation: null,
    }));
    const args = apply.mock.calls[0][0];
    fireEvent.keyDown(document.body, { ctrlKey: true, key: "n" });
    fireEvent.keyDown(document.body, { key: "F2" });
    fireEvent.change(editor, { target: { value: "Should not be saved" } });
    await act(async () => queuedScan({ payload: { barcode: "12345678", ts: 1, terminator: "manual" } }));
    expect(screen.queryByRole("button", { name: "Custom line" })).not.toBeInTheDocument();
    expect(saveDraft).toHaveBeenCalledOnce();
    await requestQuit("user-close-while-applying", true);
    expect(quit).not.toHaveBeenCalled();
    expect(emit).toHaveBeenCalledWith("app://graceful-quit-cancelled", { generation: "user-close-while-applying" });
    await act(async () => fireEvent.click(screen.getByRole("button", { name: "Cancel update" })));
    expect(cancelUpdate).toHaveBeenCalledExactlyOnceWith(args.operation_id);
    expect(screen.getByRole("heading", { name: "Updating PaintKiDukaan" })).toBeInTheDocument();
    expect(screen.queryByRole("tab", { name: "FBill" })).not.toBeInTheDocument();
    await act(async () => finishApply({ kind: "cancelled" }));
    expect(await screen.findByRole("tab", { name: "FBill" })).toBeInTheDocument();
    expect(screen.queryByRole("region", { name: "Update progress" })).not.toBeInTheDocument();
  });

  it("does not apply after a failed save or cancelling the dirty restart decision", async () => {
    const banner = await offerUpdate(true);
    fireEvent.click(banner.getByRole("button", { name: "Update now" }));
    saveDraft.mockRejectedValueOnce(new Error("Cannot save the change"));
    fireEvent.click(within(confirmation()).getByRole("button", { name: "Save as Draft" }));
    expect(await screen.findByText("Cannot save the change")).toBeInTheDocument();
    expect(apply).not.toHaveBeenCalled();
    fireEvent.click(within(confirmation()).getByRole("button", { name: "Cancel" }));
    expect(screen.getByRole("textbox", { name: "Line 1 name" })).toHaveValue("Tint sample");
    expect(apply).not.toHaveBeenCalled();
  });

  it.each(["Could not download update", "Update signature did not verify", "Installer could not launch"])(
    "restores the workspace after %s; retries exact exit offer or quits without updating",
    async (reason) => {
      const banner = await offerUpdate(true);
      apply.mockRejectedValue(new Error(reason));
      fireEvent.click(banner.getByRole("button", { name: "Update on exit" }));
      await requestQuit("exit-failure", true);
      fireEvent.click(within(confirmation()).getByRole("button", { name: "Discard" }));
      expect(await screen.findByText(reason)).toBeInTheDocument();
      expect(deleteDraft).toHaveBeenCalledBefore(apply);
      expect(quit).not.toHaveBeenCalled();
      const args = apply.mock.calls[0][0];
      fireEvent.click(screen.getByRole("button", { name: "Retry" }));
      await waitFor(() => expect(apply).toHaveBeenCalledTimes(2));
      expect(apply.mock.calls[1][0]).toMatchObject({
        offer_id: args.offer_id, mode: "installOnExit", quit_generation: "exit-failure",
      });
      expect(apply.mock.calls[1][0].operation_id).not.toBe(args.operation_id);
      await screen.findByText(reason);
      fireEvent.click(screen.getByRole("button", { name: "Quit without updating" }));
      expect(quit).toHaveBeenCalledExactlyOnceWith("exit-failure");
    },
  );

  it("never uses a user's armed offer for maintenance and resolves dirty work", async () => {
    const banner = await offerUpdate(true);
    fireEvent.click(banner.getByRole("button", { name: "Update on exit" }));
    await requestQuit("maintenance-dirty", true, "maintenance");
    fireEvent.click(within(confirmation()).getByRole("button", { name: "Discard" }));
    await waitFor(() => expect(quit).toHaveBeenCalledExactlyOnceWith("maintenance-dirty"));
    expect(apply).not.toHaveBeenCalled();
  });

  it("lets maintenance supersede an uncommitted exit transfer without reusing the old generation", async () => {
    const banner = await offerUpdate();
    let rejectApply!: (error: Error) => void;
    apply.mockReturnValueOnce(new Promise((_, reject) => { rejectApply = reject; }));
    fireEvent.click(banner.getByRole("button", { name: "Update on exit" }));
    await requestQuit("old-user", true);
    await waitFor(() => expect(apply).toHaveBeenCalledOnce());
    await requestQuit("new-maintenance", true, "maintenance");
    expect(quit).toHaveBeenCalledExactlyOnceWith("new-maintenance");
    await act(async () => rejectApply(new Error("Old transfer aborted")));
    expect(screen.queryByText("Old transfer aborted")).not.toBeInTheDocument();
    expect(apply).toHaveBeenCalledOnce();
    expect(emit).not.toHaveBeenCalledWith("app://graceful-quit-cancelled", { generation: "old-user" });
  });
});
