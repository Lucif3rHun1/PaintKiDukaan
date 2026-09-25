import { describe, it, expect, vi, beforeEach } from "vitest";
import { render, screen } from "@testing-library/react";
import userEvent from "@testing-library/user-event";

const apiMocks = vi.hoisted(() => ({ restore: vi.fn(), testRestore: vi.fn() }));
vi.mock("../../src/shell/backup/api", () => apiMocks);

import { RestoreDialog } from "../../src/shell/backup/RestoreDialog";

describe("RestoreDialog", () => {
  beforeEach(() => {
    apiMocks.testRestore.mockReset().mockResolvedValue({ ok: true, db_quick_check: "ok", message: "" });
  });

  it("enables Recover only after a passing test of the current file and password", async () => {
    const user = userEvent.setup();
    render(<RestoreDialog open onClose={vi.fn()} onDone={vi.fn()} />);
    const recover = screen.getByRole("button", { name: /Recover…/ });
    expect(recover).toBeDisabled();

    await user.type(screen.getByPlaceholderText("/abs/path/to/backup.pkb1"), "/b/shop.pkb1");
    await user.type(screen.getByLabelText("Recovery password"), "secret123");
    await user.click(screen.getByRole("button", { name: "Test recover" }));
    expect(await screen.findByText("Backup verified")).toBeInTheDocument();
    expect(recover).toBeEnabled();

    // A different password was never tested.
    await user.type(screen.getByLabelText("Recovery password"), "4");
    expect(recover).toBeDisabled();
  });
});
