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
const progressOrder = { downloading: 0, verifying: 1, installing: 2 };

export function useUpdater(enabled: boolean) {
  const session = useSecurity((s) => s.session);
  const [state, setState] = useState(initial);
  const [currentVersion, setCurrentVersion] = useState("Loading…");
  const value = useRef(initial);
  const scope = useRef({ enabled: false, session });
  const checking = useRef<Promise<void> | null>(null);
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

  const check = useCallback((): Promise<void> => {
    if (checking.current) return checking.current;
    const live = currentLease();
    if (!live() || active.current || transfer.current) return Promise.resolve();
    patch({ pending: { kind: "checking" } });
    const task = (async () => {
      let result: UpdatePromptKind;
      try {
        result = await cmdUpdateCheck();
      } catch (error) {
        result = { kind: "checkFailed", reason: extractError(error) };
      }
      if (live()) patch({ pending: result, armed: false, dismissed: false, failure: null });
    })().finally(() => { checking.current = null; });
    checking.current = task;
    return task;
  }, [currentLease, patch]);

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
