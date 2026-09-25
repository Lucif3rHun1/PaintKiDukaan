import { Fragment, type ReactNode } from "react";

import { LoadError } from "./LoadError";
import { Skeleton } from "./Skeleton";
import { cn } from "./cn";

export interface SummarySegment {
  label?: string;
  value: ReactNode;
}

export interface SummaryLineProps {
  segments: readonly SummarySegment[];
  loading?: boolean;
  error?: unknown;
  onRetry?: () => void;
  className?: string;
}

/** One line of period totals above a list: "Bills: 42 · ₹1,23,400 · collected ₹98,000 (79%)". */
export function SummaryLine({ segments, loading, error, onRetry, className }: SummaryLineProps) {
  if (loading) return <Skeleton width="24rem" className={cn("my-1 max-w-full", className)} />;
  if (error) return <LoadError compact error={error} title="Totals unavailable" onRetry={onRetry} className={className} />;
  return (
    <p className={cn("flex flex-wrap items-center gap-x-2 text-sm text-muted-foreground", className)}>
      {segments.map((segment, i) => (
        <Fragment key={i}>
          {i > 0 ? <span aria-hidden="true">·</span> : null}
          <span>
            {segment.label ? `${segment.label} ` : null}
            <span className="font-medium text-foreground tabular-nums">{segment.value}</span>
          </span>
        </Fragment>
      ))}
    </p>
  );
}
