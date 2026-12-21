import { useLayoutEffect, useRef, useState } from "react";
import { ConfirmDialog } from "../shell/components/ConfirmDialog";
import { toast } from "./feedback/toast";
import { invoke } from "./ipc";
import { takeUiLease } from "./security/state";
import { definitiveRejection, type WriteIntent } from "./useWriteIntent";

const LABELS = {
  record_customer_payment: "customer payment",
  record_vendor_payment: "vendor payment",
  cmd_adjust_stock: "stock adjustment",
  cmd_edit_sale: "FBill edit",
  cmd_convert_held_to_final: "held bill conversion",
  cmd_convert_quotation: "quotation conversion",
  cmd_convert_to_fbill: "FBill copy",
  cmd_delete_held_bill: "held bill deletion",
  cmd_complete_inward: "inward costing",
  cmd_update_inward_header: "inward edit",
  cmd_void_inward: "inward cancellation",
  cmd_reverse_vendor_payment: "payment reversal",
  cmd_admin_reopen_day: "day reopening",
};
type Command = keyof typeof LABELS;
type Claim = { request_id: string; status: "new" | "unconfirmed" | "committed" };

function writeIntent(command: Command, target_id: number, request_id?: string) {
  return invoke<Claim>("cmd_write_intent", request_id
    ? { action: "ack", command, target_id, request_id }
    : { action: "claim", command, target_id });
}

// Only the UUID survives closing the form. Never infer that two identical payments are one.
export function useClaimedWrite(refresh: () => Promise<unknown>, scope?: unknown) {
  const last = useRef<(WriteIntent & { live: () => boolean }) | null>(null);
  const generation = useRef(0);
  const answer = useRef<((yes: boolean) => void) | null>(null);
  const [review, setReview] = useState<{ committed: boolean; label: string } | null>(null);
  useLayoutEffect(() => {
    setReview(null);
    return () => {
      generation.current++;
      last.current = null;
      answer.current?.(false);
      answer.current = null;
    };
  }, [scope]);

  function respond(yes: boolean) {
    answer.current?.(yes);
    answer.current = null;
    setReview(null);
  }

  async function run<A, T>(
    command: Command,
    targetId: number,
    fields: A,
    send: (fields: A, requestId: string) => Promise<T>,
  ): Promise<{ value: T } | null> {
    const lease = takeUiLease();
    const started = generation.current;
    const live = () => lease() && started === generation.current;
    const input = JSON.stringify([command, targetId, fields]);
    if (!live()) return null;
    const retry = last.current?.input === input && last.current.live() ? last.current : null;
    const claim = retry ? { request_id: retry.request_id, status: "unconfirmed" } : await writeIntent(command, targetId);
    if (!live()) return null;
    if (!claim?.request_id || !["new", "unconfirmed", "committed"].includes(claim.status)) {
      throw new Error("Couldn’t check the previous request. Nothing was submitted.");
    }
    const { request_id, status } = claim;
    const committed = status === "committed";
    if (!retry && status !== "new") {
      const accepted = await new Promise<boolean>((resolve) => {
        answer.current = resolve;
        setReview({ committed, label: `${LABELS[command]} for #${targetId}` });
      });
      if (!accepted || !live()) return null;
      if (committed) {
        last.current = null;
        await writeIntent(command, targetId, request_id);
        if (live()) await refresh();
        return null;
      }
    }

    last.current = { request_id, input, live };
    let value: T;
    try {
      value = await send(fields, request_id);
    } catch (error) {
      if (live() && definitiveRejection(error)) last.current = null;
      throw error;
    }
    if (!live()) return null;
    last.current = null;
    try {
      await writeIntent(command, targetId, request_id);
    } catch {
      if (live()) toast.warning("Saved. You may need to acknowledge this entry next time.");
    }
    return live() ? { value } : null;
  }

  const dialog = review && (
    <ConfirmDialog
      open
      title={review.committed ? "Previous entry already recorded" : "Check the previous entry"}
      body={review.committed
        ? `The previous ${review.label} was recorded. Check the record before acknowledging it. Submit separately for a new entry.`
        : `The previous ${review.label} wasn’t confirmed. Check the records and the values on this form. Retry uses those values with the original request ID.`}
      confirmLabel={review.committed ? "Acknowledge" : "Retry"}
      onConfirm={() => respond(true)}
      onCancel={() => respond(false)}
    />
  );
  return { run, dialog };
}
