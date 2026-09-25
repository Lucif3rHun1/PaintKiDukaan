import { useState, type ReactNode } from "react";
import { useQuery, useQueryClient } from "@tanstack/react-query";
import { zodResolver } from "@hookform/resolvers/zod";
import { useForm, type UseFormRegisterReturn } from "react-hook-form";
import { AlertCircle, Eye, EyeOff, Shield } from "lucide-react";

import { Card, Section, Button, Badge, Select, Alert, Field, LoadError } from "../../../components/ui";
import { SkeletonRow } from "../../../components/ui/SkeletonRow";
import { getPdeStatus, changeDecoyPin, changeDuressPin } from "../../../lib/security/ipc";
import { changePin, setRecoveryPassphrase } from "../../../lib/security/pin";
import type { SecurityPolicy } from "../../../domain/types";
import { ipc } from "../../lib/ipc";
import { toast } from "../../../lib/feedback/toast";
import { INLINE_ERROR_META } from "../../../lib/query/meta";
import { PdeSetupWizard } from "../../../lib/security/pdeSetup";
import {
  changeDecoyPinSchema,
  type ChangeDecoyPinInput,
  changeDuressPinSchema,
  type ChangeDuressPinInput,
  changePinSchema,
  type ChangePinInput,
  changeRecoveryPassphraseSchema,
  type ChangeRecoveryPassphraseInput,
} from "../../../lib/security/pin";
import { BackupPanel } from "../../backup/BackupPanel";
import { ThemeSettings } from "./ThemeSettings";
import { RoleGuard } from "../../../lib/security/roleGuard";
import { extractError } from "../../../lib/extractError";

export function BackupSettings() {
  return (
    <RoleGuard minRole="owner">
      <Card>
        <Section title="Backup" description="Create protected backups and manage restore points.">
          <BackupPanel />
        </Section>
      </Card>
    </RoleGuard>
  );
}

export function SecuritySettings() {
  return (
    <RoleGuard minRole="owner">
      <div className="space-y-6">
        <PdeSettingsCard />
        <SecurityPolicyCard />
      </div>
    </RoleGuard>
  );
}

/** A labelled secret input; the label stays visible, the error lands in its description. */
function SecretField({ label, error, visible = false, numeric = true, field }: {
  label: string;
  error?: string;
  visible?: boolean;
  numeric?: boolean;
  field: UseFormRegisterReturn;
}) {
  return (
    <Field label={label} error={error}>
      <input
        className="input"
        autoComplete="off"
        inputMode={numeric ? "numeric" : undefined}
        maxLength={numeric ? 6 : undefined}
        type={visible ? "text" : "password"}
        {...field}
      />
    </Field>
  );
}

function SecretForm({ title, error, onSubmit, onCancel, submitting, submitLabel, action, children }: {
  title: string;
  error: string | null;
  onSubmit: () => void;
  onCancel: () => void;
  submitting: boolean;
  submitLabel: string;
  action?: ReactNode;
  children: ReactNode;
}) {
  return (
    <form onSubmit={onSubmit} className="space-y-3 rounded-lg border border-border bg-surface-sunken p-3">
      <div className="flex items-center justify-between gap-2">
        <p className="text-sm font-medium text-foreground">{title}</p>
        {action}
      </div>
      {error && (
        <p className="flex items-center gap-1.5 text-sm text-destructive" role="alert">
          <AlertCircle className="h-4 w-4" />{error}
        </p>
      )}
      <div className="space-y-2">{children}</div>
      <div className="flex gap-2">
        <Button variant="ghost" size="sm" type="button" onClick={onCancel}>Cancel</Button>
        <Button size="sm" type="submit" loading={submitting}>{submitLabel}</Button>
      </div>
    </form>
  );
}

function ShowPinsToggle({ shown, onToggle }: { shown: boolean; onToggle: () => void }) {
  return (
    <Button type="button" variant="ghost" size="sm" onClick={onToggle} icon={shown ? EyeOff : Eye}>
      {shown ? "Hide PINs" : "Show PINs"}
    </Button>
  );
}

function PdeSettingsCard() {
  const pde = useQuery({ queryKey: ["settings", "pde"], queryFn: () => getPdeStatus(), gcTime: 0, meta: INLINE_ERROR_META });
  // The Safety Settings card's query: its save writes the new policy here, so the duress warning follows it.
  const policyQ = useQuery({ queryKey: ["settings", "securityPolicy"], queryFn: ipc.getSecurityPolicy, gcTime: 0, meta: INLINE_ERROR_META });
  const [showWizard, setShowWizard] = useState(false);
  const [showDecoyChange, setShowDecoyChange] = useState(false);
  const [showDuressChange, setShowDuressChange] = useState(false);
  const reload = () => void pde.refetch();

  const loadError = pde.error ?? policyQ.error;
  if (loadError) {
    return (
      <LoadError
        error={loadError}
        title="Couldn't load decoy and duress PIN status"
        onRetry={() => {
          void pde.refetch();
          void policyQ.refetch();
        }}
      />
    );
  }

  if (!pde.data || !policyQ.data) {
    return (
      <Card>
        <Section title="Plausible Deniability" description="Decoy and duress PIN setup.">
          <SkeletonRow count={3} />
        </Section>
      </Card>
    );
  }

  if (showWizard) {
    return (
      <Card>
        <Section title="Set up Plausible Deniability" description="Create decoy and duress PINs.">
          <PdeSetupWizard
            onComplete={() => {
              setShowWizard(false);
              reload();
            }}
            onCancel={() => setShowWizard(false)}
          />
        </Section>
      </Card>
    );
  }

  const pdeStatus = pde.data;
  const policy = policyQ.data;

  return (
    <Card>
      <Section
        title="Plausible Deniability"
        description="Decoy and duress PIN setup for emergencies."
        action={
          pdeStatus.enabled ? (
            <Badge variant="success">Enabled</Badge>
          ) : (
            <Badge variant="muted">Disabled</Badge>
          )
        }
      >
        {!pdeStatus.enabled ? (
          <div className="space-y-3">
            <p className="text-sm text-muted-foreground">
              PDE creates a separate protected shop data store with fake data. Use the decoy PIN to show
              fake data to an intruder, or the duress PIN to silently delete real data.
            </p>
            <Button onClick={() => setShowWizard(true)}>
              <Shield className="mr-2 h-4 w-4" />
              Set up PDE
            </Button>
          </div>
        ) : (
          <div className="space-y-4">
            {pdeStatus.has_duress && !policy.wipe_on_duress && (
              <Alert variant="warning" title="Duress PIN without self-destruct">
                The emergency PIN currently shows the same fake shop as your decoy PIN.
                Enable "Delete data on duress" in Safety Settings for the emergency PIN to actually protect your data.
              </Alert>
            )}

            {/* ponytail: fake shop preview — PdeStatus doesn't include fake_shop_name yet. Add when backend returns it. */}

            <div className="rounded-lg border border-border bg-surface-sunken p-3 space-y-2">
              <div className="flex items-center justify-between text-sm">
                <span className="text-muted-foreground">Decoy PIN</span>
                <div className="flex items-center gap-2">
                  <Badge variant={pdeStatus.has_decoy ? "success" : "muted"}>
                    {pdeStatus.has_decoy ? "Set" : "Not set"}
                  </Badge>
                  <Button variant="ghost" size="sm" onClick={() => setShowDecoyChange(true)}>
                    Change
                  </Button>
                </div>
              </div>
              <div className="flex items-center justify-between text-sm">
                <span className="text-muted-foreground">Duress PIN</span>
                <div className="flex items-center gap-2">
                  <Badge variant={pdeStatus.has_duress ? "success" : "muted"}>
                    {pdeStatus.has_duress ? "Set" : "Not set"}
                  </Badge>
                  <Button variant="ghost" size="sm" onClick={() => setShowDuressChange(true)}>
                    Change
                  </Button>
                </div>
              </div>
            </div>

            {showDecoyChange && (
              <ChangeDecoyPinForm
                onDone={() => { setShowDecoyChange(false); reload(); }}
                onCancel={() => setShowDecoyChange(false)}
              />
            )}
            {showDuressChange && (
              <ChangeDuressPinForm
                onDone={() => { setShowDuressChange(false); reload(); }}
                onCancel={() => setShowDuressChange(false)}
              />
            )}
          </div>
        )}
      </Section>
    </Card>
  );
}

function ChangeDecoyPinForm({ onDone, onCancel }: { onDone: () => void; onCancel: () => void }) {
  const [error, setError] = useState<string | null>(null);
  const [showPins, setShowPins] = useState(false);

  const {
    register,
    formState: { errors, isSubmitting },
    handleSubmit,
  } = useForm<ChangeDecoyPinInput>({
    resolver: zodResolver(changeDecoyPinSchema),
    mode: "onChange",
    defaultValues: { currentRealPin: "", newDecoyPin: "", newDecoyPinConfirm: "" },
  });

  async function onSubmit(input: ChangeDecoyPinInput) {
    setError(null);
    try {
      await changeDecoyPin({
        current_real_pin: input.currentRealPin,
        new_decoy_pin: input.newDecoyPin,
      });
      onDone();
    } catch (err) {
      setError(extractError(err));
    }
  }

  return (
    <SecretForm
      title="Change decoy PIN"
      error={error}
      onSubmit={handleSubmit(onSubmit)}
      onCancel={onCancel}
      submitting={isSubmitting}
      submitLabel="Save"
      action={<ShowPinsToggle shown={showPins} onToggle={() => setShowPins((v) => !v)} />}
    >
      <SecretField label="Current real PIN" visible={showPins} error={errors.currentRealPin?.message} field={register("currentRealPin")} />
      <SecretField label="New decoy PIN" visible={showPins} error={errors.newDecoyPin?.message} field={register("newDecoyPin")} />
      <SecretField label="Confirm new decoy PIN" visible={showPins} error={errors.newDecoyPinConfirm?.message} field={register("newDecoyPinConfirm")} />
    </SecretForm>
  );
}

function ChangeDuressPinForm({ onDone, onCancel }: { onDone: () => void; onCancel: () => void }) {
  const [error, setError] = useState<string | null>(null);
  const [showPins, setShowPins] = useState(false);

  const {
    register,
    formState: { errors, isSubmitting },
    handleSubmit,
  } = useForm<ChangeDuressPinInput>({
    resolver: zodResolver(changeDuressPinSchema),
    mode: "onChange",
    defaultValues: { currentRealPin: "", newDuressPin: "", newDuressPinConfirm: "" },
  });

  async function onSubmit(input: ChangeDuressPinInput) {
    setError(null);
    try {
      await changeDuressPin({
        current_real_pin: input.currentRealPin,
        new_duress_pin: input.newDuressPin,
      });
      onDone();
    } catch (err) {
      setError(extractError(err));
    }
  }

  return (
    <SecretForm
      title="Change duress PIN"
      error={error}
      onSubmit={handleSubmit(onSubmit)}
      onCancel={onCancel}
      submitting={isSubmitting}
      submitLabel="Save"
      action={<ShowPinsToggle shown={showPins} onToggle={() => setShowPins((v) => !v)} />}
    >
      <SecretField label="Current real PIN" visible={showPins} error={errors.currentRealPin?.message} field={register("currentRealPin")} />
      <SecretField label="New duress PIN" visible={showPins} error={errors.newDuressPin?.message} field={register("newDuressPin")} />
      <SecretField label="Confirm new duress PIN" visible={showPins} error={errors.newDuressPinConfirm?.message} field={register("newDuressPinConfirm")} />
    </SecretForm>
  );
}

/** The form mounts only once the saved policy loaded, so a failed read can never save a made-up policy. */
function SecurityPolicyCard() {
  // gcTime 0: a remount reads the saved policy again instead of a cached copy.
  const saved = useQuery({ queryKey: ["settings", "securityPolicy"], queryFn: ipc.getSecurityPolicy, gcTime: 0, meta: INLINE_ERROR_META });

  if (saved.error) {
    return <LoadError error={saved.error} title="Couldn't load safety settings" onRetry={() => void saved.refetch()} />;
  }

  return (
    <Card>
      {saved.data ? (
        <SecurityPolicyForm initial={saved.data} />
      ) : (
        <Section title="Safety Settings" description="Emergency response and duress behavior.">
          <SkeletonRow count={3} />
        </Section>
      )}
    </Card>
  );
}

function SecurityPolicyForm({ initial }: { initial: SecurityPolicy }) {
  const [policy, setPolicy] = useState(initial);
  const [saving, setSaving] = useState(false);
  const queryClient = useQueryClient();

  async function handleSave() {
    setSaving(true);
    try {
      await ipc.updateSecurityPolicy(policy);
      queryClient.setQueryData(["settings", "securityPolicy"], policy);
      toast.success("Safety settings saved");
    } catch (e) {
      toast.error("Failed to save safety settings", extractError(e));
    } finally {
      setSaving(false);
    }
  }

  return (
    <Section
      title="Safety Settings"
      description="Emergency response and duress behavior."
      action={
        <Button onClick={handleSave} loading={saving} size="sm">
          Save
        </Button>
      }
    >
      <div className="space-y-4">
        <label className="flex items-center justify-between gap-3 rounded-lg border border-border bg-surface-sunken p-3">
          <div>
            <span className="text-sm font-medium text-foreground">Delete data on duress</span>
            <p className="text-xs text-muted-foreground">Silently delete real data when duress PIN is used.</p>
          </div>
          <input
            type="checkbox"
            className="h-5 w-5 rounded border-border bg-card text-primary focus:ring-primary"
            checked={policy.wipe_on_duress}
            onChange={(e) =>
              setPolicy((p) => ({ ...p, wipe_on_duress: e.target.checked }))
            }
          />
        </label>

        <div className="space-y-1.5">
          <label className="text-sm font-medium text-foreground" htmlFor="wipeTimeout">
            Delete timeout (minutes)
          </label>
          <input
            id="wipeTimeout"
            type="range"
            min={1}
            max={30}
            value={policy.wipe_timeout_minutes}
            onChange={(e) =>
              setPolicy((p) => ({
                ...p,
                wipe_timeout_minutes: Number(e.target.value),
              }))
            }
            className="w-full accent-accent"
          />
          <div className="flex justify-between text-xs text-muted-foreground">
            <span>1 min</span>
            <span className="font-medium text-foreground">{policy.wipe_timeout_minutes} min</span>
            <span>30 min</span>
          </div>
        </div>

        <div className="space-y-1.5">
          <label className="text-sm font-medium text-foreground" htmlFor="hostileResponse">
            Emergency response
          </label>
          <Select
            id="hostileResponse"
            value={policy.hostile_response}
            onChange={(e) =>
              setPolicy((p) => ({
                ...p,
                hostile_response: e.target.value as "warn" | "lock" | "wipe",
              }))
            }
            options={[
              { value: "warn", label: "Warn — show alert to user" },
              { value: "lock", label: "Lock — auto-lock the app immediately" },
              { value: "wipe", label: "Delete — erase real data" },
            ]}
            size="md"
          />
          <p className="text-xs text-muted-foreground">
            What to do when suspicious activity is detected (e.g., USB debugging, screen recording).
          </p>
        </div>
      </div>
    </Section>
  );
}

function ChangeOwnerPinForm({ onDone, onCancel }: { onDone: () => void; onCancel: () => void }) {
  const [error, setError] = useState<string | null>(null);

  const {
    register,
    formState: { errors, isSubmitting },
    handleSubmit,
    reset,
  } = useForm<ChangePinInput>({
    resolver: zodResolver(changePinSchema),
    mode: "onChange",
    defaultValues: { oldPin: "", newPin: "", newPinConfirm: "" },
  });

  async function onSubmit(input: ChangePinInput) {
    setError(null);
    try {
      await changePin({
        oldPin: input.oldPin,
        newPin: input.newPin,
      });
      reset();
      onDone();
    } catch (err) {
      setError(extractError(err));
    }
  }

  return (
    <SecretForm title="Change owner PIN" error={error} onSubmit={handleSubmit(onSubmit)} onCancel={onCancel} submitting={isSubmitting} submitLabel="Change PIN">
      <SecretField label="Current PIN" error={errors.oldPin?.message} field={register("oldPin")} />
      <SecretField label="New PIN" error={errors.newPin?.message} field={register("newPin")} />
      <SecretField label="Confirm new PIN" error={errors.newPinConfirm?.message} field={register("newPinConfirm")} />
    </SecretForm>
  );
}

function SetRecoveryPassphraseForm({ onDone, onCancel }: { onDone: () => void; onCancel: () => void }) {
  const [error, setError] = useState<string | null>(null);

  const {
    register,
    formState: { errors, isSubmitting },
    handleSubmit,
    reset,
  } = useForm<ChangeRecoveryPassphraseInput>({
    resolver: zodResolver(changeRecoveryPassphraseSchema),
    mode: "onChange",
    defaultValues: { currentPin: "", newPassphrase: "", newPassphraseConfirm: "" },
  });

  async function onSubmit(input: ChangeRecoveryPassphraseInput) {
    setError(null);
    try {
      await setRecoveryPassphrase({
        currentPin: input.currentPin,
        newPassphrase: input.newPassphrase,
      });
      reset();
      onDone();
    } catch (err) {
      setError(extractError(err));
    }
  }

  return (
    <SecretForm title="Set recovery password" error={error} onSubmit={handleSubmit(onSubmit)} onCancel={onCancel} submitting={isSubmitting} submitLabel="Set Password">
      <SecretField label="Current PIN (for verification)" error={errors.currentPin?.message} field={register("currentPin")} />
      <SecretField label="New recovery password" numeric={false} error={errors.newPassphrase?.message} field={register("newPassphrase")} />
      <SecretField label="Confirm recovery password" numeric={false} error={errors.newPassphraseConfirm?.message} field={register("newPassphraseConfirm")} />
    </SecretForm>
  );
}

function OwnerSecuritySettings() {
  const [showChangePin, setShowChangePin] = useState(false);
  const [showRecoveryPassphrase, setShowRecoveryPassphrase] = useState(false);

  return (
    <RoleGuard minRole="owner">
      <Card>
        <Section title="Owner Security" description="Change PIN and manage recovery password. Owner access only.">
          <div className="space-y-4">
            <div className="rounded-lg border border-border bg-surface-sunken p-4">
              <div className="flex items-center justify-between mb-3">
                <div>
                  <p className="font-medium text-foreground">Change Owner PIN</p>
                  <p className="text-xs text-muted-foreground">Update the primary 6-digit PIN used to unlock the app.</p>
                </div>
                <Button variant="ghost" size="sm" onClick={() => setShowChangePin(!showChangePin)}>
                  {showChangePin ? "Hide" : "Change"}
                </Button>
              </div>
              {showChangePin && (
                <ChangeOwnerPinForm
                  onDone={() => setShowChangePin(false)}
                  onCancel={() => setShowChangePin(false)}
                />
              )}
            </div>

            <div className="rounded-lg border border-border bg-surface-sunken p-4">
              <div className="flex items-center justify-between mb-3">
                <div>
                  <p className="font-medium text-foreground">Recovery Password</p>
                  <p className="text-xs text-muted-foreground">Set a strong password for emergency data recovery.</p>
                </div>
                <Button variant="ghost" size="sm" onClick={() => setShowRecoveryPassphrase(!showRecoveryPassphrase)}>
                  {showRecoveryPassphrase ? "Hide" : "Set"}
                </Button>
              </div>
              {showRecoveryPassphrase && (
                <SetRecoveryPassphraseForm
                  onDone={() => setShowRecoveryPassphrase(false)}
                  onCancel={() => setShowRecoveryPassphrase(false)}
                />
              )}
            </div>
          </div>
        </Section>
      </Card>
    </RoleGuard>
  );
}

/* Re-export components so they can be imported from Settings.tsx */
export { ThemeSettings, OwnerSecuritySettings };
