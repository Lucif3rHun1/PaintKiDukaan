import { formatRupeesFromPaise, formatRupeesCompact } from "../../lib/money";
import { cn } from "./cn";

export interface MoneyProps {
  paise: number;
  compact?: boolean;
  muted?: boolean;
  negative?: boolean;
  /** An outstanding balance: 0 is "—", below 0 is a muted "Advance ₹x", and money owed to us is red. */
  balance?: "receivable" | "payable";
  className?: string;
}

export function Money({ paise, compact, muted, negative, balance, className }: MoneyProps) {
  const format = compact ? formatRupeesCompact : formatRupeesFromPaise;
  const settled = balance !== undefined && paise <= 0;
  const text = !settled ? format(paise) : paise === 0 ? "—" : `Advance ${format(-paise)}`;
  const destructive = balance ? balance === "receivable" && paise > 0 : negative || paise < 0;
  return (
    <span
      className={cn(
        "tabular-nums",
        (muted || settled) && "text-muted-foreground",
        destructive && "text-destructive",
        className,
      )}
    >
      {text}
    </span>
  );
}

// ponytail: keep inner structure (value flex-1 justify-end) in sync with
// MoneyInput — read-only text gets ₹ from formatRupeesFromPaise(), not a second
// prefix span. Don't simplify to a single text span.
export interface MoneyStaticProps {
  paise: number;
  className?: string;
  tone?: "default" | "muted" | "destructive" | "success";
}

export function MoneyStatic({
  paise,
  className,
  tone = "default",
}: MoneyStaticProps) {
  return (
    <div className={cn("flex items-center justify-end gap-1.5", className)}>
      <span
        className={cn(
          "tabular-nums",
          tone === "muted" && "text-muted-foreground",
          tone === "destructive" && "text-destructive",
          tone === "success" && "text-success",
        )}
      >
        {formatRupeesFromPaise(paise)}
      </span>
    </div>
  );
}
