import { beforeEach, describe, expect, it, vi } from "vitest";

const items = vi.hoisted(() => ({
  getItem: vi.fn(),
  listBrands: vi.fn(),
  previewNextBarcode: vi.fn(),
  updateItem: vi.fn(),
}));
const toast = vi.hoisted(() => ({ success: vi.fn(), warning: vi.fn(), error: vi.fn() }));

vi.mock("@/domain/items/api", () => items);
vi.mock("@/lib/settings", () => ({ getSetting: vi.fn(), loadString: vi.fn().mockResolvedValue("Paint Ki Dukaan") }));
vi.mock("@/lib/feedback/toast", () => ({ toast }));

import { seedLabels, useLabelBatchSeed } from "./seed";

const item = (id: number, name: string, barcode: string | null) => ({ id, name, barcode, brand_id: null, sku_code: `SKU-${id}` });

describe("seedLabels", () => {
  beforeEach(() => {
    vi.clearAllMocks();
    useLabelBatchSeed.getState().clear();
    window.location.hash = "#/inward/9";
    items.listBrands.mockResolvedValue([]);
  });

  it("queues one label per whole base unit, generates a missing barcode, and names skipped items", async () => {
    items.getItem.mockImplementation(async (id: number) =>
      id === 1 ? item(1, "red paint", "111") : id === 2 ? item(2, "blue paint", null) : item(3, "green paint", null),
    );
    items.previewNextBarcode.mockImplementation(async (_b: null, name: string) => {
      if (name === "green paint") throw new Error("no sequence");
      return "222";
    });

    await seedLabels(
      [
        { item_id: 1, qty: 2.5 },
        { item_id: 2, qty: 0.4 },
        { item_id: 3, qty: 4 },
      ],
      "PINV-0142",
    );

    const { rows, source } = useLabelBatchSeed.getState();
    expect(source).toBe("PINV-0142");
    expect(rows.map((r) => r.label.barcode)).toEqual(["111", "111", "222"]);
    expect(rows[0].label).toMatchObject({ line1: "Paint Ki Dukaan", line2: "Red Paint", sku: "SKU-1" });
    expect(items.updateItem).toHaveBeenCalledWith(2, { barcode: "222" });
    expect(window.location.hash).toBe("#/barcodes");
    expect(toast.warning).toHaveBeenCalledWith("3 labels queued · 1 item skipped: Green Paint");
  });

  it("stays put when nothing could be labelled", async () => {
    items.getItem.mockRejectedValue(new Error("gone"));

    await seedLabels([{ item_id: 7, qty: 1 }], "PINV-0001");

    expect(useLabelBatchSeed.getState().rows).toEqual([]);
    expect(window.location.hash).toBe("#/inward/9");
    expect(toast.warning).toHaveBeenCalledWith("No labels to print · 1 item skipped: Item #7");
  });

  it("reprints with the stored lines, a null line printing blank", async () => {
    items.getItem.mockResolvedValue(item(1, "red paint", "111"));

    await seedLabels([{ item_id: 1, qty: 1, line1: null, line2: "Old Name" }], "Reprint");

    expect(useLabelBatchSeed.getState().rows[0].label).toMatchObject({ line1: undefined, line2: "Old Name", barcode: "111" });
  });
});
