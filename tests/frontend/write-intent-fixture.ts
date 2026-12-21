/** Happy path only. Recovery tests keep their own backend state across remounts. */
export function freshWriteIntent(...commands: string[]) {
  return ({ action, command, target_id, request_id }: {
    action: string; command: string; target_id: number; request_id?: string;
  }) => {
    if (!commands.includes(command) || !Number.isSafeInteger(target_id)) {
      throw new Error(`Unexpected write intent: ${command} for ${target_id}`);
    }
    if (action === "claim" && request_id === undefined) return { request_id: crypto.randomUUID(), status: "new" };
    if (action === "ack" && request_id) return { request_id, status: "committed" };
    throw new Error(`Unexpected write intent action: ${action}`);
  };
}

export function mockWriteIntents(...commands: string[]) {
  const intent = freshWriteIntent(...commands);
  globalThis.__tauriInvokeMock.mockImplementation(async (cmd, args) => {
    if (cmd === "cmd_write_intent") return intent(args);
    return undefined;
  });
}
