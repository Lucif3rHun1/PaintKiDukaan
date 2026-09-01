/**
 * BulkLabelsPage — bulk barcode label generation.
 *
 * Workflow:
 *   1. Pick an item (barcode auto-fills from item.barcode, locked per master plan §7).
 *   2. Tweak the label count + 2 text lines.
 *   3. Choose printer type + label size.
 *   4. Preview the live label on the right.
 *   5. "Add to list" pushes N copies onto the batch.
 *   6. Bottom actions: Download PDF / Print (TSPL raw, PDF fallback).
 *
 * Bulk list is component-state (not persisted to DB) — re-decision v1.
 *
 * This file is layout and wiring. The logic lives beside it:
 *   - `labelJobs.ts`     pure row building, capacity, TSPL job shaping
 *   - `usePrintConfig.ts` printer/size/layout state + per-tab persistence
 *   - `useLabelBatch.ts`  the queue, printing, and the print-history ledger
 */
import { useEffect, useMemo, useRef, useState } from "react";
import { Printer } from "lucide-react";
import { useQuery } from "@tanstack/react-query";
import { getSetting, listBrands, listItems } from "../domain/items/api";
import type { LabelPrintRecord } from "../domain/types";
import { BarcodeThumb } from "../components/ui/BarcodeThumb";
import { formatItemName } from "../domain/items/display";
import { Select } from "../components/ui/Select";
import { LOCKED_FORMAT, THERMAL_SIZES, type BatchLabel, type ThermalSize } from "../pos/print";
import { TsplLabelPreview } from "../pos/TsplLabelPreview";
import { Alert, Badge, Button, Card, Skeleton } from "../components/ui";
import { useShortcut } from "../lib/shortcuts";
import { useFocusShortcut } from "../lib/shortcuts/useFocusShortcut";
import { extractError } from "../lib/extractError";
import { generateSimpleSequence, type SequenceType } from "./sequence";
import { chunkStrips, splitCustomLines, textOverflows } from "./labelJobs";
import { ItemPicker } from "./ItemPicker";
import { LabelConfigurator } from "./LabelConfigurator";
import {
  MAX_LABELS_PER_ROW,
  PRINTER_PRESETS,
  usePrintConfig,
  type ComposeTab,
  type PrinterType,
} from "./usePrintConfig";
import { useLabelBatch } from "./useLabelBatch";

const INPUT_CLASS =
  "w-full rounded-md border border-border bg-background px-2.5 py-2 text-sm text-foreground outline-none focus:border-primary focus:ring-2 focus:ring-primary/20";

export function BulkLabelsPage() {
  const [activeTab, setActiveTab] = useState<ComposeTab>("items");

  const config = usePrintConfig(activeTab);
  const { rollW, rollH, cols, tsplConfig, labelCapacity } = config;
  const batchState = useLabelBatch({
    printer: config.printer,
    sizeChoice: config.sizeChoice,
    labelsPerRow: config.labelsPerRow,
    cols,
    tsplConfig,
    defaultPrinterName: config.defaultPrinterName,
  });
  const { batch, actionMsg, setActionMsg, busy } = batchState;

  // ── Item compose state ─────────────────────────────────────────────────────
  const [selectedItemId, setSelectedItemId] = useState<number | "">("");
  const [count, setCount] = useState<number>(1);
  const [line1, setLine1] = useState("");
  const [line2, setLine2] = useState("");
  const [skuOverride, setSkuOverride] = useState("");
  const shopNameRef = useRef(""); // ponytail: ref avoids re-triggering auto-fill on async load

  // ── Custom compose state ───────────────────────────────────────────────────
  const [customMode, setCustomMode] = useState<"freetext" | "sequence">("freetext");
  const [customText, setCustomText] = useState("");
  const [customCount, setCustomCount] = useState(1);
  const [seqType, setSeqType] = useState<SequenceType>("numeric");
  const [seqPrefix, setSeqPrefix] = useState("");
  const [seqSuffix, setSeqSuffix] = useState("");
  const [seqStart, setSeqStart] = useState(1);
  const [seqCount, setSeqCount] = useState(10);

  // Items refetch on every mount + window focus so the picker always reflects
  // the latest items.barcode values (e.g. after editing from ItemList).
  const itemsQuery = useQuery({
    queryKey: ["bulk-labels-items"],
    queryFn: () => listItems({ limit: 500 }),
    staleTime: 0,
    refetchOnWindowFocus: true,
  });
  const items = useMemo(() => itemsQuery.data ?? [], [itemsQuery.data]);

  const brandsQuery = useQuery({
    queryKey: ["bulk-labels-brands"],
    queryFn: () => listBrands(),
    staleTime: 60_000,
  });
  const brands = useMemo(() => brandsQuery.data ?? [], [brandsQuery.data]);
  const brandMap = useMemo(() => new Map(brands.map((b) => [b.id, b.name])), [brands]);

  const selectedItem = useMemo(
    () => items.find((i) => i.id === selectedItemId) ?? null,
    [items, selectedItemId],
  );

  const queuedCounts = useMemo(() => {
    const m = new Map<number, number>();
    for (const r of batch) if (r.itemId != null) m.set(r.itemId, (m.get(r.itemId) ?? 0) + 1);
    return m;
  }, [batch]);

  // Shop name + the saved label template supply the default text lines.
  useEffect(() => {
    let cancelled = false;
    getSetting("shop_name")
      .then((v) => { if (!cancelled) shopNameRef.current = v || ""; })
      .catch(() => {});
    getSetting("receipt_template").then((raw) => {
      if (cancelled || !raw) return;
      try {
        const tpl = JSON.parse(raw);
        if (tpl.label_line1) setLine1(tpl.label_line1);
        if (tpl.label_line2) setLine2(tpl.label_line2);
      } catch { /* ignore corrupt JSON */ }
    }).catch((err: unknown) => console.error("Failed to read label template:", err));
    return () => { cancelled = true; };
  }, []);

  // Picking an item refills the text lines from it; clearing blanks them.
  useEffect(() => {
    if (!selectedItem) {
      setLine1("");
      setLine2("");
      setSkuOverride("");
      return;
    }
    const rawLine1 = shopNameRef.current || selectedItem.label_line1 || "";
    setLine1(rawLine1.replace(/^"|"$/g, ""));
    setLine2(formatItemName(selectedItem, brands));
    setSkuOverride(selectedItem.sku_code);
  }, [selectedItem, brands]);

  // ── Add actions ────────────────────────────────────────────────────────────
  function addToList() {
    if (!selectedItem?.barcode) {
      setActionMsg("Pick an item with a barcode first.");
      return;
    }
    batchState.addItemLabels({
      itemId: selectedItem.id,
      itemName: formatItemName(selectedItem, brands),
      barcode: selectedItem.barcode,
      sku: skuOverride.trim() || selectedItem.sku_code,
      line1,
      line2,
      count,
    });
  }

  const sequenceTexts = (n: number) =>
    generateSimpleSequence({ type: seqType, prefix: seqPrefix, suffix: seqSuffix, start: seqStart, count: n });

  function addCustomSequence() {
    const texts = sequenceTexts(Math.max(1, Math.floor(seqCount)));
    // Auto-fit to the longest entry so multi-digit numbers don't clip.
    config.autoFit(texts.reduce((a, b) => (b.length > a.length ? b : a), ""), "fill");
    batchState.addSequenceLabels(texts);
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
  useFocusShortcut({ key: "F2", selector: '[data-shortcut="item-picker"]', description: "Focus item picker" });
  useShortcut({ key: "F5", scope: "page", description: "Refresh history", onMatch: () => { void batchState.loadHistory(); } });
  useShortcut({
    key: "F6", scope: "page", description: "Add to batch",
    onMatch: () => { if (selectedItem?.barcode) addToList(); },
  });

  function loadRecordConfig(record: LabelPrintRecord) {
    config.applySection({
      ...(record.printer ? { printer: record.printer as PrinterType } : {}),
      ...(record.labelSize ? { sizeChoice: record.labelSize } : {}),
      ...(record.labelsPerRow != null ? { labelsPerRow: record.labelsPerRow } : {}),
      ...(record.tsplConfig ? { tsplConfig: safeParse(record.tsplConfig) } : {}),
    });
    setActionMsg(`Loaded config from "${record.itemName}" print — review and Print when ready.`);
  }

  // ── Preview ────────────────────────────────────────────────────────────────
  const customPreview: BatchLabel | null =
    customMode === "sequence"
      ? (sequenceTexts(1)[0] ? { line1: sequenceTexts(1)[0] } : null)
      : (customText.trim() ? splitCustomLines(customText) : null);
  const previewLabel: BatchLabel | null =
    activeTab === "items"
      ? (selectedItem?.barcode
          ? { barcode: selectedItem.barcode, line1: line1.trim() || undefined, line2: line2.trim() || undefined }
          : null)
      : customPreview;

  const customOverflows = textOverflows(customText, labelCapacity);
  const itemError = itemsQuery.error ? extractError(itemsQuery.error) : null;

  return (
    <div className="grid gap-4 lg:grid-cols-12">
      {/* LEFT: compose — 5 cols */}
      <Card as="section" depth="flat" className="space-y-3 bg-card p-4 lg:col-span-5">
        <header className="flex items-center justify-between">
          <h3 className="text-sm font-semibold text-foreground">Compose label</h3>
          <Badge variant="muted" className="font-mono text-xs">{LOCKED_FORMAT}</Badge>
        </header>

        <TabStrip
          options={[["items", "Items"], ["custom", "Custom"]]}
          value={activeTab}
          onChange={setActiveTab}
        />

        {activeTab === "items" && (
          <>
            <ItemPicker
              items={items}
              brands={brands}
              brandMap={brandMap}
              selectedItem={selectedItem}
              onSelect={setSelectedItemId}
              queuedCounts={queuedCounts}
              loading={itemsQuery.isLoading}
              error={itemError}
            />

            <div className="grid grid-cols-2 gap-3">
              <Labelled text="Count">
                <input type="number" min={1} max={500} value={count || ""}
                  onChange={(e) => setCount(e.target.value === "" ? 0 : Number(e.target.value))}
                  className={INPUT_CLASS} />
              </Labelled>
              <Labelled text="Barcode">
                <input type="text" value={selectedItem?.barcode ?? ""} readOnly placeholder="(auto from item)"
                  className="w-full cursor-not-allowed rounded-md border border-border bg-muted px-2.5 py-2 font-mono text-sm text-muted-foreground" />
              </Labelled>
            </div>

            <div className="grid grid-cols-2 gap-3">
              <Labelled text="Line 1">
                <input type="text" value={line1} onChange={(e) => setLine1(e.target.value)}
                  placeholder="Item name" className={INPUT_CLASS} />
              </Labelled>
              <Labelled text="Line 2">
                <input type="text" value={line2} onChange={(e) => setLine2(e.target.value)}
                  placeholder="SKU / size" className={INPUT_CLASS} />
              </Labelled>
            </div>

            <Labelled text="SKU">
              <input type="text" value={skuOverride} onChange={(e) => setSkuOverride(e.target.value)}
                placeholder={selectedItem?.sku_code ?? "SKU code"} className={INPUT_CLASS} />
            </Labelled>
          </>
        )}

        {activeTab === "custom" && (
          <>
            <TabStrip
              options={[["freetext", "Free Text"], ["sequence", "Sequence"]]}
              value={customMode}
              onChange={setCustomMode}
            />

            {customMode === "freetext" && (
              <div className="space-y-3">
                <Labelled text="Text">
                  <textarea
                    value={customText}
                    onChange={(e) => setCustomText(e.target.value)}
                    placeholder="Type label text here... (each line becomes a label line)"
                    rows={4}
                    className={`${INPUT_CLASS} resize-none`}
                  />
                  <p className="text-xs text-muted-foreground">
                    Capacity: {labelCapacity.maxCharsPerLine} chars/line, {labelCapacity.maxLines} lines max at font {tsplConfig.font}
                  </p>
                  {customOverflows && (
                    <p className="text-xs text-destructive">
                      Text exceeds label capacity ({labelCapacity.maxCharsPerLine} chars/line, {labelCapacity.maxLines} lines max)
                    </p>
                  )}
                </Labelled>
                <Labelled text="Count">
                  <input type="number" min={1} max={500} value={customCount || ""}
                    onChange={(e) => setCustomCount(e.target.value === "" ? 0 : Number(e.target.value))}
                    className={INPUT_CLASS} />
                </Labelled>
              </div>
            )}

            {customMode === "sequence" && (
              <div className="space-y-3">
                <Labelled text="Sequence type">
                  <Select value={seqType} onChange={(e) => setSeqType(e.target.value as SequenceType)} size="md"
                    options={[
                      { value: "numeric", label: "Numbers (1, 2, 3...)" },
                      { value: "lowercase", label: "Lowercase (a, b, c...)" },
                      { value: "uppercase", label: "Uppercase (A, B, C...)" },
                    ]} />
                </Labelled>
                <div className="grid grid-cols-2 gap-3">
                  <Labelled text="Prefix">
                    <input type="text" value={seqPrefix} onChange={(e) => setSeqPrefix(e.target.value)}
                      placeholder="e.g. SKU-" className={INPUT_CLASS} />
                  </Labelled>
                  <Labelled text="Suffix">
                    <input type="text" value={seqSuffix} onChange={(e) => setSeqSuffix(e.target.value)}
                      placeholder="e.g. -A" className={INPUT_CLASS} />
                  </Labelled>
                </div>
                <div className="grid grid-cols-2 gap-3">
                  <Labelled text="Start">
                    <input type="number" min={1} value={seqStart}
                      onChange={(e) => setSeqStart(Number(e.target.value) || 1)} className={INPUT_CLASS} />
                  </Labelled>
                  <Labelled text="Count">
                    <input type="number" min={1} max={500} value={seqCount || ""}
                      onChange={(e) => setSeqCount(e.target.value === "" ? 0 : Number(e.target.value))}
                      className={INPUT_CLASS} />
                  </Labelled>
                </div>
              </div>
            )}
          </>
        )}

        {/* Printer settings */}
        <div className="grid grid-cols-2 gap-3 sm:grid-cols-3">
          <Labelled text="Printer">
            <Select
              value={config.printer}
              onChange={(e) => config.setPrinter(e.target.value as PrinterType)}
              options={[
                { value: "thermal", label: "Thermal" },
                { value: "laser-a4", label: "Laser (A4 sheet)" },
              ]}
              size="md"
            />
          </Labelled>
          <Labelled text={config.printer === "thermal" ? "Label size" : "Labels per A4"}>
            <Select
              value={config.sizeChoice}
              onChange={(e) => config.setSizeChoice(e.target.value)}
              options={PRINTER_PRESETS[config.printer].map((p) => ({
                value: String(p),
                label:
                  config.printer === "thermal" && THERMAL_SIZES[p as ThermalSize]
                    ? THERMAL_SIZES[p as ThermalSize].label
                    : `${p}${config.printer === "laser-a4" ? " per sheet" : " mm"}`,
              }))}
              size="md"
            />
          </Labelled>
          {config.printer === "thermal" && (
            <Labelled text="Labels per row">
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
            </Labelled>
          )}
        </div>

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
            disabled={!selectedItem?.barcode} shortcut="F6" className="w-full">
            + Add {Math.max(1, count)} label{count === 1 ? "" : "s"} to batch
          </Button>
        )}
        {activeTab === "custom" && customMode === "freetext" && (
          <Button type="button" variant="default"
            onClick={() => batchState.addFreeTextLabels(customText, customCount)}
            disabled={!customText.trim() || customOverflows} className="w-full">
            + Add {Math.max(1, customCount)} custom label{customCount === 1 ? "" : "s"} to batch
          </Button>
        )}
        {activeTab === "custom" && customMode === "sequence" && (
          <Button type="button" variant="default" onClick={addCustomSequence}
            disabled={seqCount < 1} className="w-full">
            + Add {Math.max(1, seqCount)} sequence label{seqCount === 1 ? "" : "s"} to batch
          </Button>
        )}

        {batchState.hasPrintedBatch && batch.length > 0 && (
          <Button type="button" variant="destructive" onClick={batchState.clearBatch} className="w-full">
            Clear all ({batch.length})
          </Button>
        )}

        {actionMsg && <Alert>{actionMsg}</Alert>}
      </Card>

      {/* RIGHT: batch + actions + preview + history — 7 cols */}
      <section className="space-y-4 lg:col-span-7">
        <Card depth="flat" className="space-y-3 bg-card p-4">
          <div className="mb-2 flex items-center justify-between">
            <div>
              <h3 className="text-sm font-semibold text-foreground">
                Batch <span className="text-muted-foreground">({batch.length})</span>
              </h3>
              {batchState.seedSource && (
                <p className="mt-0.5 text-xs text-muted-foreground">
                  Seeded from {batchState.seedSource}. Review, then Print.
                </p>
              )}
            </div>
            {batch.length > 0 && (
              <Button type="button" size="sm" variant="secondary" onClick={batchState.clearBatch}>
                Clear all
              </Button>
            )}
          </div>

          <div className="max-h-[320px] overflow-y-auto rounded-md border border-border bg-background">
            {batch.length === 0 ? (
              <p className="p-4 text-center text-xs text-muted-foreground">
                No labels yet — add from the left.
              </p>
            ) : (
              <table className="w-full text-left text-xs">
                <thead className="sticky top-0 border-b border-border bg-background text-muted-foreground">
                  <tr>
                    <th className="px-2.5 py-1.5 font-medium">Barcode</th>
                    <th className="font-medium">Item</th>
                    <th className="text-right font-medium">Action</th>
                  </tr>
                </thead>
                <tbody>
                  {batch.map((row) => (
                    <tr key={row.id} className="border-b border-border hover:bg-muted/50">
                      <td className="px-2.5 py-1.5">
                        {row.label.barcode ? (
                          <>
                            <BarcodeThumb value={row.label.barcode} containerWidth={80} containerHeight={28} />
                            <div className="mt-0.5 font-mono text-xs text-muted-foreground">
                              {row.label.barcode}
                            </div>
                          </>
                        ) : (
                          <div className="font-mono text-xs text-muted-foreground">
                            {[row.label.line1, row.label.line2, row.label.line3].filter(Boolean).join(" · ") || "(empty)"}
                          </div>
                        )}
                      </td>
                      <td className="py-1.5 text-foreground">{row.itemName}</td>
                      <td className="py-1.5 text-right">
                        <Button type="button" size="sm" variant="destructive"
                          onClick={() => batchState.removeRow(row.id)}>
                          Remove
                        </Button>
                      </td>
                    </tr>
                  ))}
                </tbody>
              </table>
            )}
          </div>

          <div className="mt-2.5 grid grid-cols-2 gap-2">
            <Button type="button" variant="secondary" onClick={() => void batchState.handleDownload()}
              disabled={batch.length === 0 || busy}>
              Download PDF
            </Button>
            <Button type="button" variant="default" onClick={() => void batchState.handlePrint()}
              disabled={batch.length === 0 || busy}>
              {batchState.hasPrintedBatch ? "Reprint" : config.defaultPrinterName ? "Print" : "Print / Download PDF"}
            </Button>
          </div>
        </Card>

        <BatchPreview
          labels={batch.map((r) => r.label)}
          rollWidthMm={rollW}
          heightMm={rollH}
          cols={cols}
          config={tsplConfig}
        />

        <Card depth="flat" className="space-y-3 bg-card p-4">
          <div className="mb-2 flex items-center justify-between">
            <h3 className="text-sm font-semibold text-foreground">Recent prints</h3>
            <Button type="button" size="sm" variant="secondary" onClick={() => void batchState.loadHistory()}
              disabled={batchState.historyLoading || busy} shortcut="F5" className="h-7 text-xs">
              Refresh
            </Button>
          </div>
          <div className="max-h-[320px] overflow-y-auto rounded-md border border-border bg-background">
            {batchState.historyLoading ? (
              <div role="status" aria-live="polite" aria-label="Loading print history" className="space-y-2 p-3">
                <Skeleton className="h-6 w-full" />
                <Skeleton className="h-6 w-11/12" />
                <Skeleton className="h-6 w-10/12" />
              </div>
            ) : batchState.history.length === 0 ? (
              <p className="p-4 text-center text-xs text-muted-foreground">No print history yet.</p>
            ) : (
              <div className="divide-y divide-border">
                {batchState.history.map((row) => (
                  <div key={row.id} className="flex items-center justify-between gap-3 px-3 py-2 hover:bg-muted/50">
                    <div className="min-w-0">
                      <p className="truncate text-xs font-medium text-foreground">{row.itemName}</p>
                      <p className="font-mono text-xs text-muted-foreground">
                        {row.barcode} · qty {row.qty}{row.printer ? ` · ${row.printer}` : ""}{row.labelSize ? ` · ${row.labelSize}` : ""}
                      </p>
                      {(row.line1 || row.line2) && (
                        <p className="max-w-[240px] truncate font-mono text-xs text-muted-foreground">
                          {[row.line1, row.line2].filter(Boolean).join(" · ")}
                        </p>
                      )}
                    </div>
                    <Button type="button" size="sm" variant="secondary" icon={Printer}
                      onClick={() => loadRecordConfig(row)} disabled={busy}>
                      Load config
                    </Button>
                  </div>
                ))}
              </div>
            )}
          </div>
        </Card>
      </section>
    </div>
  );
}

// ── Local layout helpers ─────────────────────────────────────────────────────

function Labelled({ text, children }: { text: string; children: React.ReactNode }) {
  return (
    <div className="space-y-1.5">
      <label className="text-xs font-medium text-muted-foreground">{text}</label>
      {children}
    </div>
  );
}

function TabStrip<T extends string>({
  options, value, onChange,
}: { options: [T, string][]; value: T; onChange: (v: T) => void }) {
  return (
    <div className="flex gap-1 rounded-md border border-border bg-surface-sunken p-0.5">
      {options.map(([key, label]) => (
        <Button key={key} type="button" size="sm"
          variant={value === key ? "default" : "ghost"}
          onClick={() => onChange(key)}
          className="flex-1 transition-[color,background-color,border-color,box-shadow] duration-fast">
          {label}
        </Button>
      ))}
    </div>
  );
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
              +{hiddenCount} more label{hiddenCount === 1 ? "" : "s"} not shown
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
