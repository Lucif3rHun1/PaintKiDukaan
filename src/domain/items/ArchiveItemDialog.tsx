import { useQueryClient } from "@tanstack/react-query";
import { ConfirmDialog } from "../../shell/components/ConfirmDialog";
import { extractError } from "../../lib/extractError";
import { toast } from "../../lib/feedback/toast";
import { invalidateStockViews } from "../../lib/query";
import type { Item } from "../types";
import { updateItem } from "./api";

/** Archive or restore one item after a confirm. Shared by the items list and the item page. */
export function ArchiveItemDialog({ item, onClose }: { item: Item | null; onClose: () => void }) {
  const qc = useQueryClient();
  const active = item?.is_active ?? true;
  const name = item?.name ?? "";
  return (
    <ConfirmDialog
      open={item !== null}
      title={active ? "Archive this item?" : "Restore this item?"}
      body={active ? `${name} will be hidden from search and sales. Existing records are kept.` : `${name} will be visible again.`}
      confirmLabel={active ? "Archive" : "Restore"}
      destructive={active}
      onConfirm={() => {
        if (!item) return;
        onClose();
        updateItem(item.id, { is_active: !active })
          .then(() => {
            toast.success(`${name} ${active ? "archived" : "restored"}`);
            void invalidateStockViews(qc);
          })
          .catch((e) => toast.error(extractError(e)));
      }}
      onCancel={onClose}
    />
  );
}
