import { useEffect, useState } from "react";
import { Clock3, DatabaseBackup, HardDrive } from "lucide-react";

import {
  RECOVERY_PASSPHRASE_MIN_LENGTH,
  backupNow,
  clearRamPassphrase,
  describePassphraseProblem,
  hasRamPassphrase,
  isMissingCredentialError,
  listTargets,
  sanitizeBackupError,
  status,
} from "./api";
import type { BackupStatus, BackupTarget } from "../lib/ipc";
import { RestoreDialog } from "./RestoreDialog";
import { useSecurity } from "../../lib/security/state";
import { toast } from "../../lib/feedback/toast";
import { Alert, Badge, Button, Card, LoadError, Skeleton } from "../../components/ui";

/**
 * Backup panel (PLAN §1 D1).
 *
 * The recovery password lives in RAM only: after lock or restart nothing
 * is held and scheduled backups show visibly PAUSED — never a silent
 * success. A backup taken here holds the typed password in RAM; locking
 * drops it. Missing credentials name the two honest exits: type the
 * password, or record an explicit Skip at day close.
 */
export function BackupPanel() {
  const [targets, setTargets] = useState<BackupTarget[]>([]);
  const [st, setSt] = useState<BackupStatus | null>(null);
  const [passphrase, setPassphrase] = useState("");
  const [ownerPin, setOwnerPin] = useState("");
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState<string | null>(null);
  const [missingCredential, setMissingCredential] = useState(false);
  const [loadError, setLoadError] = useState<unknown>(null);
  const [restoreOpen, setRestoreOpen] = useState(false);
  const [ramHeld, setRamHeld] = useState(() => hasRamPassphrase());

  const refresh = () => {
    setLoadError(null);
    void Promise.all([listTargets(), status()])
      .then(([t, s]) => {
        setTargets(t);
        setSt(s);
      })
      .catch(setLoadError);
  };

  useEffect(refresh, []);

  // D1 lifecycle, frontend memory only: lock drops the RAM credential and
  // the typed field, so the panel asks again instead of reusing a secret
  // it no longer holds. Restart clears module state by itself.
  useEffect(
    () =>
      useSecurity.subscribe((s) => {
        if (s.phase !== "unlocked" || s.session.locked) {
          clearRamPassphrase();
          setRamHeld(false);
          setPassphrase("");
          setOwnerPin("");
        }
      }),
    [],
  );

  const onBackup = async () => {
    const problem = describePassphraseProblem(passphrase);
    if (problem) {
      setError(problem);
      setMissingCredential(false);
      return;
    }
    if (!/^\d{6}$/.test(ownerPin)) {
      setError("Enter your 6-digit owner PIN — wrong attempts count against lockout, like unlock.");
      setMissingCredential(false);
      return;
    }
    setBusy(true);
    setError(null);
    setMissingCredential(false);
    try {
      await backupNow(passphrase, ownerPin);
      setPassphrase("");
      setOwnerPin("");
      setRamHeld(hasRamPassphrase());
      toast.success("Backup created");
      refresh();
    } catch (e) {
      // Never claim success: the toast above runs only on resolve.
      // Never leak the selected path: sanitize before display.
      setError(sanitizeBackupError(e));
      setMissingCredential(isMissingCredentialError(e));
    } finally {
      setBusy(false);
    }
  };

  return (
    <div className="space-y-3 text-sm">
      {st ? (
        <Card depth="raised">
          <Card.Body className="grid gap-4 sm:grid-cols-3">
            <div className="space-y-1">
              <div className="flex items-center gap-2 text-xs text-muted-foreground">
                <DatabaseBackup className="h-4 w-4" aria-hidden="true" />
                Last backup
              </div>
              <p className="font-medium tabular-nums text-foreground">
                {st.last_backup_unix_ms
                  ? new Date(st.last_backup_unix_ms).toLocaleString("en-IN")
                  : "Never"}
              </p>
              <Badge variant={st.is_due ? "warning" : "success"}>
                {!st.last_backup_unix_ms
                  ? "Backup required"
                  : st.is_due
                    ? `Overdue — ${st.backup_age_hours.toFixed(1)} h old`
                    : `${st.backup_age_hours.toFixed(1)} h old`}
              </Badge>
              {st.last_backup_portable === null ? null : (
                <p className="text-xs text-muted-foreground">
                  {st.last_backup_portable
                    ? "Protected by the recovery password — restores on any computer."
                    : "Locked to this computer — no recovery password was in memory, so this backup will not open after a machine or drive replacement."}
                </p>
              )}
            </div>
            <div className="space-y-1">
              <div className="flex items-center gap-2 text-xs text-muted-foreground">
                <Clock3 className="h-4 w-4" aria-hidden="true" />
                Last test restore
              </div>
              <p className="font-medium tabular-nums text-foreground">
                {st.last_test_restore_unix_ms
                  ? new Date(st.last_test_restore_unix_ms).toLocaleString("en-IN")
                  : "Never tested"}
              </p>
              <Badge variant={st.last_test_restore_unix_ms ? "success" : "muted"}>
                {st.last_test_restore_unix_ms ? "Recovery verified" : "Not yet verified"}
              </Badge>
            </div>
            <div className="space-y-1">
              <div className="flex items-center gap-2 text-xs text-muted-foreground">
                <HardDrive className="h-4 w-4" aria-hidden="true" />
                Backup targets
              </div>
              <p className="text-2xl font-bold leading-7 tabular-nums text-foreground">{targets.length}</p>
              <Badge variant={targets.length > 0 ? "info" : "warning"}>
                {targets.length > 0 ? "Ready" : "No target available"}
              </Badge>
            </div>
          </Card.Body>
        </Card>
      ) : loadError ? (
        <LoadError error={loadError} title="Couldn't load backup status" onRetry={refresh} />
      ) : (
        <div className="grid gap-3 sm:grid-cols-3" aria-label="Loading backup status">
          <Skeleton variant="card" />
          <Skeleton variant="card" />
          <Skeleton variant="card" />
        </div>
      )}
      {st && loadError ? (
        <LoadError compact error={loadError} title="Couldn't refresh backup status" onRetry={refresh} />
      ) : null}

      {st && !ramHeld ? (
        <Alert variant="warning" title="Scheduled backups paused">
          Waiting for the owner and the recovery password in memory. Type the recovery password below and back up now —
          nothing runs silently while paused.
        </Alert>
      ) : null}

      {!st ? null : st.is_due || targets.length === 0 ? (
        <Alert variant="warning" title="Backup protection needs attention">
          {targets.length === 0
            ? "No backup target is available. Check the configured destination before relying on recovery."
            : !st.last_backup_unix_ms
              ? `No completed backup is recorded. Automatic backups run every ${st.interval_hours} hours while the app is unlocked — create one now to protect shop data.`
              : `Last backup was ${st.backup_age_hours.toFixed(1)} hours ago, past the ${st.interval_hours}-hour schedule. Automatic backups only run while the app is unlocked and the recovery password is in memory — back up now.`}
        </Alert>
      ) : (
        <Alert variant="success" title="Backup protection is ready">
          {`Automatic backups run every ${st.interval_hours} hours and the last ${st.retention_count} are kept.`}
        </Alert>
      )}

      <Card depth="flat" className="bg-surface-sunken">
        <Card.Body className="space-y-3">
          <label className="block">
            <span className="mb-1 block font-medium text-foreground">Recovery password</span>
            <input
              type="password"
              value={passphrase}
              onChange={(e) => setPassphrase(e.target.value)}
              className="input"
              placeholder="Used to protect this backup"
              autoComplete="off"
            />
            <span className="mt-1 block text-xs text-muted-foreground">
              At least {RECOVERY_PASSPHRASE_MIN_LENGTH} characters. Kept in memory only — never stored, never logged.
            </span>
          </label>
          <label className="block">
            <span className="mb-1 block font-medium text-foreground">Current owner PIN</span>
            <input
              type="password"
              value={ownerPin}
              onChange={(e) => setOwnerPin(e.target.value)}
              className="input"
              placeholder="Owner PIN for this backup"
              autoComplete="off"
              inputMode="numeric"
              aria-describedby="owner-pin-hint"
            />
            <span id="owner-pin-hint" className="mt-1 block text-xs text-muted-foreground">
              Verified on every backup — wrong attempts count against lockout, like unlock.
            </span>
          </label>
          <div className="flex flex-wrap gap-2">
            <Button type="button" loading={busy} onClick={onBackup} icon={DatabaseBackup}>
              Back up now
            </Button>
            <Button type="button" variant="secondary" onClick={() => setRestoreOpen(true)}>
              Restore from file…
            </Button>
          </div>
          {error ? (
            <Alert variant="destructive" title="Backup action failed">
              {error}
              {missingCredential ? (
                <span className="mt-1 block">
                  Type the recovery password above and try again, or record an explicit Skip at day close.
                </span>
              ) : null}
            </Alert>
          ) : null}
        </Card.Body>
      </Card>

      {targets.length > 0 ? (
        <Card depth="flat">
          <Card.Body>
            <div className="mb-2 font-medium text-foreground">Available targets</div>
            <ul className="divide-y divide-border rounded-md border border-border bg-surface-sunken">
              {targets.map((target) => (
                <li key={target.id} className="flex flex-col gap-1 px-3 py-2 sm:flex-row sm:items-center sm:justify-between">
                  <span className="font-medium text-foreground">
                    {target.label} <span className="text-xs font-normal text-muted-foreground">({target.kind})</span>
                  </span>
                  <span className="min-w-0 break-all font-mono text-xs text-muted-foreground">{target.path}</span>
                </li>
              ))}
            </ul>
          </Card.Body>
        </Card>
      ) : null}

      <RestoreDialog
        open={restoreOpen}
        onClose={() => setRestoreOpen(false)}
        onTestSuccess={refresh}
        onDone={refresh}
      />
    </div>
  );
}
