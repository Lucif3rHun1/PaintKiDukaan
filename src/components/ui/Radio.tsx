import { cn } from "./cn";

export interface RadioProps {
  checked: boolean;
  onChange: () => void;
  label: string;
  name?: string;
  className?: string;
}

export function Radio({ checked, onChange, label, name, className }: RadioProps) {
  return (
    <label className={cn("flex min-h-10 items-center gap-2 text-sm cursor-pointer", className)}>
      {/* The input leads the circle so `peer-*` can reach it — the real focus
          ring lands on a clipped 1px box, so the circle has to draw it. */}
      <input
        type="radio"
        name={name}
        checked={checked}
        onChange={onChange}
        className="peer sr-only"
      />
      <span
        className={cn(
          "flex h-4 w-4 items-center justify-center rounded-full border-2 transition-colors peer-focus-visible:ring-2 peer-focus-visible:ring-ring/40",
          checked
            ? "border-primary bg-primary"
            : "border-muted-foreground/40 bg-background hover:border-muted-foreground/60",
        )}
      >
        {checked && <span className="h-1.5 w-1.5 rounded-full bg-primary-foreground" />}
      </span>
      {label}
    </label>
  );
}
