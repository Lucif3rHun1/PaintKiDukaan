import { useEffect, useRef } from "react";
import { Button } from "../../components/ui/Button";
import { InlineDialog } from "../../components/ui/InlineDialog";

export interface ConfirmDialogProps {
  open: boolean;
  title: string;
  body?: string;
  confirmLabel?: string;
  cancelLabel?: string;
  destructive?: boolean;
  busy?: boolean;
  /** Optional third action between Cancel and Confirm — the dirty-form guard uses it for Discard. */
  dangerLabel?: string;
  onDanger?: () => void;
  onConfirm: () => void;
  onCancel: () => void;
}

export function ConfirmDialog({
  open,
  title,
  body,
  confirmLabel = "Confirm",
  cancelLabel = "Cancel",
  destructive = false,
  busy = false,
  dangerLabel,
  onDanger,
  onConfirm,
  onCancel,
}: ConfirmDialogProps) {
  const confirm = useRef<HTMLButtonElement>(null);
  const wasBusy = useRef(false);
  useEffect(() => {
    if (open && wasBusy.current && !busy) confirm.current?.focus();
    wasBusy.current = busy;
  }, [open, busy]);

  return (
    <InlineDialog open={open} onClose={onCancel} dismissible={!busy} title={title} size="sm">
      {body && <p className="text-sm text-muted-foreground">{body}</p>}
      <div className="mt-6 flex justify-end gap-2">
          <Button type="button" variant="secondary" onClick={onCancel} disabled={busy}>
            {cancelLabel}
          </Button>
          {onDanger && (
            <Button type="button" variant="danger" onClick={onDanger} disabled={busy}>
              {dangerLabel ?? "Discard"}
            </Button>
          )}
          <Button
            ref={confirm}
            type="button"
            variant={destructive ? "danger" : "primary"}
            loading={busy}
            onClick={onConfirm}
          >
            {confirmLabel}
          </Button>
      </div>
    </InlineDialog>
  );
}
