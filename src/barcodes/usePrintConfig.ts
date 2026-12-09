// Where and how the labels get printed: printer type, label size, columns and
// the TSPL layout config — plus the geometry those imply and the per-tab
// persistence that remembers them.
//
// Extracted from BulkLabelsPage so the preset/restore rules and the tab
// save-load handoff can be asserted without mounting the page.
import { useCallback, useEffect, useMemo, useRef, useState } from "react";
import { getSetting } from "../domain/items/api";
import { extractError } from "../lib/extractError";
import { toast } from "../lib/feedback/toast";
import { takeUiLease, useSecurity } from "../lib/security/state";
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
    let value: unknown = JSON.parse(raw);
    if (typeof value === "string") value = JSON.parse(value);
    if (!value || typeof value !== "object" || Array.isArray(value)) return null;
    const cfg = value as Partial<SectionPrintConfig>;
    if (cfg.printer != null && cfg.printer !== "thermal" && cfg.printer !== "laser-a4") return null;
    if (cfg.sizeChoice != null && typeof cfg.sizeChoice !== "string") return null;
    if (cfg.labelsPerRow != null && !Number.isFinite(cfg.labelsPerRow)) return null;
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

function currentOwnerId() {
  const { phase, session } = useSecurity.getState();
  return phase === "unlocked" && !session.locked && session.user?.role === "owner"
    ? session.user.id
    : undefined;
}

function useEditableState<T>(initial: T, markEdited: () => void) {
  const [value, setValue] = useState(initial);
  const editValue: typeof setValue = useCallback((next) => {
    markEdited();
    setValue(next);
  }, [markEdited]);
  return [value, setValue, editValue] as const;
}

export function usePrintConfig(activeTab: ComposeTab, restored?: Partial<Record<ComposeTab, SectionPrintConfig>>) {
  const activeTabRef = useRef(activeTab);
  const editRef = useRef<{ tab: ComposeTab; ownerId: number | undefined; live: () => boolean } | null>(null);
  const draftsRef = useRef<Partial<Record<ComposeTab, SectionPrintConfig>>>(restored ? { ...restored } : {});
  const markEdited = useCallback(() => {
    editRef.current = { tab: activeTab, ownerId: currentOwnerId(), live: takeUiLease() };
  }, [activeTab]);
  const initial = restored?.[activeTab] ?? DEFAULT_SECTION_CONFIG;
  const [printer, setPrinter, editPrinter] = useEditableState<PrinterType>(initial.printer, markEdited);
  const [sizeChoice, setSizeChoice, editSizeChoice] = useEditableState(initial.sizeChoice, markEdited);
  const [labelsPerRow, setLabelsPerRow, editLabelsPerRow] = useEditableState(initial.labelsPerRow, markEdited);
  const [tsplConfig, setTsplConfig, editTsplConfig] = useEditableState(initial.tsplConfig, markEdited);
  const [defaultPrinterName, setDefaultPrinterName] = useState<string | null>(null);

  const applyLoadedSection = useCallback((cfg: Partial<SectionPrintConfig>) => {
    if (cfg.printer) setPrinter(cfg.printer);
    if (cfg.sizeChoice) setSizeChoice(cfg.sizeChoice);
    if (cfg.labelsPerRow != null) setLabelsPerRow(clampPerRow(cfg.labelsPerRow));
    if (cfg.tsplConfig) setTsplConfig(normalizeTsplConfig(cfg.tsplConfig));
  }, [setPrinter, setSizeChoice, setLabelsPerRow, setTsplConfig]);

  const applySection = useCallback((cfg: Partial<SectionPrintConfig>) => {
    markEdited();
    applyLoadedSection(cfg);
  }, [markEdited, applyLoadedSection]);

  // ── Mount: look up the default label printer ──────────────────────────────
  useEffect(() => {
    const live = takeUiLease();
    let cancelled = false;
    ipc.getDefaultPrinter("label").then((defaultPrinter) => {
      if (cancelled || !live() || !defaultPrinter || defaultPrinter.use_case !== "label") return;
      setDefaultPrinterName(defaultPrinter.name);
      if (activeTabRef.current !== "items" || editRef.current || draftsRef.current.items) return;
      if (defaultPrinter.label_width_mm && defaultPrinter.label_height_mm) {
        const key = `${defaultPrinter.label_width_mm}x${defaultPrinter.label_height_mm}`;
        if (THERMAL_SIZES[key as ThermalSize]) {
          setPrinter("thermal");
          setSizeChoice(key);
        }
      }
    }).catch((err: unknown) => { if (!cancelled && live()) console.error("Failed to read default label printer:", err); });

    return () => { cancelled = true; };
  }, [setPrinter, setSizeChoice]);

  const saveEdit = useCallback((tab: ComposeTab, config: SectionPrintConfig) => {
    const edit = editRef.current;
    if (edit?.tab !== tab || edit.ownerId === undefined || edit.ownerId !== currentOwnerId() || !edit.live()) return;
    edit.ownerId = undefined;
    void ipc.setSetting(sectionKey(tab), config).catch((error: unknown) => {
      if (edit.live()) toast.error(`Couldn't save label settings: ${extractError(error)}`);
    });
  }, []);

  // ── Tab switch: save the departing tab, load the arriving one ──────────────
  useEffect(() => {
    const prevTab = activeTabRef.current;
    if (prevTab !== activeTab) {
      if (editRef.current?.tab === prevTab) {
        const departing = { printer, sizeChoice, labelsPerRow, tsplConfig };
        draftsRef.current[prevTab] = departing;
        saveEdit(prevTab, departing);
      }
      editRef.current = null;
      activeTabRef.current = activeTab;
      applyLoadedSection(draftsRef.current[activeTab] ?? DEFAULT_SECTION_CONFIG);
    }
    if (draftsRef.current[activeTab]) return;

    let cancelled = false;
    const live = takeUiLease();
    const canApply = () => !cancelled && live() && editRef.current?.tab !== activeTab;
    getSetting(sectionKey(activeTab)).then((raw) => {
      if (!canApply()) return;
      const cfg = parseSectionConfig(raw);
      if (cfg) {
        applyLoadedSection(cfg);
      } else if (activeTab === "items") {
        // Legacy fallback: the old single-section tspl_config key.
        return getSetting("label.tspl_config").then((legacyRaw) => {
          if (canApply() && legacyRaw) {
            setTsplConfig(normalizeTsplConfig(JSON.parse(legacyRaw) as Partial<TsplConfig>));
          }
        });
      }
    }).catch(() => { /* no saved config; defaults stand */ });

    return () => { cancelled = true; };
  }, [activeTab, applyLoadedSection, saveEdit, setTsplConfig]);

  // Persist within-tab edits (debounced).
  useEffect(() => {
    if (editRef.current?.tab !== activeTab || editRef.current.ownerId === undefined) return;
    const timer = setTimeout(() => {
      saveEdit(activeTab, { printer, sizeChoice, labelsPerRow, tsplConfig });
    }, 300);
    return () => clearTimeout(timer);
  }, [printer, sizeChoice, labelsPerRow, tsplConfig, activeTab, saveEdit]);

  // ── Preset rules ───────────────────────────────────────────────────────────
  // Keep sizeChoice valid for the current printer type.
  useEffect(() => {
    const presets = PRINTER_PRESETS[printer];
    if (!presets.includes(sizeChoice)) setSizeChoice(presets[0]);
  }, [printer, sizeChoice]);

  // ── Derived geometry ───────────────────────────────────────────────────────
  const thermalSize = printer === "thermal" ? THERMAL_SIZES[sizeChoice as ThermalSize] : null;
  const rollW = thermalSize?.w ?? 100;
  const rollH = thermalSize?.h ?? 50;
  // Laser ignores the thermal column count without replacing it.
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
    editTsplConfig((c) => {
      const { usableW, availH } = fitArea(rollW, rollH, cols, c);
      const pick = mode === "fill" ? calcOptimalFontFill : calcOptimalFont;
      const opt = pick(text, usableW, availH);
      return { ...c, font: opt.font, xmul: opt.xmul, ymul: opt.ymul };
    });
  }, [rollW, rollH, cols, editTsplConfig]);

  const resetTspl = useCallback(() => editTsplConfig(DEFAULT_TSPL_CONFIG), [editTsplConfig]);

  function captureLayouts() {
    const tab = activeTabRef.current;
    const layouts = { ...draftsRef.current };
    if (editRef.current?.tab === tab || layouts[tab]) {
      layouts[tab] = { printer, sizeChoice, labelsPerRow, tsplConfig };
    }
    for (const tab of ["items", "custom"] as const) {
      const layout = layouts[tab];
      if (!layout) continue;
      const { printer, sizeChoice, labelsPerRow, tsplConfig } = layout;
      const { font, xmul, ymul, topMarginMm, sideMarginMm, spacingMm } = tsplConfig;
      layouts[tab] = { printer, sizeChoice, labelsPerRow, tsplConfig: { font, xmul, ymul, topMarginMm, sideMarginMm, spacingMm } };
    }
    return layouts;
  }

  return {
    printer, setPrinter: editPrinter,
    sizeChoice, setSizeChoice: editSizeChoice,
    labelsPerRow, setLabelsPerRow: editLabelsPerRow,
    tsplConfig, setTsplConfig: editTsplConfig,
    defaultPrinterName,
    // derived
    rollW, rollH, cols, labelCapacity,
    // ops
    autoFit, resetTspl, applySection, captureLayouts,
  };
}
