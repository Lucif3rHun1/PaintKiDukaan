import { zodResolver } from "@hookform/resolvers/zod";
import logo from "../../assets/logo-128.png";
import { AlertCircle, KeyRound, Timer } from "lucide-react";
import { useCallback, useEffect, useLayoutEffect, useRef, useState } from "react";
import { useForm, useWatch } from "react-hook-form";

import { isAppError } from "../../domain/types";
import { extractError } from "../../lib/extractError";
import type { AuthSessionResponse } from "../../lib/types";
import { type UnlockInput, unlockSchema } from "./pin";
import { takeUiLease, useSecurity } from "./state";
import { clearIdleCheckpoint, isStaffResumeAvailable } from "./idleCheckpoint";
import { getLockoutStatus, loginUser, unlock } from "./ipc";
import { Alert, Button } from "../../components/ui";
import { isUsbGateError, usbAdmissionOpen, usbGateErrorMessage, type UsbGate, type UsbGateStatus } from "./usb";
import { UsbApprovalReview, UsbGateBlocker } from "./usbGateView";

const pinClass = "h-14 w-full rounded-md border border-input bg-surface-sunken px-4 text-center text-2xl font-semibold tracking-[0.5em] text-foreground outline-none transition-[color,background-color,border-color,box-shadow] duration-fast ease-standard placeholder:text-muted-foreground focus-visible:border-ring focus-visible:ring-2 focus-visible:ring-ring/40 disabled:cursor-not-allowed disabled:opacity-50 motion-reduce:transition-none";

type Lockout = { kind: "checking" | "error" | "ready" } | { kind: "locked"; deadline: number };

function formatTimeRemaining(totalSeconds: number): string {
  const minutes = Math.floor(totalSeconds / 60);
  const seconds = totalSeconds % 60;
  if (minutes > 0) return `${minutes}m ${seconds}s remaining`;
  return `${seconds}s remaining`;
}

export function LockScreen({ usbGate }: { usbGate?: UsbGate }) {
  const [backendError, setBackendError] = useState<string | null>(null);
  const [failedAttempts, setFailedAttempts] = useState(0);
  const [lockout, setLockout] = useState<Lockout>({ kind: "checking" });
  const lockoutRef = useRef(lockout);
  const statusRead = useRef<symbol | null>(null);
  const [clock, setClock] = useState(Date.now);
  const [isWiped, setIsWiped] = useState(false);
  const setPhase = useSecurity((state) => state.setPhase);
  const loginUsers = useSecurity((state) => state.loginUsers);
  const [selectedUserId, setSelectedUserId] = useState<number | null>(null);
  const [staffAvailable, setStaffAvailable] = useState(isStaffResumeAvailable);
  const [resumeStaff, setResumeStaff] = useState(staffAvailable);
  const [staffPin, setStaffPin] = useState("");
  const [remembered, setRemembered] = useState<ReadonlySet<string>>(new Set());
  const submitting = useRef(false);
  const usbStatus = usbGate?.status;
  const liveApproval = usbStatus?.state === "approval_required" ? usbStatus : null;
  // The monitor clears the status while it re-checks the device list. Keep
  // the last review list so a benign USB event does not unmount the PIN
  // field while the owner is typing.
  const [stickyApproval, setStickyApproval] = useState<UsbGateStatus | null>(null);
  const usbChecking = usbStatus === undefined || usbStatus?.state === "checking";
  useEffect(() => {
    // A review the gate has moved past (ready, unavailable) must not come
    // back on the next re-check.
    if (liveApproval || !usbChecking) setStickyApproval(liveApproval);
  }, [liveApproval, usbChecking]);
  const approval = liveApproval ?? (usbChecking ? stickyApproval : null);

  const {
    register,
    control,
    formState: { errors, isSubmitting },
    handleSubmit,
    reset,
    resetField,
    setFocus,
  } = useForm<UnlockInput>({
    resolver: zodResolver(unlockSchema),
    mode: "onChange",
    defaultValues: { pin: "" },
  });

  const pin = useWatch({ control, name: "pin" });
  const usbAllowsPin = !usbGate || usbAdmissionOpen(usbStatus) || approval !== null;
  const pinReady = lockout.kind === "ready";
  // While the monitor re-checks the device list the review is still on
  // screen, but the decision must wait for the current list: approving a
  // snapshot the backend has already superseded is what caused the retry
  // loop.
  const canSubmit = usbAllowsPin && pinReady && unlockSchema.safeParse({ pin }).success
    && (!resumeStaff || unlockSchema.safeParse({ pin: staffPin }).success)
    && (!approval || liveApproval !== null);
  const selectedUser = loginUsers.find((user) => user.id === selectedUserId) ?? loginUsers[0] ?? null;

  const refreshLockout = useCallback(async () => {
    if (statusRead.current) return;
    const request = Symbol();
    statusRead.current = request;
    const live = takeUiLease();
    const update = (next: Lockout) => {
      lockoutRef.current = next;
      setLockout(next);
    };
    update({ kind: "checking" });
    try {
      const { locked_until, server_now } = await getLockoutStatus();
      if (statusRead.current !== request || !live()) return;
      if (locked_until !== null && locked_until > server_now) {
        const now = Date.now();
        setClock(now);
        update({ kind: "locked", deadline: now + (locked_until - server_now) });
      } else {
        update({ kind: "ready" });
      }
    } catch {
      if (statusRead.current === request && live()) update({ kind: "error" });
    } finally {
      if (statusRead.current === request) statusRead.current = null;
    }
  }, []);

  useEffect(() => {
    const onForeground = () => {
      if (document.visibilityState !== "hidden" && !submitting.current) void refreshLockout();
    };
    void refreshLockout();
    window.addEventListener("focus", onForeground);
    document.addEventListener("visibilitychange", onForeground);
    return () => {
      statusRead.current = null;
      window.removeEventListener("focus", onForeground);
      document.removeEventListener("visibilitychange", onForeground);
    };
  }, [refreshLockout]);

  const deadline = lockout.kind === "locked" ? lockout.deadline : null;
  useEffect(() => {
    if (deadline === null) return;
    // The estimated deadline only triggers a fresh read. It never enables a PIN attempt on its own.
    const interval = window.setInterval(() => {
      const now = Date.now();
      if (now >= deadline) {
        window.clearInterval(interval);
        void refreshLockout();
      } else {
        setClock(now);
      }
    }, 1000);
    return () => window.clearInterval(interval);
  }, [deadline, refreshLockout]);

  useLayoutEffect(() => {
    if (!pinReady) {
      resetField("pin");
      setStaffPin("");
    } else if (usbAllowsPin && document.activeElement === document.body) {
      setFocus("pin");
    }
  }, [lockout.kind, pinReady, resetField, setFocus, usbAllowsPin]);

  useEffect(() => {
    if (selectedUserId === null && loginUsers.length > 0) {
      setSelectedUserId(loginUsers[0].id);
    }
  }, [loginUsers, selectedUserId]);

  // Clear the typed PIN only when the approval set really changed. A gate
  // event that did not alter the pending devices must not wipe the field
  // the owner is typing into.
  const reviewKey = approval
    ? `${approval.revision}|${approval.pending.map((device) => device.attachment_id).join(",")}`
    : "";
  const lastReviewKey = useRef<string | null>(null);
  useLayoutEffect(() => {
    if (lastReviewKey.current === reviewKey) return;
    lastReviewKey.current = reviewKey;
    resetField("pin");
    setStaffPin("");
    setRemembered(new Set());
  }, [reviewKey, resetField]);

  async function onSubmit(input: UnlockInput) {
    if (!canSubmit || lockoutRef.current.kind !== "ready" || submitting.current
        || (usbGate && usbGate.current() !== usbStatus)) return;
    const live = takeUiLease();
    const staffCredential = resumeStaff ? staffPin : undefined;
    submitting.current = true;
    setBackendError(null);
    resetField("pin");
    setStaffPin("");
    try {
      let response: AuthSessionResponse;
      let proof: string | undefined;
      if (!approval && !staffAvailable && selectedUser && selectedUser.role !== "owner") {
        response = await loginUser(selectedUser.name, input.pin);
      } else {
        const reply = await unlock({
          pin: input.pin,
          ...(staffCredential === undefined ? {} : { staff_pin: staffCredential }),
          ...(approval && {
            usb_approval: {
              revision: approval.revision,
              devices: approval.pending.map(({ attachment_id, remember_scope }) => ({
                attachment_id, remember: remember_scope !== null && remembered.has(attachment_id),
              })),
            },
          }),
        });
        response = reply;
        proof = reply.resume_from_generation;
      }
      if (!live()) return;
      if (usbGate && (approval || usbGate.current() !== usbStatus)) {
        const newest = await usbGate.refresh();
        if (!live()) return;
        if (!usbAdmissionOpen(newest) || usbGate.current() !== newest) {
          setBackendError(newest?.state === "approval_required"
            ? "The USB connections changed during sign-in. Review the current connections and enter your PIN again."
            : "USB access changed during sign-in. Check the connections and enter your PIN again.");
          return;
        }
      }
      if (approval && resumeStaff && response.user?.role !== "cashier" && response.user?.role !== "stocker") {
        setBackendError("Could not verify the staff session. Quit and reopen the app.");
        return;
      }
      if (!useSecurity.getState().acceptUnlock(response, proof)) {
        const retryStaff = response.user != null && response.user.role !== "owner";
        reset();
        setStaffPin("");
        setStaffAvailable(retryStaff);
        setResumeStaff(retryStaff);
        setBackendError("The app locked during sign-in. Enter your PIN again.");
        return;
      }
      setFailedAttempts(0);
    } catch (error) {
      if (!live()) return;
      reset();
      setStaffPin("");
      if (usbGate && isUsbGateError(error)) {
        setBackendError(usbGateErrorMessage(error)
          ?? "USB access changed. Review the current status and enter your PIN again.");
        setRemembered(new Set());
        void usbGate.refresh();
        return;
      }
      if (isAppError(error) && error.code === "wiped") {
        clearIdleCheckpoint();
        setIsWiped(true);
        setBackendError(null);
        return;
      }

      if (isAppError(error) && error.code === "locked_out") {
        setFailedAttempts(0);
        void refreshLockout();
        return;
      }

      if (isAppError(error) && error.code === "wrong_pin") {
        setFailedAttempts((current) => current + 1);
      }
      setBackendError(extractError(error));
    } finally {
      submitting.current = false;
    }
  }

  function enterRecovery() {
    if (submitting.current) return;
    reset();
    setStaffPin("");
    setPhase("restore-recovery");
  }

  if (usbGate && !approval && !usbAdmissionOpen(usbStatus)) {
    return <UsbGateBlocker gate={usbGate} onRecover={isSubmitting ? undefined : enterRecovery} />;
  }

  // Wiped state — must use recovery
  if (isWiped) {
    return (
      <main className="flex min-h-dvh w-full items-center justify-center bg-surface-canvas px-4 py-8 text-foreground sm:px-6">
        <div className="w-full max-w-lg space-y-6">
          <div className="flex flex-col items-center text-center">
            <div className="mb-4 flex h-16 w-16 items-center justify-center rounded-xl bg-destructive/10">
              <img src={logo} alt="" className="h-14 w-14 rounded-xl" />
            </div>
            <p className="text-sm font-medium text-destructive">Data deleted</p>
            <h1 className="mt-2 text-2xl font-semibold tracking-tight">Recovery required</h1>
          </div>
          <div className="rounded-xl border border-destructive/30 bg-destructive/10 p-5 text-sm leading-6 text-destructive">
            <p className="font-medium">Too many failed attempts — data has been deleted.</p>
            <p className="mt-1.5 text-destructive/80">
              You must use your recovery password to restore your data and set a new PIN.
            </p>
          </div>
          <Button
            className="h-12 w-full"
            variant="primary"
            size="lg"
            type="button"
            onClick={() => setPhase("restore-recovery")}
          >
            Use recovery password
          </Button>
        </div>
      </main>
    );
  }

  return (
    <main className="flex min-h-dvh w-full items-center justify-center bg-surface-canvas px-4 py-8 text-foreground sm:px-6">
      <div className="w-full max-w-md rounded-xl border border-border bg-surface-raised p-5 shadow-raised sm:p-6">
        <form className="space-y-5" onSubmit={handleSubmit(onSubmit)}>
          <div className="flex items-center gap-3">
            <img src={logo} alt="PaintKiDukaan" className="h-12 w-12 rounded-lg" />
            <div>
              <h1 className="text-lg font-semibold text-foreground">PaintKiDukaan</h1>
              <p className="text-sm text-muted-foreground">Secure shop access</p>
            </div>
          </div>

          {/* Welcome */}
          {approval ? (
            <UsbApprovalReview status={approval} remembered={remembered} disabled={isSubmitting || !pinReady}
              onRemember={(id, checked) => setRemembered((previous) => {
                const next = new Set(previous);
                if (checked) next.add(id);
                else next.delete(id);
                return next;
              })} />
          ) : <div>
            {resumeStaff ? (
              <>
                <h2 className="text-2xl font-semibold tracking-tight text-foreground">Resume staff session</h2>
                <p className="mt-1.5 text-sm text-muted-foreground">Enter the shop PIN and your staff PIN.</p>
              </>
            ) : selectedUser && !staffAvailable ? (
              <>
                <h2 className="text-2xl font-semibold tracking-tight text-foreground">
                  Welcome back, {selectedUser.name}
                </h2>
                <div className="mt-2 inline-flex items-center rounded-full bg-primary/10 px-3 py-1 text-xs font-medium text-primary ring-1 ring-primary/20">
                  {selectedUser.role}
                </div>
              </>
            ) : (
              <>
                <h2 className="text-2xl font-semibold tracking-tight text-foreground">Enter your PIN</h2>
                <p className="mt-1.5 text-sm text-muted-foreground">Enter your PIN to continue</p>
              </>
            )}
          </div>}

          {/* Error */}
          {backendError ? (
            <Alert variant="destructive">
              <div className="flex gap-3">
                <AlertCircle className="mt-0.5 h-5 w-5 shrink-0" aria-hidden="true" />
                <span className="leading-snug">{backendError}</span>
              </div>
            </Alert>
          ) : null}

          {/* Lockout */}
          {lockout.kind === "checking" ? (
            <p role="status" className="text-sm text-muted-foreground">Checking PIN lockout…</p>
          ) : lockout.kind === "error" ? (
            <Alert variant="destructive" title="Could not check PIN lockout">
              PIN entry stays paused until the app verifies the lockout status.
              <div className="mt-2">
                <Button type="button" variant="secondary" onClick={() => void refreshLockout()}>Retry PIN status</Button>
              </div>
            </Alert>
          ) : deadline !== null ? (
            <div className="flex items-start gap-3 rounded-xl border border-warning/30 bg-warning/10 p-4">
              <Timer className="mt-0.5 h-5 w-5 shrink-0 text-warning" aria-hidden="true" />
              <div>
                <p role="alert" className="text-sm font-semibold text-warning">Too many wrong attempts</p>
                <p className="mt-0.5 text-sm text-warning/80">{formatTimeRemaining(Math.max(0, Math.ceil((deadline - clock) / 1000)))}</p>
              </div>
            </div>
          ) : null}

          {!approval && !staffAvailable && loginUsers.length > 1 ? (
            <fieldset>
              <legend className="mb-2 text-sm font-medium text-foreground">Account</legend>
              <div className="grid gap-2 sm:grid-cols-2">
                {loginUsers.map((user) => (
                  <label key={user.id} className="relative cursor-pointer">
                    <input
                      type="radio"
                      name="login-user"
                      value={user.id}
                      aria-label={`${user.name} — ${user.role}`}
                      checked={selectedUser?.id === user.id}
                      onChange={() => setSelectedUserId(user.id)}
                      className="peer sr-only"
                    />
                    <span className="flex min-h-12 items-center justify-between gap-3 rounded-md border border-input bg-surface-sunken px-3 text-sm text-foreground transition-[color,background-color,border-color,box-shadow] duration-fast ease-standard hover:bg-muted/60 peer-checked:border-primary peer-checked:bg-primary/10 peer-focus-visible:ring-2 peer-focus-visible:ring-ring/40 motion-reduce:transition-none">
                      <span className="min-w-0 truncate font-medium">{user.name}</span>
                      <span className="shrink-0 text-xs capitalize text-muted-foreground">{user.role}</span>
                    </span>
                  </label>
                ))}
              </div>
            </fieldset>
          ) : null}

          {/* PIN input */}
          <div>
            <label className="mb-2 block text-sm font-medium text-foreground" htmlFor="pin">
              {approval ? "Owner PIN" : resumeStaff ? "Shop PIN" : selectedUser && !staffAvailable ? `${selectedUser.name} PIN` : "Owner PIN"}
            </label>
            <div className="relative">
              <input
                id="pin"
                className={pinClass}
                 aria-label={approval ? "Owner PIN" : resumeStaff ? "Shop PIN" : "Six digit PIN"}
                 aria-invalid={Boolean(errors.pin)}
                 autoFocus
                 autoComplete="off"
                inputMode="numeric"
                maxLength={6}
                placeholder="••••••"
                type="password"
                disabled={!pinReady || isSubmitting}
                {...register("pin")}
              />
              <KeyRound className="pointer-events-none absolute left-5 top-1/2 h-5 w-5 -translate-y-1/2 text-muted-foreground/60" aria-hidden="true" />
            </div>
            {errors.pin?.message ? (
              <p className="mt-2 flex items-center gap-1.5 text-sm text-destructive" role="alert">
                <AlertCircle className="h-4 w-4" aria-hidden="true" />
                {errors.pin.message}
              </p>
            ) : null}
          </div>

          {resumeStaff && (
            <div>
              <label className="mb-2 block text-sm font-medium text-foreground" htmlFor="staff-pin">Staff PIN</label>
              <input
                id="staff-pin"
                className={pinClass}
                type="password"
                inputMode="numeric"
                autoComplete="off"
                maxLength={6}
                placeholder="••••••"
                disabled={!pinReady || isSubmitting}
                value={staffPin}
                onChange={(event) => setStaffPin(event.target.value)}
              />
            </div>
          )}

          {/* Attempt counter */}
          <div className="min-h-12 text-sm text-muted-foreground">
            {failedAttempts > 0 && pinReady ? (
              <p role="alert" className="rounded-lg bg-muted/50 px-4 py-3">
                Failed attempts: <span className="font-semibold text-foreground">{failedAttempts}</span>/5
                {failedAttempts >= 3 && (
                  <span className="ml-2 text-warning">— more failures will lock you out</span>
                )}
              </p>
            ) : (
              <p className="px-1 text-muted-foreground/80">Your PIN stays in memory only. Never stored in plain text.</p>
            )}
          </div>

          {/* Submit */}
          <Button
            className="h-12 w-full"
            variant="primary"
            size="lg"
            type="submit"
            loading={isSubmitting}
            disabled={!canSubmit}
          >
            {deadline !== null ? "Please wait..." : approval
              ? approval.pending.length === 0 ? "Acknowledge and unlock" : "Approve for PaintKiDukaan"
              : "Unlock"}
          </Button>

          {staffAvailable && (
            <Button type="button" variant="outline" className="w-full" disabled={isSubmitting} onClick={() => {
              reset();
              setStaffPin("");
              setBackendError(null);
              setResumeStaff(!resumeStaff);
            }}>
              {resumeStaff ? "Unlock as owner instead" : "Resume staff session instead"}
            </Button>
          )}

          <Button
            className="w-full"
            variant="ghost"
            size="md"
            type="button"
            disabled={isSubmitting}
            onClick={enterRecovery}
          >
            Forgot PIN? Use recovery password
          </Button>
        </form>
      </div>
    </main>
  );
}
