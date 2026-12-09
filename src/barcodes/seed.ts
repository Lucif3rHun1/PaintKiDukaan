import { create } from "zustand";
import { getItem, listBrands, recordLabelPrint } from "@/domain/items/api";
import { formatItemName } from "@/domain/items/display";
import type { Brand, Item } from "@/domain/types";
import { extractError } from "@/lib/extractError";
import { toast } from "@/lib/feedback/toast";
import { setHash } from "@/lib/navigate";
import { routes } from "@/lib/routes";
import { takeUiLease, useSecurity } from "@/lib/security/state";
import type { LabelOperation } from "@/lib/security/idleCheckpoint";
import { getSetting, loadString } from "@/lib/settings";
import { itemGroup, labelCount, labelPrice, mergeGroups, plural, type BatchGroup } from "./labelJobs";

export type HistoryRow = Parameters<typeof recordLabelPrint>[0];

type LabelBatch = {
  groups: BatchGroup[];
  /** Where seeded labels came from (inward bills, items), oldest first. */
  sources: string[];
  /** The batch as it stands has reached a printer. Any edit clears it. */
  printed: boolean;
  blockedOperation: LabelOperation | null;
  /** History rows whose write failed; Retry save sends exactly these. */
  unsaved: HistoryRow[];
  add: (groups: readonly BatchGroup[], source?: string) => void;
  setCopies: (id: number, copies: number) => void;
  remove: (id: number) => void;
  clear: () => void;
  markPrinted: () => void;
  setUnsaved: (rows: HistoryRow[]) => void;
};

// The label batch lives here, not in the page, so it survives leaving
// #/barcodes and so seedLabels (inward, items) can add to it from anywhere.
export const useLabelBatch = create<LabelBatch>((set) => ({
  groups: [],
  sources: [],
  printed: false,
  blockedOperation: null,
  unsaved: [],
  // Adding to a printed batch starts a new one, so the printed labels can't go out twice.
  add: (incoming, source) =>
    set((s) => {
      if (s.blockedOperation) return s;
      const groups = s.printed ? [] : s.groups;
      const sources = s.printed ? [] : s.sources;
      return {
        groups: mergeGroups(groups, incoming),
        sources: source && !sources.includes(source) ? [...sources, source] : sources,
        printed: false,
      };
    }),
  setCopies: (id, copies) =>
    set((s) => ({ groups: s.groups.map((g) => (g.id === id ? { ...g, copies } : g)), printed: false })),
  remove: (id) => set((s) => ({ groups: s.groups.filter((g) => g.id !== id), printed: false })),
  clear: () => set({ groups: [], sources: [], printed: false, blockedOperation: null }),
  markPrinted: () => set({ printed: true }),
  setUnsaved: (unsaved) => set({ unsaved }),
}));

// Capture runs before the security transition. Never carry the live batch into another session.
useSecurity.subscribe((state, previous) => {
  if ((state.phase !== "unlocked" && state.phase !== previous.phase) || state.session !== previous.session) {
    useLabelBatch.setState({ groups: [], sources: [], printed: false, unsaved: [], blockedOperation: null });
  }
});

/** The v2 name projection already includes the group and, for non-default variations, its label. */
export function defaultLabelLines(
  item: Pick<Item, "name" | "brand_id" | "label_line1" | "label_line2"> &
    Parameters<typeof labelPrice>[0] & { group_id?: number },
  shopName: string,
  brands: Brand[],
): { line1: string; line2: string } {
  if (item.group_id != null || item.has_catalogue_rate != null) {
    const brand = brands.find((entry) => entry.id === item.brand_id);
    return {
      line1: brand ? `${brand.name}-${item.name}` : item.name,
      line2: [labelPrice(item), item.label_line1, item.label_line2].filter(Boolean).join(" · "),
    };
  }
  return { line1: item.label_line1 || shopName, line2: item.label_line2 || formatItemName(item, brands) };
}

/** Queue copies from counts already in sell units (never basis quantities) and
 *  open the labels page. An item without a minted barcode or that can't be
 *  loaded is skipped and named in the toast. A reprint
 *  passes the lines it printed with (null prints that line blank). */
export async function seedLabels(
  lines: readonly { item_id: number; qty: number; line1?: string | null; line2?: string | null }[],
  source: string,
  live: () => boolean = takeUiLease(),
): Promise<void> {
  if (!live()) return;
  if (useLabelBatch.getState().blockedOperation) {
    toast.warning("Review and clear the interrupted label batch before adding more labels.");
    return;
  }
  const startHash = window.location.hash;
  try {
    const [shopName, brands] = await Promise.all([loadString(getSetting, "shop_name").catch(() => ""), listBrands()]);
    if (!live()) return;
    const skipped: string[] = [];
    const loadItem = async (id: number): Promise<(Item & { barcode: string; displayName: string }) | null> => {
      let name = `Item #${id}`;
      try {
        const item = await getItem(id);
        if (!live()) return null;
        if (!item) throw new Error("item not found");
        name = formatItemName(item, brands);
        if (!item.barcode) throw new Error("no shop barcode");
        return { ...item, barcode: item.barcode, displayName: name };
      } catch (e) {
        if (!live()) return null;
        console.warn(`[seedLabels] skipped ${name}:`, e);
        skipped.push(name);
        return null;
      }
    };

    const items = new Map<number, Awaited<ReturnType<typeof loadItem>>>();
    const groups: BatchGroup[] = [];
    for (const line of lines) {
      if (!live()) return;
      if (!items.has(line.item_id)) items.set(line.item_id, await loadItem(line.item_id));
      const item = items.get(line.item_id);
      if (!item) continue;
      const text = "line1" in line
        ? { line1: line.line1 ?? "", line2: line.line2 ?? "" }
        : defaultLabelLines(item, shopName, brands);
      groups.push(itemGroup({
        itemId: item.id, itemName: item.displayName, barcode: item.barcode, sku: item.sku_code, count: line.qty, ...text,
      }));
    }

    // The user moved on while barcodes were made: don't pull them to the labels page.
    if (!live() || window.location.hash !== startHash || useLabelBatch.getState().blockedOperation) return;
    const note = skipped.length > 0
      ? ` · ${skipped.length} item${plural(skipped.length)} skipped: ${skipped.join(", ")}`
      : "";
    const count = labelCount(groups);
    if (count === 0) {
      toast.warning(`No labels to print${note}`);
      return;
    }
    useLabelBatch.getState().add(groups, source);
    setHash(routes.labels);
    const message = `${count} label${plural(count)} queued${note}`;
    if (note) toast.warning(message);
    else toast.success(message);
  } catch (e) {
    if (live()) toast.error(`Couldn't prepare labels: ${extractError(e)}`);
  }
}
