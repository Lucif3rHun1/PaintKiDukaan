import { render, screen } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { useState } from "react";
import { describe, expect, it, vi } from "vitest";
import { TabsLegacy } from "../../src/components/ui/Tabs";

function Harness({ onChange }: { onChange?: (id: string) => void }) {
  const [value, setValue] = useState("business");
  return (
    <TabsLegacy
      ariaLabel="Dashboard sections"
      value={value}
      onChange={(id) => {
        setValue(id);
        onChange?.(id);
      }}
      items={[
        { id: "business", label: "Business" },
        { id: "inventory", label: "Stock" },
      ]}
    />
  );
}

describe("TabsLegacy selected state", () => {
  it("marks the selected tab with aria-selected and leaves others muted", () => {
    render(<Harness />);
    const business = screen.getByRole("tab", { name: "Business" });
    const stock = screen.getByRole("tab", { name: "Stock" });
    expect(business).toHaveAttribute("aria-selected", "true");
    expect(stock).toHaveAttribute("aria-selected", "false");
  });

  it("moves focus with arrow keys and selects with Enter (manual activation)", async () => {
    const user = userEvent.setup();
    const onChange = vi.fn();
    render(<Harness onChange={onChange} />);
    const business = screen.getByRole("tab", { name: "Business" });
    business.focus();
    await user.keyboard("{ArrowRight}");
    const stock = screen.getByRole("tab", { name: "Stock" });
    expect(stock).toHaveFocus();
    await user.keyboard("{Enter}");
    expect(onChange).toHaveBeenCalledWith("inventory");
    expect(screen.getByRole("tab", { name: "Stock" })).toHaveAttribute(
      "aria-selected",
      "true",
    );
  });
});
