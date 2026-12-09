// Pure label-batch logic for BulkLabelsPage: turning inputs into batch groups,
// checking they fit the physical label, and shaping the batch into the exact
// TSPL print jobs sent over `ipc.printRaw`.
//
// Nothing here touches React or IPC — the page's decisions live here so they
// can be asserted directly. Geometry constants (dots per mm, font metrics)
// stay in `src/pos/tspl.ts`; this module composes them, never reimplements.
import { buildTsplBytes, type calcLabelCapacity } from "../pos/tspl";
import type { BatchLabel } from "../pos/print";
import type { TsplConfig } from "../pos/tsplConfig";
import type { Item } from "../domain/types";
import { formatRupeesFromPaise } from "../lib/money";

type LabelRate = Partial<Pick<Item, "retail_price_paise" | "sell_unit" | "unit_label">> & {
  has_catalogue_rate?: boolean;
  catalogue_rate_milli?: number | null;
  price_basis?: string;
};

export function labelPrice(item: LabelRate): string {
  if (item.has_catalogue_rate !== true || item.catalogue_rate_milli == null ||
      item.retail_price_paise == null || !Number.isSafeInteger(item.retail_price_paise)) return "";
  const unit = item.price_basis === "sqft" && item.sell_unit === "pc"
    ? "sheet"
    : item.sell_unit || item.unit_label || "piece";
  // The paise cache is already per sell unit. Keep the currency prefix printable by bitmap fonts.
  return `${formatRupeesFromPaise(item.retail_price_paise).replace("₹", "Rs ")} /${unit}`;
}

/** Whole sell units in a stock balance, not a count of square feet or other basis units. */
export function stockLabelCopies(item: Pick<Item, "current_qty"> & { measure?: number | null }): number {
  const measureMilli = Math.round((item.measure ?? 1) * 1000);
  if (!Number.isFinite(item.current_qty) || !Number.isFinite(measureMilli) || measureMilli <= 0) return 0;
  return Math.max(0, Math.floor(Math.round(item.current_qty * 1000) / measureMilli));
}

/** One batch entry: an item's label, a free-text label or a sequence run. Each label prints `copies` times. */
export interface BatchGroup {
  id: number; // local key for edit/remove
  labels: BatchLabel[];
  copies: number;
  itemId?: number; // undefined for custom (non-item) labels
  itemName: string;
}

export type LabelCapacity = ReturnType<typeof calcLabelCapacity>;

// ponytail: module-level counter; ids only need to be unique within the batch
let groupIdSeq = 1;
const nextGroupId = () => groupIdSeq++;

// ── Building groups ────────────────────────────────────────────────────────────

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

const atLeastOne = (n: number) => Math.max(1, Math.floor(n) || 0);

/** `count` copies of one item's label. Count is floored at 1 — a blank count field still adds one. */
export function itemGroup(spec: ItemRowSpec): BatchGroup {
  return {
    id: nextGroupId(),
    labels: [{ barcode: spec.barcode, line1: spec.line1.trim() || undefined, line2: spec.line2.trim() || undefined, sku: spec.sku }],
    copies: atLeastOne(spec.count),
    itemId: spec.itemId,
    itemName: spec.itemName,
  };
}

/** `count` copies of one free-text label. Empty text yields nothing. */
export function freeTextGroup(text: string, count: number): BatchGroup | null {
  if (!text.trim()) return null;
  return { id: nextGroupId(), labels: [splitCustomLines(text)], copies: atLeastOne(count), itemName: "Custom" };
}

/** A sequence run: one label per entry. */
export function sequenceGroup(texts: string[]): BatchGroup {
  return { id: nextGroupId(), labels: texts.map((t) => ({ line1: t || undefined })), copies: 1, itemName: "Sequence" };
}

// ── The batch ────────────────────────────────────────────────────────────────

export const plural = (n: number) => (n === 1 ? "" : "s");

export const labelCount = (groups: readonly BatchGroup[]): number =>
  groups.reduce((n, g) => n + g.labels.length * g.copies, 0);

/** Every label in print order: each group's labels, each repeated `copies` times. */
export function expandBatch(groups: readonly BatchGroup[]): BatchLabel[] {
  return groups.flatMap((g) => g.labels.flatMap((l) => Array<BatchLabel>(g.copies).fill(l)));
}

const sameLabel = (a: BatchLabel, b: BatchLabel) => labelKey(a) === labelKey(b) && a.sku === b.sku;

/** New groups go on top, in order; an item label already queued with the same text gains the copies instead. */
export function mergeGroups(batch: readonly BatchGroup[], incoming: readonly BatchGroup[]): BatchGroup[] {
  const next = [...batch];
  const fresh: BatchGroup[] = [];
  for (const g of incoming) {
    const same = (b: BatchGroup) => g.itemId != null && b.itemId === g.itemId && sameLabel(b.labels[0], g.labels[0]);
    const i = next.findIndex(same);
    const j = fresh.findIndex(same);
    if (i >= 0) next[i] = { ...next[i], copies: next[i].copies + g.copies };
    else if (j >= 0) fresh[j] = { ...fresh[j], copies: fresh[j].copies + g.copies };
    else fresh.push(g);
  }
  return [...fresh, ...next];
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
 * One print-history entry per item, carrying its label count. Custom labels
 * have nothing to attribute a print to and are dropped. The first group's text
 * wins for an item queued with varying lines.
 */
export function groupForRecord(groups: readonly BatchGroup[]): { itemId: number; label: BatchLabel; qty: number }[] {
  const byItem = new Map<number, { itemId: number; label: BatchLabel; qty: number }>();
  for (const g of groups) {
    if (g.itemId == null) continue;
    const qty = g.labels.length * g.copies;
    const hit = byItem.get(g.itemId);
    if (hit) hit.qty += qty;
    else byItem.set(g.itemId, { itemId: g.itemId, label: g.labels[0], qty });
  }
  return [...byItem.values()];
}
