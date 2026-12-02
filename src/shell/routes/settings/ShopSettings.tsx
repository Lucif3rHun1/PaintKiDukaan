import { useEffect, useMemo, useState } from "react";
import { toast } from "../../../lib/feedback/toast";
import { Alert, Button, Card, Field, LoadError, Skeleton } from "../../../components/ui";
import { useGlobalShortcuts } from "../../../lib/shortcuts/useGlobalShortcuts";
import { useDirtyForm } from "../../../pos/hooks/useDirtyForm";
import { ipc } from "../../lib/ipc";
import { loadString } from "./components/SettingsFields";
import { extractError } from "../../../lib/extractError";

const GSTIN_PATTERN = /^[0-9]{2}[A-Z]{5}[0-9]{4}[A-Z][1-9A-Z]Z[0-9A-Z]$/;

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
    Promise.all([
      loadString(ipc.getSetting, "shop_name"),
      loadString(ipc.getSetting, "phone"),
      loadString(ipc.getSetting, "gstin"),
      loadString(ipc.getSetting, "address"),
    ])
      .then(([name, phone, gstin, address]) =>
        setInfo({ name: name ?? "", phone: phone ?? "", gstin: gstin ?? "", address: address ?? "" }),
      )
      .catch((error: unknown) => setLoadError({ error }));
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
  const [shopName, setShopName] = useState(initial.name);
  const [phone, setPhone] = useState(initial.phone);
  const [gstin, setGstin] = useState(initial.gstin);
  const [address, setAddress] = useState(initial.address);
  const [baseline, setBaseline] = useState(initial);
  const [saving, setSaving] = useState(false);
  const [gstinError, setGstinError] = useState<string | null>(null);
  const { markDirty, resetDirty } = useDirtyForm();

  const isDirty = useMemo(
    () => shopName !== baseline.name || phone !== baseline.phone || gstin !== baseline.gstin || address !== baseline.address,
    [shopName, phone, gstin, address, baseline],
  );

  useEffect(() => {
    if (isDirty) markDirty();
    else resetDirty();
  }, [isDirty, markDirty, resetDirty]);

  useEffect(() => () => resetDirty(), [resetDirty]);

  async function save() {
    if (saving) return;
    const cleanGstin = gstin.trim().toUpperCase();
    if (cleanGstin && !GSTIN_PATTERN.test(cleanGstin)) {
      setGstinError("Enter a valid 15-character GSTIN or leave it blank.");
      return;
    }
    setGstinError(null);
    setSaving(true);
    try {
      await ipc.setSetting("shop_name", shopName);
      await ipc.setSetting("phone", phone);
      await ipc.setSetting("gstin", cleanGstin);
      await ipc.setSetting("address", address);
      setGstin(cleanGstin);
      setBaseline({ name: shopName, phone, gstin: cleanGstin, address });
      toast.success("Shop info saved");
    } catch (e) {
      toast.error("Failed to save", extractError(e));
    } finally {
      setSaving(false);
    }
  }

  useGlobalShortcuts({ onSave: () => void save() });

  return (
    <div className="space-y-3">
      {!shopName.trim() ? <Alert variant="warning" title="Shop identity is incomplete">Enter the shop name, then save before issuing customer documents.</Alert> : null}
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
            <Button onClick={save} loading={saving} shortcut="Ctrl+S">Save</Button>
          </div>
        </Card.Body>
      </Card>
    </div>
  );
}
