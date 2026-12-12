import { CheckCircle2, RefreshCw } from "lucide-react";

import { Alert, Button, Card, EmptyState, Section, UpdateBanner } from "@/components/ui";
import type { UpdaterController } from "@/shell/hooks/useUpdater";

export function Updates({ updater }: { readonly updater: UpdaterController }) {
  const { pending, currentVersion } = updater;
  return (
    <Section
      title="Application updates"
      description="PaintKiDukaan checks for updates after unlock. You choose when to install."
      actions={
        <Button
          type="button" variant="secondary" icon={RefreshCw}
          loading={pending.kind === "checking"}
          disabled={Boolean(updater.operation) || updater.failure?.attempt.mode === "installOnExit"}
          onClick={() => void updater.check()}
        >
          {pending.kind === "checkFailed" ? "Retry check" : "Check now"}
        </Button>
      }
    >
      <Card>
        <Card.Header>
          <p className="font-medium text-foreground">Installed version</p>
          <p className="text-sm text-muted-foreground">{currentVersion}</p>
        </Card.Header>
        <Card.Body>
          {pending.kind === "checking" ? <p role="status" className="text-sm text-muted-foreground">Checking for updates…</p> : null}
          {pending.kind === "unavailable" ? (
            <Alert title="Updates unavailable">This build does not have an updater public key configured.</Alert>
          ) : null}
          {pending.kind === "upToDate" ? (
            <EmptyState icon={CheckCircle2} title="You’re up to date" description="No newer version was found." className="py-6" />
          ) : null}
          {pending.kind === "checkFailed" ? (
            <Alert variant="destructive" title="Update check failed">{pending.reason}</Alert>
          ) : null}
          <UpdateBanner updater={updater} settings />
        </Card.Body>
      </Card>
    </Section>
  );
}
