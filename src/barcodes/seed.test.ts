import { beforeEach, describe, expect, it, vi } from "vitest";

const items = vi.hoisted(() => ({
  getItem: vi.fn(),
  listBrands: vi.fn(),
  previewNextBarcode: vi.fn(),
  updateItem: vi.fn(),
  recordLabelPrint: vi.fn(),
}));
const toast = vi.hoisted(() => ({ success: vi.fn(), warning: vi.fn(), error: vi.fn() }));

vi.mock("@/domain/items/api", () => items);
vi.mock("@/lib/settings", () => ({ getSetting: vi.fn(), loadString: vi.fn().mockResolvedValue("Paint Ki Dukaan") }));
vi.mock("@/lib/feedback/toast", () => ({ toast }));

import { defaultLabelLines, seedLabels, useLabelBatch } from "./seed";

const item = (id: number, name: string, barcode: string | null) =>
  ({ id, name, barcode, brand_id: null, sku_code: `SKU-${id}`, label_line1: null, label_line2: null });

describe("seedLabels", () => {
  beforeEach(() => {
    vi.clearAllMocks();
    useLabelBatch.getState().clear();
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

    const { groups, sources } = useLabelBatch.getState();
    expect(sources).toEqual(["PINV-0142"]);
    expect(groups.map((g) => [g.labels[0].barcode, g.copies])).toEqual([["111", 2], ["222", 1]]);
    expect(groups[0].labels[0]).toMatchObject({ line1: "Paint Ki Dukaan", line2: "Red Paint", sku: "SKU-1" });
    expect(items.updateItem).toHaveBeenCalledWith(2, { barcode: "222" });
    expect(window.location.hash).toBe("#/barcodes");
    expect(toast.warning).toHaveBeenCalledWith("3 labels queued · 1 item skipped: Green Paint");
  });

  it("adds to the batch already queued, merging copies and listing every source", async () => {
    items.getItem.mockResolvedValue(item(1, "red paint", "111"));

    await seedLabels([{ item_id: 1, qty: 2 }], "PINV-0001");
    window.location.hash = "#/inward/10";
    await seedLabels([{ item_id: 1, qty: 3 }], "PINV-0002");

    const { groups, sources } = useLabelBatch.getState();
    expect(groups.map((g) => g.copies)).toEqual([5]);
    expect(sources).toEqual(["PINV-0001", "PINV-0002"]);
  });

  it("stays put when nothing could be labelled", async () => {
    items.getItem.mockRejectedValue(new Error("gone"));

    await seedLabels([{ item_id: 7, qty: 1 }], "PINV-0001");

    expect(useLabelBatch.getState().groups).toEqual([]);
    expect(window.location.hash).toBe("#/inward/9");
    expect(toast.warning).toHaveBeenCalledWith("No labels to print · 1 item skipped: Item #7");
  });

  it("reprints with the stored lines, a null line printing blank", async () => {
    items.getItem.mockResolvedValue(item(1, "red paint", "111"));

    await seedLabels([{ item_id: 1, qty: 1, line1: null, line2: "Old Name" }], "Reprint");

    expect(useLabelBatch.getState().groups[0].labels[0]).toMatchObject({ line1: undefined, line2: "Old Name", barcode: "111" });
  });
});

describe("defaultLabelLines", () => {
  const brands = [{ id: 4, name: "asian paints" }] as never[];

  it("prefers the item's own label lines", () => {
    const i = { ...item(1, "red", "1"), label_line1: "Custom top", label_line2: "Custom bottom" };
    expect(defaultLabelLines(i, "Shop", brands)).toEqual({ line1: "Custom top", line2: "Custom bottom" });
  });

  it("falls back to the shop name and the brand-prefixed item name", () => {
    expect(defaultLabelLines({ ...item(1, "royale", "1"), brand_id: 4 }, "Shop", brands)).toEqual({
      line1: "Shop",
      line2: expect.stringMatching(/asian paints.*royale/i),
    });
  });
});
