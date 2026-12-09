import { useLayoutEffect, useRef, useState } from "react";
import {
  acknowledgeIdleCheckpoint, readIdleCheckpoint, registerCheckpoint,
  type CheckpointFields, type CheckpointKind, type RawMoney,
} from "./idleCheckpoint";
import { takeUiLease } from "./state";

export function useIdleCheckpoint<K extends CheckpointKind>(kind: K, key: string) {
  const [resume] = useState(() => readIdleCheckpoint(kind, key));
  return resume;
}

export function useCommitIdleCheckpoint<K extends CheckpointKind>(
  kind: K,
  key: string,
  hydrated: ReturnType<typeof useIdleCheckpoint<K>>,
  capture: () => CheckpointFields<K> | null,
) {
  useLayoutEffect(() => {
    const unregister = registerCheckpoint(kind, key, capture);
    acknowledgeIdleCheckpoint(hydrated);
    return unregister;
  });
}

export function useIdleWrite(interrupted = false) {
  const active = useRef(false);
  function begin() {
    if (interrupted || active.current) return null;
    active.current = true;
    const live = takeUiLease();
    return {
      live,
      finish: () => { active.current = false; },
    };
  }
  return { blocked: interrupted, active, begin };
}

export function useRawMoney<K extends string>(initial?: RawMoney<K>) {
  const current = useRef<RawMoney<K>>(initial ?? {});
  const [text, setText] = useState(current.current);
  function rekey(move: (key: K) => K | null) {
    const next: RawMoney<K> = {};
    for (const key of Object.keys(current.current) as K[]) {
      const target = move(key);
      if (target !== null) next[target] = current.current[key];
    }
    current.current = next;
    setText(next);
  }
  function clear(match: (key: K) => boolean = () => true) {
    rekey((key) => match(key) ? null : key);
  }
  return {
    current,
    pending: Object.keys(text).length !== 0,
    clear,
    rekey,
    slot: (key: K) => ({
      value: text[key],
      onChange: (value: string | undefined) => {
        if (value === undefined) {
          if (current.current[key] !== undefined) clear((k) => k === key);
        } else {
          const next = { ...current.current, [key]: value };
          current.current = next;
          setText(next);
        }
      },
    }),
  };
}
