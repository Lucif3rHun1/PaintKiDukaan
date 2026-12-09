import { useLayoutEffect, useRef, type RefObject } from "react";
import {
  acknowledgeIdleCheckpoint, registerCheckpoint,
  type CheckpointFields, type IdleEditorDialog, type IdleEditorKind,
} from "./idleCheckpoint";
import { useIdleCheckpoint, useIdleWrite } from "./useIdleCheckpoint";

export type IdleEditorSlot<K extends IdleEditorKind> = {
  fields?: CheckpointFields<K>;
  attach: (capture: () => CheckpointFields<K> | null) => () => void;
};

export function bindIdleEditor<K extends IdleEditorKind>(
  kind: K,
  fields: CheckpointFields<NoInfer<K>> | undefined,
  slot: RefObject<(() => IdleEditorDialog | null) | null>,
): IdleEditorSlot<K> {
  return {
    fields,
    attach(capture) {
      const read = () => {
        const fields = capture();
        return fields ? { kind, fields } as IdleEditorDialog : null;
      };
      slot.current = read;
      return () => { if (slot.current === read) slot.current = null; };
    },
  };
}

export function useIdleEditor<K extends IdleEditorKind>(
  kind: K, key: string, nested?: IdleEditorSlot<K>, onDirty?: () => void,
) {
  const resume = useIdleCheckpoint(kind, nested ? "" : key);
  const memory = nested ? nested.fields : resume?.fields;
  const dirty = useRef(memory != null);
  const write = useIdleWrite(memory?.interruptedWrite);
  useLayoutEffect(() => { if (memory) onDirty?.(); }, [memory, onDirty]);
  return {
    memory, dirty, write,
    markDirty() {
      dirty.current = true;
      onDirty?.();
    },
    commit(capture: () => CheckpointFields<K> | null) {
      if (nested) return nested.attach(capture);
      const unregister = registerCheckpoint(kind, key, capture);
      acknowledgeIdleCheckpoint(resume);
      return unregister;
    },
  };
}
