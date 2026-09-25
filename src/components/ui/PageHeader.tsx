import type { ReactNode } from "react";
import { ArrowLeft } from "lucide-react";
import { Button } from "./Button";
import { cn } from "./cn";
import { useShortcut } from "../../lib/shortcuts";
import { setHash } from "../../lib/navigate";

export type PageHeaderAccent = "blue" | "green" | "amber" | "purple" | "red" | "slate";

export interface PageHeaderBack {
  readonly label: string;
  readonly href: string;
  /** Replaces following `href`, e.g. to ask about unsaved changes first. */
  readonly onBack?: () => void;
}

export interface PageHeaderProps {
  /** Detail pages: a back link before the title; Esc follows it. */
  readonly back?: PageHeaderBack;
  readonly title: string;
  /** Beside the title, e.g. a count badge. */
  readonly titleAddon?: ReactNode;
  /** One muted line under the title; detail pages put the record's meta here. */
  readonly description?: string;
  readonly accent?: PageHeaderAccent;
  readonly actions?: ReactNode;
  readonly children?: ReactNode;
}

const accentClasses: Record<PageHeaderAccent, string> = {
  blue: "border-b-2 border-b-page-blue",
  green: "border-b-2 border-b-page-green",
  amber: "border-b-2 border-b-page-amber",
  purple: "border-b-2 border-b-page-purple",
  red: "border-b-2 border-b-page-red",
  slate: "border-b border-border",
};

export function PageHeader({
  back,
  title,
  titleAddon,
  description,
  accent = "slate",
  actions,
  children,
}: PageHeaderProps) {
  return (
    <header
      className={cn(
        "px-4 py-3 text-foreground",
        accentClasses[accent],
      )}
    >
      <div className="flex flex-col gap-3 sm:flex-row sm:items-start sm:justify-between">
        <div className="min-w-0 space-y-1">
          <div className="flex flex-wrap items-center gap-2">
            {back ? <BackButton {...back} /> : null}
            <h1 className="text-2xl font-semibold tracking-tight text-foreground text-balance">{title}</h1>
            {titleAddon}
          </div>
          {description ? (
            <p className="max-w-3xl text-sm leading-6 text-muted-foreground text-pretty">{description}</p>
          ) : null}
        </div>
        {actions ? <div className="flex shrink-0 flex-wrap items-center gap-2">{actions}</div> : null}
      </div>
      {children ? <div className="mt-3 border-t border-border pt-3">{children}</div> : null}
    </header>
  );
}

function BackButton({ label, href, onBack }: PageHeaderBack) {
  const goBack = onBack ?? (() => setHash(href));
  // Page scope: skipped while typing in a field or while a dialog or menu is open.
  useShortcut({ key: "Escape", description: `Back to ${label}`, onMatch: goBack });
  return (
    <Button type="button" variant="ghost" size="sm" icon={ArrowLeft} shortcut="Esc" onClick={goBack}>
      {label}
    </Button>
  );
}
