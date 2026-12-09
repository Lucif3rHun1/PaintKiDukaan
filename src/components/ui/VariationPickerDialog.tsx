import { useId, type KeyboardEvent } from "react";
import { formatQty } from "../../lib/format/qty";
import { Button } from "./Button";
import { EmptyState } from "./EmptyState";
import { InlineDialog } from "./InlineDialog";

export interface VariationPickerOption {
  id: number;
  label: string;
  unitLabel: string;
  stockQty: number;
  stockDisplay?: string;
  priceLabel?: string;
  requiresPrice?: boolean;
  canSelect?: boolean;
}

export interface VariationPickerDialogProps {
  isOpen: boolean;
  onClose: () => void;
  onSelect: (id: number) => void;
  groupName: string;
  sharedPriceLabel?: string;
  variations: readonly VariationPickerOption[];
  mode: "sale" | "inward";
}

function moveFocus(event: KeyboardEvent<HTMLUListElement>) {
  const { key, target, currentTarget } = event;
  if (!(target instanceof HTMLButtonElement)) return;
  const buttons = Array.from(currentTarget.querySelectorAll<HTMLButtonElement>("button:not(:disabled)"));
  const index = buttons.indexOf(target);
  let next: number;
  switch (key) {
    case "Home": next = 0; break;
    case "End": next = buttons.length - 1; break;
    case "ArrowUp":
    case "ArrowLeft": next = index - 1; break;
    case "ArrowDown":
    case "ArrowRight": next = index + 1; break;
    default: return;
  }
  event.preventDefault();
  event.stopPropagation();
  buttons[next]?.focus();
}

export function VariationPickerDialog({
  isOpen,
  onClose,
  onSelect,
  groupName,
  sharedPriceLabel,
  variations,
  mode,
}: VariationPickerDialogProps) {
  const prefix = useId();
  const canSelect = (variation: VariationPickerOption) =>
    mode === "inward" ||
    (Number.isFinite(variation.stockQty) && variation.stockQty > 0 && variation.canSelect !== false);
  const firstSelectable = variations.findIndex(canSelect);

  return (
    <InlineDialog
      open={isOpen}
      onClose={onClose}
      title={groupName}
      description={sharedPriceLabel ? `Shared price: ${sharedPriceLabel}` : "Choose a variation."}
      size="lg"
      className="[overflow-wrap:anywhere]"
    >
      {variations.length === 0 ? (
        <EmptyState title="No variations found" description="Close the picker and choose another group." />
      ) : (
        <ul
          className="mt-8 grid max-h-[55vh] gap-3 overflow-y-auto p-1 md:grid-cols-2"
          onKeyDown={moveFocus}
        >
          {variations.map((variation, index) => {
            const enabled = canSelect(variation);
            const id = `${prefix}-${index}`;
            const price = variation.requiresPrice ? "Enter price" : variation.priceLabel;
            const description = [`${id}-unit`, `${id}-stock`];
            if (!enabled) description.push(`${id}-status`);
            if (price) description.push(`${id}-price`);
            return (
              <li key={variation.id} className="min-w-0">
                <Button
                  type="button"
                  variant="outline"
                  disabled={!enabled}
                  data-autofocus={index === firstSelectable ? "" : undefined}
                  aria-labelledby={`${id}-label`}
                  aria-describedby={description.join(" ")}
                  onClick={() => onSelect(variation.id)}
                  className="h-full min-h-11 w-full flex-col items-start justify-start gap-1.5 whitespace-normal rounded-lg p-3 text-left focus-visible:ring-ring disabled:bg-muted disabled:text-muted-foreground disabled:opacity-100 dark:disabled:bg-muted"
                >
                  <span id={`${id}-label`} className="font-semibold">{variation.label}</span>
                  <span className="flex flex-col gap-1 text-xs text-muted-foreground">
                    <span id={`${id}-unit`}>Unit: {variation.unitLabel}</span>
                    <span id={`${id}-stock`} className="tabular-nums">
                      Stock: {variation.stockDisplay ?? formatQty(variation.stockQty, variation.unitLabel)}
                    </span>
                    {!enabled && (
                      <span id={`${id}-status`}>{variation.stockQty <= 0 ? "Out of stock" : "Insufficient stock"}</span>
                    )}
                    {price && <span id={`${id}-price`} className="font-semibold tabular-nums">{price}</span>}
                  </span>
                </Button>
              </li>
            );
          })}
        </ul>
      )}
    </InlineDialog>
  );
}
