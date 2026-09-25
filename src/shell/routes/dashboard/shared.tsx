import { type ReactNode } from "react";

import { LoadError, SkeletonRow } from "../../../components/ui";

interface RowProps {
  icon: React.ElementType<{ className?: string }>;
  label: string;
  value: ReactNode;
}

export function Row({ icon: Icon, label, value }: RowProps) {
  return (
    <div className="flex items-center justify-between gap-3">
      <span className="flex items-center gap-2 text-muted-foreground">
        <Icon className="h-4 w-4" />
        {label}
      </span>
      <span className="font-medium tabular-nums">{value}</span>
    </div>
  );
}

interface RegionQuery {
  isLoading: boolean;
  error: unknown;
  data: unknown;
  refetch: () => unknown;
}

/** loading / error / onRetry for a region fed by `queries`: any failed input fails the region. */
export function regionState(...queries: RegionQuery[]) {
  return {
    loading: queries.some((q) => q.isLoading),
    error: queries.find((q) => q.error)?.error,
    onRetry: () => queries.forEach((q) => void q.refetch()),
  };
}

/** Loading, then error with Retry, then `children`. Cached content stays, with a "Couldn't refresh" note. */
export function QueryRegion({
  queries,
  name,
  skeleton = <SkeletonRow count={3} />,
  children,
}: {
  queries: RegionQuery[];
  name: string;
  skeleton?: ReactNode;
  children: ReactNode;
}) {
  const { loading, error, onRetry } = regionState(...queries);
  if (loading) return skeleton;
  if (error && queries.some((q) => q.data === undefined)) {
    return <LoadError compact error={error} title={`Couldn't load ${name}`} onRetry={onRetry} className="justify-center py-6" />;
  }
  return (
    <>
      {children}
      {error ? <LoadError compact error={error} title="Couldn't refresh" onRetry={onRetry} className="pt-1" /> : null}
    </>
  );
}
