import { getVersion } from "@tauri-apps/api/app";
import { useCallback, useEffect, useRef, useState } from "react";

import type { UpdatePromptKind } from "@/domain/types";
import { extractError } from "@/lib/extractError";
import { toast } from "@/lib/feedback/toast";
import { cmdUpdateApply, cmdUpdateCheck } from "@/shell/lib/ipc";

export interface UpdaterController {
  readonly pending: UpdatePromptKind;
  readonly currentVersion: string;
  readonly check: () => Promise<UpdatePromptKind>;
  readonly apply: () => Promise<void>;
}

export function useUpdater(enabled = true): UpdaterController {
  const [pending, setPending] = useState<UpdatePromptKind>({ kind: "upToDate" });
  const [currentVersion, setCurrentVersion] = useState("Loading…");
  const didAutoCheck = useRef(false);

  const check = useCallback(async (): Promise<UpdatePromptKind> => {
    try {
      const result = await cmdUpdateCheck();
      // Rust already keeps a known updateAvailable across failed/stale checks.
      setPending(result);
      return result;
    } catch (error) {
      const failed: UpdatePromptKind = { kind: "checkFailed", reason: extractError(error) };
      // IPC itself failed: don't drop a known mandatory update.
      setPending((previous) => (previous.kind === "updateAvailable" ? previous : failed));
      toast.error(`Update check failed: ${failed.reason}`);
      return failed;
    }
  }, []);

  const apply = useCallback(async (): Promise<void> => {
    try {
      // Only returns on failure: success exits into the installer (Windows) or relaunches (macOS).
      await cmdUpdateApply();
    } catch (error) {
      toast.error(`Update could not be applied: ${extractError(error)}`);
    }
  }, []);

  useEffect(() => {
    void getVersion()
      .then(setCurrentVersion)
      .catch((error: unknown) => {
        setCurrentVersion("Unavailable");
        toast.error(`Current version unavailable: ${extractError(error)}`);
      });
  }, []);

  useEffect(() => {
    if (!enabled || didAutoCheck.current) return;
    didAutoCheck.current = true;
    void check();
  }, [check, enabled]);

  return { pending, currentVersion, check, apply };
}
