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

  it.each([1, 2, 3, 4])("matches the TSPL roll and strip layout for %i columns in the PDF", async (cols) => {
    const labels = Array.from({ length: cols + 1 }, (_, i) => ({ line1: `L${i}` }));
    const [job] = buildTsplJobs(labels, cols, 100, 50, DEFAULT_TSPL_CONFIG);
    const tspl = new TextDecoder().decode(new Uint8Array(job));
    const size = tspl.match(/^SIZE (\d+) mm, (\d+) mm/);
    expect(size?.slice(1)).toEqual(["100", "50"]);
    const strips = tspl.match(/^PRINT 1,1$/gm);
    expect(strips).toHaveLength(2);

    const blob = await buildLabelPdfBlob(labels, { type: "thermal", size: "100x50", labelsPerRow: cols });
    const pdf = new TextDecoder().decode(await blob.arrayBuffer());
    const pages = [...pdf.matchAll(/\/MediaBox \[0 0 ([\d.]+) ([\d.]+)\]/g)];
    expect(pages).toHaveLength(strips!.length);
    const mm = (points: string) => Number(points) * 25.4 / 72;
    for (const [, width, height] of pages) {
      expect(mm(width)).toBeCloseTo(Number(size![1]));
      expect(mm(height)).toBeCloseTo(Number(size![2]));
    }
    // Each text origin must land inside its own cell, restarting at column zero on page two.
    const positions = [...pdf.matchAll(/([\d.]+) [\d.]+ Td\s+\((L\d+)\) Tj/g)];
    expect(positions.map(([, , text]) => text)).toEqual(labels.map(({ line1 }) => line1));
    positions.forEach(([, x], i) => {
      expect(Math.floor(mm(x) / (100 / cols))).toBe(i % cols);
    });
  });

  function mockBarcodeCanvas() {
    const noop = () => {};
    const ctx = { clearRect: noop, save: noop, fillRect: noop, translate: noop, restore: noop, fillText: noop };
    vi.spyOn(HTMLCanvasElement.prototype, "getContext").mockReturnValue(ctx as unknown as CanvasRenderingContext2D);
    vi.spyOn(HTMLCanvasElement.prototype, "toDataURL").mockReturnValue(
      "data:image/png;base64,iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAQAAAC1HAwCAAAAC0lEQVR42mNkYAAAAAYAAjCB0C8AAAAASUVORK5CYII=",
    );
  }

  it("rejects a Code 128 barcode wider than a 12.5 mm TSPL cell even at one dot per module", () => {
    expect(() => buildTsplJobs([{ barcode: "ABC-DEFGH" }], 4, 50, 25, DEFAULT_TSPL_CONFIG))
      .toThrow(/barcode/i);
  });

  it("rejects a barcode wider than one cell instead of clipping it in the PDF", async () => {
    mockBarcodeCanvas();
    await expect(buildLabelPdfBlob([{ barcode: "ABC-DEFGH" }], {
      type: "thermal", size: "50x25", labelsPerRow: 4,
    })).rejects.toThrow(/barcode/i);
  });

  it("fits four barcodes into 25 mm cells on the same 100 mm roll in TSPL and PDF", async () => {
    mockBarcodeCanvas();
    const labels = ["A", "B", "C", "D"].map((id) => ({ barcode: `ABC-DEFG${id}` }));
    const [job] = buildTsplJobs(labels, 4, 100, 50, DEFAULT_TSPL_CONFIG);
    const tspl = new TextDecoder().decode(new Uint8Array(job));
    expect(tspl).toContain("SIZE 100 mm, 50 mm");
    const bars = [...tspl.matchAll(/^BARCODE (\d+),.*,"128",\d+,0,0,1,1,"([^"]+)"/gm)];
    expect(bars.map(([, , code]) => code)).toEqual(labels.map(({ barcode }) => barcode));
    bars.forEach(([, x], i) => expect(Math.floor(Number(x) / (25 * 8))).toBe(i));

    const blob = await buildLabelPdfBlob(labels, { type: "thermal", size: "100x50", labelsPerRow: 4 });
    const pdf = new TextDecoder().decode(await blob.arrayBuffer());
    expect(pdf.match(/\/MediaBox \[0 0 283\.46\d+ 141\.73\d+\]/g)).toHaveLength(1);
    const images = [...pdf.matchAll(/([\d.]+) 0 0 [\d.]+ ([\d.]+) [\d.]+ cm\s+\/I\d+ Do/g)];
    expect(images).toHaveLength(4);
    images.forEach(([, width, x], i) => {
      expect(Number(x) * 25.4 / 72).toBeGreaterThanOrEqual(i * 25 - 0.01);
      expect((Number(x) + Number(width)) * 25.4 / 72).toBeLessThanOrEqual((i + 1) * 25 + 0.01);
    });
  });

  it("preserves the thermal PDF stock width and text behavior", async () => {
    mockBarcodeCanvas();
    const label = { barcode: "R-124-004", sku: "R-124-004", ...defaultLabelLines(paint, "", []) };
    const full = await buildLabelPdfBlob([label], { type: "thermal", size: "100x50", labelsPerRow: 1 });
    const medium = await buildLabelPdfBlob([label], { type: "thermal", size: "50x25", labelsPerRow: 1 });
    const twoUp = await buildLabelPdfBlob([label, label], { type: "thermal", size: "50x25", labelsPerRow: 2 });
    const decoder = new TextDecoder("windows-1252");
    const fullText = decoder.decode(await full.arrayBuffer());
    const mediumText = decoder.decode(await medium.arrayBuffer());
    expect(fullText).toMatch(/\/MediaBox \[0 0 283\.46\d+ 141\.73\d+\]/);
    expect(fullText).toContain("(Rs 1,250.00 /can) Tj");
    expect(mediumText).toMatch(/\/MediaBox \[0 0 141\.73\d+ 70\.86\d+\]/);
    expect(mediumText).toContain("Royale · 124 · 4 L");
    expect(mediumText).not.toContain("Rs 1,250.00");
    const twoUpText = decoder.decode(await twoUp.arrayBuffer());
    expect(twoUpText).toMatch(/\/MediaBox \[0 0 141\.73\d+ 70\.86\d+\]/);
    expect(twoUpText).toContain("Royale · 124 · 4 L");
    expect(twoUpText).not.toContain("Rs 1,250.00");
    expect(twoUpText.match(/\(R-124-004\) Tj/g)).toHaveLength(2);
  });
});
