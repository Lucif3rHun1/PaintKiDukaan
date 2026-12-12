import { Alert } from "./Alert";
import { Button } from "./Button";
import type { UpdaterController } from "@/shell/hooks/useUpdater";

interface UpdateBannerProps {
  readonly updater: UpdaterController;
  readonly settings?: boolean;
  readonly hideOffer?: boolean;
}

export function UpdateBanner({ updater, settings = false, hideOffer = false }: UpdateBannerProps) {
  const { pending, operation, failure } = updater;
  if (settings && (operation || failure)) return null;

  if (operation) {
    const { progress, cancelRequested } = operation;
    const title = progress.phase === "downloading" ? "Downloading update"
      : progress.phase === "verifying" ? "Verifying update signature" : "Installing update";
    const percent = progress.phase === "downloading" && progress.totalBytes && progress.totalBytes > 0
      ? Math.min(100, Math.floor(100 * progress.receivedBytes / progress.totalBytes)) : undefined;
    return (
      <Alert variant="info" role="region" aria-label="Update progress">
        <div className="flex flex-wrap items-center justify-between gap-3">
          <div className="min-w-0 flex-1">
            <p role="status" className="font-medium text-foreground">{title}</p>
            {progress.phase === "downloading" ? (
              <div className="mt-1 flex flex-wrap items-center gap-x-2 gap-y-1">
                <progress aria-label="Update download" max={100} value={percent} className="h-2 w-36 max-w-full accent-primary" />
                <span className="tabular-nums">
                  {percent === undefined ? `${(progress.receivedBytes / 1048576).toFixed(1)} MiB received` : `${percent}%`}
                </span>
              </div>
            ) : progress.phase === "installing" ? <p>Do not close PaintKiDukaan.</p> : null}
          </div>
          {progress.phase !== "installing" ? (
            <Button type="button" size="sm" variant="secondary" autoFocus loading={cancelRequested} onClick={() => void updater.cancel()}>
              {cancelRequested ? "Cancelling…" : "Cancel update"}
            </Button>
          ) : null}
        </div>
      </Alert>
    );
  }

  if (failure) {
    return (
      <Alert variant="destructive" title="Update could not be completed">
        <p className="break-words">{failure.reason}</p>
        <div className="mt-2 flex flex-wrap gap-2">
          <Button type="button" size="sm" onClick={updater.retry}>Retry</Button>
          {failure.attempt.mode === "installOnExit" ? (
            <Button type="button" size="sm" variant="secondary" onClick={updater.quitWithoutUpdating}>Quit without updating</Button>
          ) : null}
          <Button type="button" size="sm" variant="ghost" onClick={updater.later}>Later</Button>
        </div>
      </Alert>
    );
  }

  if (pending.kind !== "updateAvailable" || hideOffer || (!settings && updater.dismissed)) return null;
  return (
    <Alert variant="info" role="region" aria-label="Update available">
      <div className="flex flex-wrap items-center justify-between gap-3">
        <div className="min-w-0 flex-1 basis-56">
          <p className="font-medium text-foreground">Version {pending.version} available</p>
          <p role="status">
            {updater.armed ? "Scheduled for the next time you quit. Nothing has downloaded yet."
              : "Update and restart now, or install when you quit."}
          </p>
          {settings && pending.notes ? (
            <p className="mt-2 max-h-40 overflow-auto whitespace-pre-wrap break-words">{pending.notes}</p>
          ) : null}
        </div>
        <div className="flex flex-wrap gap-2">
          <Button type="button" size="sm" onClick={updater.updateNow}>Update now</Button>
          <Button type="button" size="sm" variant="secondary" disabled={updater.armed} onClick={updater.arm}>Update on exit</Button>
          <Button type="button" size="sm" variant="ghost" onClick={updater.later}>Later</Button>
        </div>
      </div>
    </Alert>
  );
}
