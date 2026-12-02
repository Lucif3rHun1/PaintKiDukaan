import { ConfirmDialog } from "../../shell/components/ConfirmDialog";

interface UnsavedChangesModalProps {
  readonly open: boolean;
  /** Omit to hide Save as Draft, e.g. when no page would restore the draft. */
  readonly onSaveDraft?: () => void;
  /** Omit to hide the Discard button — a caller that cannot actually discard must not offer it. */
  readonly onDiscard?: () => void;
  readonly onCancel: () => void;
  readonly description?: string;
}

/**
 * The one dirty-form guard: a single ConfirmDialog (native dialog, so Esc
 * cancels, focus is trapped and return focus is automatic). Never stack
 * another overlay on top of it — save-as-draft writes directly, no confirm.
 */
export function UnsavedChangesModal({
  open,
  onSaveDraft,
  onDiscard,
  onCancel,
  description,
}: UnsavedChangesModalProps) {
  const body = description ?? "You have unsaved changes. What would you like to do?";
  // Draftable: Save as Draft (primary) + Discard (danger) + Cancel.
  if (onSaveDraft) {
    return (
      <ConfirmDialog
        open={open}
        title="Unsaved changes"
        body={body}
        confirmLabel="Save as Draft"
        onConfirm={onSaveDraft}
        dangerLabel="Discard"
        onDanger={onDiscard ?? onCancel}
        cancelLabel="Cancel"
        onCancel={onCancel}
      />
    );
  }
  // Not draftable (edits, master forms): Discard (destructive) + Cancel.
  return (
    <ConfirmDialog
      open={open}
      title="Unsaved changes"
      body={body}
      confirmLabel="Discard"
      destructive
      onConfirm={onDiscard ?? onCancel}
      cancelLabel="Cancel"
      onCancel={onCancel}
    />
  );
}
