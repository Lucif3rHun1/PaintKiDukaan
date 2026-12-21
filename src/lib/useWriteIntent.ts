import { useLayoutEffect, useRef, useState } from "react";
import { takeUiLease } from "./security/state";
import { useIdleWrite } from "./security/useIdleCheckpoint";
import type { WriteIntent } from "./types";

export type { WriteIntent };

export function definitiveRejection(error: unknown) {
  return typeof error === "object" && error !== null && "code" in error && (
    error.code === "validation" || error.code === "conflict" || error.code === "not_found"
    || error.code === "forbidden" || error.code === "unauthorized" || error.code === "wrong_pin"
    || error.code === "invalid_pin_format" || error.code === "wrong_recovery_passphrase"
  );
}

/** One unresolved submission per form, never a cache shared by identical payments. */
export function useWriteIntent(initial?: WriteIntent) {
  const pending = useRef(initial);
  const mounted = useRef(false);
  useLayoutEffect(() => {
    mounted.current = true;
    return () => { mounted.current = false; };
  }, []);

  async function run<A, T>(
    fields: A,
    send: (fields: A, requestId: string) => Promise<T>,
    persist?: () => Promise<void>,
  ): Promise<T> {
    // Only business fields belong here. Attach credentials inside send, never in a draft.
    const input = JSON.stringify(fields);
    if (pending.current?.input !== input) pending.current = { request_id: crypto.randomUUID(), input };
    const { request_id } = pending.current;
    const live = takeUiLease();
    if (persist) await persist();
    if (!live() || !mounted.current) throw new Error("Submission stopped because the form closed.");
    try {
      const result = await send(fields, request_id);
      pending.current = undefined;
      return result;
    } catch (error) {
      // An untyped bridge error, timeout or internal failure may follow a commit.
      if (definitiveRejection(error)) {
        pending.current = undefined;
        if (persist && live() && mounted.current) await persist();
      }
      throw error;
    }
  }

  return { pending, run };
}

/** Guard the whole dialog action synchronously, including any follow-up work. */
export function useDialogWrite() {
  const write = useIdleWrite();
  const [busy, setBusy] = useState(false);
  async function submit(run: (live: () => boolean) => Promise<void>, reject: (error: unknown) => void) {
    const operation = write.begin();
    if (!operation) return;
    setBusy(true);
    try {
      await run(operation.live);
    } catch (error) {
      if (operation.live()) reject(error);
    } finally {
      operation.finish();
      if (operation.live()) setBusy(false);
    }
  }
  return { busy, submit };
}
