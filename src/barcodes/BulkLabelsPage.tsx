/**
 * BulkLabelsPage — bulk barcode label generation (#/barcodes).
 *
 * Compose on the left (an item's label or custom text), review the batch on the
 * right, then Print (TSPL raw, PDF fallback) or Download PDF from the header.
 *
 * This file is layout and wiring. The logic lives beside it:
 *   - `labelJobs.ts`      pure batch groups, capacity, TSPL job shaping
 *   - `seed.ts`           the batch store (survives navigation) and seeding from other pages
 *   - `usePrintConfig.ts` printer/size/layout state + per-tab persistence
 *   - `usePrintBatch.ts`  printing and the print-history ledger
 */
import { useLayoutEffect, useMemo, useRef, useState } from "react";
import { Download, Printer, RotateCcw, X } from "lucide-react";
import { useQuery } from "@tanstack/react-query";
import { getItem, listBrands } from "../domain/items/api";
import type { Item, LabelPrintRecord } from "../domain/types";
import { BarcodeThumb } from "../components/ui/BarcodeThumb";
import { formatItemName } from "../domain/items/display";
import { Select } from "../components/ui/Select";
import { LOCKED_FORMAT, THERMAL_SIZES, type BatchLabel, type ThermalSize } from "../pos/print";
import { TsplLabelPreview } from "../pos/TsplLabelPreview";
import { Alert, Badge, Button, Card, Field, LoadError, PageHeader, Skeleton, TabsLegacy, recordLinkClass } from "../components/ui";
import { useShortcut } from "../lib/shortcuts";
import { useFocusShortcut } from "../lib/shortcuts/useFocusShortcut";
import { formatDateTime } from "../lib/date";
import { routes } from "../lib/routes";
import { toast } from "../lib/feedback/toast";
import { useCommitIdleCheckpoint, useIdleCheckpoint } from "../lib/security/useIdleCheckpoint";
import { getSetting, loadString } from "../lib/settings";
import { generateSimpleSequence, type SequenceType } from "./sequence";
import {
  chunkStrips, expandBatch, freeTextGroup, groupForRecord, itemGroup, labelCount, plural, sequenceGroup, splitCustomLines,
  stockLabelCopies, textOverflows, type BatchGroup,
} from "./labelJobs";
import { ITEM_PICKER_ID, ItemPicker } from "./ItemPicker";
import { LabelConfigurator } from "./LabelConfigurator";
import {
  MAX_LABELS_PER_ROW,
  PRINTER_PRESETS,
  usePrintConfig,
  type ComposeTab,
  type PrinterType,
} from "./usePrintConfig";
import { defaultLabelLines, seedLabels, useLabelBatch } from "./seed";
import { usePrintBatch } from "./usePrintBatch";

export function BulkLabelsPage() {
  const resume = useIdleCheckpoint("labels", routes.labels);
  const memory = resume?.fields;
  const [activeTab, setActiveTab] = useState<ComposeTab>(memory?.activeTab ?? "items");

  const config = usePrintConfig(activeTab, memory?.layouts);
  const { rollW, rollH, cols, tsplConfig, labelCapacity } = config;
  const { groups, sources, printed, unsaved, blockedOperation, add, setCopies, remove, clear } = useLabelBatch();
  const printing = usePrintBatch({
    printer: config.printer,
    sizeChoice: config.sizeChoice,
    labelsPerRow: config.labelsPerRow,
    cols,
    tsplConfig,
    defaultPrinterName: config.defaultPrinterName,
  });
  const { busy, history } = printing;
  const total = labelCount(groups);
  const labels = useMemo(() => expandBatch(groups), [groups]);

  // ── Item compose state ─────────────────────────────────────────────────────
  const [pickedItem, setPickedItem] = useState<Item | null>(null);
  const retainedId = pickedItem ? null : memory?.selectedItemId ?? null;
  const retainedItem = useQuery({
    queryKey: ["idle-resumed-item", retainedId],
    queryFn: () => getItem(retainedId!),
    enabled: retainedId !== null,
  });
  const selectedItem = pickedItem ?? (
    !retainedItem.isError && retainedItem.data?.id === retainedId && retainedItem.data.is_active ? retainedItem.data : null
  );
  const [count, setCount] = useState(memory?.count ?? 1);
  const [line1, setLine1] = useState(memory?.line1 ?? "");
  const [line2, setLine2] = useState(memory?.line2 ?? "");
  const [skuOverride, setSkuOverride] = useState(memory?.skuOverride ?? "");
  const copiesRef = useRef<HTMLInputElement>(null);
  const balanceCopies = selectedItem ? stockLabelCopies(selectedItem) : 0;
  const countError = count !== 0 && (!Number.isInteger(count) || count < 1 || count > 500)
    ? "Enter a whole number from 1 to 500."
    : undefined;

  // ── Custom compose state ───────────────────────────────────────────────────
  const [customMode, setCustomMode] = useState<"freetext" | "sequence">(memory?.customMode ?? "freetext");
  const [customText, setCustomText] = useState(memory?.customText ?? "");
  const [customCount, setCustomCount] = useState(memory?.customCount ?? 1);
  const [seqType, setSeqType] = useState<SequenceType>(memory?.seqType ?? "numeric");
  const [seqPrefix, setSeqPrefix] = useState(memory?.seqPrefix ?? "");
  const [seqSuffix, setSeqSuffix] = useState(memory?.seqSuffix ?? "");
  const [seqStart, setSeqStart] = useState(memory?.seqStart ?? 1);
  const [seqCount, setSeqCount] = useState(memory?.seqCount ?? 10);

  useLayoutEffect(() => {
    if (memory) {
      useLabelBatch.setState({
        groups: memory.groups, printed: memory.printed, blockedOperation: memory.operation, sources: [], unsaved: [],
      });
    }
  }, [memory]);

  useCommitIdleCheckpoint("labels", routes.labels, resume, () => {
    const batch = useLabelBatch.getState();
    const operation = printing.operation.current ?? batch.blockedOperation;
    const layouts = config.captureLayouts();
    const selectedItemId = pickedItem?.id ?? retainedId;
    const dirty = selectedItemId !== null || count !== 1 || line1 !== "" || line2 !== "" || skuOverride !== ""
      || activeTab !== "items" || customMode !== "freetext" || customText !== "" || customCount !== 1
      || seqType !== "numeric" || seqPrefix !== "" || seqSuffix !== "" || seqStart !== 1 || seqCount !== 10;
    if (!dirty && batch.groups.length === 0 && !operation && Object.keys(layouts).length === 0) return null;
    return {
      activeTab, selectedItemId, count, line1, line2, skuOverride, customMode, customText, customCount,
      seqType, seqPrefix, seqSuffix, seqStart, seqCount, layouts, operation, interruptedWrite: operation !== null,
      printed: batch.printed,
      groups: batch.groups.map(({ id, itemId, itemName, copies, labels }) => ({
        id, itemId, itemName, copies,
        labels: labels.map(({ barcode, sku, line1, line2, line3 }) => ({ barcode, sku, line1, line2, line3 })),
      })),
    };
  });

  const brandsQuery = useQuery({
    queryKey: ["bulk-labels-brands"],
    queryFn: () => listBrands(),
    staleTime: 60_000,
  });
  const brands = useMemo(() => brandsQuery.data ?? [], [brandsQuery.data]);
  // The shop name fills line 1 of items without their own label line.
  const shopNameQuery = useQuery({
    queryKey: ["setting", "shop_name"],
    queryFn: () => loadString(getSetting, "shop_name"),
    staleTime: 60_000,
  });
  const shopName = shopNameQuery.data ?? "";

  const queuedCounts = useMemo(() => new Map(groupForRecord(groups).map((g) => [g.itemId, g.qty])), [groups]);

  /** Committing an item fills its label text once; later edits to the lines stick. */
  function commitItem(item: Item) {
    const text = defaultLabelLines(item, shopName, brands);
    setPickedItem(item);
    setLine1(text.line1);
    setLine2(text.line2);
    setSkuOverride(item.sku_code);
    copiesRef.current?.focus();
    copiesRef.current?.select();
  }

  // ── Add actions ────────────────────────────────────────────────────────────
  function queue(group: BatchGroup) {
    if (useLabelBatch.getState().blockedOperation) return;
    add([group]);
    const n = labelCount([group]);
    toast.success(`Added ${n} label${plural(n)} to the batch.`);
  }

  function addToList() {
    if (countError) return;
    if (!selectedItem?.barcode) {
      toast.warning("Pick an item with a barcode first.");
      return;
    }
    queue(itemGroup({
      itemId: selectedItem.id,
      itemName: formatItemName(selectedItem, brands),
      barcode: selectedItem.barcode,
      sku: skuOverride.trim() || selectedItem.sku_code,
      line1,
      line2,
      count,
    }));
  }

  const sequenceTexts = (n: number) =>
    generateSimpleSequence({ type: seqType, prefix: seqPrefix, suffix: seqSuffix, start: seqStart, count: n });

  function addCustomSequence() {
    const texts = sequenceTexts(Math.max(1, Math.floor(seqCount)));
    // Auto-fit to the longest entry so multi-digit numbers don't clip.
    config.autoFit(texts.reduce((a, b) => (b.length > a.length ? b : a), ""), "fill");
    queue(sequenceGroup(texts));
  }

  function autoFitCurrent() {
    if (customMode === "freetext") {
      // Free text: tallest font that fits; wordWrap handles width.
      config.autoFit(customText.split("\n").map((l) => l.trim()).find(Boolean) ?? "", "wrap");
    } else {
      // Sequence: fill the label with the last (widest) entry.
      const seq = sequenceTexts(Math.max(seqCount, 1));
      config.autoFit(seq[seq.length - 1] ?? "", "fill");
    }
  }

  // ── Shortcuts ──────────────────────────────────────────────────────────────
  useFocusShortcut({ key: "F2", selector: `#${ITEM_PICKER_ID}`, description: "Focus item picker" });
  useShortcut({ key: "F5", scope: "page", description: "Refresh history", onMatch: () => { void history.refetch(); } });
  useShortcut({
    key: "F6", scope: "page", allowInInputs: true, description: "Add to batch",
    onMatch: () => { if (activeTab === "items" && selectedItem?.barcode) addToList(); },
  });
  useShortcut({
    key: "F9", scope: "page", allowInInputs: true, description: "Print labels",
    onMatch: () => { void printing.handlePrint(); },
  });

  function loadRecordConfig(record: LabelPrintRecord) {
    config.applySection({
      ...(record.printer ? { printer: record.printer as PrinterType } : {}),
      ...(record.labelSize ? { sizeChoice: record.labelSize } : {}),
      ...(record.labelsPerRow != null ? { labelsPerRow: record.labelsPerRow } : {}),
      ...(record.tsplConfig ? { tsplConfig: safeParse(record.tsplConfig) } : {}),
    });
  }

  // ── Preview ────────────────────────────────────────────────────────────────
  const customPreview: BatchLabel | null =
    customMode === "sequence"
      ? (sequenceTexts(1)[0] ? { line1: sequenceTexts(1)[0] } : null)
      : (customText.trim() ? splitCustomLines(customText) : null);
  const previewLabel: BatchLabel | null =
    activeTab === "items"
      ? (selectedItem?.barcode
          ? {
              barcode: selectedItem.barcode,
              line1: line1.trim() || undefined,
              line2: line2.trim() || undefined,
              sku: skuOverride.trim() || selectedItem.sku_code,
            }
          : null)
      : customPreview;

  const customOverflows = textOverflows(customText, labelCapacity);
  const sizeLabel = (p: string | number) =>
    config.printer === "thermal" && THERMAL_SIZES[p as ThermalSize]
      ? THERMAL_SIZES[p as ThermalSize].label
      : `${p}${config.printer === "laser-a4" ? " per sheet" : " mm"}`;

  return (
    <div className="flex min-h-0 flex-1 flex-col gap-3 overflow-auto">
      <PageHeader
        title="Barcode labels"
        titleAddon={<Badge variant="muted" size="sm" className="font-mono">{LOCKED_FORMAT}</Badge>}
        description="Prepare and print product labels for supported printers."
        actions={
          <>
            <Button type="button" size="sm" variant="outline" icon={Download}
              onClick={() => void printing.handleDownload()} disabled={total === 0 || busy || !!blockedOperation}>
              Download PDF
            </Button>
            <Button type="button" size="sm" icon={Printer} shortcut="F9" loading={busy}
              onClick={() => void printing.handlePrint()} disabled={total === 0 || busy || !!blockedOperation}>
              {printed ? "Reprint" : "Print"} {total} label{plural(total)}
            </Button>
          </>
        }
      />

      {blockedOperation && (
        <Alert variant="warning" title="Check the interrupted label batch">
          {blockedOperation === "print" ? "Some labels may already have reached the printer."
            : blockedOperation === "download" ? "A PDF may already have downloaded."
            : "Labels may already have printed or downloaded. Some history rows may have saved."}
          {" "}Check the output and print history, then clear this batch. It cannot be sent or retried again.
        </Alert>
      )}
      {printing.printError && (
        <Alert variant="destructive" role="alert">
          <div className="flex items-center justify-between gap-3">
            <span>{printing.printError}</span>
            <Button type="button" size="icon-xs" variant="ghost" icon={X} aria-label="Dismiss" onClick={printing.clearPrintError} />
          </div>
        </Alert>
      )}
      {unsaved.length > 0 && (
        <Alert variant="warning" role="status">
          <div className="flex items-center justify-between gap-3">
            <span>Printed, but history not saved.</span>
            <Button type="button" size="xs" variant="outline" onClick={() => void printing.retrySave()} disabled={busy || !!blockedOperation}>
              Retry save
            </Button>
          </div>
        </Alert>
      )}

      <div className="grid gap-4 lg:grid-cols-12">
        {/* LEFT: compose — 5 cols */}
        <Card as="section" depth="flat" className="space-y-3 bg-card p-4 lg:col-span-5">
          <h3 className="text-sm font-semibold text-foreground">Compose label</h3>

          <TabsLegacy
            ariaLabel="Label kind"
            items={[{ id: "items", label: "Items" }, { id: "custom", label: "Custom" }]}
            value={activeTab}
            onChange={setActiveTab}
          />

          {activeTab === "items" && (
            <>
              {shopNameQuery.error && (
                <LoadError compact error={shopNameQuery.error} onRetry={() => void shopNameQuery.refetch()}
                  title="Shop name unavailable: line 1 is blank for items without their own label line" />
              )}
              {brandsQuery.error && (
                <LoadError compact error={brandsQuery.error} onRetry={() => void brandsQuery.refetch()}
                  title="Brands unavailable: label names leave out the brand" />
              )}
              <div className="space-y-1.5">
                <span className="text-xs font-medium text-muted-foreground">Item</span>
                <ItemPicker brands={brands} onCommit={commitItem} queuedCounts={queuedCounts} />
                {selectedItem && (
                  <p className="text-xs text-muted-foreground">Selected: {formatItemName(selectedItem, brands)}</p>
                )}
                {retainedId !== null && !selectedItem && (
                  <p role="status" className="text-xs text-muted-foreground">
                    {retainedItem.isPending ? `Checking item #${retainedId}…` : `Item #${retainedId} unavailable. Pick another item.`}
                  </p>
                )}
              </div>

              <div className="grid grid-cols-2 gap-3">
                <Field label="Copies" error={countError} hint="One label per copy, not per unit of stock measure.">
                  <input ref={copiesRef} type="number" min={1} max={500} step={1} value={count || ""}
                    onChange={(e) => setCount(e.target.value === "" ? 0 : Number(e.target.value))}
                    onKeyDown={(e) => { if (e.key === "Enter") { e.preventDefault(); addToList(); } }}
                    className="input w-full" />
                </Field>
                <Field label="Barcode">
                  <input type="text" value={selectedItem?.barcode ?? ""} readOnly placeholder="(auto from item)"
                    className="input w-full cursor-not-allowed bg-muted font-mono text-muted-foreground" />
                </Field>
              </div>
              {balanceCopies > 0 && balanceCopies <= 500 && (
                <Button type="button" variant="outline" size="xs" onClick={() => setCount(balanceCopies)}>
                  Use stock count ({balanceCopies} label{plural(balanceCopies)})
                </Button>
              )}

              <div className="grid grid-cols-2 gap-3">
                <Field label="Line 1">
                  <input type="text" value={line1} onChange={(e) => setLine1(e.target.value)}
                    placeholder="Group and variation" className="input w-full" />
                </Field>
                <Field label="Line 2">
                  <input type="text" value={line2} onChange={(e) => setLine2(e.target.value)}
                    placeholder="Price and label text" className="input w-full" />
                </Field>
              </div>

              <Field label="SKU">
                <input type="text" value={skuOverride} onChange={(e) => setSkuOverride(e.target.value)}
                  placeholder={selectedItem?.sku_code ?? "SKU code"} className="input w-full" />
              </Field>
            </>
          )}

          {activeTab === "custom" && (
            <>
              <TabsLegacy
                ariaLabel="Custom label mode"
                items={[{ id: "freetext", label: "Free text" }, { id: "sequence", label: "Sequence" }]}
                value={customMode}
                onChange={setCustomMode}
              />

              {customMode === "freetext" && (
                <div className="space-y-3">
                  <Field label="Text">
                    <textarea
                      value={customText}
                      onChange={(e) => setCustomText(e.target.value)}
                      placeholder="Type label text here... (each line becomes a label line)"
                      rows={4}
                      className="input w-full resize-none"
                    />
                  </Field>
                  <p className="text-xs text-muted-foreground">
                    Capacity: {labelCapacity.maxCharsPerLine} chars/line, {labelCapacity.maxLines} lines max at font {tsplConfig.font}
                  </p>
                  {customOverflows && (
                    <p className="text-xs text-destructive">
                      Text exceeds label capacity ({labelCapacity.maxCharsPerLine} chars/line, {labelCapacity.maxLines} lines max)
                    </p>
                  )}
                  <Field label="Count">
                    <input type="number" min={1} max={500} value={customCount || ""}
                      onChange={(e) => setCustomCount(e.target.value === "" ? 0 : Number(e.target.value))}
                      className="input w-full" />
                  </Field>
                </div>
              )}

              {customMode === "sequence" && (
                <div className="space-y-3">
                  <Field label="Sequence type">
                    <Select value={seqType} onChange={(e) => setSeqType(e.target.value as SequenceType)} size="md"
                      options={[
                        { value: "numeric", label: "Numbers (1, 2, 3...)" },
                        { value: "lowercase", label: "Lowercase (a, b, c...)" },
                        { value: "uppercase", label: "Uppercase (A, B, C...)" },
                      ]} />
                  </Field>
                  <div className="grid grid-cols-2 gap-3">
                    <Field label="Prefix">
                      <input type="text" value={seqPrefix} onChange={(e) => setSeqPrefix(e.target.value)}
                        placeholder="e.g. SKU-" className="input w-full" />
                    </Field>
                    <Field label="Suffix">
                      <input type="text" value={seqSuffix} onChange={(e) => setSeqSuffix(e.target.value)}
                        placeholder="e.g. -A" className="input w-full" />
                    </Field>
                  </div>
                  <div className="grid grid-cols-2 gap-3">
                    <Field label="Start">
                      <input type="number" min={1} value={seqStart}
                        onChange={(e) => setSeqStart(Number(e.target.value) || 1)} className="input w-full" />
                    </Field>
                    <Field label="Count">
                      <input type="number" min={1} max={500} value={seqCount || ""}
                        onChange={(e) => setSeqCount(e.target.value === "" ? 0 : Number(e.target.value))}
                        className="input w-full" />
                    </Field>
                  </div>
                </div>
              )}
            </>
          )}

          {/* Printer and layout: one summary line, open to change. */}
          <details className="rounded-md border border-border">
            <summary className="cursor-pointer px-3 py-2 text-sm text-foreground">
              {config.printer === "thermal" ? "Thermal" : "Laser (A4 sheet)"} · {sizeLabel(config.sizeChoice)}
              {config.printer === "thermal" && ` · ${config.labelsPerRow} per row`}
              <span className="text-muted-foreground"> · {config.defaultPrinterName ?? "no default label printer"}</span>
            </summary>
            <div className="grid grid-cols-2 gap-3 border-t border-border p-3 sm:grid-cols-3">
              <Field label="Printer">
                <Select
                  value={config.printer}
                  onChange={(e) => config.setPrinter(e.target.value as PrinterType)}
                  options={[
                    { value: "thermal", label: "Thermal" },
                    { value: "laser-a4", label: "Laser (A4 sheet)" },
                  ]}
                  size="md"
                />
              </Field>
              <Field label={config.printer === "thermal" ? "Label size" : "Labels per A4"}>
                <Select
                  value={config.sizeChoice}
                  onChange={(e) => config.setSizeChoice(e.target.value)}
                  options={PRINTER_PRESETS[config.printer].map((p) => ({ value: String(p), label: sizeLabel(p) }))}
                  size="md"
                />
              </Field>
              {config.printer === "thermal" && (
                <div className="space-y-1.5">
                  <span className="text-xs font-medium text-muted-foreground">Labels per row</span>
                  <div className="flex gap-1" role="radiogroup" aria-label="Labels per row">
                    {Array.from({ length: MAX_LABELS_PER_ROW }, (_, i) => i + 1).map((n) => (
                      <Button key={n} type="button" size="sm"
                        variant={config.labelsPerRow === n ? "default" : "outline"}
                        aria-pressed={config.labelsPerRow === n}
                        onClick={() => config.setLabelsPerRow(n)}>
                        {n}
                      </Button>
                    ))}
                  </div>
                </div>
              )}
            </div>
          </details>

          {config.printer === "thermal" && rollW < 100 && (
            <p className="text-xs text-muted-foreground">
              {rollW < 40 ? "PDF for this size prints the barcode and SKU only."
                : "PDF for this size prints the first text line only. Use direct thermal printing for both lines."}
            </p>
          )}

          <LabelConfigurator
            config={tsplConfig}
            onChange={config.setTsplConfig}
            onReset={config.resetTspl}
            onAutoFit={autoFitCurrent}
            rollWidthMm={rollW}
            heightMm={rollH}
            cols={cols}
            previewLabel={previewLabel}
            emptyHint={activeTab === "items" ? "Pick an item to preview" : "Enter text to preview"}
          />

          {/* Add to batch */}
          {activeTab === "items" && (
            <Button type="button" variant="default" onClick={addToList}
              disabled={!selectedItem?.barcode || !!countError || !!blockedOperation} shortcut="F6" className="w-full">
              + Add {Math.max(1, count)} label{plural(Math.max(1, count))} to batch
            </Button>
          )}
          {activeTab === "custom" && customMode === "freetext" && (
            <Button type="button" variant="default"
              onClick={() => { const g = freeTextGroup(customText, customCount); if (g) queue(g); }}
              disabled={!customText.trim() || customOverflows || !!blockedOperation} className="w-full">
              + Add {Math.max(1, customCount)} custom label{plural(Math.max(1, customCount))} to batch
            </Button>
          )}
          {activeTab === "custom" && customMode === "sequence" && (
            <Button type="button" variant="default" onClick={addCustomSequence}
              disabled={seqCount < 1 || !!blockedOperation} className="w-full">
              + Add {Math.max(1, seqCount)} sequence label{plural(Math.max(1, seqCount))} to batch
            </Button>
          )}
        </Card>

        {/* RIGHT: batch + preview + history — 7 cols */}
        <section className="space-y-4 lg:col-span-7">
          <Card depth="flat" className="space-y-3 bg-card p-4">
            <div className="flex items-center justify-between">
              <div>
                <h3 className="text-sm font-semibold text-foreground">
                  Batch{" "}
                  <span className="font-normal text-muted-foreground">
                    — {groups.length} item{plural(groups.length)} · {total} label{plural(total)}
                    {sources.length > 0 && ` · from ${sources.join(", ")}`}
                  </span>
                </h3>
              </div>
              {(groups.length > 0 || blockedOperation) && (
                <Button type="button" size="sm" variant="secondary" onClick={clear}>
                  Clear all
                </Button>
              )}
            </div>

            <div className="max-h-[320px] overflow-y-auto rounded-md border border-border bg-background">
              {groups.length === 0 ? (
                <p className="p-4 text-center text-xs text-muted-foreground">
                  Add labels from the left or from an inward bill
                </p>
              ) : (
                <table className="w-full text-left text-xs">
                  <thead className="sticky top-0 border-b border-border bg-background text-muted-foreground">
                    <tr>
                      <th className="px-2.5 py-1.5 font-medium">Label</th>
                      <th className="font-medium">Item</th>
                      <th className="w-24 font-medium">Copies</th>
                      <th className="font-medium">Line 1 / 2</th>
                      <th className="w-10"><span className="sr-only">Remove</span></th>
                    </tr>
                  </thead>
                  <tbody>
                    {groups.map((g) => (
                      <tr key={g.id} className="border-b border-border hover:bg-muted/50">
                        <td className="px-2.5 py-1.5">
                          {g.labels[0].barcode ? (
                            <>
                              <BarcodeThumb value={g.labels[0].barcode} containerWidth={80} containerHeight={28} />
                              <div className="mt-0.5 font-mono text-xs text-muted-foreground">{g.labels[0].barcode}</div>
                            </>
                          ) : (
                            <div className="font-mono text-xs text-muted-foreground">{groupText(g)}</div>
                          )}
                        </td>
                        <td className="py-1.5 text-foreground">
                          {g.itemId != null ? (
                            <a href={routes.item(g.itemId)} className={recordLinkClass}>{g.itemName}</a>
                          ) : g.itemName}
                        </td>
                        <td className="py-1.5">
                          <input type="number" min={1} max={500} value={g.copies} aria-label={`Copies of ${g.itemName}`} disabled={!!blockedOperation}
                            onChange={(e) => { const n = Math.floor(Number(e.target.value)); if (n >= 1) setCopies(g.id, n); }}
                            className="input h-8 w-20" />
                        </td>
                        <td className="py-1.5 text-muted-foreground">
                          {g.itemId != null ? [g.labels[0].line1, g.labels[0].line2].filter(Boolean).join(" / ") || "—" : "—"}
                        </td>
                        <td className="py-1.5 pr-1.5 text-right">
                          <Button type="button" size="icon-xs" variant="ghost" icon={X}
                            aria-label={`Remove ${g.itemName}`} disabled={!!blockedOperation} onClick={() => remove(g.id)} />
                        </td>
                      </tr>
                    ))}
                  </tbody>
                </table>
              )}
            </div>
          </Card>

          <BatchPreview labels={labels} rollWidthMm={rollW} heightMm={rollH} cols={cols} config={tsplConfig} />

          <Card depth="flat" className="space-y-3 bg-card p-4">
            <div className="flex items-center justify-between">
              <h3 className="text-sm font-semibold text-foreground">Recent prints</h3>
              <Button type="button" size="sm" variant="secondary" onClick={() => void history.refetch()}
                disabled={history.isFetching} shortcut="F5">
                Refresh
              </Button>
            </div>
            {history.error ? (
              <LoadError error={history.error} title="Couldn't load print history" onRetry={() => void history.refetch()} />
            ) : (
              <div className="max-h-[320px] overflow-y-auto rounded-md border border-border bg-background">
                {history.isLoading ? (
                  <div role="status" aria-live="polite" aria-label="Loading print history" className="space-y-2 p-3">
                    <Skeleton className="h-6 w-full" />
                    <Skeleton className="h-6 w-11/12" />
                    <Skeleton className="h-6 w-10/12" />
                  </div>
                ) : !history.data?.length ? (
                  <p className="p-4 text-center text-xs text-muted-foreground">No print history yet.</p>
                ) : (
                  <div className="divide-y divide-border">
                    {history.data.map((row) => (
                      <div key={row.id} className="flex items-center justify-between gap-3 px-3 py-2 hover:bg-muted/50">
                        <div className="min-w-0">
                          <a href={routes.item(row.itemId)} className={`${recordLinkClass} truncate text-xs font-medium`}>
                            {row.itemName}
                          </a>
                          <p className="text-xs text-muted-foreground">
                            {formatDateTime(row.createdAt)}{row.userName ? ` · ${row.userName}` : ""}
                          </p>
                          <p className="font-mono text-xs text-muted-foreground">
                            {row.barcode} · qty {row.qty}{row.printer ? ` · ${row.printer}` : ""}{row.labelSize ? ` · ${row.labelSize}` : ""}
                          </p>
                          {(row.line1 || row.line2) && (
                            <p className="max-w-[240px] truncate font-mono text-xs text-muted-foreground">
                              {[row.line1, row.line2].filter(Boolean).join(" · ")}
                            </p>
                          )}
                        </div>
                        <div className="flex shrink-0 gap-1.5">
                          <Button type="button" size="sm" variant="secondary" icon={Printer} disabled={busy}
                            onClick={() => {
                              loadRecordConfig(row);
                              toast.info(`Loaded config from "${row.itemName}" print — review and Print when ready.`);
                            }}>
                            Load config
                          </Button>
                          <Button type="button" size="sm" variant="outline" icon={RotateCcw} disabled={busy || !!blockedOperation}
                            onClick={() => {
                              loadRecordConfig(row);
                              void seedLabels(
                                [{ item_id: row.itemId, qty: row.qty, line1: row.line1, line2: row.line2 }],
                                `reprint of ${row.itemName}`,
                              );
                            }}>
                            Reprint
                          </Button>
                        </div>
                      </div>
                    ))}
                  </div>
                )}
              </div>
            )}
          </Card>
        </section>
      </div>
    </div>
  );
}

// ── Local layout helpers ─────────────────────────────────────────────────────

/** A custom group's text: its one label, or a sequence run's first and last. */
function groupText(g: BatchGroup): string {
  const text = (l: BatchLabel) => [l.line1, l.line2, l.line3].filter(Boolean).join(" · ");
  if (g.labels.length === 1) return text(g.labels[0]) || "(empty)";
  return `${text(g.labels[0])} … ${text(g.labels[g.labels.length - 1])} (${g.labels.length})`;
}

/** The whole batch as it will come off the roll, capped at a readable number of strips. */
function BatchPreview({
  labels, rollWidthMm, heightMm, cols, config,
}: {
  labels: BatchLabel[];
  rollWidthMm: number;
  heightMm: number;
  cols: number;
  config: React.ComponentProps<typeof TsplLabelPreview>["config"];
}) {
  // Each cell fits inside the right panel; panel ≈ 580px minus padding.
  const cellW = Math.floor(560 / cols);
  const cellH = Math.round(cellW * (heightMm / (rollWidthMm / cols)));
  const MAX_STRIPS = 8;
  const visibleStrips = chunkStrips(labels, cols).slice(0, MAX_STRIPS);
  const hiddenCount = labels.length - visibleStrips.length * cols;

  return (
    <Card depth="raised" className="space-y-3 bg-surface-raised p-4">
      <div className="mb-2 flex items-center justify-between">
        <h3 className="text-sm font-semibold text-foreground">
          Print preview
          <span className="ml-1.5 font-normal text-muted-foreground text-xs">
            — actual TSPL layout, {rollWidthMm / cols} × {heightMm} mm cell
          </span>
        </h3>
      </div>

      {labels.length === 0 ? (
        <div style={{ height: cellH || 160 }}
          className="flex items-center justify-center rounded-md border border-dashed border-border bg-background">
          <p className="text-center text-xs text-muted-foreground">Add labels to the batch to preview</p>
        </div>
      ) : (
        <div className="max-h-[480px] overflow-y-auto space-y-1 rounded-md border border-border bg-background p-2">
          {visibleStrips.map((strip, si) => (
            <div key={si} className="flex" style={{ gap: 2 }}>
              {Array.from({ length: cols }, (_, ci) =>
                strip[ci] ? (
                  <TsplLabelPreview key={ci} label={strip[ci]}
                    rollWidthMm={rollWidthMm} heightMm={heightMm} labelsPerRow={cols}
                    config={config} displayWidth={cellW} />
                ) : (
                  <div key={ci} style={{ width: cellW, height: cellH }}
                    className="rounded border border-dashed border-border bg-muted/20" />
                ),
              )}
            </div>
          ))}
          {hiddenCount > 0 && (
            <p className="py-1 text-center text-xs text-muted-foreground">
              +{hiddenCount} more label{plural(hiddenCount)} not shown
            </p>
          )}
        </div>
      )}
    </Card>
  );
}

function safeParse(json: string) {
  try {
    return JSON.parse(json);
  } catch {
    return undefined;
  }
}
