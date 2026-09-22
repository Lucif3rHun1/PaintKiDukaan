import { cloneElement, isValidElement, useId } from "react";

export function Field({
  label,
  htmlFor,
  required,
  error,
  hint,
  children,
}: {
  label: string;
  htmlFor?: string;
  required?: boolean;
  error?: string;
  hint?: string;
  children: React.ReactNode;
}) {
  const id = useId();
  const hintId = hint && !error ? `${id}-hint` : undefined;
  const errorId = error ? `${id}-error` : undefined;

  // The hint and the error render outside the <label> so they land in the
  // control's *description*, not its accessible name — and so they survive a
  // caller that puts its own aria-label on the control.
  const control = isValidElement<Record<string, unknown>>(children)
    ? cloneElement(children, {
        "aria-describedby": errorId ?? hintId,
        "aria-invalid": error ? true : undefined,
        "aria-required": required || undefined,
      })
    : children;

  return (
    <div>
      <label className="block" htmlFor={htmlFor}>
        <span className="mb-1 block text-sm font-medium text-foreground">
          {label}
          {required && <span aria-hidden="true" className="text-destructive"> *</span>}
        </span>
        {control}
      </label>
      {hintId && (
        <span id={hintId} className="mt-1 block text-xs text-muted-foreground">{hint}</span>
      )}
      {errorId && (
        <span id={errorId} role="alert" className="mt-1 block text-xs text-destructive">{error}</span>
      )}
    </div>
  );
}
