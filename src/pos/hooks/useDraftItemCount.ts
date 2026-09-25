import { useEffect, useState } from "react";

import { getDraft } from "../api";

/** Lines in the saved draft of this form; 0 when there is none or it can't be read. */
export function useDraftItemCount(formType: string): number {
  const [count, setCount] = useState(0);
  useEffect(() => {
    let cancelled = false;
    getDraft(formType)
      .then((draft) => {
        const data: unknown = draft ? JSON.parse(draft.data_json) : null;
        const lines = typeof data === "object" && data !== null && "lines" in data && Array.isArray(data.lines) ? data.lines.length : 0;
        if (!cancelled) setCount(lines);
      })
      // A missing or unreadable draft only hides the chip.
      .catch(() => undefined);
    return () => { cancelled = true; };
  }, [formType]);
  return count;
}
