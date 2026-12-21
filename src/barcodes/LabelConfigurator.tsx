// The TSPL layout controls, the live single-label preview, and the raw TSPL
// dump — everything that answers "what will one label look like".
//
// `Spinner` lives at module scope on purpose: it used to be declared inside the
// page's render, which gave it a new component identity every render and
// remounted its <input> on each keystroke.
import { Alert, Button, Card } from "../components/ui";
import { extractError } from "../lib/extractError";
import { TsplLabelPreview } from "../pos/TsplLabelPreview";
import { buildTsplString } from "../pos/tspl";
import type { TsplConfig } from "../pos/tsplConfig";
import type { BatchLabel } from "../pos/print";

interface SpinnerProps {
  label: string;
  value: number;
  step: number;
  min: number;
  max: number;
  unit?: string;
  onChange: (v: number) => void;
}

function Spinner({ label, value, step, min, max, unit = "mm", onChange }: SpinnerProps) {
  const clamp = (v: number) => Math.round(Math.min(max, Math.max(min, v)) * 10) / 10;
  return (
    <div className="space-y-1">
      <span className="text-xs font-medium text-muted-foreground">{label}</span>
      <div className="flex items-center">
        <Button type="button" size="icon-sm" variant="secondary" onClick={() => onChange(clamp(value - step))}
          className="rounded-r-none transition-[color,background-color,border-color,box-shadow] duration-fast">−</Button>
        <input
          type="number" value={value} step={step} min={min} max={max}
          aria-label={label}
          onChange={(e) => { const v = parseFloat(e.target.value); if (!isNaN(v)) onChange(clamp(v)); }}
          className="h-7 w-14 border-y border-border bg-background text-center font-mono text-xs text-foreground outline-none focus:border-primary"
        />
        <Button type="button" size="icon-sm" variant="secondary" onClick={() => onChange(clamp(value + step))}
          className="rounded-l-none transition-[color,background-color,border-color,box-shadow] duration-fast">+</Button>
        {unit && <span className="ml-1.5 text-xs text-muted-foreground">{unit}</span>}
      </div>
    </div>
  );
}

interface Props {
  config: TsplConfig;
  onChange: (updater: (c: TsplConfig) => TsplConfig) => void;
  onReset: () => void;
  onAutoFit: () => void;
  rollWidthMm: number;
  heightMm: number;
  cols: number;
  /** The label to render, or null when there is nothing to preview yet. */
  previewLabel: BatchLabel | null;
  emptyHint: string;
}

const PREVIEW_W = 300;

export function LabelConfigurator({
  config, onChange, onReset, onAutoFit,
  rollWidthMm, heightMm, cols, previewLabel, emptyHint,
}: Props) {
  const cellWmm = rollWidthMm / cols;
  const previewH = Math.round(PREVIEW_W * (heightMm / cellWmm));
  let rawTspl = "";
  let previewError = "";
  if (previewLabel) {
    try {
      rawTspl = buildTsplString([previewLabel], rollWidthMm, heightMm, cols, config);
    } catch (error) {
      previewError = extractError(error);
    }
  }

  return (
    <Card depth="flat" className="space-y-3 bg-surface-sunken p-3">
      <div className="flex items-center justify-between border-b border-border pb-2">
        <span className="text-xs font-semibold text-foreground">
          Label configurator
          <span className="ml-1.5 font-normal text-muted-foreground">{cellWmm} × {heightMm} mm</span>
        </span>
        <Button type="button" size="sm" variant="ghost" onClick={onReset}>Reset</Button>
      </div>

      <div className="grid grid-cols-2 gap-3">
        <Spinner
          label="Font (2–5)" value={Number(config.font)} step={1} min={2} max={5} unit=""
          onChange={(v) => onChange((c) => ({ ...c, font: String(Math.round(v)) as TsplConfig["font"] }))}
        />
        <Spinner
          label="Size ×" value={config.xmul} step={1} min={1} max={10} unit=""
          onChange={(v) => onChange((c) => ({ ...c, xmul: v, ymul: v }))}
        />
        <div className="space-y-1">
          <span className="text-xs font-medium text-muted-foreground">Auto-fit</span>
          <Button type="button" size="sm" variant="secondary" onClick={onAutoFit}>Auto</Button>
        </div>
        <Spinner
          label="Spacing" value={config.spacingMm} step={0.5} min={0} max={10}
          onChange={(v) => onChange((c) => ({ ...c, spacingMm: v }))}
        />
        <Spinner
          label="Top margin" value={config.topMarginMm} step={0.5} min={0} max={30}
          onChange={(v) => onChange((c) => ({ ...c, topMarginMm: v }))}
        />
        <Spinner
          label="Side margin" value={config.sideMarginMm} step={0.5} min={0} max={15}
          onChange={(v) => onChange((c) => ({ ...c, sideMarginMm: v }))}
        />
      </div>

      <div className="flex justify-center pt-1">
        {previewError ? (
          <Alert variant="warning" role="status">{previewError}</Alert>
        ) : previewLabel ? (
          <TsplLabelPreview
            label={previewLabel}
            rollWidthMm={rollWidthMm} heightMm={heightMm} labelsPerRow={cols}
            config={config} displayWidth={PREVIEW_W}
          />
        ) : (
          <div style={{ width: PREVIEW_W, height: previewH }}
            className="flex items-center justify-center rounded border border-dashed border-border bg-muted/30">
            <p className="text-xs text-muted-foreground">{emptyHint}</p>
          </div>
        )}
      </div>

      {/* Raw TSPL viewer — shows exactly what gets sent to the printer */}
      {rawTspl && (
        <details className="group">
          <summary className="cursor-pointer select-none text-xs text-muted-foreground hover:text-foreground">
            Raw TSPL ▸
          </summary>
          <pre className="mt-1 max-h-48 overflow-auto rounded border border-border bg-surface-sunken p-2 font-mono text-xs leading-relaxed text-foreground">
            {rawTspl}
          </pre>
        </details>
      )}
    </Card>
  );
}
