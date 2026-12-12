import { useContext, useLayoutEffect, useRef, useState } from "react";
import { useQuery } from "@tanstack/react-query";
import { toast } from "../../../lib/feedback/toast";
import { Alert, Button, DataTable, EmptyState, Field, InlineDialog, LoadError, Section, Select, SkeletonRow } from "../../../components/ui";
import type { ColumnDef } from "../../../components/ui";
import { formatDateForDisplay } from "../../../lib/date";
import { toTitleCase } from "../../../lib/format/titleCase";
import { useFocusShortcut } from "../../../lib/shortcuts/useFocusShortcut";
import { ipc, type Device } from "../../lib/ipc";
import { extractError } from "../../../lib/extractError";
import { resetStaffPin } from "../../../lib/security/ipc";
import { pinSchema } from "../../../lib/security/pin";
import { isSessionGeneration, takeUiLease, useSecurity } from "../../../lib/security/state";
import { UsbGateContext, usbAdmissionOpen, type UsbGate } from "../../../lib/security/usb";

const inputCls = "input bg-surface-sunken";

/* ── 1. UsersSettings ───────────────────────────────────────────── */

interface UserRecord {
  id: number;
  name: string;
  role: string;
  is_active: boolean;
}

function isStaff(user: UserRecord) {
  return user.role === "cashier" || user.role === "stocker";
}

function UsersTable({ users, onDelete, onResetPin }: {
  users: UserRecord[];
  onDelete: (user: UserRecord) => void;
  onResetPin?: (user: UserRecord, trigger: HTMLButtonElement) => void;
}) {
  const columns: ColumnDef<UserRecord>[] = [
    { header: "Name", cell: (user) => <span className="font-medium text-foreground">{user.name}</span> },
    { header: "Role", cell: (user) => toTitleCase(user.role) },
    { header: "Status", cell: (user) => (user.is_active ? "Active" : "Inactive") },
    {
      header: "Actions",
      align: "right",
      cell: (user) =>
        !isStaff(user) ? (
          <span className="text-muted-foreground" title="The owner account cannot be deleted">
            —
          </span>
        ) : (
          <div className="flex flex-wrap justify-end gap-2">
            {onResetPin && (
              <Button type="button" variant="secondary" size="sm"
                aria-label={`${user.is_active ? "Reset PIN for" : "Reactivate"} ${user.name}`}
                onClick={(event) => onResetPin(user, event.currentTarget)}>
                {user.is_active ? "Reset PIN" : "Reactivate"}
              </Button>
            )}
            {user.is_active && <Button variant="danger" size="sm" onClick={() => onDelete(user)}>Delete</Button>}
          </div>
        ),
    },
  ];

  return (
    <DataTable
      data={users}
      columns={columns}
      keyExtractor={(user) => user.id}
      emptyState={<EmptyState title="No users yet" description="Add a cashier or stocker below." />}
    />
  );
}

function ResetStaffPinDialog({ user, deceptive, sessionIsCurrent, onClose, onSuccess }: {
  user: UserRecord;
  /** Fake Shop session: the backend refuses as `unauthorized`; show it as a wrong owner PIN. */
  deceptive: boolean;
  sessionIsCurrent: () => boolean;
  onClose: () => void;
  onSuccess: () => void;
}) {
  const [ownerPin, setOwnerPin] = useState("");
  const [newPin, setNewPin] = useState("");
  const [confirmPin, setConfirmPin] = useState("");
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState<string | null>(null);
  const mounted = useRef(false);
  const submitting = useRef(false);
  const pinMismatch = confirmPin.length === 6 && confirmPin !== newPin;
  const valid = pinSchema.safeParse(ownerPin).success && pinSchema.safeParse(newPin).success && confirmPin === newPin;

  useLayoutEffect(() => {
    mounted.current = true;
    return () => { mounted.current = false; };
  }, []);

  async function submit() {
    const live = () => mounted.current && sessionIsCurrent();
    if (submitting.current || !valid || !live()) return;
    submitting.current = true;
    setBusy(true);
    setError(null);
    const request = resetStaffPin(user.id, newPin, ownerPin);
    setOwnerPin("");
    setNewPin("");
    setConfirmPin("");
    try {
      const updated = await request;
      if (!live()) return;
      if (updated?.id !== user.id || updated.name !== user.name || updated.role !== user.role || updated.is_active !== true) {
        throw new Error("Could not verify the updated account. Reload the user list before trying again.");
      }
      onSuccess();
    } catch (failure) {
      if (!live()) return;
      const code = typeof failure === "object" && failure !== null && "code" in failure ? failure.code : null;
      // Must match AppError::WrongPin's user_message so a Fake Shop refusal reads like a wrong PIN.
      setError(deceptive && code === "unauthorized" ? "Incorrect PIN" : extractError(failure));
    } finally {
      submitting.current = false;
      if (live()) setBusy(false);
    }
  }

  const action = user.is_active ? "Reset PIN" : "Reactivate";
  return (
    <InlineDialog open onClose={onClose} dismissible={!busy} title={`${action}: ${user.name}`} size="sm"
      description="The new PIN replaces the old one. The account’s name, role, and history stay unchanged.">
      <form className="space-y-3" onSubmit={(event) => { event.preventDefault(); void submit(); }}>
        {error && <Alert variant="destructive">{error}</Alert>}
        <fieldset disabled={busy} className="space-y-3">
          <Field label="Current owner PIN">
            <input type="password" inputMode="numeric" autoComplete="off" maxLength={6} data-autofocus
              className={inputCls} value={ownerPin} onChange={(event) => setOwnerPin(event.target.value)} />
          </Field>
          <Field label="New staff PIN" hint="Enter six digits.">
            <input type="password" inputMode="numeric" autoComplete="off" maxLength={6}
              className={inputCls} value={newPin} onChange={(event) => setNewPin(event.target.value)} />
          </Field>
          <Field label="Confirm new staff PIN" error={pinMismatch ? "PINs do not match." : undefined}>
            <input type="password" inputMode="numeric" autoComplete="off" maxLength={6}
              className={inputCls} value={confirmPin} onChange={(event) => setConfirmPin(event.target.value)} />
          </Field>
        </fieldset>
        <div className="flex flex-wrap justify-end gap-2">
          <Button type="button" variant="secondary" onClick={onClose} disabled={busy}>Cancel</Button>
          <Button type="submit" loading={busy} disabled={!valid}>{action}</Button>
        </div>
      </form>
    </InlineDialog>
  );
}

export function UsersSettings() {
  const users = useQuery({ queryKey: ["settings", "users"], queryFn: ipc.listUsers });
  const [creating, setCreating] = useState(false);
  const [newName, setNewName] = useState("");
  const [newRole, setNewRole] = useState<string>("cashier");
  const [newPin, setNewPin] = useState("");
  const [confirmDeleteUser, setConfirmDeleteUser] = useState<UserRecord | null>(null);
  const [pinTarget, setPinTarget] = useState<{ key: number; user: UserRecord; live: () => boolean; close: () => void } | null>(null);
  const disposePinTarget = useRef<(() => void) | null>(null);
  const pinDialogKey = useRef(0);
  const trigger = useRef<HTMLButtonElement | null>(null);
  const gate = useContext(UsbGateContext);
  const session = useSecurity((state) => state.phase === "unlocked" ? state.session : null);
  const canResetPin = session !== null && !session.locked && session.user?.role === "owner"
    && isSessionGeneration(session.generation)
    && (gate === null || usbAdmissionOpen(gate.status));
  const activeTarget = canResetPin && users.data && !users.error && pinTarget?.live() ? pinTarget : null;
  useLayoutEffect(() => () => disposePinTarget.current?.(), []);
  useLayoutEffect(() => {
    if (activeTarget) return;
    pinTarget?.close();
    if (canResetPin) trigger.current?.focus();
    trigger.current = null;
  }, [activeTarget, canResetPin, pinTarget]);
  useFocusShortcut({ key: "F6", selector: "#team-user-name", description: "Add user" });

  function openPinDialog(user: UserRecord, button: HTMLButtonElement) {
    const liveSession = takeUiLease();
    const actor = useSecurity.getState();
    const snapshot = gate?.current();
    if (!liveSession() || actor.phase !== "unlocked" || actor.session !== session
      || (gate && !usbAdmissionOpen(snapshot))) return;

    disposePinTarget.current?.();
    const state = snapshot?.state;
    const revision = snapshot?.revision;
    const sameSnapshot = (next: UsbGate["status"]) => usbAdmissionOpen(next)
      && next?.state === state && next?.revision === revision;
    let valid = true;
    // Subscribe before rendering so a batched close and reopen cannot revive this dialog.
    const unsubscribe = gate?.subscribe((next) => { if (!sameSnapshot(next)) close(); });
    function dispose() {
      if (!valid) return;
      valid = false;
      unsubscribe?.();
      disposePinTarget.current = null;
    }
    function close() {
      if (!valid) return;
      dispose();
      setPinTarget(null);
    }
    const live = () => valid && liveSession() && (!gate || sameSnapshot(gate.current()));
    disposePinTarget.current = dispose;
    if (!live()) {
      close();
      return;
    }
    trigger.current = button;
    setPinTarget({ key: ++pinDialogKey.current, user, live, close });
  }

  async function createUser() {
    if (!newName.trim() || newPin.length !== 6) return;
    setCreating(true);
    try {
      await ipc.createUser(newName.trim(), newRole, newPin);
      setNewName("");
      setNewPin("");
      setNewRole("cashier");
      toast.success("User created");
      void users.refetch();
    } catch (e) {
      toast.error("Failed to create user", extractError(e));
    } finally {
      setCreating(false);
    }
  }

  async function confirmDeleteUserAction() {
    if (!confirmDeleteUser) return;
    try {
      await ipc.deleteUser(confirmDeleteUser.id);
      toast.success("User removed");
      void users.refetch();
    } catch (e) {
      toast.error("Failed to delete user", extractError(e));
    } finally {
      setConfirmDeleteUser(null);
    }
  }

  if (users.error) return <LoadError error={users.error} title="Couldn't load users" onRetry={() => void users.refetch()} />;
  if (!users.data) return <SkeletonRow count={3} />;

  const list = users.data;
  const pinValid = /^\d{6}$/.test(newPin);

  return (
    <div className="space-y-3">
      {list.length <= 1 ? (
        <Alert variant="warning" title="No additional staff account">
          Add a cashier or stocker account so daily work does not rely on owner access.
        </Alert>
      ) : null}
      <Section title={`Users (${list.length})`} description="Active accounts can sign in according to their role.">
        <div className="space-y-4 text-sm">
          <UsersTable users={list} onDelete={(user) => isStaff(user) && setConfirmDeleteUser(user)}
            onResetPin={canResetPin ? openPinDialog : undefined} />

          <div className="flex flex-col items-stretch gap-3 rounded-lg border border-border bg-surface-sunken p-3 md:flex-row md:items-end">
            <Field label="Name">
              <input id="team-user-name" value={newName} onChange={(e) => setNewName(e.target.value)} placeholder="e.g. Ravi" className={inputCls} />
            </Field>
            <Field label="Role">
              <Select
                value={newRole}
                onChange={(e) => setNewRole(e.target.value)}
                options={[
                  { value: "cashier", label: "Cashier" },
                  { value: "stocker", label: "Stocker" },
                ]}
                size="md"
              />
            </Field>
            <Field label="PIN (6 digits)">
              <input
                type="password"
                inputMode="numeric"
                maxLength={6}
                pattern="\d{6}"
                value={newPin}
                onChange={(e) => setNewPin(e.target.value.replace(/\D/g, "").slice(0, 6))}
                placeholder="••••••"
                className={inputCls}
              />
            </Field>
            <Button onClick={createUser} loading={creating} disabled={!newName.trim() || !pinValid} shortcut="F6">
              Add user
            </Button>
          </div>
        </div>
      </Section>
      {activeTarget && (
        <ResetStaffPinDialog key={activeTarget.key} user={activeTarget.user} deceptive={session?.pinRole !== "real"}
          sessionIsCurrent={activeTarget.live}
          onClose={activeTarget.close} onSuccess={() => {
            activeTarget.close();
            toast.success(activeTarget.user.is_active ? "Staff PIN reset" : "Staff account reactivated");
            void users.refetch();
          }} />
      )}
      <InlineDialog
        open={confirmDeleteUser !== null}
        onClose={() => setConfirmDeleteUser(null)}
        title="Delete user"
        description={`Delete user "${confirmDeleteUser?.name}"? They will no longer be able to log in.`}
        size="sm"
      >
        <div className="flex justify-end gap-3">
          <Button variant="secondary" onClick={() => setConfirmDeleteUser(null)}>
            Cancel
          </Button>
          <Button variant="danger" onClick={confirmDeleteUserAction}>
            Delete
          </Button>
        </div>
      </InlineDialog>
    </div>
  );
}

/* ── 2. DevicesSettings ─────────────────────────────────────────── */

const ROLES = ["owner", "cashier", "stocker"] as const;

function DevicesTable({ devices, onRevoke }: { devices: Device[]; onRevoke: (device: Device) => void }) {
  const columns: ColumnDef<Device>[] = [
    { header: "Name", cell: (device) => <span className="font-medium text-foreground">{device.name}</span> },
    { header: "Role", cell: (device) => toTitleCase(device.role) },
    {
      header: "Enrolled",
      cell: (device) => <span className="text-muted-foreground">{formatDateForDisplay(device.enrolled_at_unix_ms)}</span>,
    },
    { header: "Status", cell: (device) => (device.is_active ? "Active" : "Revoked") },
    {
      header: "Revoke",
      align: "right",
      cell: (device) =>
        device.is_active ? (
          <Button variant="danger" size="sm" onClick={() => onRevoke(device)}>
            Revoke
          </Button>
        ) : (
          <span className="text-muted-foreground">—</span>
        ),
    },
  ];

  return (
    <DataTable
      data={devices}
      columns={columns}
      keyExtractor={(device) => device.id}
      emptyState={<EmptyState title="No devices enrolled" description="Add this or another computer below." />}
    />
  );
}

export function DevicesSettings() {
  const devices = useQuery({ queryKey: ["settings", "devices"], queryFn: ipc.listDevices });
  const [enrolling, setEnrolling] = useState(false);
  const [newName, setNewName] = useState("");
  const [newRole, setNewRole] = useState<string>("cashier");
  const [confirmRevokeDevice, setConfirmRevokeDevice] = useState<Device | null>(null);

  async function enroll() {
    if (!newName.trim()) return;
    setEnrolling(true);
    try {
      await ipc.enrollDevice(newName.trim(), newRole);
      setNewName("");
      toast.success("Device added");
      void devices.refetch();
    } catch (e) {
      toast.error("Failed to add device", extractError(e));
    } finally {
      setEnrolling(false);
    }
  }

  async function confirmRevokeDeviceAction() {
    if (!confirmRevokeDevice) return;
    try {
      await ipc.revokeDevice(confirmRevokeDevice.id);
      toast.success("Device removed");
      void devices.refetch();
    } catch (e) {
      toast.error("Failed to remove device", extractError(e));
    } finally {
      setConfirmRevokeDevice(null);
    }
  }

  if (devices.error) return <LoadError error={devices.error} title="Couldn't load devices" onRetry={() => void devices.refetch()} />;
  if (!devices.data) return <SkeletonRow count={3} />;

  const list = devices.data;
  const active = list.filter((device) => device.is_active).length;

  return (
    <div className="space-y-3">
      {active === 0 ? (
        <Alert variant="warning" title="No active trusted device">
          Add a device before expecting it to unlock this shop.
        </Alert>
      ) : null}
      <Section
        title={`Devices (${list.length})`}
        description="Devices allowed to unlock this shop. Each device gets a PIN entry screen for its role."
      >
        <div className="space-y-4 text-sm">
          <DevicesTable devices={list} onRevoke={setConfirmRevokeDevice} />

          <div className="flex flex-col items-stretch gap-3 rounded-lg border border-border bg-surface-sunken p-3 md:flex-row md:items-end">
            <Field label="Device name">
              <input value={newName} onChange={(e) => setNewName(e.target.value)} placeholder="e.g. Counter PC" className={inputCls} />
            </Field>
            <Field label="Role">
              <Select
                value={newRole}
                onChange={(e) => setNewRole(e.target.value)}
                options={ROLES.map((r) => ({ value: r, label: toTitleCase(r) }))}
                size="md"
              />
            </Field>
            <Button onClick={enroll} loading={enrolling} disabled={!newName.trim()}>
              Add device
            </Button>
          </div>
        </div>
      </Section>
      <InlineDialog
        open={confirmRevokeDevice !== null}
        onClose={() => setConfirmRevokeDevice(null)}
        title="Revoke device"
        description={`Remove device "${confirmRevokeDevice?.name}"? It will no longer be able to unlock the app.`}
        size="sm"
      >
        <div className="flex justify-end gap-3">
          <Button variant="secondary" onClick={() => setConfirmRevokeDevice(null)}>
            Cancel
          </Button>
          <Button variant="danger" onClick={confirmRevokeDeviceAction}>
            Revoke
          </Button>
        </div>
      </InlineDialog>
    </div>
  );
}
