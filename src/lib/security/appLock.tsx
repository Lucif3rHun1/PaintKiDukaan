import { Alert, Button } from "../../components/ui";
import { captureIdleCheckpoint, clearIdleCheckpoint } from "./idleCheckpoint";
import { lock, type LockAcknowledgement } from "./ipc";
import { isSessionGeneration, recordSessionTeardown, takeUiLease, useSecurity, type Session } from "./state";

let attempt: { session: Session; live: () => boolean } | undefined;

export async function requestAppLock(): Promise<void> {
  const { phase, session, setPhase } = useSecurity.getState();
  if (phase !== "unlocked" && phase !== "lock-failed") return;
  const generation = session.generation;
  if (!isSessionGeneration(generation) || !session.pinRole) {
    attempt = undefined;
    clearIdleCheckpoint();
    setPhase("lock-failed");
    return;
  }
  if (phase === "unlocked") captureIdleCheckpoint(session);
  setPhase("locking");
  const currentAttempt = { session, live: takeUiLease() };
  attempt = currentAttempt;

  let acknowledgement: LockAcknowledgement | null = null;
  try {
    acknowledgement = await lock(generation);
  } catch {
    // An IPC error is not proof of teardown.
  }

  const current = useSecurity.getState();
  if (attempt !== currentAttempt || !currentAttempt.live()) return;
  if (acknowledgement?.source_generation === generation && recordSessionTeardown(generation)) {
    attempt = undefined;
    current.setLocked();
  } else {
    setPhase("lock-failed");
    attempt = { session, live: takeUiLease() };
  }
}

export function applyTrayLockRequest(request: LockAcknowledgement): void {
  if (typeof request?.source_generation === "string"
      && request.source_generation === useSecurity.getState().session.generation) {
    void requestAppLock();
  }
}

export function applyNativeSessionLock(acknowledgement: LockAcknowledgement): void {
  const source = acknowledgement?.source_generation;
  if (!recordSessionTeardown(source)) return;
  const { phase, session, setLocked } = useSecurity.getState();
  if (source !== session.generation || !session.pinRole) return;
  if (phase === "unlocked") {
    attempt = undefined;
    setLocked(true);
  } else if ((phase === "locking" || phase === "lock-failed")
      && attempt?.session === session && attempt.live()) {
    attempt = undefined;
    setLocked();
  }
}

export function AppLockStatus({ pending }: { pending: boolean }) {
  return (
    <main className="flex min-h-dvh items-center justify-center bg-surface-canvas px-4 py-8 text-foreground">
      <div className="w-full max-w-md space-y-4">
        {pending ? (
          <p role="status" className="text-center">Locking the app…</p>
        ) : (
          <>
            <Alert variant="destructive" title="App lock could not be confirmed">
              Shop data is hidden, but the app may still be unlocked. If retry fails, quit the app from the tray and reopen it.
            </Alert>
            <Button type="button" onClick={requestAppLock}>Retry app lock</Button>
          </>
        )}
      </div>
    </main>
  );
}

export function InterruptedWriteNotice() {
  return (
    <Alert variant="warning" title="Check whether the last submission saved">
      The app locked while this was saving. It won’t submit again from this form. Check the records before starting over.
    </Alert>
  );
}
