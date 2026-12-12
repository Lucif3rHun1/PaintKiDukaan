import { Fragment, useCallback, useEffect, useRef, useState, type ReactNode } from "react";
import { useQuery } from "@tanstack/react-query";
import { Activity, ChevronDown, Lock, LogOut, Plus } from "lucide-react";

import logo32 from "../assets/logo-32.png";
import logo64 from "../assets/logo-64.png";
const LOGO_64 = logo64;
import { Button, cn, Toaster, UpdateBanner } from "../components/ui";
import { DraftBadge } from "../components/ui/DraftBadge";
import { KbdHint } from "../components/ui/KbdHint";
import { useMediaQuery } from "../lib/hooks/useMediaQuery";
import { ShortcutOverlay, type ShortcutGroup } from "../components/ui/ShortcutOverlay";
import type { SaveStatus } from "../pos/hooks/useAutosave";
import type { Draft } from "../domain/types";
import { popModalScope, pushModalScope, useShortcut } from "../lib/shortcuts";
import { toTitleCase } from "../lib/format/titleCase";
import { routes } from "../lib/routes";
import { resolveNewAction, runNewOpener, type NewAction } from "../lib/shortcuts/newActions";
import { AlertBell } from "./components/AlertBell";
import { roleCanAccessShellTarget } from "./access";
import type { Role } from "../lib/security/state";
import { ipc, type BackupStatus } from "./lib/ipc";
import { loadString } from "./routes/settings/components/SettingsFields";
import { useGlobalShortcuts } from "../lib/shortcuts/useGlobalShortcuts";
import type { UpdaterController } from "./hooks/useUpdater";
import { NAV, type NavEntry } from "./nav";
import { parseHash, type Route } from "./routing";

interface AppShellUser {
  name?: string;
  role?: Role;
}

interface AppShellProps {
  route: Route;
  /** Raw `location.hash`; picks the active settings category, which `route` does not carry. */
  hash: string;
  user: AppShellUser | null;
  bootstrapError?: string | null;
  onNavigate: (hash: string) => void;
  onLock: () => void;
  onLogout?: () => void;
  children: ReactNode;
  updater: UpdaterController;
}

const ALT_ORDER = "1234567890";

const PAGE_TITLES: Record<Route["tab"], string> = {
  dashboard: "Dashboard",
  sales: "Sales",
  inward: "Inward",
  items: "Items",
  barcodes: "Barcode labels",
  formulas: "Shade formulas",
  customers: "Customers",
  vendors: "Vendors",
  "sales-report": "Reports",
  "day-close": "Day Close",
  settings: "Settings",
  health: "Health",
  logs: "Logs",
  "not-found": "Page not found",
};

function pageTitle(route: Route): string {
  return route.tab === "sales" && route.view.startsWith("return") ? "Returns" : PAGE_TITLES[route.tab];
}

// ponytail: pages that render their own PageHeader, so the desktop header doesn't repeat the title.
// Add a page here when it gets a PageHeader; drop the shell title once every page has one.
function hasPageHeader(route: Route): boolean {
  switch (route.tab) {
    case "dashboard":
    case "items":
    case "barcodes":
    case "sales-report":
    case "settings":
    case "day-close":
    case "customers":
    case "vendors":
    case "sales":
    case "inward":
    case "formulas":
    case "health":
    case "logs":
      return true;
    default:
      return false;
  }
}

/** The entry to highlight. Where several entries share a page (Sales/Returns, Reports)
 *  the longest href the current path sits under wins. */
function activeEntryId(entries: readonly NavEntry[], route: Route, hash: string): string | undefined {
  const candidates = entries.filter((entry) => parseHash(entry.href).tab === route.tab);
  if (candidates.length <= 1) return candidates[0]?.id;
  const current = hash.split("?")[0];
  return candidates
    .filter((entry) => current === entry.href || current.startsWith(`${entry.href}/`))
    .sort((a, b) => b.href.length - a.href.length)[0]?.id;
}

export function AppShell({ route, hash, user, bootstrapError, onNavigate, onLock, onLogout, children, updater }: AppShellProps) {
  const wide = useMediaQuery("(min-width: 1280px)");
  const collapsed = !wide;
  const [showShortcuts, setShowShortcuts] = useState(false);

  const [pageBadge, setPageBadge] = useState<{ status: SaveStatus; draft: Draft | null }>({ status: "idle", draft: null });

  useEffect(() => {
    const onPageBadge = (event: Event) => {
      const detail = (event as CustomEvent<typeof pageBadge>).detail;
      if (detail) setPageBadge(detail);
    };
    window.addEventListener("paintkiduakan:page-badge", onPageBadge);
    return () => window.removeEventListener("paintkiduakan:page-badge", onPageBadge);
  }, []);

  const role = user?.role ?? "stocker";
  const isOwner = role === "owner";
  const isStocker = role === "stocker";
  // ponytail: isOwner/isStocker only kept where fine-grained checks are still needed
  // (backup badge, AlertBell, desktop/mobile header visibility).
  const shopNameQuery = useQuery({
    queryKey: ["app", "shopName"],
    queryFn: () => loadString(ipc.getSetting, "shop_name"),
    refetchInterval: 60_000,
    enabled: role === "owner" || role === "cashier",
  });
  const backupQuery = useQuery({
    queryKey: ["app", "backup"],
    queryFn: () => ipc.backupStatus(),
    refetchInterval: 45_000,
    enabled: role === "owner",
  });
  // A failed load must not pass for the default name (errors never render as a plausible value).
  const shopName = shopNameQuery.isLoadingError ? "Couldn't load shop name" : shopNameQuery.data || "PaintKiDukaan";
  const displayRole = toTitleCase(user?.role ?? "stocker");
  const title = pageTitle(route);
  const ownHeader = hasPageHeader(route);

  useEffect(() => {
    document.title = `${title} · PaintKiDukaan`;
  }, [title]);

  const visible = NAV.filter((entry) => roleCanAccessShellTarget(role, entry.id));
  const activeId = activeEntryId(visible, route, hash);
  const altEntries = visible
    .filter((entry): entry is NavEntry & { alt: string } => entry.alt !== undefined)
    .sort((a, b) => ALT_ORDER.indexOf(a.alt) - ALT_ORDER.indexOf(b.alt));

  const newAction = resolveNewAction(route, role) ?? (route.tab === "inward" && isStocker
    ? { label: "New inward", href: routes.newInward, minRole: "stocker" } satisfies NewAction : null);
  const runNewAction = (action: NewAction | null) => {
    if (!action) return;
    if (action.href) onNavigate(action.href);
    else if (action.opener) runNewOpener(action.opener);
  };
  const pageOwnsNewButton = newAction?.ownsButton && "view" in route && route.view === "list";
  useShortcut({ key: "n", ctrl: true, description: newAction?.label ?? "New", onMatch: () => runNewAction(newAction) });
  useGlobalShortcuts({ onHelp: () => setShowShortcuts((v) => !v) });

  const shortcutGroups: ShortcutGroup[] = [
    {
      title: "Global Navigation",
      items: altEntries.map((entry) => ({ key: entry.alt, alt: true, label: entry.label })),
    },
    {
      title: "Global Actions",
      items: [
        ...(newAction ? [{ key: "N", ctrl: true, label: newAction.label }] : []),
        { key: "S", ctrl: true, label: "Save" },
        { key: "Esc", label: "Close / Cancel" },
        { key: "?", shift: true, label: "Toggle this cheatsheet" },
      ],
    },
    ...(!isStocker ? [{
      title: "Sales Entry",
      items: [
        { key: "F2", label: "Scan item" },
        { key: "F5", label: "Refresh" },
        { key: "F6", label: "New bill" },
        { key: "F9", label: "Save bill" },
      ],
    }] : []),
    {
      title: "Inward",
      items: [
        { key: "F2", label: "Find product group" },
        { key: "F9", label: "Receive stock" },
      ],
    },
  ];

  return (
      <div className="flex h-dvh min-h-0 overflow-hidden bg-sidebar text-sidebar-foreground">
        <aside
          className={cn(
            "hidden shrink-0 flex-col border-r border-sidebar-border bg-sidebar p-2 md:flex",
            collapsed ? "w-14" : "w-60",
          )}
        >
        <div className={cn("flex items-center gap-2 px-1 py-1.5", collapsed && "justify-center")}>
          <img
            src={collapsed ? logo32 : LOGO_64}
            alt="PaintKiDukaan"
            width={collapsed ? 32 : 64}
            height={collapsed ? 32 : 64}
            className={cn("shrink-0 rounded-md object-contain ring-1 ring-inset ring-border/40", collapsed ? "h-8 w-8" : "h-10 w-10")}
          />
          {!collapsed ? (
            <span className="flex-1 truncate text-sm font-semibold tracking-tight text-sidebar-foreground">PaintKiDukaan</span>
          ) : null}
        </div>

        <nav aria-label="Primary" className="sidebar-scroll mt-2 flex-1 space-y-0.5 overflow-y-auto overflow-x-hidden">
          {visible.map((entry, index) => (
            <Fragment key={entry.id}>
              {entry.group && entry.group !== visible[index - 1]?.group ? (
                <SidebarGroupLabel collapsed={collapsed}>{entry.group}</SidebarGroupLabel>
              ) : null}
              <SidebarLinkButton entry={entry} active={entry.id === activeId} collapsed={collapsed} onNavigate={onNavigate} />
            </Fragment>
          ))}
        </nav>

        <AccountMenu
          user={user}
          shopName={shopName}
          collapsed={collapsed}
          onLock={onLock}
          onLogout={onLogout ?? onLock}
        />
      </aside>

      <div className="flex min-w-0 flex-1 flex-col overflow-hidden">
        {/* Desktop top bar */}
        <header className="hidden h-14 items-center justify-between gap-3 border-b border-border bg-surface-panel px-4 text-foreground md:flex">
          <div className="flex min-w-0 items-center gap-2 text-sm font-semibold text-foreground tracking-tight">
            {ownHeader ? null : <span className="truncate">{title}</span>}
            {route.tab !== "dashboard" ? <DraftBadge draft={pageBadge.draft} /> : null}
            <span className={cn("truncate font-normal text-muted-foreground", !ownHeader && "hidden lg:inline")}>
              {ownHeader ? null : " · "}{shopName}{" · "}{displayRole}
            </span>
          </div>
          <div className="flex shrink-0 items-center gap-2">
            {/* A list that owns its filled New button (F6) hides this copy; Ctrl+N still works. */}
            {newAction && !pageOwnsNewButton ? (
              <Button type="button" variant="primary" size="sm" icon={Plus} shortcut="Ctrl+N" onClick={() => runNewAction(newAction)}>
                {newAction.label}
              </Button>
            ) : null}
            {!isStocker ? <AlertBell currentRole={user?.role} /> : null}
            {isOwner ? <BackupActivity status={backupQuery.data} error={backupQuery.error} /> : null}
            <Button
              variant="ghost"
              size="sm"
              icon={Lock}
              type="button"
              onClick={onLock}
              aria-label="Lock app"
            />
          </div>
        </header>

        <header className="flex min-h-14 items-center justify-between border-b border-sidebar-border bg-sidebar px-4 py-2 md:hidden">
          <div className="flex min-w-0 items-center gap-2">
            <img src={LOGO_64} alt="PaintKiDukaan" width={28} height={28} className="h-7 w-7 rounded-md object-contain" />
            <span className="flex min-w-0 flex-col leading-tight">
              <span className="truncate text-sm font-semibold text-sidebar-foreground">{title}</span>
              <span className="truncate text-xs text-sidebar-foreground/60">{shopName}{" · "}{displayRole}</span>
            </span>
          </div>
          <div className="flex items-center gap-1">
            {!isStocker ? <AlertBell currentRole={user?.role} /> : null}
            {isOwner ? <BackupActivity status={backupQuery.data} error={backupQuery.error} /> : null}
            <Button
              variant="ghost"
              size="sm"
              icon={Lock}
              type="button"
              onClick={onLock}
              aria-label="Lock app"
            />
          </div>
        </header>

        <div className="flex min-h-11 border-b border-sidebar-border bg-sidebar px-2 py-1 md:hidden">
          <nav className="flex min-w-0 flex-1 overflow-x-auto" aria-label="Primary navigation">
            {visible.slice(0, 7).map((entry) => (
              <SidebarLinkButton key={entry.id} entry={entry} active={entry.id === activeId} collapsed={false} onNavigate={onNavigate} mobile />
            ))}
          </nav>
          <MobileMoreMenu entries={visible.slice(7)} activeId={activeId} onNavigate={onNavigate} />
        </div>

        <main className="flex min-h-0 flex-1 flex-col overflow-y-auto bg-surface-canvas px-4 pb-4 pt-3 text-foreground sm:px-6 sm:pb-6 sm:pt-4">
          {bootstrapError ? (
            <p className="mb-4 rounded-xl border border-destructive/30 bg-destructive/10 p-3 text-sm text-destructive" role="alert">
              {bootstrapError}
            </p>
          ) : null}
          <div className="shrink-0 [&:has(>*)]:mb-3">
            <UpdateBanner updater={updater} hideOffer={hash === routes.settings("system/updates")} />
          </div>
          {children}
        </main>
      </div>
      {altEntries.map((entry) => (
        <NavShortcut key={entry.id} entry={entry} onNavigate={onNavigate} />
      ))}
      <Toaster />
      <ShortcutOverlay open={showShortcuts} onClose={() => setShowShortcuts(false)} groups={shortcutGroups} />
    </div>
  );
}

/** Alt+<digit> for one nav entry; rendered only for entries the role can open. */
function NavShortcut({ entry, onNavigate }: { entry: NavEntry & { alt: string }; onNavigate: (hash: string) => void }) {
  useShortcut({ key: entry.alt, alt: true, scope: "global", description: entry.label, onMatch: () => onNavigate(entry.href) });
  return null;
}

function SidebarGroupLabel({ collapsed, children }: { collapsed: boolean; children: ReactNode }) {
  if (collapsed) return <div className="mx-2 my-2 h-px bg-sidebar-border" aria-hidden="true" />;
  return (
    <div className="mb-1 mt-3 flex items-center gap-2 px-2">
      <span className="text-[11px] font-semibold uppercase tracking-wider text-sidebar-foreground/50">{children}</span>
      <span className="h-px flex-1 bg-sidebar-border" aria-hidden="true" />
    </div>
  );
}

function SidebarLinkButton({
  entry,
  active,
  collapsed,
  mobile = false,
  onNavigate,
}: {
  entry: NavEntry;
  active: boolean;
  collapsed: boolean;
  mobile?: boolean;
  onNavigate: (hash: string) => void;
}) {
  const Icon = entry.icon;
  const shortcut = entry.alt ? `Alt+${entry.alt}` : undefined;
  return (
    <button
      type="button"
      onClick={() => onNavigate(entry.href)}
      aria-current={active ? "page" : undefined}
      aria-label={collapsed ? entry.label : undefined}
      className={cn(
        "flex items-center gap-2 rounded-md text-sm outline-none transition-colors duration-fast focus-visible:ring-2 focus-visible:ring-sidebar-ring motion-reduce:transition-none",
        mobile ? "min-h-11 shrink-0 px-3 text-xs" : "h-9 w-full px-2",
        collapsed && "justify-center px-0",
        active ? "bg-sidebar-primary font-semibold text-sidebar-primary-foreground shadow-sm ring-1 ring-inset ring-white/15" : mobile ? "text-sidebar-foreground/60 hover:text-sidebar-foreground" : "text-sidebar-foreground/70 hover:bg-sidebar-accent hover:text-sidebar-accent-foreground",
      )}
      title={collapsed ? (shortcut ? `${entry.label} (${shortcut})` : entry.label) : undefined}
    >
      <Icon className="h-4 w-4 shrink-0" aria-hidden="true" />
      {!collapsed ? <span className="truncate">{entry.label}</span> : null}
      {shortcut && !collapsed && !mobile ? <KbdHint keys={shortcut} /> : null}
    </button>
  );
}

function BackupActivity({ status, error }: { status: BackupStatus | undefined; error: unknown }) {
  const [label, tone] = error
    ? ["Couldn't check backup", "text-muted-foreground"]
    : !status
      ? ["Checking backup", "text-muted-foreground"]
      : status.last_backup_unix_ms === null
        ? ["Never backed up", "text-destructive"]
        : status.is_due
          ? ["Backup overdue", "text-destructive"]
          : ["Backup healthy", "text-success"];
  const alarm = tone === "text-destructive";
  return (
    <div className="group relative">
      <a
        href={routes.settings("system/backup")}
        className="flex h-10 min-w-10 items-center justify-center gap-1.5 rounded-md px-2 outline-none hover:bg-muted focus-visible:ring-2 focus-visible:ring-ring/40"
        aria-label={label}
        aria-describedby="backup-activity-details"
      >
        <Activity className={cn("h-4 w-4", tone)} aria-hidden="true" />
        {alarm ? <span className={cn("hidden text-xs font-medium lg:inline", tone)}>{label}</span> : null}
      </a>
      <div id="backup-activity-details" role="tooltip" className="pointer-events-none absolute right-0 top-full z-20 mt-2 whitespace-nowrap rounded-lg border border-border bg-popover px-3 py-2 text-xs text-popover-foreground opacity-0 shadow-overlay transition-opacity duration-fast group-hover:opacity-100 group-focus-within:opacity-100">
        <div className="font-medium">Backup status</div>
        <div>{label}</div>
        {!error && status && status.last_backup_unix_ms !== null ? <div>Last backup {Math.round(status.backup_age_hours)}h ago</div> : null}
      </div>
    </div>
  );
}

function AccountMenu({ user, shopName, collapsed, onLock, onLogout }: { user: AppShellUser | null; shopName?: string | null; collapsed: boolean; onLock: () => void; onLogout: () => void }) {
  const wrapperRef = useRef<HTMLDivElement | null>(null);
  const triggerRef = useRef<HTMLButtonElement | null>(null);
  const firstItemRef = useRef<HTMLButtonElement | null>(null);
  const enterFrameRef = useRef<number | null>(null);
  const [open, setOpen] = useState(false);
  const [isClosing, setIsClosing] = useState(false);
  const [isVisible, setIsVisible] = useState(false);

  const closeMenu = useCallback(() => {
    if (!open) return;
    if (enterFrameRef.current !== null) {
      window.cancelAnimationFrame(enterFrameRef.current);
      enterFrameRef.current = null;
    }
    setOpen(false);
    setIsVisible(false);
    if (window.matchMedia("(prefers-reduced-motion: reduce)").matches) {
      setIsClosing(false);
      return;
    }
    setIsClosing(true);
  }, [open]);

  function openMenu() {
    if (enterFrameRef.current !== null) window.cancelAnimationFrame(enterFrameRef.current);
    setOpen(true);
    setIsClosing(false);
    if (window.matchMedia("(prefers-reduced-motion: reduce)").matches) {
      setIsVisible(true);
      return;
    }
    setIsVisible(false);
    enterFrameRef.current = window.requestAnimationFrame(() => {
      setIsVisible(true);
      enterFrameRef.current = null;
    });
  }

  useEffect(() => {
    if (!open) return;
    const firstItem = firstItemRef.current;
    window.setTimeout(() => firstItem?.focus(), 0);

    function handleOutside(e: MouseEvent) {
      if (wrapperRef.current && !wrapperRef.current.contains(e.target as Node)) closeMenu();
    }
    function handleEscape(e: KeyboardEvent) {
      if (e.key === "Escape") {
        e.stopPropagation(); // see AlertBell: the popped modal scope can't stop Esc = back
        closeMenu();
        triggerRef.current?.focus();
      }
    }
    pushModalScope(); // Esc closes the menu, not the page behind it
    document.addEventListener("mousedown", handleOutside);
    document.addEventListener("keydown", handleEscape);
    return () => {
      popModalScope();
      document.removeEventListener("mousedown", handleOutside);
      document.removeEventListener("keydown", handleEscape);
    };
  }, [open, closeMenu]);

  useEffect(
    () => () => {
      if (enterFrameRef.current !== null) window.cancelAnimationFrame(enterFrameRef.current);
    },
    [],
  );

  const displayName = toTitleCase(user?.name ?? "Owner");
  const displayRole = toTitleCase(user?.role ?? "stocker");

  return (
    <div ref={wrapperRef} className="relative border-t border-sidebar-border pt-3">
      <button
        ref={triggerRef}
        type="button"
        aria-haspopup="menu"
        aria-expanded={open}
        aria-controls="account-menu"
        onClick={() => {
          if (open) closeMenu();
          else openMenu();
        }}
        className={cn(
          "flex w-full items-center gap-2 rounded-lg border border-sidebar-border bg-sidebar-accent px-2 py-2 text-left outline-none transition-colors hover:bg-sidebar-accent/80 focus-visible:ring-2 focus-visible:ring-sidebar-ring",
          collapsed && "justify-center px-0",
        )}
      >
        <div className="flex h-8 w-8 shrink-0 items-center justify-center rounded-md bg-sidebar-primary text-xs font-semibold text-sidebar-primary-foreground">
          {(user?.name ?? "Owner").slice(0, 1).toUpperCase()}
        </div>
        {!collapsed ? (
          <>
            <div className="min-w-0 flex-1">
              <div className="truncate text-sm font-medium text-sidebar-foreground">{displayName}</div>
              <div className="truncate text-xs text-sidebar-foreground/60">{displayRole}</div>
            </div>
            <ChevronDown className={cn("h-4 w-4 text-sidebar-foreground/60 transition-transform motion-reduce:transition-none", open && "rotate-180")} aria-hidden="true" />
          </>
        ) : null}
      </button>
      {open || isClosing ? (
        <div
          id="account-menu"
          role="menu"
          onTransitionEnd={(event) => {
            if (isClosing && event.target === event.currentTarget && event.propertyName === "opacity") {
              setIsClosing(false);
            }
          }}
          className={cn(
            "absolute bottom-full left-0 z-30 mb-2 w-56 origin-bottom-left rounded-xl border border-border bg-popover p-1.5 text-sm text-popover-foreground shadow-overlay transition-[opacity,transform] duration-fast ease-enter will-change-transform motion-reduce:transition-none motion-reduce:opacity-100 motion-reduce:scale-100",
            isVisible ? "scale-100 opacity-100" : "scale-[0.97] opacity-0",
          )}
        >
          {/* User header */}
          <div className="flex items-center gap-3 px-3 py-2.5">
            <div className="flex h-9 w-9 shrink-0 items-center justify-center rounded-full bg-primary text-sm font-semibold text-primary-foreground">
              {(user?.name ?? "Owner").slice(0, 1).toUpperCase()}
            </div>
            <div className="min-w-0 flex-1">
              <div className="truncate font-medium text-foreground">{displayName}</div>
              <div className="truncate text-xs text-muted-foreground">{shopName || "PaintKiDukaan"} · {displayRole}</div>
            </div>
          </div>

          <div className="my-1 h-px bg-border" />

          {/* Menu items */}
          <button
            ref={firstItemRef}
            type="button"
            role="menuitem"
            onClick={() => { onLock(); closeMenu(); }}
            className="flex w-full items-center gap-2.5 rounded-lg px-3 py-2 text-left text-foreground transition-colors hover:bg-muted focus:bg-muted outline-none focus-visible:ring-2 focus-visible:ring-ring/40"
          >
            <Lock className="h-4 w-4 text-muted-foreground" aria-hidden="true" />
            Lock
          </button>
          <button
            type="button"
            role="menuitem"
            onClick={() => { onLogout(); closeMenu(); }}
            className="flex w-full items-center gap-2.5 rounded-lg px-3 py-2 text-left text-destructive transition-colors hover:bg-destructive/10 focus:bg-destructive/10 outline-none focus-visible:ring-2 focus-visible:ring-ring/40"
          >
            <LogOut className="h-4 w-4" aria-hidden="true" />
            Logout
          </button>
        </div>
      ) : null}
    </div>
  );
}

function MobileMoreMenu({ entries, activeId, onNavigate }: { entries: readonly NavEntry[]; activeId: string | undefined; onNavigate: (hash: string) => void }) {
  const [open, setOpen] = useState(false);
  const ref = useRef<HTMLDivElement>(null);
  const triggerRef = useRef<HTMLButtonElement>(null);
  const firstItemRef = useRef<HTMLButtonElement>(null);

  useEffect(() => {
    if (!open) return;
    const onClick = (e: MouseEvent) => {
      if (ref.current && e.target instanceof Node && !ref.current.contains(e.target)) setOpen(false);
    };
    const onKeyDown = (e: KeyboardEvent) => {
      if (e.key !== "Escape") return;
      e.stopPropagation(); // see AlertBell: the popped modal scope can't stop Esc = back
      setOpen(false);
      triggerRef.current?.focus();
    };
    window.setTimeout(() => firstItemRef.current?.focus(), 0);
    pushModalScope(); // Esc closes the menu, not the page behind it
    document.addEventListener("mousedown", onClick);
    document.addEventListener("keydown", onKeyDown);
    return () => {
      popModalScope();
      document.removeEventListener("mousedown", onClick);
      document.removeEventListener("keydown", onKeyDown);
    };
  }, [open]);

  if (entries.length === 0) return null;

  return (
    <div className="relative shrink-0" ref={ref}>
      <button
        ref={triggerRef}
        type="button"
        onClick={() => setOpen((v) => !v)}
        aria-haspopup="menu"
        aria-expanded={open}
        aria-controls="mobile-more-menu"
        className="min-h-11 shrink-0 rounded-md px-3 text-xs text-sidebar-foreground/60 outline-none hover:text-sidebar-foreground focus-visible:ring-2 focus-visible:ring-sidebar-ring"
      >
        More <span aria-hidden="true">▾</span>
      </button>
      {open && (
        <div id="mobile-more-menu" role="menu" className="absolute right-0 z-30 mt-1 w-44 rounded-lg border border-border bg-popover p-1 shadow-overlay">
          {entries.map((entry, index) => (
            <button
              ref={index === 0 ? firstItemRef : undefined}
              key={entry.id}
              type="button"
              role="menuitem"
              onClick={() => {
                onNavigate(entry.href);
                setOpen(false);
              }}
              aria-current={entry.id === activeId ? "page" : undefined}
              className={cn(
                "flex min-h-10 w-full items-center gap-2 rounded-md px-3 text-left text-sm outline-none focus-visible:ring-2 focus-visible:ring-ring/40",
                entry.id === activeId ? "bg-primary text-primary-foreground" : "hover:bg-muted"
              )}
            >
              <entry.icon className="h-4 w-4" aria-hidden="true" />
              <span>{entry.label}</span>
            </button>
          ))}
        </div>
      )}
    </div>
  );
}
