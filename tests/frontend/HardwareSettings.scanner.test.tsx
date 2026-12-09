import { QueryClient, QueryClientProvider } from "@tanstack/react-query";
import { fireEvent, render, screen, waitFor } from "@testing-library/react";
import { expect, it } from "vitest";

import { ScannerSettings } from "../../src/shell/routes/settings/HardwareSettings";

const invoke = globalThis.__tauriInvokeMock;

function renderScanner() {
  const queryClient = new QueryClient({ defaultOptions: { queries: { retry: false } } });
  return render(
    <QueryClientProvider client={queryClient}>
      <ScannerSettings />
    </QueryClientProvider>,
  );
}

it.each(["numeric", "legacy string"] as const)("loads %s settings and round-trips raw numbers", async (type) => {
  const initial = (value: number) => type === "numeric" ? value : String(value);
  const stored = new Map<string, unknown>([
    ["scanner_min_length", initial(7)],
    ["scanner_avg_ms_per_char", initial(32)],
    ["scanner_timeout_ms", initial(250)],
    ["scanner_max_sd_ms", initial(8.5)],
  ]);
  invoke.mockImplementation(async (command: string, { key, value }: { key: string; value?: unknown }) => {
    if (command === "get_setting") return stored.has(key) ? JSON.stringify(stored.get(key)) : "";
    if (command === "set_setting") stored.set(key, value);
  });

  const { unmount } = renderScanner();
  const min = await screen.findByLabelText("Min length (chars)");
  const average = screen.getByLabelText("Avg ms per char");
  expect(min).toHaveValue(7);
  expect(average).toHaveValue(32);
  fireEvent.change(min, { target: { value: "9" } });
  fireEvent.change(average, { target: { value: "41" } });
  const save = screen.getByRole("button", { name: /^Save/ });
  fireEvent.click(save);
  await waitFor(() => expect(save).toBeEnabled());

  expect(Object.fromEntries(stored)).toMatchObject({
    scanner_min_length: 9,
    scanner_avg_ms_per_char: 41,
    scanner_timeout_ms: 250,
    scanner_max_sd_ms: 8.5,
  });

  unmount();
  renderScanner();
  expect(await screen.findByLabelText("Min length (chars)")).toHaveValue(9);
  expect(screen.getByLabelText("Avg ms per char")).toHaveValue(41);
});

it.each([
  ["Min length (chars)", "0"],
  ["Avg ms per char", "8.5"],
])("rejects invalid %s without writing settings", async (label, value) => {
  invoke.mockResolvedValue("");
  renderScanner();
  fireEvent.change(await screen.findByLabelText(label), { target: { value } });
  fireEvent.click(screen.getByRole("button", { name: /^Save/ }));

  expect(screen.getByRole("alert")).toHaveTextContent("must be positive whole numbers");
  expect(invoke.mock.calls.filter(([command]) => command === "set_setting")).toHaveLength(0);
});

it("reports a failed write and leaves the edited values available to retry", async () => {
  invoke.mockImplementation(async (command: string) => {
    if (command === "set_setting") throw "could not persist setting";
    return "";
  });
  renderScanner();
  const min = await screen.findByLabelText("Min length (chars)");
  const save = screen.getByRole("button", { name: /^Save/ });
  fireEvent.change(min, { target: { value: "7" } });
  fireEvent.click(save);

  expect(await screen.findByRole("alert")).toHaveTextContent("could not persist setting");
  expect(min).toHaveValue(7);
  expect(save).toBeEnabled();
});

it("reports a failed read and does not offer to save defaults", async () => {
  invoke.mockRejectedValue("could not read settings");
  renderScanner();

  expect(await screen.findByText("Couldn't load scanner settings")).toBeVisible();
  expect(screen.getByText("could not read settings")).toBeVisible();
  expect(screen.queryByRole("button", { name: /^Save/ })).not.toBeInTheDocument();
});
