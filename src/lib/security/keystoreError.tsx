import { AlertTriangle } from "lucide-react";

import { Alert, Button } from "../../components/ui";
import { extractError } from "../extractError";
import { isAppError } from "../types";

/** Owner-facing copy for the backend-disabled wipe (interim fail-closed policy). */
export const WIPE_DISABLED_NOTICE =
  "In-app data reset is disabled until it requires a verified owner credential. Nothing was deleted.";

/**
 * Toast text after a failed wipe. Only the known backend-disabled Forbidden
 * maps to the owner-facing notice; every other error keeps extractError text
 * so a different backend failure is never reported as "disabled".
 */
export function wipeErrorMessage(e: unknown): string {
  if (isAppError(e) && e.code === "forbidden" && e.message.includes("in-app data reset is disabled")) {
    return WIPE_DISABLED_NOTICE;
  }
  return extractError(e);
}

export interface KeystoreErrorProps {
  reason: string | null;
  onTryPin(): void;
  onWipe(): Promise<void>;
}

export function KeystoreError({ reason, onTryPin }: KeystoreErrorProps) {
  // `onWipe` stays in the props contract for callers; erase is disabled below.
  return (
    <div className="flex min-h-screen items-center justify-center bg-background px-6 text-foreground">
      <div className="w-full max-w-md space-y-5 rounded-xl border border-border bg-card p-8 shadow-overlay">
        <div className="flex items-center gap-3">
          <span className="flex h-11 w-11 shrink-0 items-center justify-center rounded-xl bg-destructive/10 text-destructive ring-1 ring-destructive/20">
            <AlertTriangle className="h-5 w-5" aria-hidden="true" />
          </span>
          <div>
            <p className="text-xs font-semibold uppercase tracking-wider text-destructive">Keystore error</p>
            <h2 className="mt-0.5 text-xl font-semibold tracking-tight text-foreground">Security Store Unavailable</h2>
          </div>
        </div>
        <Alert variant="destructive" title="Action required">
          {reason}
        </Alert>
        <Alert variant="warning" title="Erase unavailable">
          {WIPE_DISABLED_NOTICE}
        </Alert>
        <div className="space-y-2 pt-1">
          <Button className="w-full" variant="secondary" onClick={onTryPin}>
            Try PIN Unlock
          </Button>
          <Button className="w-full" variant="danger" disabled>
            Erase &amp; Start Fresh
          </Button>
        </div>
      </div>
    </div>
  );
}
