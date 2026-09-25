// Behaviour tests for the pure bulk-label logic: what gets queued, what fits
// on a label, and the exact shape of the TSPL jobs handed to the printer.
import { describe, it, expect } from "vitest";
import {
  buildTsplJobs,
  chunkStrips,
  expandBatch,
  fitArea,
  freeTextGroup,
  groupForRecord,
  itemGroup,
  labelCount,
  mergeGroups,
  runLengthEncode,
  sequenceGroup,
  splitCustomLines,
  textOverflows,
  type BatchGroup,
} from "../../src/barcodes/labelJobs";
import { calcLabelCapacity } from "../../src/pos/tspl";
import { DEFAULT_TSPL_CONFIG } from "../../src/pos/tsplConfig";
import type { BatchLabel } from "../../src/pos/print";

const itemSpec = (over: Partial<Parameters<typeof itemGroup>[0]> = {}) => ({
  itemId: 1,
  itemName: "Asian Emulsion 1L",
  barcode: "8901234567890",
  sku: "SKU1",
  line1: "  Paint Ki Dukaan  ",
  line2: "Emulsion 1L",
  count: 1,
  ...over,
});

describe("itemGroup", () => {
  it("is one label printed count times", () => {
    const g = itemGroup(itemSpec({ count: 3 }));
    expect(g.labels).toHaveLength(1);
    expect(g.copies).toBe(3);
    expect(g.itemId).toBe(1);
    expect(itemGroup(itemSpec()).id).not.toBe(g.id);
  });

  it("trims the text lines and drops blank ones", () => {
    const g = itemGroup(itemSpec({ line1: "  Shop  ", line2: "   " }));
    expect(g.labels[0].line1).toBe("Shop");
    expect(g.labels[0].line2).toBeUndefined();
  });

  it("floors a zero or fractional count at one label", () => {
    expect(itemGroup(itemSpec({ count: 0 })).copies).toBe(1);
    expect(itemGroup(itemSpec({ count: -5 })).copies).toBe(1);
    expect(itemGroup(itemSpec({ count: 2.9 })).copies).toBe(2);
  });

  it("carries the barcode and sku through untouched", () => {
    const g = itemGroup(itemSpec());
    expect(g.labels[0].barcode).toBe("8901234567890");
    expect(g.labels[0].sku).toBe("SKU1");
  });
});

describe("the batch", () => {
  it("expands each group's labels by its copies, in order", () => {
    const batch = [itemGroup(itemSpec({ count: 2 })), sequenceGroup(["A-1", "A-2"])];
    expect(labelCount(batch)).toBe(4);
    expect(expandBatch(batch).map((l) => l.barcode ?? l.line1)).toEqual(["8901234567890", "8901234567890", "A-1", "A-2"]);
  });

  it("adds copies to an item label already queued, and puts new groups on top", () => {
    const first = itemGroup(itemSpec({ count: 2 }));
    const custom = freeTextGroup("Hello", 1)!;
    const merged = mergeGroups(
      [first],
      [itemGroup(itemSpec({ count: 3 })), custom, itemGroup(itemSpec({ itemId: 2, count: 1 })), itemGroup(itemSpec({ itemId: 2, count: 4 }))],
    );
    expect(merged.map((g) => [g.itemId, g.copies])).toEqual([[undefined, 1], [2, 5], [1, 5]]);
    expect(merged[2].id).toBe(first.id);
  });

  it("keeps a differently worded label of the same item separate", () => {
    const merged = mergeGroups([itemGroup(itemSpec())], [itemGroup(itemSpec({ line2: "Other" }))]);
    expect(merged).toHaveLength(2);
  });

  it("never merges custom labels", () => {
    expect(mergeGroups([freeTextGroup("x", 1)!], [freeTextGroup("x", 1)!])).toHaveLength(2);
  });
});

describe("splitCustomLines", () => {
  it("maps the first two non-blank lines to line1 and line2", () => {
    expect(splitCustomLines("Top\nBottom")).toEqual({
      line1: "Top", line2: "Bottom", line3: undefined,
    });
  });

  it("joins everything past the second line into line3", () => {
    expect(splitCustomLines("a\nb\nc\nd").line3).toBe("c d");
  });

  it("skips blank lines rather than emitting empty label lines", () => {
    expect(splitCustomLines("\n\nOnly\n\n")).toEqual({
      line1: "Only", line2: undefined, line3: undefined,
    });
  });
});

describe("freeTextGroup", () => {
  it("queues nothing for blank text", () => {
    expect(freeTextGroup("   \n  ", 5)).toBeNull();
  });

  it("is one label with the text lines, printed count times, with no item", () => {
    const g = freeTextGroup("One\nTwo", 4)!;
    expect(g.labels).toEqual([{ line1: "One", line2: "Two", line3: undefined }]);
    expect(g.copies).toBe(4);
    expect(g.itemId).toBeUndefined();
  });
});

describe("sequenceGroup", () => {
  it("makes one label per entry with the text on line 1", () => {
    expect(sequenceGroup(["A-1", "A-2"]).labels.map((l) => l.line1)).toEqual(["A-1", "A-2"]);
  });

  it("leaves line1 undefined for an empty entry rather than printing a blank string", () => {
    expect(sequenceGroup([""]).labels[0].line1).toBeUndefined();
  });
});

describe("textOverflows", () => {
  const capacity = { maxCharsPerLine: 10, maxLines: 2, usableWidth: 100 };

  it("passes text that fits", () => {
    expect(textOverflows("short\nline", capacity)).toBe(false);
  });

  it("never flags empty text", () => {
    expect(textOverflows("   ", capacity)).toBe(false);
  });

  it("flags a line wider than the label", () => {
    expect(textOverflows("this line is far too wide", capacity)).toBe(true);
  });

  it("flags more lines than the label can hold", () => {
    expect(textOverflows("one\ntwo\nthree", capacity)).toBe(true);
  });

  it("counts a wrapped line as the several lines it becomes", () => {
    // 10 chars fits on one line; two such lines exactly fill a 2-line label.
    expect(textOverflows("abcdefghij\nabcdefghij", capacity)).toBe(false);
    // Three do not.
    expect(textOverflows("abcdefghij\nabcdefghij\nabcdefghij", capacity)).toBe(true);
  });

  it("agrees with the capacity the TSPL builder reports", () => {
    const cap = calcLabelCapacity(50, 25, 1, DEFAULT_TSPL_CONFIG);
    expect(textOverflows("x".repeat(cap.maxCharsPerLine), cap)).toBe(false);
    expect(textOverflows("x".repeat(cap.maxCharsPerLine + 1), cap)).toBe(true);
  });
});

describe("fitArea", () => {
  it("splits the roll width between the columns and subtracts both side margins", () => {
    const cfg = { ...DEFAULT_TSPL_CONFIG, sideMarginMm: 1, topMarginMm: 2 };
    // 100mm roll, 2 cols -> 400 dots per cell, minus 8 dots of margin per side.
    expect(fitArea(100, 50, 2, cfg).usableW).toBe(400 - 16);
    expect(fitArea(100, 50, 2, cfg).availH).toBe(50 * 8 - 16);
  });

  it("never reports negative height for a margin taller than the label", () => {
    const cfg = { ...DEFAULT_TSPL_CONFIG, topMarginMm: 100 };
    expect(fitArea(50, 25, 1, cfg).availH).toBe(0);
  });
});

describe("runLengthEncode", () => {
  const lbl = (barcode: string): BatchLabel => ({ barcode, line1: "L1", line2: "L2" });

  it("collapses consecutive identical labels into a single repeat count", () => {
    expect(runLengthEncode([lbl("A"), lbl("A"), lbl("A")])).toEqual([
      { label: lbl("A"), qty: 3 },
    ]);
  });

  it("does not merge identical labels that are not adjacent", () => {
    const runs = runLengthEncode([lbl("A"), lbl("B"), lbl("A")]);
    expect(runs.map((r) => r.qty)).toEqual([1, 1, 1]);
  });

  it("treats labels differing only in text as distinct", () => {
    const runs = runLengthEncode([
      { barcode: "A", line1: "x" },
      { barcode: "A", line1: "y" },
    ]);
    expect(runs).toHaveLength(2);
  });

  it("ignores fields the printer does not render, like sku", () => {
    const runs = runLengthEncode([
      { barcode: "A", sku: "S1" },
      { barcode: "A", sku: "S2" },
    ]);
    expect(runs).toEqual([{ label: { barcode: "A", sku: "S1" }, qty: 2 }]);
  });

  it("returns nothing for an empty batch", () => {
    expect(runLengthEncode([])).toEqual([]);
  });
});

describe("chunkStrips", () => {
  const labels = [1, 2, 3, 4, 5].map((n) => ({ line1: String(n) }));

  it("groups labels into rows of the requested width", () => {
    expect(chunkStrips(labels, 2).map((s) => s.length)).toEqual([2, 2, 1]);
  });

  it("gives one label per strip at a single column", () => {
    expect(chunkStrips(labels, 1)).toHaveLength(5);
  });

  it("treats a zero column count as one rather than looping forever", () => {
    expect(chunkStrips(labels, 0)).toHaveLength(5);
  });
});

describe("buildTsplJobs", () => {
  const label = (n: number): BatchLabel => ({ barcode: `890000000000${n}` });
  const decode = (bytes: number[]) => new TextDecoder().decode(new Uint8Array(bytes));

  it("sends nothing for an empty batch", () => {
    expect(buildTsplJobs([], 1, 50, 25, DEFAULT_TSPL_CONFIG)).toEqual([]);
  });

  it("puts a whole single-column batch in ONE job, so the spooler is not flooded", () => {
    const jobs = buildTsplJobs([label(1), label(2), label(3)], 1, 50, 25, DEFAULT_TSPL_CONFIG);
    expect(jobs).toHaveLength(1);
  });

  it("uses PRINT qty for repeated identical single-column labels", () => {
    const jobs = buildTsplJobs([label(1), label(1), label(1)], 1, 50, 25, DEFAULT_TSPL_CONFIG);
    const tspl = decode(jobs[0]);
    expect(tspl).toContain("PRINT 3");
    expect(tspl).not.toContain("PRINT 1,1\r\nPRINT 1,1");
  });

  it("keeps a multi-column batch in ONE job, with every strip inside it", () => {
    const jobs = buildTsplJobs(
      [label(1), label(2), label(3), label(4), label(5)],
      2, 100, 50, DEFAULT_TSPL_CONFIG,
    );
    expect(jobs).toHaveLength(1);
    // 5 labels across 2 columns is 3 strips (2 + 2 + 1); each ends in its own
    // PRINT, so no label is dropped by batching them into a single payload.
    expect(decode(jobs[0]).match(/PRINT 1,1/g)).toHaveLength(3);
  });

  it("keeps SIZE at the physical roll width when splitting into columns", () => {
    const [job] = buildTsplJobs([label(1), label(2)], 2, 100, 50, DEFAULT_TSPL_CONFIG);
    expect(decode(job)).toContain("SIZE 100 mm, 50 mm");
  });
});

describe("groupForRecord", () => {
  const group = (over: Partial<BatchGroup>): BatchGroup => ({
    id: Math.random(),
    labels: [{ barcode: "B1", line1: "L1", line2: "L2" }],
    copies: 1,
    itemId: 1,
    itemName: "Item",
    ...over,
  });

  it("gives one entry per item carrying its label count", () => {
    const grouped = groupForRecord([group({ itemId: 7, copies: 3 }), group({ itemId: 2 }), group({ itemId: 7, copies: 2 })]);
    expect(grouped.map((g) => [g.itemId, g.qty])).toEqual([[7, 5], [2, 1]]);
    expect(grouped[0].label).toMatchObject({ barcode: "B1", line1: "L1" });
  });

  it("drops custom labels — a print with no item has nothing to record against", () => {
    expect(groupForRecord([group({ itemId: undefined }), group({ itemId: 3 })]).map((g) => g.itemId)).toEqual([3]);
    expect(groupForRecord([group({ itemId: undefined })])).toEqual([]);
  });
});
