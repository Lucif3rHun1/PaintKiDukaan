import { AlertCircle } from "lucide-react";

import { extractError } from "../../lib/extractError";
import { Alert } from "./Alert";
import { Button } from "./Button";
import { cn } from "./cn";

export interface LoadErrorProps {
  error: unknown;
  title?: string;
  onRetry?: () => void;
  /** One muted line for small regions (cards, KPI tiles); the message moves to a tooltip. */
  compact?: boolean;
  className?: string;
}

/** A failed read: says what could not load, why, and offers Retry. Never a fake empty state. */
export function LoadError({ error, title = "Couldn't load data", onRetry, compact, className }: LoadErrorProps) {
  const message = extractError(error);
  const retry = onRetry ? (
    <Button type="button" size="xs" variant={compact ? "link" : "secondary"} onClick={onRetry} className={compact ? "h-auto px-0" : "mt-2"}>
      Retry
    </Button>
  ) : null;
  if (compact) {
    return (
      <p role="status" title={message} className={cn("flex flex-wrap items-center gap-1.5 text-xs text-muted-foreground", className)}>
        <AlertCircle aria-hidden="true" className="size-3.5 shrink-0 text-destructive" />
        <span>{title}</span>
        <span className="sr-only">: {message}</span>
        {retry}
      </p>
    );
  }
  return (
    <Alert variant="destructive" title={title} className={className}>
      {message}
      {retry ? <div>{retry}</div> : null}
    </Alert>
  );
}
