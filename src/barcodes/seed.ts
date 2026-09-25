import { create } from "zustand";
import type { BatchLabel } from "@/pos/print";
import { getItem, listBrands, previewNextBarcode, updateItem } from "@/domain/items/api";
import { formatItemName } from "@/domain/items/display";
import { extractError } from "@/lib/extractError";
import { toast } from "@/lib/feedback/toast";
import { setHash } from "@/lib/navigate";
import { routes } from "@/lib/routes";
import { getSetting, loadString } from "@/lib/settings";

export type SeedRow = {
  id: number;
  label: BatchLabel;
  itemId?: number;
  itemName: string;
};

type LabelBatchSeed = {
  rows: SeedRow[];
  source: string | null;
  setSeed: (rows: SeedRow[], source: string) => void;
  consume: () => SeedRow[];
  clear: () => void;
};

// Cross-page handoff: seedLabels (or ItemForm / ItemList) writes a pre-built
// label batch here, then navigates to #/barcodes. BulkLabelsPage consumes
// the seed on mount and clears it.
export const useLabelBatchSeed = create<LabelBatchSeed>((set, get) => ({
  rows: [],
  source: null,
  setSeed: (rows, source) => set({ rows, source }),
  consume: () => {
    const { rows } = get();
    set({ rows: [], source: null });
    return rows;
  },
  clear: () => set({ rows: [], source: null }),
}));
/** Queue one label per whole base unit of each line (at least one) and open the
 *  labels page. An item without a barcode gets one generated; an item that can't
 *  be loaded or given a barcode is skipped and named in the toast. A reprint
 *  passes the lines it printed with (null prints that line blank). */
export async function seedLabels(
  lines: readonly { item_id: number; qty: number; line1?: string | null; line2?: string | null }[],
  source: string,
): Promise<void> {
  const startHash = window.location.hash;
  try {
    // A stocker can't read settings yet (B26, S17): print without the shop name, as the labels page does.
    const [shopName, brands] = await Promise.all([loadString(getSetting, "shop_name").catch(() => ""), listBrands()]);
    const skipped: string[] = [];
    const loadLabel = async (id: number): Promise<BatchLabel | null> => {
      let name = `Item #${id}`;
      try {
        const item = await getItem(id);
        if (!item) throw new Error("item not found");
        name = formatItemName(item, brands);
        let barcode = item.barcode;
        if (!barcode) {
          barcode = await previewNextBarcode(item.brand_id ?? null, item.name);
          await updateItem(id, { barcode });
        }
        // The item's own label lines win; the shop name and item name fill in.
        return {
          barcode,
          line1: item.label_line1 || shopName || undefined,
          line2: item.label_line2 || name,
          sku: item.sku_code ?? undefined,
        };
      } catch (e) {
        console.warn(`[seedLabels] skipped ${name}:`, e);
        skipped.push(name);
        return null;
      }
    };

    const labels = new Map<number, BatchLabel | null>();
    const rows: SeedRow[] = [];
    for (const line of lines) {
      if (!labels.has(line.item_id)) labels.set(line.item_id, await loadLabel(line.item_id));
      const label = labels.get(line.item_id);
      if (!label) continue;
      const printed = "line1" in line ? { line1: line.line1 ?? undefined, line2: line.line2 ?? undefined } : {};
      for (let i = 0; i < Math.max(1, Math.floor(line.qty)); i++) {
        rows.push({ id: rows.length + 1, label: { ...label, ...printed }, itemId: line.item_id, itemName: label.line2 ?? "" });
      }
    }

    // The user moved on while barcodes were made: don't pull them to the labels page.
    if (window.location.hash !== startHash) return;
    const note = skipped.length > 0
      ? ` · ${skipped.length} item${skipped.length === 1 ? "" : "s"} skipped: ${skipped.join(", ")}`
      : "";
    if (rows.length === 0) {
      toast.warning(`No labels to print${note}`);
      return;
    }
    useLabelBatchSeed.getState().setSeed(rows, source);
    setHash(routes.labels);
    const message = `${rows.length} label${rows.length === 1 ? "" : "s"} queued${note}`;
    if (note) toast.warning(message);
    else toast.success(message);
  } catch (e) {
    toast.error(`Couldn't prepare labels: ${extractError(e)}`);
  }
}
