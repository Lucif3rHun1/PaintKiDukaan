import { useCallback, useEffect, useState } from "react";
import { useQuery } from "@tanstack/react-query";
import { Barcode, Loader2, Plus, Printer, ScanLine } from "lucide-react";
import {
  Alert,
  Badge,
  Button,
  Card,
  DataTable,
  EmptyState,
  Field,
  InlineDialog,
  LoadError,
  Radio,
  Section,
  Select,
  Skeleton,
  SkeletonRow,
  type LegacyColumnDef,
} from "../../../components/ui";
import { emit } from "@tauri-apps/api/event";
import { ipc } from "../../lib/ipc";
import { extractError } from "../../../lib/extractError";
import { useShortcut } from "../../../lib/shortcuts";
import { toast } from "../../../lib/feedback/toast";
import { ConfirmDialog } from "../../components/ConfirmDialog";
import { UsbTrustPanel } from "./UsbTrustPanel";
import { loadNumber, loadString, saveSetting } from "./components/SettingsFields";
import type {
  DiscoveredPrinter,
  NewPrinterInput,
  PrinterConnectionType,
  PrinterRecord,
  ReceiptPaperSize,
} from "./printing-types";

const RECEIPT_PAPER_OPTIONS: { value: ReceiptPaperSize; label: string }[] = [
  { value: "a4", label: "A4 (default)" },
  { value: "a5", label: "A5" },
  { value: "thermal-58mm", label: "Thermal 58mm" },
  { value: "thermal-80mm", label: "Thermal 80mm" },
];

const CONNECTION_OPTIONS: { value: PrinterConnectionType; label: string }[] = [
  { value: "usb", label: "USB" },
  { value: "bluetooth", label: "Bluetooth" },
  { value: "network", label: "Network" },
  { value: "serial", label: "Serial" },
  { value: "system", label: "System (driver)" },
];

type ModalState =
  | { mode: "add"; prefill?: DiscoveredPrinter }
  | { mode: "edit"; printer: PrinterRecord }
  | null;

export function PrintersSettings() {
  const [printers, setPrinters] = useState<PrinterRecord[] | null>(null);
  const [discovered, setDiscovered] = useState<DiscoveredPrinter[] | null>(null);
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState<string | null>(null);
  const [loadError, setLoadError] = useState<unknown>(null);
  const [modal, setModal] = useState<ModalState>(null);
  const [confirmDelete, setConfirmDelete] = useState<PrinterRecord | null>(null);
  const defaultPrinter = printers?.find((printer) => printer.is_default) ?? null;

  const reload = useCallback(async () => {
    setLoadError(null);
    try {
      setPrinters(await ipc.listPrinters());
    } catch (e) {
      setLoadError(e);
    }
  }, []);

  useEffect(() => {
    void reload();
  }, [reload]);

  useShortcut({ key: "F6", scope: "page", description: "Add printer", onMatch: () => setModal({ mode: "add" }) });

  /** Runs one printer action; failures stay on screen next to the table. */
  async function act(run: () => Promise<unknown>) {
    setBusy(true);
    setError(null);
    try {
      await run();
      await reload();
      return true;
    } catch (e) {
      setError(extractError(e));
      return false;
    } finally {
      setBusy(false);
    }
  }

  async function save(input: NewPrinterInput, editingId?: number) {
    const ok = await act(() => (editingId !== undefined ? ipc.updatePrinter(editingId, input) : ipc.createPrinter(input)));
    if (ok) {
      setModal(null);
      toast.success(editingId !== undefined ? "Printer saved" : "Printer added");
    }
  }

  async function remove() {
    const printer = confirmDelete;
    setConfirmDelete(null);
    if (printer && (await act(() => ipc.deletePrinter(printer.id)))) toast.success(`${printer.name} deleted`);
  }

  async function discover() {
    setBusy(true);
    setError(null);
    try {
      setDiscovered(await ipc.discoverSystemPrinters());
    } catch (e) {
      setError(extractError(e));
    } finally {
      setBusy(false);
    }
  }

  const columns: LegacyColumnDef<PrinterRecord>[] = [
    { header: "Name", id: "name", cell: (p) => <span className="font-medium">{p.name}</span> },
    { header: "Use", id: "use", width: "90px", cell: (p) => (p.use_case === "label" ? "Label" : "Receipt") },
    {
      header: "Paper",
      id: "paper",
      width: "130px",
      cell: (p) => (p.use_case === "label" ? "Per item" : RECEIPT_PAPER_OPTIONS.find((o) => o.value === (p.paper_size ?? "a4"))?.label),
    },
    { header: "Connection", id: "connection", width: "140px", cell: (p) => CONNECTION_OPTIONS.find((o) => o.value === p.connection_type)?.label ?? p.connection_type },
    { header: "Default", id: "default", width: "90px", cell: (p) => (p.is_default ? <Badge variant="success">Default</Badge> : null) },
    {
      header: "Actions",
      id: "actions",
      align: "right",
      width: "240px",
      cell: (p) => (
        <div className="flex justify-end gap-1">
          <Button size="sm" variant="secondary" onClick={() => setModal({ mode: "edit", printer: p })} disabled={busy}>
            Edit
          </Button>
          {!p.is_default ? (
            <Button size="sm" variant="ghost" onClick={() => void act(() => ipc.setDefaultPrinter(p.id))} disabled={busy}>
              Set default
            </Button>
          ) : null}
          <Button size="sm" variant="ghost" className="text-destructive hover:bg-destructive/10" onClick={() => setConfirmDelete(p)} disabled={busy} aria-label={`Delete ${p.name}`}>
            Delete
          </Button>
        </div>
      ),
    },
  ];

  return (
    <div className="space-y-4">
      <div className="flex flex-wrap justify-end gap-2">
        <Button variant="secondary" icon={ScanLine} onClick={discover} disabled={busy}>
          Discover
        </Button>
        <Button icon={Plus} onClick={() => setModal({ mode: "add" })} shortcut="F6">
          Add printer
        </Button>
      </div>

      {error ? <Alert variant="destructive" title="Printer action failed">{error}</Alert> : null}
      {printers !== null && !loadError && !defaultPrinter ? (
        <Alert variant="warning" title="No default printer">Add a printer or mark an existing printer as default before printing receipts or labels.</Alert>
      ) : null}

      {loadError ? (
        <LoadError error={loadError} title="Couldn't load printers" onRetry={() => void reload()} />
      ) : printers === null ? (
        <SkeletonRow count={3} />
      ) : (
        <DataTable
          data={printers}
          columns={columns}
          keyExtractor={(p) => p.id}
          caption="Saved printers"
          emptyState={<EmptyState icon={<Printer className="h-8 w-8" />} title="No printers yet" description="Discover devices on this machine or add one manually." />}
        />
      )}
      <p className="text-xs text-muted-foreground">Each printer serves one use (receipt or label). Label stock size is set per item on the barcode label page.</p>

      {discovered ? (
        <Section
          title="Discovered printers"
          description={
            discovered.length > 0
              ? "Pick one to add it as a receipt or label printer."
              : "No devices found. Plug the printer in (USB / power on / share the network printer) and try again."
          }
        >
          {discovered.length > 0 ? (
            <div className="grid gap-2 md:grid-cols-2">
              {discovered.map((d) => (
                <Card key={`${d.name}-${d.port_name ?? ""}`} depth="flat">
                  <Card.Body className="flex items-center justify-between gap-2">
                    <div className="min-w-0">
                      <div className="truncate font-medium">{d.name}</div>
                      <div className="truncate text-xs text-muted-foreground">
                        {d.driver_name ?? "—"} · {d.port_name ?? "—"} · {d.connection_type}
                      </div>
                    </div>
                    <Button
                      size="sm"
                      onClick={() => {
                        setModal({ mode: "add", prefill: d });
                        setDiscovered(null);
                      }}
                    >
                      Add
                    </Button>
                  </Card.Body>
                </Card>
              ))}
            </div>
          ) : null}
          <div className="flex justify-end pt-2">
            <Button size="sm" variant="ghost" onClick={() => setDiscovered(null)}>
              Dismiss
            </Button>
          </div>
        </Section>
      ) : null}

      {modal ? <PrinterModal state={modal} saving={busy} onCancel={() => setModal(null)} onSave={save} /> : null}
      <ConfirmDialog
        open={confirmDelete !== null}
        title="Delete printer"
        body={`Delete ${confirmDelete?.name ?? "this printer"}? Receipts and labels will no longer print to it.`}
        confirmLabel="Delete"
        destructive
        onConfirm={() => void remove()}
        onCancel={() => setConfirmDelete(null)}
      />
    </div>
  );
}

interface ScannerConfig {
  minLength: number;
  avgMs: number;
  terminator: string;
  timeoutMs: number;
  maxSdMs: number;
}

async function loadScannerConfig(): Promise<ScannerConfig> {
  const [minLength, avgMs, terminator, timeoutMs, maxSdMs] = await Promise.all([
    loadNumber(ipc.getSetting, "scanner_min_length", 4),
    loadNumber(ipc.getSetting, "scanner_avg_ms_per_char", 25),
    loadString(ipc.getSetting, "scanner_terminator", "enter"),
    loadNumber(ipc.getSetting, "scanner_timeout_ms", 200),
    loadNumber(ipc.getSetting, "scanner_max_sd_ms", 8),
  ]);
  return { minLength, avgMs, terminator, timeoutMs, maxSdMs };
}

/** The form mounts only on a successful load, so a failed read can never save the defaults. */
export function ScannerSettings() {
  // gcTime 0: a remount reads the saved values again instead of a cached copy.
  const config = useQuery({ queryKey: ["settings", "scanner"], queryFn: loadScannerConfig, gcTime: 0 });
  return (
    <div className="space-y-6">
      <UsbTrustPanel />
      {config.error ? <LoadError error={config.error} title="Couldn't load scanner settings" onRetry={() => void config.refetch()} />
        : config.data ? <ScannerForm initial={config.data} /> : <Skeleton variant="card" className="h-60" />}
    </div>
  );
}

function ScannerForm({ initial }: { initial: ScannerConfig }) {
  const [minLength, setMinLength] = useState(initial.minLength);
  const [avgMs, setAvgMs] = useState(initial.avgMs);
  const [terminator, setTerminator] = useState(initial.terminator);
  const [timeoutMs, setTimeoutMs] = useState(initial.timeoutMs);
  const [maxSdMs, setMaxSdMs] = useState(initial.maxSdMs);
  const [testInput, setTestInput] = useState("");
  const [lastFired, setLastFired] = useState<string | null>(null);
  const [saving, setSaving] = useState(false);
  const [error, setError] = useState<string | null>(null);

  async function save() {
    if (saving) return;
    if (![minLength, avgMs].every((value) => Number.isSafeInteger(value) && value >= 1)) {
      setError("Minimum length and average ms per character must be positive whole numbers.");
      return;
    }
    setSaving(true);
    setError(null);
    try {
      await ipc.setSetting("scanner_min_length", minLength);
      await ipc.setSetting("scanner_avg_ms_per_char", avgMs);
      await saveSetting(ipc.setSetting, "scanner_terminator", terminator);
      await ipc.setSetting("scanner_timeout_ms", timeoutMs);
      await ipc.setSetting("scanner_max_sd_ms", maxSdMs);
      toast.success("Scanner settings saved");
    } catch (e) {
      setError(extractError(e));
    } finally {
      setSaving(false);
    }
  }

  async function fireScan() {
    const trimmed = testInput.trim();
    if (trimmed.length === 0) return;
    setTestInput("");
    setLastFired(trimmed);
    try {
      await emit("barcode:scan", { barcode: trimmed, ts: Date.now(), terminator: "manual" });
    } catch (e) {
      setError(extractError(e));
    }
  }

  useShortcut({ key: "F9", scope: "page", description: "Save scanner settings", onMatch: () => void save() });
  useShortcut({ key: "F8", scope: "page", description: "Fire test scan", onMatch: () => void fireScan() });

  return (
    <div className="space-y-4">
      {error ? <Alert variant="destructive" title="Scanner action failed">{error}</Alert> : null}
      <Section title="Scanner behaviour" description="Minimum length and average time per character identify scans. Terminator and advanced settings are saved but not used for scan detection.">
        <Card depth="flat" className="bg-surface-sunken">
          <Card.Body className="grid gap-3 md:grid-cols-2">
          <Field label="Min length (chars)">
            <input
              className="input"
              type="number"
              min={1}
              value={minLength}
              onChange={(e) => setMinLength(Number(e.target.value))}
            />
          </Field>
          <Field label="Avg ms per char">
            <input
              className="input"
              type="number"
              min={1}
              value={avgMs}
              onChange={(e) => setAvgMs(Number(e.target.value))}
            />
          </Field>
          <Field label="Terminator mode">
            <Select
              value={terminator}
              onChange={(e) => setTerminator(e.target.value)}
              options={[
                { value: "enter", label: "Enter" },
                { value: "tab", label: "Tab" },
                { value: "enter+tab", label: "Enter + Tab" },
                { value: "timeout", label: "Timeout (time-gap)" },
              ]}
              size="md"
            />
          </Field>
          <details className="col-span-full rounded-lg border border-border bg-surface-raised px-3 py-2">
            <summary className="cursor-pointer select-none text-sm font-medium text-foreground">Advanced scanner settings</summary>
            <div className="mt-3 grid gap-3 md:grid-cols-2">
              <Field label="Timeout ms (time-gap mode)">
                <input
                  className="input"
                  type="number"
                  min={50}
                  value={timeoutMs}
                  onChange={(e) => setTimeoutMs(Number(e.target.value))}
                />
              </Field>
              <Field label="Max inter-key SD (ms)">
                <input
                  className="input"
                  type="number"
                  min={1}
                  step={0.5}
                  value={maxSdMs}
                  onChange={(e) => setMaxSdMs(Number(e.target.value))}
                />
              </Field>
            </div>
          </details>
          </Card.Body>
        </Card>
        <div className="flex justify-end">
          <Button onClick={() => void save()} loading={saving} shortcut="F9">
            Save
          </Button>
        </div>
      </Section>

      <Section
        title="Manual test"
        description="Type a barcode and press Fire scan to run the full ItemSearchInput to lookupItem to handlePick flow."
      >
        <div className="flex gap-2">
          <input
            className="input flex-1"
            placeholder="e.g. 8901234567894"
            aria-label="Test barcode"
            value={testInput}
            onChange={(e) => setTestInput(e.target.value)}
            onKeyDown={(e) => {
              if (e.key === "Enter") {
                e.preventDefault();
                void fireScan();
              }
            }}
          />
          <Button onClick={fireScan} disabled={testInput.trim().length === 0} shortcut="F8">
            <Barcode className="h-4 w-4" /> Fire scan
          </Button>
        </div>
        {lastFired ? (
          <p className="text-xs text-muted-foreground">Last fired: <span className="font-mono">{lastFired}</span></p>
        ) : null}
      </Section>
    </div>
  );
}

function PrinterModal({
  state,
  saving,
  onCancel,
  onSave,
}: {
  state: NonNullable<ModalState>;
  saving: boolean;
  onCancel: () => void;
  onSave: (input: NewPrinterInput, editingId?: number) => void;
}) {
  const initial: NewPrinterInput =
    state.mode === "edit"
      ? {
          name: state.printer.name,
          use_case: state.printer.use_case,
          connection_type: state.printer.connection_type,
          address: state.printer.address,
          driver_name: state.printer.driver_name,
          port_name: state.printer.port_name,
          is_default: state.printer.is_default,
          label_width_mm: state.printer.label_width_mm,
          label_height_mm: state.printer.label_height_mm,
          paper_size: state.printer.paper_size,
        }
      : state.prefill
        ? {
            name: state.prefill.name,
            use_case: "receipt",
            connection_type: asConnectionType(state.prefill.connection_type),
            address: state.prefill.port_name ?? "",
            driver_name: state.prefill.driver_name,
            port_name: state.prefill.port_name,
            is_default: false,
            label_width_mm: null,
            label_height_mm: null,
            paper_size: "a4",
          }
        : blankPrinter();

  const [input, setInput] = useState<NewPrinterInput>(initial);
  const editingId = state.mode === "edit" ? state.printer.id : undefined;

  function update<K extends keyof NewPrinterInput>(key: K, value: NewPrinterInput[K]) {
    setInput((prev) => ({ ...prev, [key]: value }));
  }

  function changeUseCase(useCase: "receipt" | "label") {
    setInput((prev) => ({
      ...prev,
      use_case: useCase,
      label_width_mm: null,
      label_height_mm: null,
      paper_size: useCase === "receipt" ? prev.paper_size ?? "a4" : null,
    }));
  }

  const title = state.mode === "edit" ? `Edit ${state.printer.name}` : "Add printer";

  return (
    <InlineDialog open onClose={onCancel} title={title} size="md">
      <div className="grid gap-3 md:grid-cols-2">
        <Field label="Name">
          <input
            className="input"
            value={input.name}
            onChange={(e) => update("name", e.target.value)}
            placeholder="e.g. Xprinter XP-80"
            autoFocus
          />
        </Field>
        <Field label="Use case">
          <div className="flex gap-4 pt-2">
            {(["receipt", "label"] as const).map((u) => (
              <Radio
                key={u}
                name="usecase"
                checked={input.use_case === u}
                onChange={() => changeUseCase(u)}
                label={u === "receipt" ? "Receipt" : "Label"}
              />
            ))}
          </div>
        </Field>
        <Field label="Connection">
          <Select
            value={input.connection_type}
            onChange={(e) => update("connection_type", e.target.value as PrinterConnectionType)}
            options={CONNECTION_OPTIONS}
            size="md"
          />
        </Field>
        <Field label="Address / port">
          <input
            className="input"
            value={input.address}
            onChange={(e) => update("address", e.target.value)}
            placeholder="USB001 or 192.168.1.50"
          />
        </Field>
        {input.use_case === "label" ? (
          <Field label="Label stock">
            <div className="rounded-lg border border-border bg-muted/30 px-3 py-2 text-xs text-muted-foreground">
              Label width and height are set per-item on the barcode label page, not here.
            </div>
          </Field>
        ) : (
          <Field label="Paper size">
            <Select
              value={input.paper_size ?? "a4"}
              onChange={(e) => update("paper_size", e.target.value as ReceiptPaperSize)}
              options={RECEIPT_PAPER_OPTIONS}
              size="md"
            />
          </Field>
        )}
        <label className="col-span-full flex items-center gap-2 text-sm">
          <input
            type="checkbox"
            checked={input.is_default}
            onChange={(e) => update("is_default", e.target.checked)}
          />
          Set as default for this use case
        </label>
      </div>
      <div className="mt-6 flex justify-end gap-2">
        <Button variant="ghost" onClick={onCancel} disabled={saving}>
          Cancel
        </Button>
        <Button onClick={() => onSave(input, editingId)} disabled={saving || !input.name.trim()}>
          {saving ? <Loader2 className="h-4 w-4 animate-spin" /> : null}
          {state.mode === "edit" ? "Save changes" : "Add printer"}
        </Button>
      </div>
    </InlineDialog>
  );
}

function blankPrinter(): NewPrinterInput {
  return {
    name: "",
    use_case: "receipt",
    connection_type: "usb",
    address: "",
    driver_name: null,
    port_name: null,
    is_default: false,
    label_width_mm: null,
    label_height_mm: null,
    paper_size: "a4",
  };
}

function asConnectionType(s: string): PrinterConnectionType {
  if (s === "usb" || s === "bluetooth" || s === "network" || s === "serial" || s === "system") {
    return s;
  }
  return "system";
}
