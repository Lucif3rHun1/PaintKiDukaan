import { fireEvent, render, screen, within } from "@testing-library/react";
import { expect, it, vi } from "vitest";

import type { UpdaterController } from "@/shell/hooks/useUpdater";
import { Updates } from "@/shell/settings/Updates";
import { UpdateBanner } from "./UpdateBanner";

function controller(patch: Partial<UpdaterController> = {}): UpdaterController {
  return {
    pending: { kind: "updateAvailable", offerId: "offer", version: "0.5.4", notes: "Release notes" },
    currentVersion: "0.5.3",
    armed: false, dismissed: false, operation: null, failure: null,
    check: vi.fn(), updateNow: vi.fn(), arm: vi.fn(), later: vi.fn(), cancel: vi.fn(), retry: vi.fn(), quitWithoutUpdating: vi.fn(),
    ...patch,
  };
}

it("presents a nonmodal offer and keeps a dismissed offer in Settings", () => {
  const updater = controller();
  const { rerender } = render(<UpdateBanner updater={updater} />);
  const banner = screen.getByRole("region", { name: "Update available" });
  expect(screen.queryByRole("dialog")).not.toBeInTheDocument();
  fireEvent.click(within(banner).getByRole("button", { name: "Update on exit" }));
  expect(updater.arm).toHaveBeenCalledOnce();
  expect(updater.updateNow).not.toHaveBeenCalled();
  fireEvent.click(within(banner).getByRole("button", { name: "Later" }));
  expect(updater.later).toHaveBeenCalledOnce();

  const dismissed = { ...updater, dismissed: true };
  rerender(<UpdateBanner updater={dismissed} />);
  expect(screen.queryByRole("region", { name: "Update available" })).not.toBeInTheDocument();
  rerender(<Updates updater={dismissed} />);
  expect(screen.getByText("Release notes")).toBeInTheDocument();
  fireEvent.click(screen.getByRole("button", { name: "Update now" }));
  expect(updater.updateNow).toHaveBeenCalledOnce();
});

it("shows checking truthfully and explains a build without updater configuration", () => {
  const updater = controller({ pending: { kind: "checking" } });
  const { rerender } = render(<Updates updater={updater} />);
  expect(screen.getByText("Checking for updates…")).toBeInTheDocument();
  expect(screen.queryByText(/up to date/i)).not.toBeInTheDocument();
  rerender(<Updates updater={{ ...updater, pending: { kind: "unavailable" } }} />);
  expect(screen.getByText(/does not have an updater public key/)).toBeInTheDocument();
});

it("does not equate a finished transfer with verification or permit cancellation after commit", () => {
  const updater = controller();
  const { rerender } = render(<UpdateBanner updater={{
    ...updater, operation: { progress: { operationId: "attempt", phase: "downloading", receivedBytes: 12, totalBytes: 12 }, cancelRequested: false },
  }} />);
  expect(screen.getByText("Downloading update")).toBeInTheDocument();
  expect(screen.getByRole("progressbar", { name: "Update download" })).toHaveValue(100);
  fireEvent.click(screen.getByRole("button", { name: "Cancel update" }));
  expect(updater.cancel).toHaveBeenCalledOnce();
  rerender(<UpdateBanner updater={{
    ...updater, operation: { progress: { operationId: "attempt", phase: "verifying" }, cancelRequested: false },
  }} />);
  expect(screen.getByText("Verifying update signature")).toBeInTheDocument();
  expect(screen.getByRole("button", { name: "Cancel update" })).toBeEnabled();
  rerender(<UpdateBanner updater={{
    ...updater, operation: { progress: { operationId: "attempt", phase: "installing" }, cancelRequested: false },
  }} />);
  expect(screen.getByText("Installing update")).toBeInTheDocument();
  expect(screen.queryByRole("button", { name: "Cancel update" })).not.toBeInTheDocument();
});
