import { type ElementType, type ReactNode } from "react";
import { Card } from "./Card";
import { LoadError } from "./LoadError";
import { Money } from "./Money";
import { Skeleton } from "./Skeleton";

function cnTone(...c: string[]): string {
  return c.filter(Boolean).join(" ");
}

export interface MetricCardProps {
  icon: ElementType<{ className?: string }>;
  label: string;
  /** The value. Pass null when there is none yet, so a failed query shows Retry instead of a fake 0. */
  children: ReactNode;
  loading?: boolean;
  /** Query error. With no value: an unavailable state with Retry. With a cached value: a "Couldn't refresh" note. */
  error?: unknown;
  onRetry?: () => void;
  tone?: "primary" | "success" | "warning" | "info" | "destructive";
  footer?: ReactNode;
  /** Neutral value text (tone on the icon only). Dashboard passes this;
   *  detail pages keep the legacy tone-colored value. */
  neutralValue?: boolean;
}

const toneTextClasses: Record<NonNullable<MetricCardProps["tone"]>, string> = {
  primary: "text-primary",
  success: "text-success",
  warning: "text-warning",
  info: "text-info",
  destructive: "text-destructive",
};

const toneIconBgClasses: Record<NonNullable<MetricCardProps["tone"]>, string> = {
  primary: "bg-primary/10 text-primary",
  success: "bg-success/10 text-success",
  warning: "bg-warning/10 text-warning",
  info: "bg-info/10 text-info",
  destructive: "bg-destructive/10 text-destructive",
};

// Values stay neutral (text-foreground): tone lives on the icon and deltas
// only. Semantic text color is reserved for receivable>0 / 90+ bucket /
// negative margin (destructive) and margin/net>=0 (success), applied by
// callers on the specific line.

export function MetricCard({
  icon: Icon,
  label,
  children,
  loading,
  tone = "primary",
  footer,
  error,
  onRetry,
  neutralValue = false,
}: MetricCardProps) {
  return (
    <Card className="h-full" depth="raised" size="sm">
      <Card.Body className="flex flex-1 flex-col gap-2">
        <div className="flex items-center justify-between text-xs text-muted-foreground">
          <span className="text-pretty">{label}</span>
          <div className={cnTone("flex h-6 w-6 items-center justify-center rounded-md", toneIconBgClasses[tone])}>
            <Icon aria-hidden="true" className="h-3.5 w-3.5" />
          </div>
        </div>
        {loading ? (
          <Skeleton className="h-8 w-28" />
        ) : error && children == null ? (
          <LoadError compact error={error} title="Couldn't load" onRetry={onRetry} className="min-h-7" />
        ) : (
          <div
            className={cnTone(
              "text-2xl font-bold leading-7 tabular-nums",
              neutralValue ? "text-foreground" : toneTextClasses[tone],
            )}
          >
            {children}
          </div>
        )}
        {error && children != null && !loading ? (
          <LoadError compact error={error} title="Couldn't refresh" onRetry={onRetry} />
        ) : null}
        {footer && <div className="mt-auto pt-2">{footer}</div>}
      </Card.Body>
    </Card>
  );
}

export { Money };
