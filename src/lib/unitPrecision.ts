import { useCallback } from "react";
import { useQuery } from "@tanstack/react-query";

import { listSaleUnits } from "../domain/units/api";

export type UnitPrecision = 0 | 3;
export type PrecisionOf = (code: string) => UnitPrecision;

/** Used until the unit list loads, and for codes missing from it. */
export const fallbackPrecision: PrecisionOf = (code) => (code === "mtr" || code === "kg" ? 3 : 0);

export function stepForPrecision(precision: number): number {
  return 10 ** -precision;
}

/** Sale-unit `quantity_precision` lookup, backed by the shared ["sale-units"] query. */
export function useUnitPrecision(): PrecisionOf {
  const { data } = useQuery({ queryKey: ["sale-units"], queryFn: () => listSaleUnits() });
  return useCallback<PrecisionOf>(
    (code) => {
      const u = data?.find((x) => x.code === code);
      if (!u) return fallbackPrecision(code);
      return u.quantity_precision > 0 ? 3 : 0;
    },
    [data],
  );
}
