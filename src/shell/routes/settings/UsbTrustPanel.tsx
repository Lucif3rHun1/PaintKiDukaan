import { useContext, useLayoutEffect, useRef, useState } from "react";
import { useQuery } from "@tanstack/react-query";
import { Alert, Button, EmptyState, Field, InlineDialog, LoadError, Section, SkeletonRow } from "../../../components/ui";
import { extractError } from "../../../lib/extractError";
import { pinSchema } from "../../../lib/security/pin";
import { takeUiLease, useSecurity } from "../../../lib/security/state";
import { isUsbGateError, listUsbTrust, revokeUsbTrust, UsbGateContext, type UsbGate, type UsbTrustEntry } from "../../../lib/security/usb";
import { toast } from "../../../lib/feedback/toast";

export function UsbTrustPanel() {
  const gate = useContext(UsbGateContext);
  const session = useSecurity((state) => state.phase === "unlocked" ? state.session : null);
  if (!gate || !session || session.locked || session.user?.role !== "owner") return null;
  if (gate.status?.state === "unsupported") {
    return (
      <Section title="USB trust">
        <p className="text-sm text-muted-foreground">USB approval for PaintKiDukaan is available on Windows only.</p>
      </Section>
    );
  }
  if (gate.status?.state !== "ready") return null;
  const actor = `${session.user.id}:${session.generation}`;
  return <TrustEntries key={actor} gate={gate} actor={actor} deceptive={session.pinRole !== "real"} />;
}

function TrustEntries({ gate, actor, deceptive }: { gate: UsbGate; actor: string; deceptive: boolean }) {
  // Fake Shop sessions render the same panel; the backend refuses them, so show no approvals instead of an error.
  const entries = useQuery({ queryKey: ["usb-trust", actor], queryFn: deceptive ? async () => [] : listUsbTrust, retry: false, gcTime: 0, staleTime: 0 });
  const [selected, setSelected] = useState<UsbTrustEntry | null>(null);
  const trigger = useRef<HTMLButtonElement | null>(null);
  useLayoutEffect(() => {
    if (selected) return;
    trigger.current?.focus();
    trigger.current = null;
  }, [selected]);

  return (
    <Section title="USB trust" description="Review remembered approvals for PaintKiDukaan. Revoking approval does not disconnect a device in Windows.">
      {entries.isError ? (
        <LoadError title="Could not load USB trust" error="The app could not read remembered approvals." onRetry={() => void entries.refetch()} />
      ) : entries.isPending ? (
        <div role="status" aria-label="Loading USB trust"><SkeletonRow count={2} /></div>
      ) : entries.data.length === 0 ? (
        <EmptyState title="No remembered USB approvals" description="Connections can be remembered when the owner approves them." />
      ) : (
        <ul className="divide-y divide-border rounded-lg border border-border">
          {entries.data.map((entry, index) => (
            <li key={entry.enrollment_id} className="flex flex-wrap items-center justify-between gap-2 px-3 py-2">
              <div className="min-w-0">
                <p className="break-words text-sm font-medium">{entry.label}</p>
                <p className="text-xs text-muted-foreground">{entry.scope === "device" ? "Device approval" : "Port approval · other devices on this port may be trusted"}</p>
              </div>
              <Button type="button" variant="secondary" aria-label={`Revoke approval ${index + 1} for ${entry.label}`} onClick={(event) => {
                trigger.current = event.currentTarget;
                setSelected(entry);
              }}>
                Revoke
              </Button>
            </li>
          ))}
        </ul>
      )}
      {selected && (
        <RevokeUsbTrust entry={selected} onClose={() => setSelected(null)} onRevoked={async () => {
          setSelected(null);
          const live = takeUiLease();
          const status = await gate.refresh();
          if (status?.state !== "ready" || !live()) return;
          void entries.refetch();
          toast.success("USB approval revoked");
        }} onGateError={() => void gate.refresh()} />
      )}
    </Section>
  );
}

function RevokeUsbTrust({ entry, onClose, onRevoked, onGateError }: {
  entry: UsbTrustEntry;
  onClose: () => void;
  onRevoked: () => Promise<void>;
  onGateError: () => void;
}) {
  const [pin, setPin] = useState("");
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState<string | null>(null);
  const running = useRef(false);

  async function submit() {
    if (running.current || !pinSchema.safeParse(pin).success) return;
    const live = takeUiLease();
    if (!live()) return;
    running.current = true;
    setBusy(true);
    setError(null);
    const request = revokeUsbTrust(entry.enrollment_id, pin);
    setPin("");
    try {
      await request;
      if (live()) await onRevoked();
    } catch (failure) {
      if (!live()) return;
      if (isUsbGateError(failure)) onGateError();
      else {
        const code = typeof failure === "object" && failure !== null && "code" in failure ? failure.code : null;
        setError(code === "wrong_pin" || code === "locked_out"
          ? extractError(failure) : "Could not revoke the USB approval. Try again.");
      }
    } finally {
      running.current = false;
      if (live()) setBusy(false);
    }
  }

  return (
    <InlineDialog open title="Revoke USB approval?" description={`${entry.label}. If it is connected, the app may lock immediately.`}
      onClose={onClose} dismissible={!busy} size="sm">
      <form className="space-y-4" onSubmit={(event) => { event.preventDefault(); void submit(); }}>
        {error && <Alert variant="destructive">{error}</Alert>}
        <Field label="Current owner PIN" required hint="Enter the PIN privately.">
          <input className="input w-full" type="password" inputMode="numeric" autoComplete="off" data-autofocus
            maxLength={6} value={pin} disabled={busy} onChange={(event) => setPin(event.target.value)} />
        </Field>
        <div className="flex flex-wrap justify-end gap-2">
          <Button type="button" variant="secondary" disabled={busy} onClick={onClose}>Cancel</Button>
          <Button type="submit" variant="danger" loading={busy} disabled={!pinSchema.safeParse(pin).success}>Revoke approval</Button>
        </div>
      </form>
    </InlineDialog>
  );
}
