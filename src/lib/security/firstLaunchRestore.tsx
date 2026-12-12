import { zodResolver } from "@hookform/resolvers/zod";
import logo from "../../assets/logo-64.png";
import {
  ArrowLeft,
  Check,
  Eye,
  EyeOff,
  FileWarning,
  FolderOpen,
  HardDrive,
  ShieldCheck,
  X,
} from "lucide-react";
import { useCallback, useState } from "react";
import { useForm, useWatch } from "react-hook-form";
import { sanitizeBackupError } from "../../shell/backup/api";

import {
  firstLaunchRestoreSchema,
  type FirstLaunchRestoreInput,
  recoveryPassphraseSchema,
} from "./pin";
import { isSessionGeneration, takeUiLease, type Role, useSecurity } from "./state";
import { ipc } from "../../shell/lib/ipc";
import { fieldError } from "../validation";
import { Alert, Button } from "../../components/ui";

interface FirstLaunchRestoreProps {
  onCancel: () => void;
}

const STEPS = [
  { key: "file", label: "File", icon: HardDrive, description: "Select your backup file to restore from" },
  { key: "passphrase", label: "Password", icon: ShieldCheck, description: "Enter the password that encrypted this backup file" },
  { key: "confirm", label: "Confirm", icon: FileWarning, description: "Replace the starting shop data with the restored backup" },
] as const;

const inputClass =
  "h-11 w-full rounded-md border border-input bg-surface-sunken px-3 text-sm text-foreground outline-none transition-[color,background-color,border-color,box-shadow] duration-fast ease-standard placeholder:text-muted-foreground focus-visible:border-ring focus-visible:ring-2 focus-visible:ring-ring/40 disabled:cursor-not-allowed disabled:opacity-50 motion-reduce:transition-none";
const labelClass = "text-sm font-medium text-foreground";

function truncateMiddle(value: string) {
  if (value.length <= 54) return value;
  return `${value.slice(0, 25)}…${value.slice(-24)}`;
}

function isRole(role: string): role is Role {
  return role === "owner" || role === "cashier" || role === "stocker";
}

export function FirstLaunchRestore({ onCancel }: FirstLaunchRestoreProps) {
  const [step, setStep] = useState<0 | 1 | 2>(0);
  const [backendError, setBackendError] = useState<string | null>(null);
  const [showPassphrase, setShowPassphrase] = useState(false);
  const [loading, setLoading] = useState(false);

  const {
    register,
    control,
    setValue,
    reset,
    formState: { errors },
    handleSubmit,
    trigger,
  } = useForm<FirstLaunchRestoreInput>({
    resolver: zodResolver(firstLaunchRestoreSchema),
    mode: "onChange",
    defaultValues: {
      envelopePath: "",
      passphrase: "",
      newPin: "",
      newPinConfirm: "",
    },
  });

  const values = useWatch({ control });
  const envelopePath = values.envelopePath ?? "";
  const passphrase = values.passphrase ?? "";
  const pathValid = envelopePath.trim().length > 0;
  const passphraseValid = recoveryPassphraseSchema.safeParse(passphrase).success;

  const moveToStep = useCallback((next: 0 | 1 | 2) => setStep(next), []);

  const pickFile = useCallback(async () => {
    try {
      const path = await ipc.pickBackupFile();
      if (path) {
        setValue("envelopePath", path, { shouldValidate: true });
      }
    } catch {
      // noop
    }
  }, [setValue]);

  async function goToPassphrase() {
    const ok = await trigger("envelopePath");
    if (ok && pathValid) moveToStep(1);
  }

  async function goToConfirm() {
    const ok = await trigger("passphrase");
    if (ok) moveToStep(2);
  }

  async function onSubmit(input: FirstLaunchRestoreInput) {
    // The Confirm step is the only place restore runs. A premature submit at the
    // passphrase step advances to Confirm instead of restoring.
    if (step !== 2) {
      if (step === 1) moveToStep(2);
      return;
    }
    setBackendError(null);
    setLoading(true);
    const live = takeUiLease();
    try {
      // Fresh install: there is no installed owner, so the artifact phrase
      // plus a NEW owner PIN unlocks the copy. Never the owner-verified
      // path — nothing installed could verify against.
      await ipc.restoreIntoFirstLaunch(input.envelopePath.trim(), input.passphrase, input.newPin);
      if (!live()) return;
      const boot = await ipc.appBootstrap();
      if (!live()) return;
      const security = useSecurity.getState();

      if (boot.kind === "locked") {
        security.setSession({ user: null, locked: true, pinRole: null });
        security.setPhase("locked");
        onCancel();
        return;
      }

      if (boot.kind === "unlocked" && isRole(boot.role) && boot.pin_role && isSessionGeneration(boot.generation)) {
        security.acceptSession({
          user: { id: boot.user_id, name: boot.user, role: boot.role },
          locked: false,
          pinRole: boot.pin_role,
          generation: boot.generation,
        });
        onCancel();
        return;
      }

      if (boot.kind === "first_launch") {
        setBackendError("Restore completed but app couldn't detect the new state. Please restart.");
        setLoading(false);
        return;
      }

      setBackendError(boot.kind === "error" ? sanitizeBackupError(boot.message) : "Restore completed but app returned an unexpected state. Please restart.");
      setLoading(false);
    } catch (error) {
      if (!live()) return;
      // Never leak the selected path: sanitize before display.
      setBackendError(sanitizeBackupError(error));
      setLoading(false);
    }
  }

  function cancelRestore() {
    // Drop typed secrets with the form; unmount drops the rest.
    reset();
    setBackendError(null);
    onCancel();
  }

  return (
    <main className="min-h-dvh bg-surface-canvas px-4 py-8 text-foreground sm:px-6">
      <section className="mx-auto flex min-h-[calc(100dvh-4rem)] max-w-md items-center">
        <form
          className="w-full rounded-xl border border-border bg-surface-raised p-5 shadow-raised sm:p-6"
          onSubmit={handleSubmit(onSubmit)}
        >
          <div className="mb-6 flex items-center justify-between gap-4">
            <div>
              <p className="text-sm font-medium text-primary">PaintKiDukaan</p>
              <h1 className="mt-1 text-2xl font-semibold tracking-tight text-foreground">
                Restore from backup
              </h1>
              <p className="mt-1 text-sm text-muted-foreground">
                Bring back your shop data from a v2 backup file.
              </p>
            </div>
            <img
              src={logo}
              alt="PaintKiDukaan"
              className="h-12 w-12 rounded-xl"
            />
          </div>

          <Alert variant="info" className="mb-6" title="V1 backups cannot be restored here">
            V1 files are kept on disk but need a separate legacy path. Pick a v2 backup file.
          </Alert>

          <div className="flex items-center justify-between px-2" aria-label="Restore progress">
            {STEPS.map((s, i) => {
              const done = i < step;
              const active = i === step;
              return (
                <div key={i} className="flex items-center">
                  {i > 0 && (
                    <div className="mx-1 h-px w-6 sm:w-10">
                      <div
                        className={`h-full transition-colors duration-fast motion-reduce:transition-none ${i <= step ? "bg-success" : "bg-border"}`}
                      />
                    </div>
                  )}
                  <div className="flex flex-col items-center gap-1">
                    <div
                      className={`flex h-7 w-7 items-center justify-center rounded-full text-xs font-semibold transition-colors duration-fast motion-reduce:transition-none ${
                        done
                          ? "bg-success text-success-foreground"
                          : active
                            ? "bg-primary text-primary-foreground ring-2 ring-primary/30"
                            : "bg-muted text-muted-foreground"
                      }`}
                    >
                      {done ? <Check className="h-3.5 w-3.5" /> : i + 1}
                    </div>
                    <span
                      className={`text-xs font-medium leading-none ${active ? "text-foreground" : "text-muted-foreground"}`}
                    >
                      {s.label}
                    </span>
                  </div>
                </div>
              );
            })}
          </div>

          <div className="surface-sunken flex items-center gap-3 rounded-lg border border-border px-3 py-3">
            <div className="flex h-8 w-8 shrink-0 items-center justify-center rounded-lg bg-primary/10 text-primary">
              {(() => {
                const Icon = STEPS[step].icon;
                return <Icon className="h-4 w-4" aria-hidden="true" />;
              })()}
            </div>
            <div className="min-w-0">
              <p className="text-sm font-medium text-foreground">{STEPS[step].label}</p>
              <p className="text-xs text-muted-foreground">{STEPS[step].description}</p>
            </div>
          </div>

          {backendError ? (
            <Alert variant="destructive">
              <FileWarning className="mt-0.5 h-4 w-4 shrink-0" aria-hidden="true" />
              <span className="leading-snug">{backendError}</span>
            </Alert>
          ) : null}

          <div>
          {step === 0 ? (
            <div>
              <label className={labelClass} htmlFor="envelopePath">
                Backup file path *
              </label>
              <div className="flex gap-2">
                <input
                  id="envelopePath"
                  className={inputClass}
                  aria-label="Backup file path"
                  aria-invalid={Boolean(errors.envelopePath)}
                  autoComplete="off"
                  placeholder="/abs/path/to/backup.pkb2"
                  type="text"
                  {...register("envelopePath")}
                />
                <Button
                  variant="secondary"
                  size="lg"
                  type="button"
                  onClick={pickFile}
                  aria-label="Browse for backup file"
                >
                  <FolderOpen className="mr-1.5 h-4 w-4" aria-hidden="true" />
                  Browse
                </Button>
              </div>
              <p className="mt-1 text-xs leading-5 text-muted-foreground">
                Absolute path to a v2 backup file. E.g. /Users/me/backups/shop-2025-01-15.pkb2
              </p>
              {fieldError(errors.envelopePath?.message, { icon: FileWarning })}
            </div>
          ) : null}

          {step === 1 ? (
            <div>
              <label className={labelClass} htmlFor="restorePassphrase">
                Backup password *
              </label>
              <div className="relative">
                <input
                  id="restorePassphrase"
                  className={`${inputClass} pr-11`}
                  aria-label="Backup password"
                  aria-invalid={Boolean(errors.passphrase)}
                  aria-describedby="archive-password-hint"
                  autoComplete="off"
                  placeholder="At least 12 characters"
                  type={showPassphrase ? "text" : "password"}
                  {...register("passphrase")}
                />
                <button
                  className="absolute inset-y-0 right-0 flex w-11 items-center justify-center rounded-md text-muted-foreground transition-colors duration-fast hover:text-foreground focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-ring/40 motion-reduce:transition-none"
                  type="button"
                  onClick={() => setShowPassphrase((v) => !v)}
                  aria-label={showPassphrase ? "Hide backup password" : "Show backup password"}
                >
                  {showPassphrase ? <EyeOff className="h-4 w-4" /> : <Eye className="h-4 w-4" />}
                </button>
              </div>
              <p id="archive-password-hint" className="mt-1 text-xs text-muted-foreground">
                Use the password that encrypted this file. It may differ from your current shop recovery password.
              </p>
              {fieldError(errors.passphrase?.message && "Backup password must be 12–256 characters.", { icon: FileWarning })}
            </div>
          ) : null}

          {step === 2 ? (
            <div className="space-y-4">
              <div className="rounded-xl border border-destructive/30 bg-destructive/10 p-3">
                <p className="text-sm font-medium text-destructive">This will replace the starting shop data.</p>
                <p className="mt-1 text-xs leading-5 text-destructive/80">
                  Set a new owner PIN. The old PIN does not carry over. Forgot PIN uses the shop recovery
                  password saved when this backup was made. Staff history is preserved. Staff stay disabled until you
                  reactivate each account with a new PIN in Settings → Team → Users.
                </p>
              </div>
              <div className="rounded-xl border border-border bg-background/60 p-3 text-sm">
                <p className="text-xs font-medium text-muted-foreground">Backup file</p>
                <p className="mt-1 break-all font-mono text-xs text-foreground">{truncateMiddle(envelopePath.trim())}</p>
              </div>
              <div className="rounded-xl border border-border bg-background/60 p-3 text-sm text-foreground">
                Password: {passphrase.length} characters
              </div>
              <div>
                <label className={labelClass} htmlFor="newPin">
                  New owner PIN *
                </label>
                <input
                  id="newPin"
                  className={inputClass}
                  aria-label="New owner PIN"
                  aria-invalid={Boolean(errors.newPin)}
                  autoComplete="off"
                  placeholder="6 digits"
                  type="password"
                  inputMode="numeric"
                  {...register("newPin")}
                />
                {fieldError(errors.newPin?.message, { icon: FileWarning })}
              </div>
              <div>
                <label className={labelClass} htmlFor="newPinConfirm">
                  Confirm new owner PIN *
                </label>
                <input
                  id="newPinConfirm"
                  className={inputClass}
                  aria-label="Confirm new owner PIN"
                  aria-invalid={Boolean(errors.newPinConfirm)}
                  autoComplete="off"
                  placeholder="6 digits"
                  type="password"
                  inputMode="numeric"
                  {...register("newPinConfirm")}
                />
                {fieldError(errors.newPinConfirm?.message, { icon: FileWarning })}
              </div>
            </div>
          ) : null}
          </div>

          <div className="mt-6 flex gap-3">
            {step > 0 ? (
              <Button
                variant="secondary"
                size="lg"
                type="button"
                onClick={() => moveToStep(step === 2 ? 1 : 0)}
                disabled={loading}
              >
                <ArrowLeft className="mr-2 h-4 w-4" aria-hidden="true" />
                Back
              </Button>
            ) : null}
            {step === 0 ? (
              <Button
                className="flex-1"
                variant="primary"
                size="lg"
                type="button"
                onClick={goToPassphrase}
                disabled={!pathValid || loading}
              >
                Continue
              </Button>
            ) : null}
            {step === 1 ? (
              <Button
                className="flex-1"
                variant="primary"
                size="lg"
                type="button"
                onClick={goToConfirm}
                disabled={!passphraseValid || loading}
              >
                Continue
              </Button>
            ) : null}
            {step === 2 ? (
              <Button
                className="flex-1"
                variant="danger"
                size="lg"
                type="submit"
                loading={loading}
              >
                Restore and continue
              </Button>
            ) : null}
          </div>

          <Button
            className="mt-4 w-full"
            variant="ghost"
            size="md"
            type="button"
            onClick={cancelRestore}
            disabled={loading}
          >
            <X className="h-4 w-4" aria-hidden="true" />
            Cancel restore
          </Button>
        </form>
      </section>
    </main>
  );
}
