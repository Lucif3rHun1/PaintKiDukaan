import { useEffect, useState } from "react";
import { FolderOpen } from "lucide-react";

import { Alert, Button, Card, InlineDialog } from "../../components/ui";
import {
  LEGACY_V1_REFUSAL,
  RECOVERY_PASSPHRASE_MIN_LENGTH,
  isLegacyV1Envelope,
  isMissingCredentialError,
  restoreExisting,
  sanitizeBackupError,
  testRestore,
} from "./api";
import { ipc } from "../lib/ipc";
import { ConfirmDialog } from "../components/ConfirmDialog";

export interface RestoreDialogProps {
  open: boolean;
  onClose: () => void;
  onTestSuccess?: () => void;
  onDone: () => void;
}

/**
 * Existing-install restore (PLAN §4.1, D3).
 *
 * The installed owner proves themselves with the current owner PIN
 * (counter-aware, backend-enforced) plus the artifact recovery password,
 * then gives explicit final confirmation. The local owner PIN and keywrap
 * stay as they are; the backend disables non-owner accounts and preserves
 * rows. V1 envelopes are refused with a clear reason (D4) — never
 * consumed, never deleted. Secrets are masked and cleared on close.
 */
export function RestoreDialog({ open, onClose, onTestSuccess, onDone }: RestoreDialogProps) {
  const [path, setPath] = useState("");
  const [passphrase, setPassphrase] = useState("");
  const [ownerPin, setOwnerPin] = useState("");
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState<string | null>(null);
  /** A passing test of exactly this file and password; Recover stays disabled until then. */
  const [tested, setTested] = useState(false);
  const [pickError, setPickError] = useState<string | null>(null);
  const [confirm, setConfirm] = useState(false);

  const reset = () => {
    setPath("");
    setPassphrase("");
    setOwnerPin("");
    setError(null);
    setTested(false);
    setPickError(null);
    setConfirm(false);
  };

  // Secrets must not survive close or unmount.
  useEffect(() => {
    if (!open) reset();
  }, [open ]);
  useEffect(() => () => reset(), []);

  const legacy = isLegacyV1Envelope(path);

  const handleBrowse = async () => {
    setPickError(null);
    try {
      const picked = await ipc.pickBackupFile();
      if (picked) {
        setPath(picked);
        setTested(false);
      }
    } catch (e) {
      setPickError(sanitizeBackupError(e));
    }
  };

  const close = () => {
    if (busy) return;
    reset();
    onClose();
  };

  const runTest = async () => {
    if (legacy) {
      setError(LEGACY_V1_REFUSAL);
      return;
    }
    if (!path || passphrase.length < RECOVERY_PASSPHRASE_MIN_LENGTH) {
      setError(!path ? "Pick a backup file." : `Backup password must be at least ${RECOVERY_PASSPHRASE_MIN_LENGTH} characters.`);
      return;
    }
    setBusy(true);
    setError(null);
    setTested(false);
    try {
      const r = await testRestore(path, passphrase);
      if (!r.ok) {
        setError(`quick_check: ${r.db_quick_check} — ${r.message}`);
      } else {
        setTested(true);
        onTestSuccess?.();
      }
    } catch (e) {
      setError(sanitizeBackupError(e));
    } finally {
      setBusy(false);
    }
  };

  const runRestore = async () => {
    setBusy(true);
    setError(null);
    try {
      await restoreExisting({ envelopePath: path, passphrase, ownerPin });
      onDone();
      reset();
      onClose();
    } catch (e) {
      if (isMissingCredentialError(e) && passphrase.length < RECOVERY_PASSPHRASE_MIN_LENGTH) {
        setError(
          "Enter the password that encrypted this backup, then test again.",
        );
      } else {
        setError(sanitizeBackupError(e));
      }
    } finally {
      setBusy(false);
    }
  };

  const pinValid = /^\d{6}$/.test(ownerPin);
  const canRecover = tested && pinValid && !legacy;

  return (
    <>
      <InlineDialog
        open={open}
        onClose={close}
        title="Recover from backup file"
        description="Choose a v2 backup. Use its backup password and confirm with your current owner PIN."
        size="md"
      >
        <div className="space-y-4">
          <Alert variant="warning" title="Current shop data will be replaced">
            Test the backup first. Applying it interrupts current work and saves the previous data separately.
            Your current owner PIN and local security keys stay unchanged. Staff history is preserved. Staff stay disabled
            until you reactivate each account with a new PIN in Settings → Team → Users.
          </Alert>

          {legacy ? (
            <Alert variant="destructive" title="V1 backup cannot be restored here">
              {LEGACY_V1_REFUSAL}
            </Alert>
          ) : null}

          <Card depth="flat" className="bg-surface-sunken">
            <Card.Body className="space-y-4">
              <label className="block text-sm">
                <span className="mb-1 block font-medium text-foreground">Backup file path</span>
                <div className="flex flex-col gap-2 sm:flex-row">
                  <input
                    type="text"
                    value={path}
                    onChange={(e) => {
                      setPath(e.target.value);
                      setTested(false);
                    }}
                    className="input min-w-0 flex-1 font-mono text-xs"
                    placeholder="/abs/path/to/backup.pkb2"
                    autoComplete="off"
                  />
                  <Button
                    type="button"
                    variant="secondary"
                    size="md"
                    icon={FolderOpen}
                    onClick={handleBrowse}
                    disabled={busy}
                  >
                    Browse…
                  </Button>
                </div>
                {pickError ? <span role="alert" className="mt-1 block text-xs text-destructive">Couldn't open the file picker: {pickError}</span> : null}
              </label>

              <label className="block text-sm">
                <span className="mb-1 block font-medium text-foreground">Backup password</span>
                <input
                  type="password"
                  value={passphrase}
                  onChange={(e) => {
                    setPassphrase(e.target.value);
                    setTested(false);
                  }}
                  className="input"
                  autoComplete="off"
                  aria-describedby="backup-password-hint"
                  placeholder={`At least ${RECOVERY_PASSPHRASE_MIN_LENGTH} characters`}
                />
              </label>
              <p id="backup-password-hint" className="text-xs text-muted-foreground">
                Use the password that encrypted this file. It may differ from your current shop recovery password.
              </p>

              <div className="block text-sm">
                <label className="mb-1 block font-medium text-foreground" htmlFor="owner-pin">
                  Current owner PIN
                </label>
                <input
                  id="owner-pin"
                  type="password"
                  inputMode="numeric"
                  value={ownerPin}
                  onChange={(e) => setOwnerPin(e.target.value)}
                  className="input"
                  autoComplete="off"
                  placeholder="6-digit owner PIN"
                  aria-describedby="owner-pin-hint"
                />
                <span id="owner-pin-hint" className="mt-1 block text-xs text-muted-foreground">
                  Wrong attempts count against lockout, like unlock.
                </span>
              </div>
            </Card.Body>
          </Card>

          {error ? <Alert variant="destructive" title="Recovery check failed">{error}</Alert> : null}

          {tested ? <Alert variant="success" title="Backup verified">Test restore OK. Confirm to apply.</Alert> : null}

          <div className="flex flex-wrap justify-end gap-2 border-t border-border pt-4">
            <Button
              type="button"
              variant="secondary"
              size="sm"
              onClick={close}
              disabled={busy}
            >
              Cancel
            </Button>
            <Button
              type="button"
              variant="secondary"
              size="sm"
              disabled={busy || legacy}
              onClick={runTest}
            >
              Test recover
            </Button>
            <Button
              type="button"
              variant="danger"
              size="sm"
              disabled={busy || !canRecover}
              onClick={() => setConfirm(true)}
            >
              Recover…
            </Button>
          </div>
        </div>
      </InlineDialog>

      <ConfirmDialog
        open={confirm}
        title="Apply recovery?"
        body="The current shop data will be replaced. The previous data is saved separately. Non-owner accounts stay disabled until the owner resets passwords."
        confirmLabel="Apply recovery"
        destructive
        onCancel={() => setConfirm(false)}
        onConfirm={() => {
          setConfirm(false);
          void runRestore();
        }}
      />
    </>
  );
}
