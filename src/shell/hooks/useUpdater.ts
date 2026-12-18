import { getVersion } from "@tauri-apps/api/app";
import { useCallback, useEffect, useLayoutEffect, useRef, useState } from "react";

import type { UpdateAttempt, UpdateProgress, UpdatePromptKind } from "@/domain/types";
import { extractError } from "@/lib/extractError";
import { takeUiLease, useSecurity } from "@/lib/security/state";
import { cmdUpdateApply, cmdUpdateCancel, cmdUpdateCheck } from "@/shell/lib/ipc";

type Pending = UpdatePromptKind | { kind: "checking" };
type Operation = { progress: UpdateProgress; cancelRequested: boolean };
type Failure = { attempt: UpdateAttempt; reason: string };
type Active = { operationId: string; live: () => boolean; begin: () => void; done: Promise<void> };

interface UpdateState {
  readonly pending: Pending;
  readonly armed: boolean;
  readonly dismissed: boolean;
  readonly operation: Operation | null;
  readonly failure: Failure | null;
}

export interface UpdaterController extends UpdateState {
  readonly currentVersion: string;
  readonly check: () => Promise<void>;
  readonly updateNow: () => void;
  readonly arm: () => void;
  readonly later: () => void;
  readonly cancel: () => Promise<void>;
  readonly retry: () => void;
  readonly quitWithoutUpdating: () => void;
}

const initial: UpdateState = {
  pending: { kind: "checking" }, armed: false, dismissed: false, operation: null, failure: null,
};
export const UPDATE_CHECK_INTERVAL_MS = 60 * 60 * 1000;
const progressOrder = { downloading: 0, verifying: 1, installing: 2 };

export function useUpdater(enabled: boolean) {
  const session = useSecurity((s) => s.session);
  const [state, setState] = useState(initial);
  const [currentVersion, setCurrentVersion] = useState("Loading…");
  const value = useRef(initial);
  const scope = useRef({ enabled: false, session });
  const checking = useRef<Promise<void> | null>(null);
  const refreshing = useRef(false);
  const active = useRef<Active | null>(null);
  const transfer = useRef<Active | null>(null);
  const [draining, setDraining] = useState(false);

  const patch = useCallback((update: Partial<UpdateState>) => {
    value.current = { ...value.current, ...update };
    setState(value.current);
  }, []);

  const currentLease = useCallback(() => {
    const captured = scope.current;
    const live = takeUiLease();
    return () => scope.current === captured && captured.enabled && useSecurity.getState().isUnlocked() && live();
  }, []);

  const runCheck = useCallback((mode: "manual" | "auto"): Promise<void> => {
    if (checking.current) {
      // A manual check must not be swallowed by a quiet refresh that may keep the old offer.
      return mode === "manual" && refreshing.current
        ? checking.current.then(() => runCheck("manual"))
        : checking.current;
    }
    const live = currentLease();
    if (!live() || active.current || transfer.current) return Promise.resolve();
    const { pending, dismissed, armed, failure } = value.current;
    if (mode === "auto" && failure) return Promise.resolve();
    // A plain check drops the backend's cached offer first, so an offer that is not safely
    // dismissed (shown, armed, or being applied) is never rechecked in the background.
    const heldId = mode === "auto" && pending.kind === "updateAvailable" ? pending.offerId : null;
    if (mode === "auto" && pending.kind === "updateAvailable" && (!dismissed || armed)) return Promise.resolve();
    if (mode === "manual") patch({ pending: { kind: "checking" } });
    refreshing.current = heldId !== null;
    const task = (async () => {
      let result: UpdatePromptKind;
      try {
        result = await cmdUpdateCheck(heldId ?? undefined);
      } catch (error) {
        result = { kind: "checkFailed", reason: extractError(error) };
      }
      if (!live() || active.current || transfer.current) return;
      if (heldId === null) {
        patch({ pending: result, armed: false, dismissed: false, failure: null });
        return;
      }
      const now = value.current;
      const unchanged = now.pending.kind === "updateAvailable" && now.pending.offerId === heldId
        && now.dismissed && !now.armed && !now.failure;
      // Same offer, non-offer, or failure: the backend kept the old offer usable. Only a newer
      // offer replaces it, and never after the user acted on the old one meanwhile.
      if (unchanged && result.kind === "updateAvailable" && result.offerId !== heldId) {
        patch({ pending: result, armed: false, dismissed: false, failure: null });
      }
    })().finally(() => { checking.current = null; refreshing.current = false; });
    checking.current = task;
    return task;
  }, [currentLease, patch]);

  const check = useCallback(() => runCheck("manual"), [runCheck]);

  useEffect(() => {
    if (!enabled) return;
    const timer = setInterval(() => { void runCheck("auto"); }, UPDATE_CHECK_INTERVAL_MS);
    return () => clearInterval(timer);
  }, [enabled, session, runCheck]);

  useLayoutEffect(() => {
    if (scope.current.enabled === enabled && scope.current.session === session) return;
    const next = { enabled, session };
    scope.current = next;
    const token = active.current;
    const dispatched = transfer.current;
    const operation = value.current.operation;
    active.current = null;
    token?.begin();
    patch(initial);
    setDraining(Boolean(dispatched));
    if (token && token === dispatched && operation && operation.progress.phase !== "installing") {
      void cmdUpdateCancel(operation.progress.operationId).catch(() => {});
    }
    if (!enabled) return;
    const start = () => { if (scope.current === next) void check(); };
    if (dispatched) void dispatched.done.then(start);
    else if (checking.current) void checking.current.then(start);
    else start();
  }, [check, enabled, patch, session]);

  useEffect(() => {
    const token = active.current;
    if (token && state.operation?.progress.operationId === token.operationId) token.begin();
  }, [state.operation]);

  useEffect(() => {
    let mounted = true;
    void getVersion().then(
      (version) => { if (mounted) setCurrentVersion(version); },
      () => { if (mounted) setCurrentVersion("Unavailable"); },
    );
    return () => { mounted = false; };
  }, []);

  const getOffer = useCallback(() => {
    const { pending } = value.current;
    const live = currentLease();
    return live() && pending.kind === "updateAvailable" ? pending : null;
  }, [currentLease]);

  const getArmedOffer = useCallback(() => value.current.armed ? getOffer() : null, [getOffer]);
  const isProtectingWorkspace = useCallback(() => Boolean(active.current || transfer.current), []);
  const getFailure = useCallback(() => value.current.failure, []);

  const arm = useCallback(() => {
    if (getOffer() && !active.current) patch({ armed: true, dismissed: false, failure: null });
  }, [getOffer, patch]);

  const later = useCallback(() => {
    if (getOffer() && !active.current) patch({ armed: false, dismissed: true, failure: null });
  }, [getOffer, patch]);

  const start = useCallback(async (attempt: UpdateAttempt) => {
    const live = currentLease();
    if (!live() || getOffer()?.offerId !== attempt.offerId || isProtectingWorkspace()) return "stale";
    const operationId = crypto.randomUUID();
    let begin!: () => void;
    let settle!: () => void;
    const protectedWorkspace = new Promise<void>((resolve) => { begin = resolve; });
    const done = new Promise<void>((resolve) => { settle = resolve; });
    const token = { operationId, live, begin, done };
    active.current = token;
    patch({
      operation: { progress: { operationId, phase: "downloading", receivedBytes: 0, totalBytes: null }, cancelRequested: false },
      armed: false,
      failure: null,
    });
    const current = () => active.current === token && live();
    try {
      // Passive effects run after the shell and its scanner listeners are unmounted.
      await protectedWorkspace;
      if (!current()) return "stale";
      transfer.current = token;
      await cmdUpdateApply(attempt, operationId, (progress) => {
        const operation = value.current.operation;
        if (!current() || progress.operationId !== operationId || !operation
            || progressOrder[progress.phase] < progressOrder[operation.progress.phase]) return;
        patch({ operation: { ...operation, progress } });
      });
      return current() ? "cancelled" : "stale";
    } catch (error) {
      if (!current()) return "stale";
      patch({ failure: { attempt, reason: extractError(error) } });
      return "failed";
    } finally {
      if (transfer.current === token) {
        transfer.current = null;
        setDraining(false);
      }
      if (active.current === token) {
        active.current = null;
        patch({ operation: null });
      }
      settle();
    }
  }, [currentLease, getOffer, isProtectingWorkspace, patch]);

  const cancel = useCallback(async () => {
    const operation = value.current.operation;
    const token = active.current;
    if (!operation || !token || !token.live() || operation.cancelRequested || operation.progress.phase === "installing") return;
    if (transfer.current !== token) {
      active.current = null;
      token.begin();
      patch({ operation: null });
      return;
    }
    patch({ operation: { ...operation, cancelRequested: true } });
    try {
      await cmdUpdateCancel(token.operationId);
    } catch (error) {
      const current = value.current.operation;
      if (active.current !== token || !token.live() || !current || current.progress.phase === "installing") return;
      patch({ operation: { ...current, cancelRequested: false } });
      throw error;
    }
  }, [patch]);

  const interruptForMaintenance = useCallback(() => {
    if (value.current.operation?.progress.phase === "installing") return false;
    const token = active.current;
    active.current = null;
    transfer.current = null;
    setDraining(false);
    token?.begin();
    patch({ operation: null, failure: null });
    return true;
  }, [patch]);

  return {
    ...state, currentVersion, check, arm, later, cancel, start, getOffer, getArmedOffer, getFailure, draining,
    isProtectingWorkspace,
    interruptForMaintenance,
  };
}
