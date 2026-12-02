import { useEffect, useSyncExternalStore, type ComponentType } from "react";

import { PageHeader, Select, cn } from "../../components/ui";
import { setHash } from "../../lib/navigate";
import { routes } from "../../lib/routes";
import { SETTINGS_PAGES, settingsRedirect, type SettingsPage } from "../routing";
import { CatalogSettings } from "./settings/CatalogSettings";
import { PrintersSettings, ScannerSettings } from "./settings/HardwareSettings";
import { ShopInfoSettings } from "./settings/ShopSettings";
import { BackupSettings, OwnerSecuritySettings, SecuritySettings, ThemeSettings } from "./settings/SystemSettings";
import { UsersSettings, DevicesSettings } from "./settings/TeamSettings";
import { Updates } from "../settings/Updates";
import type { UpdaterController } from "../hooks/useUpdater";

const GROUP_LABELS: Record<string, string> = {
  shop: "Shop",
  catalog: "Catalog",
  printing: "Hardware",
  team: "Team",
  system: "System",
};

const PAGES: Record<SettingsPage, { title: string; description: string; Component: ComponentType<{ updater: UpdaterController }> }> = {
  "shop/shop-info": { title: "Shop info", description: "Name, phone, GSTIN and address printed on bills.", Component: ShopInfoSettings },
  "catalog/catalog": { title: "Catalog lists", description: "Brands, categories, units, locations and customer types.", Component: CatalogSettings },
  "printing/printers": { title: "Printers", description: "Receipt and label printers used by this computer.", Component: PrintersSettings },
  "printing/scanner": { title: "Scanner", description: "Tune how barcode scanner input is told apart from typing.", Component: ScannerSettings },
  "team/users": { title: "Users", description: "Accounts that can sign in, and their roles.", Component: UsersSettings },
  "team/devices": { title: "Devices", description: "Devices allowed to unlock the app, and their roles.", Component: DevicesSettings },
  "system/backup": { title: "Backup & restore", description: "Protected backups, test restores and recovery.", Component: BackupSettings },
  "system/security": { title: "Security", description: "Decoy and duress PINs and emergency response.", Component: SecuritySettings },
  "system/owner-security": { title: "Owner PIN", description: "Change the owner PIN and the recovery password.", Component: OwnerSecuritySettings },
  "system/theme": { title: "Appearance", description: "Light, dark, or match the computer.", Component: ThemeSettings },
  "system/updates": { title: "Updates", description: "The installed version and new releases.", Component: Updates },
};

const groupOf = (page: SettingsPage) => page.split("/")[0];
const GROUPS = [...new Set(SETTINGS_PAGES.map(groupOf))];

function subscribeHash(onChange: () => void) {
  window.addEventListener("hashchange", onChange);
  return () => window.removeEventListener("hashchange", onChange);
}

/** Two panes: the settings rail (a Select below lg) and the open page. */
export function Settings({ updater }: { updater: UpdaterController }) {
  const hash = useSyncExternalStore(subscribeHash, () => window.location.hash);
  const redirect = settingsRedirect(hash);

  useEffect(() => {
    // replace, not assign: Back must not land on a hash that redirects forward again.
    if (redirect) window.location.replace(redirect);
  }, [redirect]);
  if (redirect) return null;

  const current = hash.split("?")[0].replace(/^#\/settings\//, "").replace(/\/+$/, "") as SettingsPage;
  const { title, description, Component } = PAGES[current];

  return (
    <div className="flex flex-col gap-4 lg:flex-row lg:gap-6">
      <nav aria-label="Settings" className="hidden w-[200px] shrink-0 self-start lg:sticky lg:top-0 lg:block">
        {GROUPS.map((group) => (
          <div key={group} className="mb-4 last:mb-0">
            <p className="px-2 pb-1.5 text-[11px] font-semibold uppercase tracking-wider text-muted-foreground">{GROUP_LABELS[group]}</p>
            {SETTINGS_PAGES.filter((page) => groupOf(page) === group).map((page) => (
              <a
                key={page}
                href={routes.settings(page)}
                aria-current={page === current ? "page" : undefined}
                className={cn(
                  "block rounded-md px-2 py-1.5 text-sm text-foreground/80 outline-none hover:bg-muted hover:text-foreground focus-visible:ring-2 focus-visible:ring-ring/40",
                  page === current && "bg-surface-selected font-semibold text-foreground ring-1 ring-inset ring-primary/20 hover:bg-surface-selected",
                )}
              >
                {PAGES[page].title}
              </a>
            ))}
          </div>
        ))}
      </nav>
      <div className="lg:hidden">
        <Select
          aria-label="Settings page"
          className="w-full"
          value={current}
          onChange={(e) => setHash(routes.settings(e.target.value))}
          options={SETTINGS_PAGES.map((page) => ({ value: page, label: `${GROUP_LABELS[groupOf(page)]} · ${PAGES[page].title}` }))}
        />
      </div>
      <div className="min-w-0 flex-1 space-y-4">
        <PageHeader title={title} description={description} />
        <Component updater={updater} />
      </div>
    </div>
  );
}
