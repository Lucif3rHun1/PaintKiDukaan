// The three unrelated create-on-the-fly dialogs the sales counter needs
// (customer, item, shade formula). They share nothing but the fact that at
// most one is open at a time — which is exactly what the barcode scanner
// needs to know, so the open state is a single value rather than three flags.
import { useState, type RefObject } from "react";
import { InlineDialog, UnsavedChangesModal, useUnsavedCloseGuard } from "../../components/ui";
import { CustomerForm } from "../../domain/customers/CustomerForm";
import { ItemForm } from "../../domain/items/ItemForm";
import { FormulaForm } from "../../domain/formulas/FormulaForm";
import { toast } from "../../lib/feedback/toast";
import type { Customer, Formula, Item } from "../../domain/types";
import type { SaleEditorDialog } from "../../lib/security/idleCheckpoint";
import { bindIdleEditor } from "../../lib/security/idleEditor";

export type SaleDialog = "customer" | "item" | "formula";

export function useSaleDialogs(memory?: SaleEditorDialog | null) {
  const [open, setOpen] = useState<SaleDialog | null>(memory?.kind ?? null);
  const [restored, setRestored] = useState(memory);
  return {
    open,
    restored,
    setOpen(next: SaleDialog | null) {
      setRestored(null);
      setOpen(next);
    },
    /** One barcode-scan listener at a time: scanning is off while a dialog is up. */
    anyOpen: open !== null,
  };
}

interface Props {
  open: SaleDialog | null;
  restored?: SaleEditorDialog | null;
  captureDialog: RefObject<(() => SaleEditorDialog | null) | null>;
  onClose: () => void;
  role: "owner" | "cashier" | "stocker";
  onCustomerCreated: (c: Customer) => void;
  onItemCreated: (item: Item) => void;
  onFormulaCreated: (f: Formula) => void;
}

export function SaleDialogs({
  open,
  restored,
  captureDialog,
  onClose,
  role,
  onCustomerCreated,
  onItemCreated,
  onFormulaCreated,
}: Props) {
  // One guard for all three create dialogs: at most one is ever open, and
  // none has a restorable draft, so the guard is Discard + Cancel only.
  const guard = useUnsavedCloseGuard();
  const requestClose = () => guard.requestClose(onClose);
  return (
    <>
      {/* Create customer dialog — the same CustomerForm as the Customers page */}
      <InlineDialog
        open={open === "customer"}
        onClose={requestClose}
        title="New customer"
        description="Capture walk-in customers without leaving the bill."
        size="md"
      >
        {open === "customer" ? (
          <CustomerForm
            idle={bindIdleEditor("customer", restored?.kind === "customer" ? restored.fields : undefined, captureDialog)}
            onDirty={guard.markDirty}
            onSaved={(c: Customer) => {
              guard.clearDirty();
              onClose();
              onCustomerCreated(c);
              toast.success(`Customer "${c.name}" created`);
            }}
            onCancel={requestClose}
            role={role}
          />
        ) : null}
      </InlineDialog>

      {/* Create item dialog — owner-only, uses the same full ItemForm as ItemDetail */}
      <InlineDialog
        open={open === "item"}
        onClose={requestClose}
        title="New item"
        description="Add a SKU with full fields."
        size="lg"
      >
        {open === "item" ? (
          <ItemForm
            idle={bindIdleEditor("item", restored?.kind === "item" ? restored.fields : undefined, captureDialog)}
            onDirty={guard.markDirty}
            onSaved={(item: Item) => {
              guard.clearDirty();
              onClose();
              toast.success(`Item "${item.name}" created and added to the bill`);
              onItemCreated(item);
            }}
            onCancel={requestClose}
          />
        ) : null}
      </InlineDialog>

      <InlineDialog
        open={open === "formula"}
        onClose={requestClose}
        title="New formula"
        description="Add a shade mix with an ID the cashier can search."
        size="md"
      >
        {open === "formula" ? (
          <FormulaForm
            idle={bindIdleEditor("formula", restored?.kind === "formula" ? restored.fields : undefined, captureDialog)}
            onDirty={guard.markDirty}
            onSaved={(f: Formula) => {
              guard.clearDirty();
              onClose();
              toast.success(`Formula "${f.id_code}" created`);
              onFormulaCreated(f);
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
