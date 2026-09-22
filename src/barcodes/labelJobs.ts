// Pure label-batch logic for BulkLabelsPage: turning inputs into batch rows,
// checking they fit the physical label, and shaping the batch into the exact
// TSPL print jobs sent over `ipc.printRaw`.
//
// Nothing here touches React or IPC — the page's decisions live here so they
// can be asserted directly. Geometry constants (dots per mm, font metrics)
// stay in `src/pos/tspl.ts`; this module composes them, never reimplements.
import { buildTsplBytes, type calcLabelCapacity } from "../pos/tspl";
import type { BatchLabel } from "../pos/print";
import type { TsplConfig } from "../pos/tsplConfig";

export interface GeneratedRow {
  id: number; // local key for delete
  label: BatchLabel;
  itemId?: number; // undefined for custom (non-item) labels
  itemName: string;
}

export type LabelCapacity = ReturnType<typeof calcLabelCapacity>;

// ponytail: module-level counter; reset on remount is acceptable for batch UI
let rowIdSeq = 1;
export function nextRowId(): number {
  return rowIdSeq++;
}

// ── Building rows ────────────────────────────────────────────────────────────

/** Split a free-text textarea into the three label lines. Blank lines drop; overflow past line 3 joins. */
export function splitCustomLines(text: string): {
  line1?: string;
  line2?: string;
  line3?: string;
} {
  const lines = text.split("\n").map((l) => l.trim()).filter(Boolean);
  return {
    line1: lines[0] || undefined,
    line2: lines[1] || undefined,
    line3: lines.slice(2).join(" ") || undefined,
  };
}

interface ItemRowSpec {
  itemId: number;
  itemName: string;
  barcode: string;
  sku: string;
  line1: string;
  line2: string;
  count: number;
}

/** `count` copies of one item's label. Count is floored at 1 — a blank count field still adds one. */
export function buildItemRows(spec: ItemRowSpec): GeneratedRow[] {
  const n = Math.max(1, Math.floor(spec.count));
  return Array.from({ length: n }, () => ({
    id: nextRowId(),
    label: {
      barcode: spec.barcode,
      line1: spec.line1.trim() || undefined,
      line2: spec.line2.trim() || undefined,
      sku: spec.sku,
    },
    itemId: spec.itemId,
    itemName: spec.itemName,
  }));
}

/** `count` copies of one free-text label. Empty text yields no rows. */
export function buildFreeTextRows(text: string, count: number): GeneratedRow[] {
  if (!text.trim()) return [];
  const n = Math.max(1, Math.floor(count));
  const lines = splitCustomLines(text);
  return Array.from({ length: n }, () => ({
    id: nextRowId(),
    label: { ...lines },
    itemName: "Custom",
  }));
}

/** One row per generated sequence entry. */
export function buildSequenceRows(texts: string[]): GeneratedRow[] {
  return texts.map((text) => ({
    id: nextRowId(),
    label: { line1: text || undefined },
    itemName: "Custom",
  }));
}

// ── Capacity ─────────────────────────────────────────────────────────────────

/**
 * Does free text exceed what one label can hold? Counts a long line as the
 * several wrapped lines it will become, so a single 3-width line can overflow
 * a 2-line label. Empty text never overflows.
 */
export function textOverflows(text: string, capacity: LabelCapacity): boolean {
  if (!text.trim()) return false;
  const lines = text.split("\n").map((l) => l.trim()).filter(Boolean);
  let totalWrapped = 0;
  for (const line of lines) {
    if (line.length > capacity.maxCharsPerLine) return true;
    totalWrapped += Math.max(1, Math.ceil(line.length / capacity.maxCharsPerLine));
  }
  return totalWrapped > capacity.maxLines;
}

/** The dot-space one label cell leaves for text, used to pick an auto-fit font. */
export function fitArea(
  rollWidthMm: number,
  heightMm: number,
  cols: number,
  config: TsplConfig,
): { usableW: number; availH: number } {
  return {
    usableW: Math.floor((rollWidthMm * 8) / cols) - Math.round(config.sideMarginMm * 8) * 2,
    availH: Math.max(0, heightMm * 8 - Math.round(config.topMarginMm * 8)),
  };
}

// ── Shaping the print job ────────────────────────────────────────────────────

function labelKey(l: BatchLabel): string {
  return `${l.barcode ?? ""}\x00${l.line1 ?? ""}\x00${l.line2 ?? ""}\x00${l.line3 ?? ""}`;
}

/** Collapse *consecutive* identical labels into one entry with a repeat count. */
export function runLengthEncode(labels: BatchLabel[]): { label: BatchLabel; qty: number }[] {
  const runs: { label: BatchLabel; qty: number }[] = [];
  for (const l of labels) {
    const last = runs.at(-1);
    if (last && labelKey(last.label) === labelKey(l)) last.qty++;
    else runs.push({ label: l, qty: 1 });
  }
  return runs;
}

/** Group labels into rows of `cols`; the final strip may be short. */
export function chunkStrips(labels: BatchLabel[], cols: number): BatchLabel[][] {
  const strips: BatchLabel[][] = [];
  for (let i = 0; i < labels.length; i += Math.max(1, cols)) {
    strips.push(labels.slice(i, i + Math.max(1, cols)));
  }
  return strips;
}

/**
 * The raw TSPL byte payloads to send, one array per `printRaw` call.
 *
 * Always ONE job, whatever the column count — a job per strip floods the
 * spooler and that is what makes labels come out blank. Single-column batches
 * additionally run-length encode identical consecutive labels into `PRINT qty`.
 *
 * ponytail: multi-column batches repeat each strip's commands verbatim, so the
 * payload grows with the label count (~500 B per strip, against the 1 MB cap in
 * `cmd_print_raw`). Run-length encode strips too if batches ever get that big.
 */
export function buildTsplJobs(
  labels: BatchLabel[],
  cols: number,
  widthMm: number,
  heightMm: number,
  config: TsplConfig,
): number[][] {
  if (labels.length === 0) return [];
  if (cols === 1) {
    const runs = runLengthEncode(labels);
    return [
      buildTsplBytes(
        runs.map((r) => r.label),
        widthMm, heightMm, 1,
        runs.map((r) => r.qty),
        config,
      ),
    ];
  }
  return [buildTsplBytes(labels, widthMm, heightMm, cols, 1, config)];
}

/**
 * Collapse a batch to one print-history entry per item, carrying the copy
 * count. Custom (item-less) rows have nothing to attribute a print to and are
 * dropped. The first row's text wins for an item printed with varying lines.
 */
export function groupForRecord(rows: GeneratedRow[]): (GeneratedRow & { qty: number })[] {
  const grouped = new Map<number, GeneratedRow & { qty: number }>();
  for (const row of rows) {
    if (row.itemId == null) continue;
    const existing = grouped.get(row.itemId);
    if (existing) existing.qty += 1;
    else grouped.set(row.itemId, { ...row, qty: 1 });
  }
  return Array.from(grouped.values());
}
