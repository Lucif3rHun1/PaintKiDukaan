// Where and how the labels get printed: printer type, label size, columns and
// the TSPL layout config — plus the geometry those imply and the per-tab
// persistence that remembers them.
//
// Extracted from BulkLabelsPage so the preset/restore rules and the tab
// save-load handoff can be asserted without mounting the page.
import { useCallback, useEffect, useMemo, useRef, useState } from "react";
import { getSetting } from "../domain/items/api";
import { ipc } from "../shell/lib/ipc";
import { THERMAL_SIZES, type PrintConfig, type ThermalSize } from "../pos/print";
import { calcLabelCapacity, calcOptimalFont, calcOptimalFontFill } from "../pos/tspl";
import { DEFAULT_TSPL_CONFIG, normalizeTsplConfig, type TsplConfig } from "../pos/tsplConfig";
import { fitArea } from "./labelJobs";

export type PrinterType = "thermal" | "laser-a4";
type LaserPerSheet = 21 | 65;

export type ComposeTab = "items" | "custom";

export const PRINTER_PRESETS: Record<PrinterType, string[]> = {
  thermal: Object.keys(THERMAL_SIZES),
  "laser-a4": ["21", "65"],
};

export const MAX_LABELS_PER_ROW = 4;

export function configFromSelect(
  printer: PrinterType,
  choice: string,
  labelsPerRow = 1,
): PrintConfig {
  if (printer === "thermal") {
    return { type: "thermal", size: choice as ThermalSize, labelsPerRow };
  }
  return { type: "laser-a4", perSheet: Number(choice) as LaserPerSheet };
}

export function formatFromSelect(printer: PrinterType, choice: string): string {
  return `${printer}-${choice}`;
}

export interface SectionPrintConfig {
  printer: PrinterType;
  sizeChoice: string;
  labelsPerRow: number;
  tsplConfig: TsplConfig;
}

export const DEFAULT_SECTION_CONFIG: SectionPrintConfig = {
  printer: "thermal",
  sizeChoice: "50x25",
  labelsPerRow: 1,
  tsplConfig: DEFAULT_TSPL_CONFIG,
};

const clampPerRow = (n: number) => Math.max(1, Math.min(MAX_LABELS_PER_ROW, n));

function sectionKey(tab: ComposeTab): string {
  return `label.print_config_${tab}`;
}

/**
 * Parse a persisted section config. Unknown/corrupt JSON yields null so the
 * caller can fall back rather than half-applying a broken record.
 */
export function parseSectionConfig(raw: string | null | undefined): Partial<SectionPrintConfig> | null {
  if (!raw) return null;
  try {
    const cfg = JSON.parse(raw) as Partial<SectionPrintConfig>;
    if (!cfg || typeof cfg !== "object") return null;
    return {
      ...(cfg.printer ? { printer: cfg.printer } : {}),
      ...(cfg.sizeChoice ? { sizeChoice: cfg.sizeChoice } : {}),
      ...(cfg.labelsPerRow != null ? { labelsPerRow: clampPerRow(cfg.labelsPerRow) } : {}),
      ...(cfg.tsplConfig ? { tsplConfig: normalizeTsplConfig(cfg.tsplConfig) } : {}),
    };
  } catch {
    return null;
  }
}

export function usePrintConfig(activeTab: ComposeTab) {
  const [printer, setPrinter] = useState<PrinterType>(DEFAULT_SECTION_CONFIG.printer);
  const [sizeChoice, setSizeChoice] = useState<string>(DEFAULT_SECTION_CONFIG.sizeChoice);
  const [labelsPerRow, setLabelsPerRow] = useState(DEFAULT_SECTION_CONFIG.labelsPerRow);
  const [tsplConfig, setTsplConfig] = useState<TsplConfig>(DEFAULT_TSPL_CONFIG);
  const [defaultPrinterName, setDefaultPrinterName] = useState<string | null>(null);

  const applySection = useCallback((cfg: Partial<SectionPrintConfig>) => {
    if (cfg.printer) setPrinter(cfg.printer);
    if (cfg.sizeChoice) setSizeChoice(cfg.sizeChoice);
    if (cfg.labelsPerRow != null) setLabelsPerRow(clampPerRow(cfg.labelsPerRow));
    if (cfg.tsplConfig) setTsplConfig(normalizeTsplConfig(cfg.tsplConfig));
  }, []);

  // ── Mount: the items-tab config, then the default label printer ────────────
  useEffect(() => {
    let cancelled = false;
    getSetting(sectionKey("items")).then((raw) => {
      if (cancelled) return;
      const cfg = parseSectionConfig(raw);
      if (cfg) {
        applySection(cfg);
        return;
      }
      // Legacy fallback: the old single-section tspl_config key.
      return getSetting("label.tspl_config").then((legacyRaw) => {
        if (cancelled || !legacyRaw) return;
        try {
          setTsplConfig(normalizeTsplConfig(JSON.parse(legacyRaw) as Partial<TsplConfig>));
        } catch { /* ignore corrupt */ }
      });
    }).catch(() => { /* no saved config; defaults stand */ });

    ipc.getDefaultPrinter("label").then((defaultPrinter) => {
      if (cancelled || !defaultPrinter || defaultPrinter.use_case !== "label") return;
      setDefaultPrinterName(defaultPrinter.name);
      if (defaultPrinter.label_width_mm && defaultPrinter.label_height_mm) {
        const key = `${defaultPrinter.label_width_mm}x${defaultPrinter.label_height_mm}`;
        if (THERMAL_SIZES[key as ThermalSize]) {
          setPrinter("thermal");
          setSizeChoice(key);
        }
      }
    }).catch((err: unknown) => console.error("Failed to read default label printer:", err));

    return () => { cancelled = true; };
  }, [applySection]);

  // ── Tab switch: save the departing tab, load the arriving one ──────────────
  const activeTabRef = useRef(activeTab);
  const tabLoadSeqRef = useRef(0);
  useEffect(() => {
    const prevTab = activeTabRef.current;
    if (prevTab === activeTab) return;

    const departing: SectionPrintConfig = { printer, sizeChoice, labelsPerRow, tsplConfig };
    ipc.setSetting(sectionKey(prevTab), JSON.stringify(departing)).catch(() => {});

    let cancelled = false;
    const loadSeq = ++tabLoadSeqRef.current;
    getSetting(sectionKey(activeTab)).then((raw) => {
      if (cancelled || tabLoadSeqRef.current !== loadSeq) return; // a later switch won
      applySection(parseSectionConfig(raw) ?? DEFAULT_SECTION_CONFIG);
    }).catch(() => {});

    activeTabRef.current = activeTab;
    return () => { cancelled = true; };
  }, [activeTab]);

  // Persist within-tab edits (debounced).
  useEffect(() => {
    const timer = setTimeout(() => {
      const cfg: SectionPrintConfig = { printer, sizeChoice, labelsPerRow, tsplConfig };
      ipc.setSetting(sectionKey(activeTabRef.current), JSON.stringify(cfg)).catch(() => {});
    }, 300);
    return () => clearTimeout(timer);
  }, [printer, sizeChoice, labelsPerRow, tsplConfig, activeTab]);

  // ── Preset rules ───────────────────────────────────────────────────────────
  // Keep sizeChoice valid for the current printer type.
  useEffect(() => {
    const presets = PRINTER_PRESETS[printer];
    if (!presets.includes(sizeChoice)) setSizeChoice(presets[0]);
  }, [printer, sizeChoice]);

  // Multi-column is thermal-only, so remember the column count across a trip
  // through laser and restore it on the way back.
  const savedLabelsPerRowRef = useRef(1);
  const prevPrinterRef = useRef(printer);
  useEffect(() => {
    if (printer === "thermal" && prevPrinterRef.current !== "thermal") {
      setLabelsPerRow(savedLabelsPerRowRef.current || 1);
    }
    prevPrinterRef.current = printer;
  }, [printer]);
  useEffect(() => {
    if (printer === "thermal") savedLabelsPerRowRef.current = labelsPerRow;
  }, [labelsPerRow, printer]);

  // ── Derived geometry ───────────────────────────────────────────────────────
  const thermalSize = printer === "thermal" ? THERMAL_SIZES[sizeChoice as ThermalSize] : null;
  const rollW = thermalSize?.w ?? 100;
  const rollH = thermalSize?.h ?? 50;
  const cols = printer === "thermal" ? Math.max(1, labelsPerRow) : 1;
  const labelCapacity = useMemo(
    () => calcLabelCapacity(rollW, rollH, cols, tsplConfig),
    [rollW, rollH, cols, tsplConfig],
  );

  /**
   * Resize the font to the largest that fits `text`.
   *  - "wrap": tallest font that fits vertically; wrapping handles width.
   *  - "fill": largest font where the text still fits on ONE line.
   */
  const autoFit = useCallback((text: string, mode: "wrap" | "fill") => {
    if (!text) return;
    setTsplConfig((c) => {
      const { usableW, availH } = fitArea(rollW, rollH, cols, c);
      const pick = mode === "fill" ? calcOptimalFontFill : calcOptimalFont;
      const opt = pick(text, usableW, availH);
      return { ...c, font: opt.font, xmul: opt.xmul, ymul: opt.ymul };
    });
  }, [rollW, rollH, cols]);

  const resetTspl = useCallback(() => setTsplConfig(DEFAULT_TSPL_CONFIG), []);

  return {
    printer, setPrinter,
    sizeChoice, setSizeChoice,
    labelsPerRow, setLabelsPerRow,
    tsplConfig, setTsplConfig,
    defaultPrinterName,
    // derived
    rollW, rollH, cols, labelCapacity,
    // ops
    autoFit, resetTspl, applySection,
  };
}
