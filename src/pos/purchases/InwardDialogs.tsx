// The two create-on-the-fly dialogs the inward pad needs (vendor, item). They
// share nothing but the fact that at most one is open at a time — which is
// exactly what the barcode scanner needs to know, so the open state is a
// single value rather than two flags.
import { useState, type RefObject } from "react";
import { InlineDialog, UnsavedChangesModal, useUnsavedCloseGuard } from "../../components/ui";
import { ItemForm } from "../../domain/items/ItemForm";
import { VendorForm } from "../../domain/vendors/VendorForm";
import type { Item, Vendor } from "../../domain/types";
import type { InwardEditorDialog } from "../../lib/security/idleCheckpoint";
import { bindIdleEditor } from "../../lib/security/idleEditor";

export type InwardDialog = "vendor" | "item";

export function useInwardDialogs(memory?: InwardEditorDialog | null) {
  const [open, setOpen] = useState<InwardDialog | null>(memory?.kind ?? null);
  const [restored, setRestored] = useState(memory);
  return {
    open,
    restored,
    setOpen(next: InwardDialog | null) {
      setRestored(null);
      setOpen(next);
    },
    /** One barcode-scan listener at a time: scanning is off while a dialog is up. */
    anyOpen: open !== null,
  };
}

interface Props {
  open: InwardDialog | null;
  restored?: InwardEditorDialog | null;
  captureDialog: RefObject<(() => InwardEditorDialog | null) | null>;
  onClose: () => void;
  /** Prefills the new vendor's name. */
  vendorName: string;
  onVendorCreated: (v: Vendor) => void;
  onItemCreated: (i: Item) => void;
}

export function InwardDialogs({ open, restored, captureDialog, onClose, vendorName, onVendorCreated, onItemCreated }: Props) {
  // The item dialog has a close guard; the vendor dialog keeps its existing close behavior.
  const guard = useUnsavedCloseGuard();
  const requestClose = () => guard.requestClose(onClose);
  return (
    <>
      <InlineDialog
        open={open === "vendor"}
        onClose={onClose}
        title="New vendor"
        description="Add a supplier without leaving the inward flow."
        size="md"
      >
        {/* Mounted only while open, so each opening starts from the typed name. */}
        {open === "vendor" ? (
          <VendorForm
            idle={bindIdleEditor("vendor", restored?.kind === "vendor" ? restored.fields : undefined, captureDialog)}
            defaultName={vendorName}
            onSaved={(v: Vendor) => {
              onClose();
              onVendorCreated(v);
            }}
            onCancel={onClose}
          />
        ) : null}
      </InlineDialog>

      <InlineDialog
        open={open === "item"}
        onClose={requestClose}
        title="New item"
        description="Add a SKU with full fields. The new item will be selected in the entry pad."
        size="lg"
      >
        {open === "item" ? (
        <ItemForm
          idle={bindIdleEditor("item", restored?.kind === "item" ? restored.fields : undefined, captureDialog)}
          onDirty={guard.markDirty}
          onSaved={(it: Item) => {
            guard.clearDirty();
            onClose();
            onItemCreated(it);
          }}
          onCancel={requestClose}
        />
        ) : null}
      </InlineDialog>

      <UnsavedChangesModal
        open={guard.guardOpen}
        onDiscard={guard.discardAndClose}
        onCancel={guard.keepEditing}
      />
    </>
  );
}
