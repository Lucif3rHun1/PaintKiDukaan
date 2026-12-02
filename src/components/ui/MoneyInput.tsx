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
}

function formatEditableValue(paise: number): string {
  if (!Number.isFinite(paise) || paise === 0) return "0.00";
  return EDIT_FORMAT.format(paise / 100);
}

function idleValue(paise: number, zeroLabel: string | undefined): string {
  return zeroLabel != null && paise === 0 ? "" : formatEditableValue(paise);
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
}: MoneyInputProps) {
  const errorId = useId();
  const [focused, setFocused] = useState(false);
  const [invalid, setInvalid] = useState(false);
  const [display, setDisplay] = useState(() => idleValue(value, zeroLabel));

  useEffect(() => {
    // Never overwrite text the user has been told is invalid — that is what
    // silently turned a typo into ₹0 at the counter.
    if (!focused && !invalid) setDisplay(idleValue(value, zeroLabel));
  }, [focused, invalid, value, zeroLabel]);

  function commitValue() {
    const raw = display.trim();
    if (raw === "") {
      if (required) {
        setInvalid(true);
        return;
      }
      setInvalid(false);
      onChange(0);
      setDisplay(zeroLabel != null ? "" : "0.00");
      return;
    }

    const nextPaise = tryParseRupeesToPaise(raw);
    if (nextPaise === null || (min != null && nextPaise < min)) {
      setInvalid(true);
      return;
    }
    setInvalid(false);
    onChange(nextPaise);
    setDisplay(formatEditableValue(nextPaise));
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
          value={display}
          onChange={(event) => {
            setDisplay(event.target.value);
            if (invalid) setInvalid(false);
          }}
          onFocus={() => {
            setFocused(true);
            setDisplay(value === 0 && zeroLabel != null ? "" : formatEditableValue(value));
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
          aria-invalid={invalid || undefined}
          aria-describedby={invalid ? errorId : undefined}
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
          Enter a valid amount
        </p>
      )}
    </div>
  );
}
