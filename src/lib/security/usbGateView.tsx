import { Alert, Button } from "../../components/ui";
import { usbDeviceClassLabel, type UsbGate, type UsbGateStatus } from "./usb";

export function UsbGateBlocker({ gate, onRecover }: { gate: UsbGate; onRecover?: () => void }) {
  const state = gate.status?.state;
  const fault = gate.status?.fault;
  const checking = gate.status === undefined || state === "checking";
  return (
    <main className="flex min-h-dvh items-center justify-center bg-surface-canvas px-4 py-8 text-foreground">
      <div className="w-full max-w-md space-y-4">
        {checking ? <h1 aria-live="polite" className="text-lg font-semibold">Checking USB connections…</h1> : (
          <Alert variant="destructive" title={state === "approval_required" ? "Owner USB review required" : "USB checks unavailable"}>
            {state === "approval_required" ? "Shop data stays hidden until the app locks and the owner reviews the USB change."
              : fault === "keystore" ? "The app could not read remembered USB approvals. Retry or contact support if this persists."
              : fault === "inventory_limit" ? "The app could not check all USB connections. Disconnect devices you do not need, then retry."
              : "Shop access is paused. Retry the status check, or restart the app if this persists."}
          </Alert>
        )}
        <Button type="button" variant="secondary" onClick={() => void gate.refresh()}>
          Retry USB status
        </Button>
        {onRecover && <Button type="button" variant="ghost" onClick={onRecover}>
          Forgot PIN? Use recovery password
        </Button>}
      </div>
    </main>
  );
}

export function UsbApprovalReview({ status, remembered, onRemember, disabled }: {
  status: UsbGateStatus;
  remembered: ReadonlySet<string>;
  onRemember: (id: string, checked: boolean) => void;
  disabled: boolean;
}) {
  return (
    <div className="space-y-3">
      <div>
        <h2 className="text-2xl font-semibold tracking-tight">Review USB connections</h2>
        <p className="mt-1.5 text-sm text-muted-foreground">
          Only the owner can approve for PaintKiDukaan. This does not block or control USB devices in Windows.
        </p>
      </div>
      {status.incident_review_required && (
        <Alert variant="warning" title="USB activity needs review">
          {status.pending.length === 0
            ? "No devices are awaiting approval now. The owner must still acknowledge the connection change."
            : "Check the connected devices before approving. Disconnect any you do not recognise."}
        </Alert>
      )}
      {status.pending.length > 0 && (
        <ul aria-label="Connections to approve" className="max-h-56 divide-y divide-border overflow-y-auto rounded-lg border border-border">
          {status.pending.map((device, index) => (
            <li key={device.attachment_id} className="space-y-1.5 px-3 py-2">
              <p className="break-words text-sm font-medium">{index + 1}. {device.label}</p>
              <p className="text-xs text-muted-foreground">{usbDeviceClassLabel(device.device_class)}</p>
              {device.remember_scope ? (
                <label className="flex items-start gap-2 text-sm">
                  <input type="checkbox" className="mt-0.5 size-4 shrink-0 focus-visible:ring-2 focus-visible:ring-ring"
                    aria-label={`Remember ${device.remember_scope} for connection ${index + 1}`}
                    checked={remembered.has(device.attachment_id)} disabled={disabled}
                    onChange={(event) => onRemember(device.attachment_id, event.target.checked)} />
                  <span>
                    {device.remember_scope === "device" ? "Remember this device" : "Remember this port"}
                    {device.remember_scope === "port" && (
                      <span className="block text-xs text-muted-foreground">A different device using this port may also be trusted.</span>
                    )}
                  </span>
                </label>
              ) : <p className="text-xs text-muted-foreground">This connection only. It cannot be remembered.</p>}
            </li>
          ))}
        </ul>
      )}
      <p className="text-sm text-muted-foreground">
        {status.pending.length > 0 && "Approval covers all listed connections. Unchecked connections are approved this time only. "}
        Enter the owner PIN privately.
      </p>
    </div>
  );
}
