import { QueryClient, QueryClientProvider } from "@tanstack/react-query";
import { act, fireEvent, render, screen, waitFor, within } from "@testing-library/react";
import { createElement } from "react";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import App from "./App";
import type { Unit } from "./domain/units/api";
import { routes } from "./lib/routes";
import { useSecurity } from "./lib/security/state";
import { ThemeProvider } from "./lib/theme";

const { emit, listeners } = vi.hoisted(() => ({
  emit: vi.fn().mockResolvedValue(undefined),
  listeners: new Map<string, (event: { payload: number }) => void>(),
}));

vi.mock("@tauri-apps/api/event", () => ({
  emit,
  listen: async (event: string, callback: (event: { payload: number }) => void) => {
    listeners.set(event, callback);
    return () => { if (listeners.get(event) === callback) listeners.delete(event); };
  },
}));

const quit = vi.fn();
const saveDraft = vi.fn();
const deleteDraft = vi.fn();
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
  saveDraft.mockResolvedValue(null);
  deleteDraft.mockResolvedValue(undefined);
  __tauriInvokeMock.mockImplementation(async (command, args) => {
    switch (command) {
      case "cmd_usb_gate_status": return { state: "unsupported", revision: "unsupported", fault: null, incident_review_required: false, pending: [] };
      case "app_bootstrap": return { kind: "unlocked", user_id: 7, user: "Cashier", role: "cashier" };
      case "plugin:app|version": return "0.5.2";
      case "cmd_update_check": return { kind: "upToDate" };
      case "list_units": return units;
      case "cmd_quit_app": return quit();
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

async function requestQuit(generation: number, dirty: boolean) {
  await act(async () => listeners.get("app://graceful-quit-requested")!({ payload: generation }));
  expect(emit).toHaveBeenCalledWith("app://graceful-quit-acknowledged", {
    generation,
    needs_confirmation: dirty,
  });
}

const confirmation = () => screen.getByRole("dialog", { name: "Unsaved changes" });

describe("native quit requests", () => {
  it("acknowledges a clean close and calls cmd_quit_app directly", async () => {
    await openSale();
    await requestQuit(1, false);
    expect(quit).toHaveBeenCalledOnce();
    expect(emit).toHaveBeenCalledBefore(quit);
    expect(screen.queryByRole("dialog", { name: "Unsaved changes" })).not.toBeInTheDocument();
  });

  it("acknowledges before showing the decision and does not quit on Cancel", async () => {
    await openSale(true);
    await requestQuit(1, true);
    expect(quit).not.toHaveBeenCalled();
    fireEvent.click(within(confirmation()).getByRole("button", { name: "Cancel" }));
    await waitFor(() => expect(screen.queryByRole("dialog", { name: "Unsaved changes" })).not.toBeInTheDocument());
    expect(quit).not.toHaveBeenCalled();
    expect(screen.getByRole("textbox", { name: "Line 1 name" })).toHaveValue("Tint sample");
    await requestQuit(3, true);
    expect(confirmation()).toBeInTheDocument();
  });

  it("waits for the draft write before quitting", async () => {
    await openSale(true);
    await requestQuit(1, true);
    let resolveWrite!: () => void;
    saveDraft.mockReturnValueOnce(new Promise<void>((resolve) => { resolveWrite = resolve; }));
    fireEvent.click(within(confirmation()).getByRole("button", { name: "Save as Draft" }));
    expect(saveDraft).toHaveBeenCalledWith(expect.objectContaining({ form_type: "sale" }));
    expect(JSON.parse(saveDraft.mock.calls[0][0].data_json).lines[0].item_name).toBe("Tint sample");
    expect(quit).not.toHaveBeenCalled();
    await act(async () => resolveWrite());
    expect(quit).toHaveBeenCalledOnce();
  });

  it("discards the draft before quitting", async () => {
    await openSale(true);
    await requestQuit(1, true);
    fireEvent.click(within(confirmation()).getByRole("button", { name: "Discard" }));
    await waitFor(() => expect(quit).toHaveBeenCalledOnce());
    expect(deleteDraft).toHaveBeenCalledBefore(quit);
    expect(saveDraft).not.toHaveBeenCalled();
  });

  it("keeps a failed save dirty and leaves quit pending for another decision", async () => {
    await openSale(true);
    await requestQuit(1, true);
    saveDraft.mockRejectedValueOnce(new Error("Cannot write draft"));
    fireEvent.click(within(confirmation()).getByRole("button", { name: "Save as Draft" }));
    expect(await screen.findByText("Cannot write draft")).toBeInTheDocument();
    expect(quit).not.toHaveBeenCalled();
    fireEvent.click(within(confirmation()).getByRole("button", { name: "Cancel" }));
    await waitFor(() => expect(screen.queryByRole("dialog", { name: "Unsaved changes" })).not.toBeInTheDocument());
    expect(screen.getByRole("textbox", { name: "Line 1 name" })).toHaveValue("Tint sample");
    await requestQuit(3, true);
    expect(confirmation()).toBeInTheDocument();
    expect(quit).not.toHaveBeenCalled();
  });
});
