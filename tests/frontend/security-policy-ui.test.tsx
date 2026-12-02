import { render, screen, waitFor, within } from "@testing-library/react";
import { QueryClient, QueryClientProvider } from "@tanstack/react-query";
import { afterEach, beforeEach, describe, expect, it } from "vitest";

import { SecuritySettings } from "../../src/shell/routes/settings/SystemSettings";
import { useSecurity } from "../../src/lib/security/state";

// Renders the real Safety Settings card over the real IPC boundary.
// Mock boundary: the Tauri invoke bridge (globalThis.__tauriInvokeMock), so
// get_setting returns the backend's JSON-encoded values and the frontend decode
// runs for real.

const invoke = globalThis.__tauriInvokeMock;

function storedSettings(values: Record<string, string>, pdeEnabled = true) {
  invoke.mockImplementation(async (cmd: string, args: unknown) => {
    if (cmd === "get_setting") {
      const key = (args as { key: string }).key;
      return values[key] ?? "";
    }
    if (cmd === "get_pde_status") {
      return { enabled: pdeEnabled, has_decoy: true, has_duress: true };
    }
    return undefined;
  });
}

function createWrapper() {
  const queryClient = new QueryClient({
    defaultOptions: { queries: { retry: false, gcTime: 0 } },
  });
  return function Wrapper({ children }: { children: React.ReactNode }) {
    return <QueryClientProvider client={queryClient}>{children}</QueryClientProvider>;
  };
}

beforeEach(() => {
  useSecurity.getState().setSession({
    user: { id: 1, name: "Owner", role: "owner" },
    locked: false,
    pinRole: "real",
  });
});

afterEach(() => {
  useSecurity.getState().reset();
});

describe("Safety Settings: automatic deletion is unavailable", () => {
  it("offers no control that enables automatic deletion and says why", async () => {
    storedSettings({ "security.hostile_response": '"warn"' });

    render(<SecuritySettings />, { wrapper: createWrapper() });

    await screen.findByRole("combobox", { name: /emergency response/i });

    // No checkbox can turn automatic deletion on.
    expect(screen.queryByRole("checkbox")).toBeNull();
    expect(screen.queryByText(/delete data on duress/i)).toBeNull();

    // The reason is stated on screen.
    expect(screen.getByText(/automatic deletion unavailable/i)).toBeInTheDocument();
  });

  it("keeps the legitimate warning and locking responses and drops the destructive one", async () => {
    storedSettings({ "security.hostile_response": '"warn"' });

    render(<SecuritySettings />, { wrapper: createWrapper() });

    const select = await screen.findByRole("combobox", { name: /emergency response/i });
    const labels = within(select).getAllByRole("option").map((o) => o.textContent);

    expect(labels).toEqual([
      "Warn — show alert to user",
      "Lock — auto-lock the app immediately",
    ]);
    expect(labels.join(" ")).not.toMatch(/erase real data/i);
    await waitFor(() => expect((select as HTMLSelectElement).value).toBe("warn"));
  });

  it("never tells the owner the duress PIN deletes real data", async () => {
    // The setup pitch is the copy that claimed a silent delete. The backend only
    // logs the refused duress wipe, so the claim must be gone.
    storedSettings({}, false);

    render(<SecuritySettings />, { wrapper: createWrapper() });

    await screen.findByText(/PDE creates a separate protected shop data store/i);

    expect(screen.queryByText(/silently delete real data/i)).toBeNull();
    expect(screen.getByText(/duress PIN to open the decoy shop/i)).toBeInTheDocument();
  });
});

describe("Safety Settings: timeout never shows an invalid value", () => {
  it("shows a stored timeout inside the slider range", async () => {
    storedSettings({ "security.wipe_timeout_minutes": "12" });

    render(<SecuritySettings />, { wrapper: createWrapper() });

    const slider = (await screen.findByLabelText(/delete timeout/i)) as HTMLInputElement;
    expect(slider.value).toBe("12");
    expect(slider.min).toBe("1");
    expect(slider.max).toBe("30");
    // The delete delay belongs to the unavailable automatic-deletion path.
    expect(slider).toBeDisabled();
  });

  it("falls back to a valid timeout for a stored zero instead of showing 0 min", async () => {
    storedSettings({ "security.wipe_timeout_minutes": "0" });

    render(<SecuritySettings />, { wrapper: createWrapper() });

    const slider = (await screen.findByLabelText(/delete timeout/i)) as HTMLInputElement;
    expect(slider.value).toBe("1");
    expect(slider.value).not.toBe("0");
    // The readout shows the same value as the slider, never an invalid "0 min".
    expect(screen.queryByText("0 min")).toBeNull();
    expect(screen.getAllByText("1 min").length).toBeGreaterThan(0);
  });
});
