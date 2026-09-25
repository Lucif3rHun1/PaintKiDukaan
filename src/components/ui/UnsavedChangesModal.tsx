import { useEffect, useRef, useState } from "react";
import { createPortal } from "react-dom";
import { Button } from "./Button";
import { Card } from "./Card";
import { cn } from "./cn";
import { popModalScope, pushModalScope } from "../../lib/shortcuts";

interface UnsavedChangesModalProps {
  readonly open: boolean;
  /** Omit to hide Save as Draft, e.g. when no page would restore the draft. */
  readonly onSaveDraft?: () => void;
  /** Omit to hide the Discard button — a caller that cannot actually discard must not offer it. */
  readonly onDiscard?: () => void;
  readonly onCancel: () => void;
  readonly description?: string;
}

export function UnsavedChangesModal({
  open,
  onSaveDraft,
  onDiscard,
  onCancel,
  description,
}: UnsavedChangesModalProps) {
  const [isMounted, setIsMounted] = useState(open);
  const [isClosing, setIsClosing] = useState(true);
  // ponytail: ref so the scope effect keys on `open` alone — inline onCancel
  // props would otherwise pop/push the modal counter on every render.
  const onCancelRef = useRef(onCancel);
  onCancelRef.current = onCancel;

  // Suppress page-scope shortcuts while open and make Esc dismiss the modal,
  // same contract as InlineDialog. Without this the page's own Esc handler
  // (clear cart / clear lines) fires behind the modal and wipes the very work
  // this dialog is asking about.
  useEffect(() => {
    if (!open) return;
    pushModalScope();
    const onKeyDown = (e: KeyboardEvent) => {
      if (e.key !== "Escape") return;
      e.preventDefault();
      e.stopPropagation();
      onCancelRef.current();
    };
    window.addEventListener("keydown", onKeyDown, true);
    return () => {
      window.removeEventListener("keydown", onKeyDown, true);
      popModalScope();
    };
  }, [open]);

  useEffect(() => {
    const reducedMotion = window.matchMedia(
      "(prefers-reduced-motion: reduce)",
    ).matches;

    if (open) {
      setIsMounted(true);
      if (reducedMotion) {
        setIsClosing(false);
        return;
      }

      setIsClosing(true);
      const frame = requestAnimationFrame(() => setIsClosing(false));
      return () => cancelAnimationFrame(frame);
    }

    if (reducedMotion || isClosing) {
      setIsMounted(false);
      return;
    }

    setIsClosing(true);
  }, [open]);

  if (!isMounted) return null;

  return createPortal(
    <div
      role="dialog"
      aria-modal="true"
      aria-labelledby="unsaved-changes-title"
      onTransitionEnd={(event) => {
        if (
          event.target === event.currentTarget &&
          event.propertyName === "opacity" &&
          !open &&
          isClosing
        ) {
          setIsMounted(false);
        }
      }}
      className={cn(
        "fixed inset-0 z-50 flex items-center justify-center bg-foreground/60 transition-opacity duration-normal ease-out motion-reduce:transition-none motion-reduce:opacity-100",
        isClosing ? "opacity-0" : "opacity-100",
      )}
    >
      <Card
        className={cn(
          "w-full max-w-sm space-y-4 p-6 transition-[opacity,transform] ease-out will-change-transform motion-reduce:transition-none motion-reduce:scale-100 motion-reduce:opacity-100",
          isClosing
            ? "scale-[0.97] opacity-0 duration-fast"
            : "scale-100 opacity-100 duration-normal",
        )}
      >
        <h2
          id="unsaved-changes-title"
          className="text-lg font-semibold text-foreground"
        >
          Unsaved Changes
        </h2>
        <p className="text-sm text-muted-foreground">
          {description ?? "You have unsaved changes. What would you like to do?"}
        </p>
        <div className="flex justify-end gap-3">
          <Button variant="secondary" onClick={onCancel}>
            Cancel
          </Button>
          {onDiscard && (
            <Button variant="danger" onClick={onDiscard}>
              Discard
            </Button>
          )}
          {onSaveDraft && (
            <Button variant="primary" onClick={onSaveDraft}>
              Save as Draft
            </Button>
          )}
        </div>
      </Card>
    </div>,
    document.body,
  );
}
