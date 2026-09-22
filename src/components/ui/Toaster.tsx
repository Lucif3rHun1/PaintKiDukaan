import { useEffect, useState } from "react";
import { createPortal } from "react-dom";
import {
  useToasts,
  toast,
  type Toast,
  type ToastVariant,
} from "../../lib/feedback/toast";
import { cn } from "./cn";
import {
  CheckCircle,
  XCircle,
  Info,
  AlertTriangle,
  X,
} from "lucide-react";

const icons: Record<ToastVariant, React.ReactNode> = {
  success: <CheckCircle className="h-4 w-4 text-success" />,
  error: <XCircle className="h-4 w-4 text-destructive" />,
  info: <Info className="h-4 w-4 text-info" />,
  warning: <AlertTriangle className="h-4 w-4 text-warning" />,
};

const bg: Record<ToastVariant, string> = {
  success: "border-success/30 bg-success/10",
  error: "border-destructive/30 bg-destructive/10",
  info: "border-info/30 bg-info/10",
  warning: "border-warning/30 bg-warning/10",
};

function ToastItem({ toast: t }: { toast: Toast }) {
  const [entered, setEntered] = useState(false);

  useEffect(() => {
    const frame = requestAnimationFrame(() => setEntered(true));
    return () => cancelAnimationFrame(frame);
  }, []);

  return (
    <div
      aria-atomic="true"
      className={cn(
        "surface-overlay mt-2 flex items-center gap-2 rounded-lg border px-3 py-2 text-sm shadow-overlay transition-[transform,opacity] ease-standard motion-reduce:translate-x-0 motion-reduce:scale-100 motion-reduce:opacity-100 motion-reduce:transition-none",
        t.exiting
          ? "translate-x-0.5 scale-[0.98] opacity-0 duration-fast"
          : entered
            ? "translate-x-0 scale-100 opacity-100 duration-normal"
            : "translate-x-0.5 scale-100 opacity-0 duration-normal",
        bg[t.variant],
      )}
    >
      {icons[t.variant]}
      <span className="text-foreground">{t.message}</span>
      {t.href ? (
        <a
          href={t.href}
          onClick={() => toast.dismiss(t.id)}
          className="shrink-0 font-medium text-primary underline underline-offset-2"
        >
          Open
        </a>
      ) : null}
      <button
        onClick={() => toast.dismiss(t.id)}
        aria-label="Dismiss"
        className="ml-1 inline-flex h-10 w-10 items-center justify-center rounded-md text-muted-foreground outline-none transition-[color,background-color,transform] duration-fast ease-standard hover:bg-muted hover:text-foreground focus-visible:ring-2 focus-visible:ring-ring/40 active:scale-[0.98] motion-reduce:transform-none motion-reduce:transition-none"
      >
        <X className="h-3 w-3" />
      </button>
    </div>
  );
}

export function Toaster() {
  const toasts = useToasts();
  // Both live regions stay mounted even while empty: a region created in the
  // same commit as its first message is not announced by NVDA or JAWS, which
  // is how a failed sale used to go by in silence. Spacing is per-toast
  // (`mt-2`) rather than a container gap so the empty region costs no height.
  return createPortal(
    <div className="fixed bottom-4 right-4 z-50 flex flex-col">
      <div role="status" className="flex flex-col">
        {toasts
          .filter((t) => t.variant !== "error")
          .map((t) => (
            <ToastItem key={t.id} toast={t} />
          ))}
      </div>
      <div role="alert" className="flex flex-col">
        {toasts
          .filter((t) => t.variant === "error")
          .map((t) => (
            <ToastItem key={t.id} toast={t} />
          ))}
      </div>
    </div>,
    document.body,
  );
}
