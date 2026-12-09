import { afterEach, describe, expect, it, vi } from "vitest";
import { buildTsplJobs, expandBatch, groupForRecord, itemGroup, stockLabelCopies } from "../../src/barcodes/labelJobs";
import { defaultLabelLines } from "../../src/barcodes/seed";
import { buildLabelPdfBlob } from "../../src/pos/print";
import { DEFAULT_TSPL_CONFIG } from "../../src/pos/tsplConfig";

const paint = {
  name: "Royale · 124 · 4 L",
  group_id: 12,
  brand_id: null,
  sell_unit: "can",
  label_line1: null,
  label_line2: null,
  has_catalogue_rate: true,
  catalogue_rate_milli: 125_000_000,
  retail_price_paise: 125_000,
  price_basis: "per_unit",
  cost_rate_milli: 98_765_432,
};

const plywood = {
  ...paint,
  name: "Plywood · 18mm · 8x4 ft",
  sell_unit: "pc",
  measure: 32,
  current_qty: 64,
  price_basis: "sqft",
  catalogue_rate_milli: 5_000_000,
  retail_price_paise: 160_000,
};

describe("variation labels", () => {
  afterEach(() => vi.restoreAllMocks());

  it("prints a can rate with the group and variation identity, not cost", () => {
    expect(defaultLabelLines(paint, "Paint Shop", [])).toEqual({
      line1: "Royale · 124 · 4 L",
      line2: "Rs 1,250.00 /can",
    });
  });

  it("omits missing prices and still shows an explicit zero catalogue rate", () => {
    expect(defaultLabelLines({ ...paint, has_catalogue_rate: false, catalogue_rate_milli: null, retail_price_paise: 0 }, "", []).line2)
      .toBe("");
    expect(defaultLabelLines({ ...paint, catalogue_rate_milli: 0, retail_price_paise: 0 }, "", []).line2)
      .toBe("Rs 0.00 /can");
  });

  it("queues two sheets from 64 sqft and preserves the existing raw printer job and history count", () => {
    const group = itemGroup({
      itemId: 7,
      itemName: plywood.name,
      barcode: "PLY-PLY-007",
      sku: "PLY-PLY-007",
      ...defaultLabelLines(plywood, "", []),
      count: stockLabelCopies(plywood),
    });
    expect(stockLabelCopies({ current_qty: 31.999, measure: 32 })).toBe(0);
    expect(group.copies).toBe(2);
    expect(group.labels[0].line2).toBe("Rs 1,600.00 /sheet");
    expect(groupForRecord([group]).map(({ itemId, qty }) => [itemId, qty])).toEqual([[7, 2]]);
    const [job, ...extraJobs] = buildTsplJobs(expandBatch([group]), 1, 100, 50, DEFAULT_TSPL_CONFIG);
    const tspl = new TextDecoder().decode(new Uint8Array(job));
    expect(extraJobs).toEqual([]);
    expect(tspl).toContain("SIZE 100 mm, 50 mm");
    expect(tspl).toMatch(/BARCODE .*,"128",80,0,0,2,2,"PLY-PLY-007"/);
    expect(tspl).toContain("PRINT 2,1\r\n");
    expect(tspl).toContain("Rs 1,600.00 /sheet");
  });

  it("preserves the thermal PDF stock width and text behavior", async () => {
    const noop = () => {};
    const ctx = { clearRect: noop, save: noop, fillRect: noop, translate: noop, restore: noop, fillText: noop };
    vi.spyOn(HTMLCanvasElement.prototype, "getContext").mockReturnValue(ctx as unknown as CanvasRenderingContext2D);
    vi.spyOn(HTMLCanvasElement.prototype, "toDataURL").mockReturnValue(
      "data:image/png;base64,iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAQAAAC1HAwCAAAAC0lEQVR42mNkYAAAAAYAAjCB0C8AAAAASUVORK5CYII=",
    );
    const label = { barcode: "R-124-004", sku: "R-124-004", ...defaultLabelLines(paint, "", []) };
    const full = await buildLabelPdfBlob([label], { type: "thermal", size: "100x50", labelsPerRow: 1 });
    const medium = await buildLabelPdfBlob([label, label], { type: "thermal", size: "50x25", labelsPerRow: 2 });
    const decoder = new TextDecoder("windows-1252");
    const fullText = decoder.decode(await full.arrayBuffer());
    const mediumText = decoder.decode(await medium.arrayBuffer());
    expect(fullText).toMatch(/\/MediaBox \[0 0 283\.46\d+ 141\.73\d+\]/);
    expect(fullText).toContain("(Rs 1,250.00 /can) Tj");
    expect(mediumText).toMatch(/\/MediaBox \[0 0 283\.46\d+ 70\.86\d+\]/);
    expect(mediumText).toContain("Royale · 124 · 4 L");
    expect(mediumText).not.toContain("Rs 1,250.00");
  });
});
