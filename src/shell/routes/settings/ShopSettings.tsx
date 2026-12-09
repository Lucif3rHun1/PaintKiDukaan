import { useEffect, useMemo, useRef, useState } from "react";
import { toast } from "../../../lib/feedback/toast";
import { Alert, Button, Card, Field, LoadError, Skeleton } from "../../../components/ui";
import { useGlobalShortcuts } from "../../../lib/shortcuts/useGlobalShortcuts";
import { useDirtyForm } from "../../../pos/hooks/useDirtyForm";
import { ipc } from "../../lib/ipc";
import { loadString } from "./components/SettingsFields";
import { extractError } from "../../../lib/extractError";
import { routes } from "../../../lib/routes";
import { InterruptedWriteNotice } from "../../../lib/security/appLock";
import { takeUiLease } from "../../../lib/security/state";
import { useCommitIdleCheckpoint, useIdleCheckpoint, useIdleWrite } from "../../../lib/security/useIdleCheckpoint";

const GSTIN_PATTERN = /^[0-9]{2}[A-Z]{5}[0-9]{4}[A-Z][1-9A-Z]Z[0-9A-Z]$/;
const SHOP_INFO_ROUTE = routes.settings("shop/shop-info");

interface ShopInfo {
  name: string;
  phone: string;
  gstin: string;
  address: string;
}

/** The form mounts only after a successful load, so a failed read can never save blanks over the shop's details. */
export function ShopInfoSettings() {
  const [info, setInfo] = useState<ShopInfo | null>(null);
  const [loadError, setLoadError] = useState<{ error: unknown } | null>(null);
  const [attempt, setAttempt] = useState(0);

  useEffect(() => {
    const live = takeUiLease();
    let cancelled = false;
    Promise.all([
      loadString(ipc.getSetting, "shop_name"),
      loadString(ipc.getSetting, "phone"),
      loadString(ipc.getSetting, "gstin"),
      loadString(ipc.getSetting, "address"),
    ])
      .then(([name, phone, gstin, address]) => {
        if (!cancelled && live()) setInfo({ name: name ?? "", phone: phone ?? "", gstin: gstin ?? "", address: address ?? "" });
      })
      .catch((error: unknown) => { if (!cancelled && live()) setLoadError({ error }); });
    return () => { cancelled = true; };
  }, [attempt]);

  if (loadError) {
    return (
      <LoadError
        error={loadError.error}
        title="Couldn't load shop info"
        onRetry={() => {
          setLoadError(null);
          setAttempt((n) => n + 1);
        }}
      />
    );
  }
  if (!info) return <Skeleton variant="card" className="h-60" />;
  return <ShopInfoForm initial={info} />;
}

function ShopInfoForm({ initial }: { initial: ShopInfo }) {
  const scope = useRef<HTMLDivElement>(null);
  const resume = useIdleCheckpoint("shop", SHOP_INFO_ROUTE);
  const memory = resume?.fields;
  const write = useIdleWrite(memory?.interruptedWrite);
  const [shopName, setShopName] = useState(memory?.name ?? initial.name);
  const [phone, setPhone] = useState(memory?.phone ?? initial.phone);
  const [gstin, setGstin] = useState(memory?.gstin ?? initial.gstin);
  const [address, setAddress] = useState(memory?.address ?? initial.address);
  const [baseline, setBaseline] = useState(initial);
  const [saving, setSaving] = useState(false);
  const [gstinError, setGstinError] = useState<string | null>(null);
  const { markDirty, resetDirty } = useDirtyForm();

  const isDirty = useMemo(
    () => shopName !== baseline.name || phone !== baseline.phone || gstin !== baseline.gstin || address !== baseline.address,
    [shopName, phone, gstin, address, baseline],
  );
  useCommitIdleCheckpoint("shop", SHOP_INFO_ROUTE, resume, () => {
    const interruptedWrite = write.active.current || write.blocked;
    return isDirty || interruptedWrite ? { name: shopName, phone, gstin, address, interruptedWrite } : null;
  });

  useEffect(() => {
    if (isDirty || write.blocked) markDirty();
    else resetDirty();
  }, [isDirty, write.blocked, markDirty, resetDirty]);

  useEffect(() => () => resetDirty(), [resetDirty]);

  async function save() {
    if (saving || write.blocked) return;
    const cleanGstin = gstin.trim().toUpperCase();
    if (cleanGstin && !GSTIN_PATTERN.test(cleanGstin)) {
      setGstinError("Enter a valid 15-character GSTIN or leave it blank.");
      return;
    }
    const attempt = write.begin();
    if (!attempt) return;
    const live = () => attempt.live() && scope.current !== null;
    setGstinError(null);
    setSaving(true);
    try {
      await ipc.setSetting("shop_name", shopName);
      if (!live()) return;
      await ipc.setSetting("phone", phone);
      if (!live()) return;
      await ipc.setSetting("gstin", cleanGstin);
      if (!live()) return;
      await ipc.setSetting("address", address);
      if (!live()) return;
      setGstin(cleanGstin);
      setBaseline({ name: shopName, phone, gstin: cleanGstin, address });
      toast.success("Shop info saved");
    } catch (e) {
      if (live()) toast.error("Failed to save", extractError(e));
    } finally {
      attempt.finish();
      if (live()) setSaving(false);
    }
  }

  useGlobalShortcuts({ onSave: () => void save() });

  return (
    <div ref={scope} className="space-y-3">
      {!shopName.trim() ? <Alert variant="warning" title="Shop identity is incomplete">Enter the shop name, then save before issuing customer documents.</Alert> : null}
      {write.blocked && <InterruptedWriteNotice />}
      <Card depth="flat">
        <Card.Body className="grid gap-4 text-sm">
          <Field label="Shop name" htmlFor="shop-name" required>
            <input id="shop-name" aria-label="Shop name" value={shopName} onChange={(e) => setShopName(e.target.value)} className="input" />
          </Field>
          <Field label="Phone" htmlFor="shop-phone">
            <input id="shop-phone" aria-label="Phone" value={phone} onChange={(e) => setPhone(e.target.value)} className="input" />
          </Field>
          <Field
            label="GSTIN"
            htmlFor="shop-gstin"
            error={gstinError ?? undefined}
            hint={baseline.gstin ? "Recorded. Clear the field to remove it." : "Not set. Optional; a valid 15-character GSTIN when entered."}
          >
            <input
              id="shop-gstin"
              aria-label="GSTIN"
              value={gstin}
              onChange={(e) => {
                setGstin(e.target.value);
                if (gstinError) setGstinError(null);
              }}
              className="input uppercase"
              aria-invalid={gstinError ? true : undefined}
            />
          </Field>
          <Field label="Address" htmlFor="shop-address">
            <textarea id="shop-address" aria-label="Address" value={address} onChange={(e) => setAddress(e.target.value)} rows={3} className="input" />
          </Field>
          <div className="flex justify-end">
            <Button onClick={save} loading={saving} disabled={write.blocked} shortcut="Ctrl+S">Save</Button>
          </div>
        </Card.Body>
      </Card>
    </div>
  );
}
