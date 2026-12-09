import { describe, it, expect, vi } from "vitest";
import { act, render, screen } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { ErrorBoundary } from "../../src/components/ui/ErrorBoundary";
import { routes } from "../../src/lib/routes";

vi.mock("../../src/lib/security/tauri", () => ({
  tauriInvoke: vi.fn().mockResolvedValue(undefined),
  generateCorrelationId: () => "cid",
}));

function Bomb() {
  if (window.location.hash !== "#/ok") throw new Error("boom");
  return <p>recovered</p>;
}

describe("ErrorBoundary navigation", () => {
  it("Go home targets the dashboard route", async () => {
    vi.spyOn(console, "error").mockImplementation(() => {});
    window.location.hash = "#/broken";
    render(
      <ErrorBoundary>
        <Bomb />
      </ErrorBoundary>,
    );
    await userEvent.click(screen.getByRole("button", { name: /go home/i }));
    expect(window.location.hash).toBe(routes.dashboard === "#/" ? "#/" : routes.dashboard);
  });

  it("clears the fallback when the hash changes", async () => {
    vi.spyOn(console, "error").mockImplementation(() => {});
    window.location.hash = "#/broken";
    render(
      <ErrorBoundary>
        <Bomb />
      </ErrorBoundary>,
    );
    expect(screen.getByRole("alert")).toBeTruthy();
    await act(async () => {
      window.location.hash = "#/ok";
      window.dispatchEvent(new HashChangeEvent("hashchange"));
    });
    expect(screen.getByText("recovered")).toBeTruthy();
  });
});
