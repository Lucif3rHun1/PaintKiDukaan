import { useEffect, useState } from "react";

import { Alert } from "../components/ui";
import { FirstLaunch } from "../lib/security/firstLaunch";
import { KeystoreError } from "../lib/security/keystoreError";
import { LockScreen } from "../lib/security/lockScreen";
import { RestoreFromRecovery } from "../lib/security/restoreFromRecovery";
import { useSecurity, type AppPhase, type User } from "../lib/security/state";

// Dev-only audit fixture (#/__security/<phase>). Renders the real phase
// components with fixture store state. main.tsx attaches no Tauri bridge for
// this entry, so every submit fails with the real IPC-unavailable error.
// keystore-error callbacks are no-ops, so its buttons do nothing. Not a live security flow.

const PHASE_PREFIX = "#/__security/";

const phases = [
  { id: "first-launch", label: "First launch" },
  { id: "locked", label: "Locked" },
  { id: "restore-recovery", label: "Restore from recovery" },
  { id: "keystore-error", label: "Keystore error" },
] as const satisfies readonly { id: AppPhase; label: string }[];

const fixtureKeystoreReason = "Fixture reason: the security store could not be opened.";

const inertOnWipe = () => Promise.resolve();

const fixtureLoginUsers: User[] = [
  { id: 1, name: "Owner", role: "owner" },
  { id: 2, name: "Asha", role: "cashier" },
];

function phaseFromHash(): AppPhase | null {
  const id = window.location.hash.startsWith(PHASE_PREFIX)
    ? window.location.hash.slice(PHASE_PREFIX.length)
    : "";
  return phases.find((phase) => phase.id === id)?.id ?? null;
}

export function SecurityPhaseShowcase() {
  const [phase, setPhaseId] = useState<AppPhase | null>(phaseFromHash);

  useEffect(() => {
    const onHashChange = () => setPhaseId(phaseFromHash());
    window.addEventListener("hashchange", onHashChange);
    return () => window.removeEventListener("hashchange", onHashChange);
  }, []);

  useEffect(() => {
    if (!phase) return;
    const security = useSecurity.getState();
    security.setLoginUsers(fixtureLoginUsers);
    security.setPhase(phase);
    return () => security.reset();
  }, [phase]);

  return (
    <div className="min-h-screen bg-background text-foreground">
      <header className="space-y-3 border-b border-border p-4">
        <Alert variant="info" title="Dev audit fixture">
          Fixture state, not a live security flow. Submits are inert: no Tauri IPC bridge is attached, so they fail with the real IPC error. Keystore error callbacks are no-ops.
        </Alert>
        <nav aria-label="Security phases">
          <ul className="flex flex-wrap gap-2">
            {phases.map((item) => (
              <li key={item.id}>
                <a
                  href={`${PHASE_PREFIX}${item.id}`}
                  aria-current={phase === item.id ? "page" : undefined}
                  className="inline-flex rounded-md border border-border px-3 py-1.5 text-sm font-medium text-foreground outline-none hover:bg-muted focus-visible:ring-2 focus-visible:ring-ring/40 aria-[current=page]:bg-muted"
                >
                  {item.label}
                </a>
              </li>
            ))}
          </ul>
        </nav>
      </header>
      <main>
        {phase === "first-launch" && <FirstLaunch />}
        {phase === "locked" && <LockScreen />}
        {phase === "restore-recovery" && <RestoreFromRecovery />}
        {phase === "keystore-error" && (
          <KeystoreError reason={fixtureKeystoreReason} onTryPin={() => {}} onWipe={inertOnWipe} />
        )}
        {!phase && (
          <div className="p-4">
            <Alert variant="warning" title="Unknown security phase">
              Choose a phase above. Supported: first-launch, locked, restore-recovery, keystore-error.
            </Alert>
          </div>
        )}
      </main>
    </div>
  );
}
