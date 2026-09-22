// WCAG AA guard for the status palette (audit #102).
//
// `--success` / `--warning` / `--destructive` / `--info` are used as BOTH the
// tint fill and the text colour on top of it — `text-success` on
// `bg-success/10` (Badge, Alert, StockStatusBadge). That makes the binding
// contrast pair "the token against a low-alpha wash of itself over a surface",
// which is a far darker bar than "the token against white". Every one of them
// failed it before this test existed (in-stock badge was 2.86:1 on 12px text).
//
// PRODUCT.md targets WCAG AA, so these pairs must stay at or above 4.5:1.
// This reads the live tokens out of src/index.css, so lightening one back
// fails here instead of shipping.

import { describe, it, expect } from "vitest";
import { readFileSync } from "node:fs";

const css = readFileSync("src/index.css", "utf8");

/** Pull the `--token: h s% l%;` declarations out of one CSS block. */
function tokens(selector: string): Record<string, [number, number, number]> {
  const start = css.indexOf(selector);
  if (start < 0) throw new Error(`block ${selector} not found in src/index.css`);
  const open = css.indexOf("{", start);
  const close = css.indexOf("\n}", open);
  const body = css.slice(open, close);
  const out: Record<string, [number, number, number]> = {};
  const re = /--([\w-]+):\s*([\d.]+)\s+([\d.]+)%\s+([\d.]+)%\s*;/g;
  let m: RegExpExecArray | null;
  while ((m = re.exec(body)) !== null) {
    out[m[1]] = [Number(m[2]), Number(m[3]), Number(m[4])];
  }
  return out;
}

type Rgb = [number, number, number];

function hslToRgb([h, s, l]: [number, number, number]): Rgb {
  const sn = s / 100;
  const ln = l / 100;
  const c = (1 - Math.abs(2 * ln - 1)) * sn;
  const hp = (((h % 360) + 360) % 360) / 60;
  const x = c * (1 - Math.abs((hp % 2) - 1));
  const [r1, g1, b1] =
    hp < 1 ? [c, x, 0] :
    hp < 2 ? [x, c, 0] :
    hp < 3 ? [0, c, x] :
    hp < 4 ? [0, x, c] :
    hp < 5 ? [x, 0, c] : [c, 0, x];
  const m = ln - c / 2;
  return [r1 + m, g1 + m, b1 + m];
}

function relativeLuminance([r, g, b]: Rgb): number {
  const lin = (v: number) => (v <= 0.04045 ? v / 12.92 : ((v + 0.055) / 1.055) ** 2.4);
  return 0.2126 * lin(r) + 0.7152 * lin(g) + 0.0722 * lin(b);
}

function contrast(a: Rgb, b: Rgb): number {
  const [hi, lo] = [relativeLuminance(a), relativeLuminance(b)].sort((x, y) => y - x);
  return (hi + 0.05) / (lo + 0.05);
}

/** `bg-token/NN` — the token composited over `surface` at `alpha`. */
function tint(fg: Rgb, alpha: number, surface: Rgb): Rgb {
  return [0, 1, 2].map((i) => fg[i] * alpha + surface[i] * (1 - alpha)) as Rgb;
}

const AA = 4.5;

/**
 * The tinted pairs that actually exist in the components, token by token —
 * each entry is [tailwind alpha, the surface token the chip is drawn on].
 * Deliberately NOT a cross-product: `bg-info/40` and `bg-destructive/40` are
 * dots and icon-button hovers with no coloured text on them, and no token
 * value can clear 4.5:1 against a 40% wash of itself.
 */
const TINTED_PAIRS: Record<string, Array<[number, string]>> = {
  // Badge, Alert, StockStatusBadge — the core stock signal, on cards and rows.
  success: [[0.1, "surface-panel"], [0.1, "surface-sunken"], [0.15, "popover"]],
  warning: [[0.1, "surface-panel"], [0.1, "surface-sunken"], [0.15, "popover"]],
  info: [[0.1, "surface-panel"], [0.1, "surface-sunken"]],
  // Plus Button's destructive variant and the dark Badge, which go to /20.
  destructive: [
    [0.1, "surface-panel"],
    [0.1, "surface-sunken"],
    [0.15, "popover"],
    [0.2, "surface-panel"],
  ],
};

describe.each([
  ["light", ":root {"],
  ["dark", '[data-theme="dark"] {'],
])("status palette in %s theme", (theme, selector) => {
  const t = tokens(selector);
  const rgb = (name: string) => {
    const v = t[name];
    if (!v) throw new Error(`--${name} missing from the ${theme} block`);
    return hslToRgb(v);
  };

  it.each(Object.keys(TINTED_PAIRS))("text-%s clears AA on its own tint", (name) => {
    const fg = rgb(name);
    for (const [alpha, surfaceToken] of TINTED_PAIRS[name]) {
      const ratio = contrast(fg, tint(fg, alpha, rgb(surfaceToken)));
      expect(
        ratio,
        `text-${name} on bg-${name}/${alpha * 100} over --${surfaceToken} = ${ratio.toFixed(2)}:1`
      ).toBeGreaterThanOrEqual(AA);
    }
  });

  it("Alert destructive clears AA on --surface-risk", () => {
    const ratio = contrast(rgb("destructive"), rgb("surface-risk"));
    expect(ratio, `text-destructive on surface-risk = ${ratio.toFixed(2)}:1`)
      .toBeGreaterThanOrEqual(AA);
  });

  // The other half of the same token: solid `bg-X` with `text-X-foreground`
  // (AlertBell's count badge, the setup-wizard step chips). In dark these
  // fills are bright, so their foreground has to be dark ink, not near-white.
  it.each(["success", "warning", "destructive", "info"])(
    "text-%s-foreground clears AA on the solid fill",
    (name) => {
      const ratio = contrast(rgb(name), rgb(`${name}-foreground`));
      expect(ratio, `${name}-foreground on bg-${name} = ${ratio.toFixed(2)}:1`)
        .toBeGreaterThanOrEqual(AA);
    }
  );
});
