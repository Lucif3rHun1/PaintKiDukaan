import { useEffect, useId, useState } from "react";

import { tryParseRupeesToPaise } from "../../lib/money";
import { cn } from "./cn";

const EDIT_FORMAT = new Intl.NumberFormat("en-IN", {
  minimumFractionDigits: 2,
  maximumFractionDigits: 2,
});

export interface MoneyInputProps {
  value: number;
  onChange: (paise: number) => void;
  disabled?: boolean;
  required?: boolean;
  min?: number;
  className?: string;
  tone?: "light" | "dark";
  /** Also takes focus when its InlineDialog opens. */
  autoFocus?: boolean;
  /** Shown instead of 0.00 while not focused, e.g. "-" for an optional discount. */
  zeroLabel?: string;
  raw?: { value: string | undefined; onChange: (value: string | undefined) => void };
  ariaLabel?: string;
  /** Interpret value, min and onChange as integer milli-paise instead of paise. */
  milliPaise?: boolean;
}

function formatEditableValue(paise: number, milliPaise: boolean): string {
  if (!Number.isFinite(paise) || paise === 0) return "0.00";
  if (milliPaise) {
    const digits = BigInt(Math.abs(paise)).toString().padStart(6, "0");
    const whole = BigInt(digits.slice(0, -5)).toLocaleString("en-IN");
    const fraction = digits.slice(-5).replace(/0+$/, "").padEnd(2, "0");
    return `${paise < 0 ? "-" : ""}${whole}.${fraction}`;
  }
  return EDIT_FORMAT.format(paise / 100);
}

function parseMilliPaise(text: string): number | null {
  const match = /^([+-]?)(\d*|\d{1,3}(?:,\d{2})*,\d{3})(?:\.(\d{0,5}))?$/.exec(text);
  if (!match || (!match[2] && !match[3])) return null;
  const amount = BigInt(`${match[1]}${match[2].replace(/,/g, "")}${(match[3] ?? "").padEnd(5, "0")}`);
  const limit = BigInt(Number.MAX_SAFE_INTEGER);
  return amount < -limit || amount > limit ? null : Number(amount);
}

function idleValue(paise: number, zeroLabel: string | undefined, milliPaise: boolean): string {
  return zeroLabel != null && paise === 0 ? "" : formatEditableValue(paise, milliPaise);
}

export function MoneyInput({
  value,
  onChange,
  disabled = false,
  required = false,
  min,
  className,
  tone = "light",
  autoFocus,
  zeroLabel,
  raw,
  ariaLabel,
  milliPaise = false,
}: MoneyInputProps) {
  const errorId = useId();
  const [focused, setFocused] = useState(false);
  const [invalid, setInvalid] = useState(false);
  const [display, setDisplay] = useState(() => idleValue(value, zeroLabel, milliPaise));
  const showPending = raw?.value !== undefined && !focused && !invalid;

  useEffect(() => {
    // Never overwrite text the user has been told is invalid — that is what
    // silently turned a typo into ₹0 at the counter.
    if (!focused && !invalid) setDisplay(idleValue(value, zeroLabel, milliPaise));
  }, [focused, invalid, value, zeroLabel, milliPaise]);

  function commitValue() {
    const text = (raw?.value ?? display).trim();
    if (text === "") {
      if (required) {
        setInvalid(true);
        return;
      }
      setInvalid(false);
      raw?.onChange(undefined);
      onChange(0);
      setDisplay(zeroLabel != null ? "" : "0.00");
      return;
    }

    const nextPaise = milliPaise ? parseMilliPaise(text) : tryParseRupeesToPaise(text);
    if (nextPaise === null || (min != null && nextPaise < min)) {
      setInvalid(true);
      return;
    }
    setInvalid(false);
    raw?.onChange(undefined);
    onChange(nextPaise);
    setDisplay(formatEditableValue(nextPaise, milliPaise));
  }

  return (
    <div className={className}>
      <div className="flex items-center justify-end gap-1.5">
        <span
          className={cn(
            "shrink-0 text-sm tabular-nums",
            tone === "dark" ? "text-muted-foreground" : "text-muted-foreground",
          )}
        >
          ₹
        </span>
        <input
          type="text"
          inputMode="decimal"
          value={raw?.value ?? display}
          onChange={(event) => {
            setDisplay(event.target.value);
            raw?.onChange(event.target.value);
            if (invalid) setInvalid(false);
          }}
          onFocus={() => {
            setFocused(true);
            setDisplay(value === 0 && zeroLabel != null ? "" : formatEditableValue(value, milliPaise));
          }}
          onBlur={() => {
            setFocused(false);
            commitValue();
          }}
          onKeyDown={(event) => {
            if (event.key === "Enter") event.currentTarget.blur();
          }}
          disabled={disabled}
          required={required}
          min={min}
          autoFocus={autoFocus}
          placeholder={zeroLabel}
          data-autofocus={autoFocus || undefined}
          data-money-pending={raw?.value !== undefined || undefined}
          aria-label={ariaLabel}
          aria-invalid={invalid || undefined}
          aria-describedby={invalid || showPending ? errorId : undefined}
          className={cn(
            "min-h-10 w-full rounded border px-2 py-1.5 text-right text-sm tabular-nums outline-none transition-colors disabled:cursor-not-allowed",
            invalid && "border-destructive text-destructive focus:border-destructive focus:ring-destructive/20",
            tone === "dark"
              ? "border-border bg-background text-foreground placeholder:text-muted-foreground focus:border-primary focus:ring-2 focus:ring-primary/20 disabled:opacity-50"
              : "border-border bg-background text-foreground placeholder:text-muted-foreground focus:border-primary focus:ring-2 focus:ring-primary/20 disabled:bg-muted disabled:text-muted-foreground",
          )}
        />
      </div>
      {/* A rejected amount is never written through, so it needs a message a
          cashier can actually read — a `title` tooltip reaches neither
          keyboard nor screen reader. */}
      {invalid && (
        <p id={errorId} role="alert" className="mt-1 text-right text-xs text-destructive">
          {milliPaise ? "Enter a valid rate with up to five decimal places in rupees" : "Enter a valid amount"}
        </p>
      )}
      {showPending && (
        <p id={errorId} className="mt-1 text-right text-xs text-muted-foreground">
          Focus and leave this amount to apply it.
        </p>
      )}
    </div>
  );
}
