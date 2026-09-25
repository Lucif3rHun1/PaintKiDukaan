// The three unrelated create-on-the-fly dialogs the sales counter needs
// (customer, item, shade formula). They share nothing but the fact that at
// most one is open at a time — which is exactly what the barcode scanner
// needs to know, so the open state is a single value rather than three flags.
import { useState } from "react";
import { InlineDialog } from "../../components/ui";
import { CustomerForm } from "../../domain/customers/CustomerForm";
import { ItemForm } from "../../domain/items/ItemForm";
import { FormulaForm } from "../../domain/formulas/FormulaForm";
import { toast } from "../../lib/feedback/toast";
import type { Customer, Formula, Item } from "../../domain/types";

export type SaleDialog = "customer" | "item" | "formula";

export function useSaleDialogs() {
  const [open, setOpen] = useState<SaleDialog | null>(null);
  return {
    open,
    setOpen,
    /** One barcode-scan listener at a time: scanning is off while a dialog is up. */
    anyOpen: open !== null,
  };
}

interface Props {
  open: SaleDialog | null;
  onClose: () => void;
  role: "owner" | "cashier" | "stocker";
  onCustomerCreated: (c: Customer) => void;
  onItemCreated: (item: Item) => void;
  onFormulaCreated: (f: Formula) => void;
}

export function SaleDialogs({
  open,
  onClose,
  role,
  onCustomerCreated,
  onItemCreated,
  onFormulaCreated,
}: Props) {
  return (
    <>
      {/* Create customer dialog — the same CustomerForm as the Customers page */}
      <InlineDialog
        open={open === "customer"}
        onClose={onClose}
        title="New customer"
        description="Capture walk-in customers without leaving the bill."
        size="md"
      >
        {open === "customer" ? (
          <CustomerForm
            onSaved={(c: Customer) => {
              onClose();
              onCustomerCreated(c);
              toast.success(`Customer "${c.name}" created`);
            }}
            onCancel={onClose}
            role={role}
          />
        ) : null}
      </InlineDialog>

      {/* Create item dialog — owner-only, uses the same full ItemForm as ItemDetail */}
      <InlineDialog
        open={open === "item"}
        onClose={onClose}
        title="New item"
        description="Add a SKU with full fields."
        size="lg"
      >
        {open === "item" ? (
          <ItemForm
            mode="create"
            onSaved={(item: Item) => {
              onClose();
              toast.success(`Item "${item.name}" created and added to the bill`);
              onItemCreated(item);
            }}
            onCancel={onClose}
          />
        ) : null}
      </InlineDialog>

      <InlineDialog
        open={open === "formula"}
        onClose={onClose}
        title="New formula"
        description="Add a shade mix with an ID the cashier can search."
        size="md"
      >
        {open === "formula" ? (
          <FormulaForm
            mode="create"
            onSaved={(f: Formula) => {
              onClose();
              toast.success(`Formula "${f.id_code}" created`);
              onFormulaCreated(f);
            }}
            onCancel={onClose}
          />
        ) : null}
      </InlineDialog>
    </>
  );
}
