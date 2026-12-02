import type { ElementType, ReactNode } from "react";
import { Card } from "./Card";
import { EmptyState } from "./EmptyState";
import { LoadError } from "./LoadError";
import { SkeletonRow } from "./SkeletonRow";
import { cn } from "./cn";

export type TopItemsBadgeTone = "primary" | "warning" | "info" | "success" | "danger";

export interface TopItemsCardItem {
  /** Stable React key */
  id?: string | number;
  /** Display name (truncated with ellipsis if too long) */
  name: string;
  /** One figure per column after the first, in column order. */
  cells: ReactNode[];
  /** Makes the whole row a link (e.g. the item or party page). */
  href?: string;
}

export interface TopItemsCardProps {
  title: string;
  subtitle?: ReactNode;
  /** Column headings: the first heads the name, each later one a right-aligned figure column
   *  (`width` is its Tailwind width class, default "w-20"), so figures line up under their heading. */
  columns: { label: string; width?: string }[];
  items: TopItemsCardItem[] | undefined;
  loading?: boolean;
  /** Numbered rank badge on each row. Off for worklists such as "Reorder now". */
  ranked?: boolean;
  badgeTone?: TopItemsBadgeTone;
  /** Header action slot (right-aligned in card header) */
  headerAction?: ReactNode;
  /** Empty state shown when items array is empty (after loading). `primary` is its action, e.g. a create link. */
  emptyState?: { icon?: ElementType<{ className?: string }> | ReactNode; title: string; description?: string; primary?: ReactNode };
  /** Query error. With no items: "Couldn't load" + Retry instead of the empty state. With cached items: a "Couldn't refresh" note. */
  error?: unknown;
  onRetry?: () => void;
  /** Optional className for the Card */
  className?: string;
}

/** 36px list row; a linked row is one full-width anchor, so Tab/Enter open it. */
const ROW_CLASS = "flex min-h-9 items-center justify-between gap-3 px-4 py-1.5 text-sm";
const ROW_LINK_CLASS =
  "outline-none transition-colors hover:bg-muted/50 focus-visible:bg-muted/50 focus-visible:ring-2 focus-visible:ring-inset focus-visible:ring-ring/40";

const toneClasses: Record<TopItemsBadgeTone, string> = {
  primary: "bg-primary/10 text-primary",
  warning: "bg-warning/10 text-warning",
  info: "bg-info/10 text-info",
  success: "bg-success/10 text-success",
  danger: "bg-destructive/10 text-destructive",
};

const cellClass = (width = "w-20") => cn("shrink-0 text-right text-xs tabular-nums text-muted-foreground", width);

/**
 * List card with column headings: (rank badge +) truncated name + fixed-width figure columns.
 * Used for the dashboard's rankings, dues lists and stock worklists.
 *
 * Items array is the source of truth; the component handles loading/empty
 * states so callers don't repeat the boilerplate.
 */
export function TopItemsCard({
  title,
  subtitle,
  columns,
  items,
  loading,
  ranked = true,
  badgeTone = "primary",
  headerAction,
  emptyState,
  error,
  onRetry,
  className,
}: TopItemsCardProps) {
  const tone = toneClasses[badgeTone];
  const [nameColumn, ...figureColumns] = columns;

  return (
    <Card className={className} size="sm">
      <Card.Header className={cn("flex items-center justify-between", !subtitle && !headerAction && "py-3")}>
        <div>
          <h3 className="text-sm font-semibold">{title}</h3>
          {subtitle ? <div className="mt-0.5 text-xs text-muted-foreground">{subtitle}</div> : null}
        </div>
        {headerAction}
      </Card.Header>
      <Card.Body className="p-0">
        {loading ? (
          <div className="p-3"><SkeletonRow count={5} /></div>
        ) : error && !items?.length ? (
          <LoadError compact error={error} title="Couldn't load" onRetry={onRetry} className="justify-center px-4 py-8" />
        ) : !items || items.length === 0 ? (
          emptyState ? (
            <div className="px-3">
              <EmptyState icon={emptyState.icon} title={emptyState.title} description={emptyState.description} primary={emptyState.primary} />
            </div>
          ) : (
            <EmptyState title="No data" className="py-8 sm:py-8" />
          )
        ) : (
          <>
            <div className="flex items-center justify-between gap-3 border-b border-border px-4 py-1 text-xs font-medium text-muted-foreground">
              <div className="flex min-w-0 flex-1 gap-3">
                {ranked ? <span className="w-6 shrink-0 text-center">#</span> : null}
                <span className="truncate">{nameColumn.label}</span>
              </div>
              {figureColumns.map((c) => (
                <span key={c.label} className={cellClass(c.width)}>{c.label}</span>
              ))}
            </div>
            <ul className="divide-y divide-border">
              {items.map((item, i) => {
                const content = (
                  <>
                    <div className="flex min-w-0 flex-1 items-center gap-3">
                      {ranked ? (
                        <span
                          className={cn(
                            "flex h-6 w-6 shrink-0 items-center justify-center rounded-full text-xs font-medium tabular-nums",
                            tone,
                          )}
                        >
                          {i + 1}
                        </span>
                      ) : null}
                      <span className="min-w-0 flex-1 truncate font-medium">{item.name}</span>
                    </div>
                    {figureColumns.map((c, j) => (
                      <div key={c.label} className={cellClass(c.width)}>{item.cells[j]}</div>
                    ))}
                  </>
                );
                return (
                  <li key={item.id ?? `${item.name}-${i}`}>
                    {item.href ? (
                      <a href={item.href} className={cn(ROW_CLASS, ROW_LINK_CLASS)}>{content}</a>
                    ) : (
                      <div className={ROW_CLASS}>{content}</div>
                    )}
                  </li>
                );
              })}
            </ul>
          </>
        )}
        {error && items?.length && !loading ? (
          <LoadError compact error={error} title="Couldn't refresh" onRetry={onRetry} className="border-t border-border px-4 py-2" />
        ) : null}
      </Card.Body>
    </Card>
  );
}
