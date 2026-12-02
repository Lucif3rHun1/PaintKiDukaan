export interface ConfirmDialogProps {
  open: boolean;
  title: string;
  body?: string;
  confirmLabel?: string;
  cancelLabel?: string;
  destructive?: boolean;
  /** Optional third action between Cancel and Confirm — the dirty-form guard uses it for Discard. */
  dangerLabel?: string;
  onDanger?: () => void;
  onConfirm: () => void;
  onCancel: () => void;
}

import { Button, InlineDialog } from "../../components/ui";

export function ConfirmDialog({
  open,
  title,
  body,
  confirmLabel = "Confirm",
  cancelLabel = "Cancel",
  destructive = false,
  dangerLabel,
  onDanger,
  onConfirm,
  onCancel,
}: ConfirmDialogProps) {
  return (
    <InlineDialog open={open} onClose={onCancel} title={title} size="sm">
      {body && <p className="text-sm text-muted-foreground">{body}</p>}
      <div className="mt-6 flex justify-end gap-2">
          <Button type="button" variant="secondary" onClick={onCancel}>
            {cancelLabel}
          </Button>
          {onDanger && (
            <Button type="button" variant="danger" onClick={onDanger}>
              {dangerLabel ?? "Discard"}
            </Button>
          )}
          <Button
            type="button"
            variant={destructive ? "danger" : "primary"}
            onClick={onConfirm}
          >
            {confirmLabel}
          </Button>
      </div>
    </InlineDialog>
  );
}
