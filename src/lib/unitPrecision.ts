import { useCallback } from "react";
import { useQuery } from "@tanstack/react-query";

import { unitRegistryQuery } from "../domain/units/api";

export type UnitPrecision = 0 | 3;
export type PrecisionOf = (code: string) => UnitPrecision | undefined;

export function stepForPrecision(precision: UnitPrecision): number {
  return 10 ** -precision;
}

export function useUnitPrecision() {
  const { data, error, isSuccess: ready } = useQuery(unitRegistryQuery);
  const precisionOf = useCallback<PrecisionOf>(
    (code) => ready ? data.find((unit) => unit.code === code)?.quantity_precision : undefined,
    [data, ready],
  );
  return { ready, error, precisionOf };
}
