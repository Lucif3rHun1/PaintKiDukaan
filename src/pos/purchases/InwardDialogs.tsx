// The two create-on-the-fly dialogs the inward pad needs (vendor, item). They
// share nothing but the fact that at most one is open at a time — which is
// exactly what the barcode scanner needs to know, so the open state is a
// single value rather than two flags.
import { useState } from "react";
import { InlineDialog } from "../../components/ui";
import { ItemForm } from "../../domain/items/ItemForm";
import { VendorForm } from "../../domain/vendors/VendorForm";
import type { Item, Vendor } from "../../domain/types";

export type InwardDialog = "vendor" | "item";

export function useInwardDialogs() {
  const [open, setOpen] = useState<InwardDialog | null>(null);
  return {
    open,
    setOpen,
    /** One barcode-scan listener at a time: scanning is off while a dialog is up. */
    anyOpen: open !== null,
  };
}

interface Props {
  open: InwardDialog | null;
  onClose: () => void;
  onVendorCreated: (v: Vendor) => void;
  onItemCreated: (i: Item) => void;
}

export function InwardDialogs({ open, onClose, onVendorCreated, onItemCreated }: Props) {
  return (
    <>
      <InlineDialog
        open={open === "vendor"}
        onClose={onClose}
        title="New vendor"
        description="Add a supplier without leaving the inward flow."
        size="md"
      >
        <VendorForm
          mode="create"
          onSaved={(v: Vendor) => {
            onClose();
            onVendorCreated(v);
          }}
          onCancel={onClose}
        />
      </InlineDialog>

      <InlineDialog
        open={open === "item"}
        onClose={onClose}
        title="New item"
        description="Add a SKU with full fields. The new item will be selected in the entry pad."
        size="lg"
      >
        <ItemForm
          mode="create"
          onSaved={(it: Item) => {
            onClose();
            onItemCreated(it);
          }}
          onCancel={onClose}
        />
      </InlineDialog>
    </>
  );
}
