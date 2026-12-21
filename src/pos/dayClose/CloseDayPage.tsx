// Close Day (template C): count the drawer against the day's cash and save the close.

import { useEffect, useMemo, useRef, useState, type KeyboardEvent, type ReactNode } from "react";
import { flushSync } from "react-dom";
import { useQuery, useQueryClient } from "@tanstack/react-query";

import {
  Alert,
  Button,
  Card,
  DatePicker,
  DraftBadge,
  Field,
  InlineDialog,
  Money,
  MoneyInput,
  PageHeader,
  Skeleton,
  UnsavedChangesModal,
} from "../../components/ui";
import { formatYyyymmdd, isPastOrToday, todayLocalYyyymmdd } from "../../lib/date";
import { extractError } from "../../lib/extractError";
import { toast } from "../../lib/feedback/toast";
import { useHashQuery, withLastQuery } from "../../lib/hooks/useHashQuery";
import { setHash } from "../../lib/navigate";
import { invalidateDashboard, invalidateList } from "../../lib/query/invalidateList";
import { routes } from "../../lib/routes";
import { isModalOpen, useShortcut } from "../../lib/shortcuts";
import { takeUiLease, useSecurity } from "../../lib/security/state";
import { useWriteIntent, type WriteIntent } from "../../lib/useWriteIntent";
import { InterruptedWriteNotice } from "../../lib/security/appLock";
import { useCommitIdleCheckpoint, useIdleCheckpoint, useIdleWrite, useRawMoney } from "../../lib/security/useIdleCheckpoint";
import type { CloseMoneyField } from "../../lib/security/idleCheckpoint";
import { hasRejectedMoneyEdit } from "../../lib/moneyEdit";
import { useGlobalShortcuts } from "../../lib/shortcuts/useGlobalShortcuts";
import { backupGateCheck, cashSalesFor, lastOpeningFor, triggerDayClose } from "../api";
import { useAutosave } from "../hooks/useAutosave";
import { setNavGuardActions, useDirtyForm } from "../hooks/useDirtyForm";
import type { NewDayClose } from "../types";
import { CashBreakdown, FigureRow as Row, VarianceBadge, useDayCloseRows, varianceStatus } from "./shared";

const DENOMINATIONS = [2000, 500, 200, 100, 50, 20, 10, 5, 2, 1];

/** Minimum recovery-phrase length, enforced client-side and server-side (PLAN §4.1, D1). */
const RECOVERY_PHRASE_MIN_LENGTH = 12;

/** Backend errors may echo filesystem paths — scrub them before display. */
function sanitizeCloseError(e: unknown): string {
  return extractError(e)
    .replace(/(?:[A-Za-z]:\\|\/)[^\n"'()[\]{}<>]*?\.(?:pkb[12]|db|sqlite|keystore)\b/gi, "selected file")
    .replace(/(\/[^\s"'()]+)+/g, "selected file")
    .replace(/[A-Za-z]:\\[^\s"'()]+/g, "selected file");
}

/** What autosave keeps under 'day_close'; all money in paise. */
interface DayCloseDraft {
  intent?: WriteIntent;
  date: string;
  opening: number | null;
  cashIn: number;
  cashOut: number;
  counted: number;
  notes: string;
  denom: Record<number, number>;
  useDenom: boolean;
}

/** Enter moves to the next field in the count card; it never submits. */
function nextFieldOnEnter(e: KeyboardEvent<HTMLElement>) {
  if (e.key !== "Enter" || !(e.target instanceof HTMLInputElement)) return;
  const fields = [...e.currentTarget.querySelectorAll<HTMLElement>("input, textarea")];
  const next = fields[fields.indexOf(e.target) + 1];
  if (next) {
    e.preventDefault();
    next.focus();
  }
}

export function CloseDayPage() {
  const resume = useIdleCheckpoint("dayClose", "close");
  const memory = resume?.fields;
  const write = useIdleWrite(memory?.interruptedWrite);
  const intent = useWriteIntent(memory?.intent);
  const raw = useRawMoney<CloseMoneyField>(memory?.raw);
  const queryClient = useQueryClient();
  const today = todayLocalYyyymmdd();
  const [query, setQuery] = useHashQuery({ date: "" });
  const [resumedDate, setResumedDate] = useState(memory?.date ?? null);
  const date = resumedDate ?? (isPastOrToday(query.date) ? query.date : today);

  // null = use the carried-forward opening; a typed value is never overwritten.
  const [openingTyped, setOpeningTyped] = useState<number | null>(memory?.opening ?? null);
  const [cashIn, setCashIn] = useState(memory?.cashIn ?? 0);
  const [cashOut, setCashOut] = useState(memory?.cashOut ?? 0);
  const [counted, setCounted] = useState(memory?.counted ?? 0);
  const [notes, setNotes] = useState(memory?.notes ?? "");
  const [denom, setDenom] = useState<Record<number, number>>(memory?.denom ?? {});
  const [useDenom, setUseDenom] = useState(memory?.useDenom ?? false);
  const [confirming, setConfirming] = useState(false);
  const [submitting, setSubmitting] = useState(false);
  const [submitError, setSubmitError] = useState<string | null>(null);
  const [backupPassphrase, setBackupPassphrase] = useState("");
  const [phraseError, setPhraseError] = useState<string | null>(null);
  const [showExitModal, setShowExitModal] = useState(false);
  const rootRef = useRef<HTMLDivElement>(null);

  // D1 lifecycle, frontend memory only: lock drops the typed phrase, so the
  // dialog asks again instead of reusing a secret it no longer holds.
  // Unmount discards this local state with the component — the phrase is
  // never written to the autosave draft, storage, or logs.
  useEffect(
    () =>
      useSecurity.subscribe((s) => {
        if (s.phase !== "unlocked" || s.session.locked) {
          setBackupPassphrase("");
          setPhraseError(null);
        }
      }),
    [],
  );

  // staleTime 0: bills, returns and closes don't invalidate these, and the backend recomputes on close.
  const summary = useQuery({
    queryKey: ["day-close", "cash", date],
    queryFn: () => cashSalesFor(date),
    staleTime: 0,
  });
  const openingQ = useQuery({
    queryKey: ["day-close", "opening", date],
    queryFn: () => lastOpeningFor(date),
    staleTime: 0,
  });
  const gate = useQuery({ queryKey: ["day-close", "backup-gate"], queryFn: backupGateCheck });
  const closedRows = useDayCloseRows(date);
  const alreadyClosed = (closedRows.data?.length ?? 0) > 0;

  const prefill = openingQ.data ?? 0;
  const opening = openingTyped ?? prefill;
  const denomTotal = DENOMINATIONS.reduce((sum, d) => sum + d * (denom[d] ?? 0), 0) * 100;
  const countedPaise = useDenom ? denomTotal : counted;
  const cash = summary.data?.cash_sales_paise;
  const expected = cash === undefined ? undefined : opening + cash + cashIn - cashOut;
  const variance = expected === undefined ? undefined : countedPaise - expected;
  const overTolerance = variance !== undefined && !varianceStatus(variance).within;

  const hasCount =
    openingTyped !== null ||
    cashIn !== 0 ||
    cashOut !== 0 ||
    counted !== 0 ||
    notes !== "" ||
    denomTotal !== 0 || useDenom;
  const dirty = hasCount || raw.pending || backupPassphrase !== "";
  const count = useMemo<DayCloseDraft>(() => (
    { date, opening: openingTyped, cashIn, cashOut, counted, notes, denom, useDenom }
  ), [date, openingTyped, cashIn, cashOut, counted, notes, denom, useDenom]);
  const draftData = hasCount ? count : null;
  useCommitIdleCheckpoint("dayClose", "close", resume, () => {
    const interruptedWrite = write.active.current || write.blocked;
    if (!hasCount && !interruptedWrite && !intent.pending.current && Object.keys(raw.current.current).length === 0 && date === today) return null;
    return { ...count, raw: raw.current.current, interruptedWrite, intent: intent.pending.current };
  });
  // One draft per day, so a half-done back-fill is never overwritten by another day's count.
  const draftKey = `day_close:${date}`;
  const { draft, resetDraft, saveNow } =
    useAutosave(draftKey, write.blocked ? null : draftData, memory?.date === date, intent.pending);
  const { markDirty, resetDirty } = useDirtyForm();
  const canSaveDraft = !write.blocked && draftData !== null && !raw.pending;
  useEffect(() => {
    if (dirty) markDirty();
    else resetDirty();
  }, [dirty, markDirty, resetDirty]);

  const savedDraft = useMemo(() => {
    if (!draft) return null;
    try {
      return JSON.parse(draft.data_json) as Partial<DayCloseDraft>;
    } catch {
      return null;
    }
  }, [draft]);
  const draftForDate = savedDraft?.date === date;

  // Restore a day's draft once, and never over what the user has already typed.
  const [restoredFor, setRestoredFor] = useState<string | null>(null);
  useEffect(() => {
    if (!savedDraft || !draftForDate || restoredFor === date) return;
    setRestoredFor(date);
    if (dirty || write.active.current) return;
    intent.pending.current = savedDraft.intent;
    setOpeningTyped(savedDraft.opening ?? null);
    setCashIn(savedDraft.cashIn ?? 0);
    setCashOut(savedDraft.cashOut ?? 0);
    setCounted(savedDraft.counted ?? 0);
    setNotes(savedDraft.notes ?? "");
    setDenom(savedDraft.denom ?? {});
    setUseDenom(savedDraft.useDenom ?? false);
  }, [savedDraft, draftForDate, restoredFor, date, dirty]);

  function clearForm() {
    raw.clear();
    setOpeningTyped(null);
    setCashIn(0);
    setCashOut(0);
    setCounted(0);
    setNotes("");
    setDenom({});
    setUseDenom(false);
    setBackupPassphrase("");
    setPhraseError(null);
    resetDirty();
    if (!write.blocked) void resetDraft();
  }

  const exitHref = withLastQuery(routes.dayClose);
  const leave = () => setHash(exitHref);
  const requestExit = () => (dirty ? setShowExitModal(true) : leave());

  // Save/discard cores shared by the page exit dialog and the app-wide nav guard.
  // Write now: leaving unmounts autosave and cancels its pending 2 s save.
  async function persistDayCloseDraft() {
    if (write.active.current) throw new Error("Wait for the day close to finish.");
    if (draftData == null) return;
    const live = takeUiLease();
    await saveNow();
    if (live()) resetDirty();
  }

  async function discardDayCloseDraft() {
    if (write.active.current) throw new Error("Wait for the day close to finish.");
    clearForm();
  }

  // ponytail: no dep array — the guard always needs the latest count closure.
  useEffect(() => {
    setNavGuardActions({ saveDraft: canSaveDraft ? persistDayCloseDraft : undefined, discard: discardDayCloseDraft });
    return () => setNavGuardActions(null);
  });

  // A missing carry-forward would close on ₹0 opening and fake a shortage: wait for it or a typed value.
  const openingKnown = openingQ.data !== undefined || openingTyped !== null;
  const canClose = !write.blocked && summary.data !== undefined && openingKnown && !alreadyClosed
    && (!memory || closedRows.isSuccess) && !submitting && !gate.isPending;
  const blockedReason = alreadyClosed
    ? null
    : summary.isPending
      ? "Loading the day’s sales…"
      : summary.isError
        ? "Sales didn’t load: retry above."
        : gate.isPending
          ? "Checking backup status…"
          : openingKnown
          ? null
          : openingQ.isError
            ? "Opening cash didn’t load: enter it."
            : "Loading opening cash…";
  const openConfirm = () => {
    if (!canClose || isModalOpen()) return;
    // F9 does not blur: commit a MoneyInput still being typed first, then
    // reject its invalid text before the dialog — MoneyInput never writes it
    // through, so the old count would otherwise close the day as-is.
    const active = document.activeElement;
    if (
      rootRef.current &&
      active instanceof HTMLElement &&
      rootRef.current.contains(active) &&
      (active instanceof HTMLInputElement || active instanceof HTMLTextAreaElement)
    ) {
      flushSync(() => active.blur());
    }
    // MoneyInput never writes a rejected amount through, so the old count would
    // close the day as-is. It marks that state with aria-invalid.
    if (hasRejectedMoneyEdit(rootRef.current)) return;
    setSubmitError(null);
    setPhraseError(null);
    setConfirming(true);
  };
  useShortcut({ key: "F9", allowInInputs: true, description: "Close day", onMatch: openConfirm });
  useGlobalShortcuts({ onSave: openConfirm });

  async function submit(decision: NewDayClose["backup_decision"], phrase?: string) {
    if (!canClose) return;
    if (decision === "back_up") {
      if (!phrase || [...phrase].length < RECOVERY_PHRASE_MIN_LENGTH) {
        setPhraseError(`Recovery password must be at least ${RECOVERY_PHRASE_MIN_LENGTH} characters.`);
        return;
      }
    }
    const operation = write.begin();
    if (!operation) return;
    setSubmitting(true);
    setSubmitError(null);
    setPhraseError(null);
    try {
      await intent.run({
        date,
        opening_cash: opening,
        cash_in: cashIn,
        cash_out: cashOut,
        counted_cash: countedPaise,
        notes: notes.trim() || null,
        backup_decision: decision,
      }, (req, requestId) => triggerDayClose({
        ...req,
        // The phrase travels only with back_up; skip/fresh send nothing and
        // the backend refuses back_up without it — never a silent skip.
        ...(decision === "back_up" ? { backup_passphrase: phrase } : {}),
      }, requestId), () => saveNow(count));
      if (!operation.live()) return;
      setBackupPassphrase("");
      setPhraseError(null);
      resetDirty();
      void resetDraft();
      invalidateDashboard(queryClient);
      invalidateList(queryClient, "cmd_list_day_close_paged");
      toast.success("Day closed");
      setHash(routes.dayCloseDay(date));
    } catch (e) {
      // Never leak the selected path: sanitize before display.
      if (operation.live()) {
        setSubmitError(sanitizeCloseError(e));
        setSubmitting(false);
      }
    } finally {
      operation.finish();
    }
  }

  function closeConfirm() {
    if (submitting) return;
    setConfirming(false);
    setBackupPassphrase("");
    setPhraseError(null);
  }

  // Figures depend on the sales load: skeleton while loading, '—' when it failed.
  const figure = (paise: number | undefined): ReactNode =>
    summary.isPending ? (
      <Skeleton className="h-4 w-20" />
    ) : paise === undefined ? (
      <span className="text-muted-foreground">—</span>
    ) : (
      <Money paise={paise} />
    );
  const needsBackupPrompt = gate.data?.needs_prompt === true || gate.isError;

  return (
    <div ref={rootRef}>
      <PageHeader
        back={{ label: "Day Close", href: exitHref, onBack: requestExit }}
        title="Close Day"
        accent="slate"
        titleAddon={
          draftForDate ? (
            <span className="inline-flex items-center gap-2">
              <DraftBadge draft={draft} />
              <button type="button" className="text-xs text-muted-foreground underline" disabled={submitting} onClick={clearForm}>
                Discard
              </button>
            </span>
          ) : null
        }
        actions={
          <DatePicker
            value={date}
            onChange={(d) => {
              setResumedDate(null);
              setQuery({ date: d === today ? "" : d });
            }}
            maxDate={today}
            className="w-40"
          />
        }
      />
      <div className="space-y-4 p-4">
        {write.blocked && <InterruptedWriteNotice />}
        {gate.data?.needs_prompt ? (
          <Alert variant="warning">Backup overdue: you’ll be asked to back up on confirm.</Alert>
        ) : null}
        {summary.isError ? (
          <Alert variant="destructive" title="Couldn’t load the day’s sales">
            {extractError(summary.error)}{" "}
            <button type="button" className="underline" onClick={() => void summary.refetch()}>
              Retry
            </button>
          </Alert>
        ) : null}

        {alreadyClosed ? (
          <Alert variant="info">
            {formatYyyymmdd(date)} is already closed.{" "}
            <a className="underline" href={routes.dayCloseDay(date)}>
              Open {formatYyyymmdd(date)}
            </a>
          </Alert>
        ) : (
          <div className="grid items-start gap-4 lg:grid-cols-[minmax(0,2fr)_minmax(0,1fr)]">
            <Card as="section" depth="flat" className="space-y-4 p-4" onKeyDown={nextFieldOnEnter}>
              <div className="flex items-center justify-between gap-3">
                <h2 className="text-sm font-semibold text-foreground">How much cash is in the drawer?</h2>
                <Button type="button" variant="ghost" size="sm" onClick={() => setUseDenom((v) => !v)}>
                  {useDenom ? "Type amount" : "Count notes"}
                </Button>
              </div>

              {useDenom ? (
                <div className="space-y-2">
                  <div className="grid grid-cols-5 gap-2 lg:grid-cols-10">
                    {DENOMINATIONS.map((d, i) => (
                      <label key={d} className="space-y-0.5 text-center">
                        <span className="text-xs text-muted-foreground">₹{d}</span>
                        <input
                          autoFocus={i === 0}
                          aria-label={`Count of ₹${d} notes`}
                          type="number"
                          min="0"
                          step="1"
                          value={denom[d] || ""}
                          onChange={(e) => setDenom({ ...denom, [d]: Math.max(0, Math.floor(Number(e.target.value)) || 0) })}
                          className="input w-full text-center text-xs"
                        />
                      </label>
                    ))}
                  </div>
                  <p className="text-sm text-muted-foreground">
                    Counted <Money paise={denomTotal} className="font-medium text-foreground" />
                  </p>
                </div>
              ) : (
                <Field label="Counted">
                  <div data-testid="counted-cash">
                    <MoneyInput raw={raw.slot("counted")} value={counted} onChange={setCounted} min={0} autoFocus className="w-full" />
                  </div>
                </Field>
              )}

              <div className="grid gap-4 sm:grid-cols-3">
                <Field label="Cash in" hint="Received outside sales">
                  <MoneyInput raw={raw.slot("cashIn")} value={cashIn} onChange={setCashIn} min={0} className="w-full" />
                </Field>
                <Field label="Cash out" hint="Spent from drawer">
                  <MoneyInput raw={raw.slot("cashOut")} value={cashOut} onChange={setCashOut} min={0} className="w-full" />
                </Field>
                <Field
                  label="Opening cash"
                  hint="Counted at the last close"
                  error={openingQ.isError && openingTyped === null ? "Couldn’t load last close: enter opening cash" : undefined}
                >
                  <div data-testid="opening-cash">
                    <MoneyInput raw={raw.slot("opening")} value={opening} onChange={setOpeningTyped} min={0} className="w-full" />
                  </div>
                </Field>
              </div>

              <Field label="Note" hint={overTolerance ? "Explain the difference" : "Optional"}>
                <textarea
                  value={notes}
                  onChange={(e) => setNotes(e.target.value)}
                  placeholder="Any remarks about this close"
                  className="input min-h-20 w-full resize-y"
                />
              </Field>

              <p className="flex flex-wrap items-center gap-x-2 text-sm text-muted-foreground">
                <span>Non-cash:</span>
                <span>Card {figure(summary.data?.card_sales_paise)}</span>
                <span aria-hidden="true">·</span>
                <span>UPI {figure(summary.data?.upi_sales_paise)}</span>
                <span aria-hidden="true">·</span>
                <span>
                  Total collected{" "}
                  {figure(summary.data && summary.data.cash_sales_paise + summary.data.card_sales_paise + summary.data.upi_sales_paise)}
                </span>
              </p>
            </Card>

            <Card as="section" depth="raised" className="space-y-2 bg-surface-raised p-4 text-sm lg:sticky lg:top-4">
              <h2 className="text-sm font-semibold text-foreground">Reconciliation</h2>
              <Row label="Opening" value={<Money paise={opening} />} />
              <Row label="+ Cash (net)" value={figure(cash)} />
              {summary.data ? <CashBreakdown summary={summary.data} /> : null}
              <Row label="+ Cash in" value={<Money paise={cashIn} />} />
              <Row label="− Cash out" value={<Money paise={cashOut} />} />
              <div className="space-y-2 border-t border-border pt-2 font-medium">
                <Row label="Expected" value={figure(expected)} />
                <Row label="Counted" value={<Money paise={countedPaise} />} />
                <Row
                  label="Variance"
                  value={variance === undefined ? figure(undefined) : <VarianceBadge paise={variance} />}
                />
              </div>
              <Button
                type="button"
                className="mt-2 w-full"
                disabled={!canClose}
                onClick={openConfirm}
                shortcut="F9"
                data-testid="close-day"
              >
                Close Day
              </Button>
              {blockedReason ? <p className="text-xs text-muted-foreground">{blockedReason}</p> : null}
            </Card>
          </div>
        )}
      </div>

      <InlineDialog
        open={confirming}
        onClose={closeConfirm}
        dismissible={!submitting}
        title="Confirm day close"
        description={`Review the reconciliation for ${formatYyyymmdd(date)} before closing.`}
        size="md"
      >
        <div className="space-y-4">
          <div className="space-y-1 rounded-lg bg-surface-sunken p-4 text-sm">
            <Row label="Date" value={formatYyyymmdd(date)} />
            <Row label="Expected" value={figure(expected)} />
            <Row label="Counted" value={<Money paise={countedPaise} />} />
            <Row label="Variance" value={variance === undefined ? "—" : <VarianceBadge paise={variance} />} />
          </div>
          {needsBackupPrompt ? (
            <Field
              label="Recovery password"
              required
              hint={`At least ${RECOVERY_PHRASE_MIN_LENGTH} characters. Kept in memory only — never stored, never logged.`}
              error={phraseError ?? undefined}
            >
              <input
                type="password"
                disabled={submitting}
                value={backupPassphrase}
                onChange={(e) => {
                  setBackupPassphrase(e.target.value);
                  if (phraseError) setPhraseError(null);
                }}
                className="input w-full"
                placeholder="Used to protect this backup"
                autoComplete="off"
                aria-label="Recovery password for backup"
              />
            </Field>
          ) : null}
          {submitError ? (
            <Alert variant="destructive" title="Day not closed">
              {submitError}
            </Alert>
          ) : null}
          <div className="flex flex-wrap justify-end gap-2 border-t border-border pt-4">
            {needsBackupPrompt ? (
              <>
                <Button
                  type="button"
                  data-autofocus
                  loading={submitting}
                  onClick={() => void submit("back_up", backupPassphrase)}
                >
                  Back up &amp; close
                </Button>
                <Button type="button" variant="secondary" disabled={submitting} onClick={() => void submit("skip")}>
                  Skip backup &amp; close
                </Button>
              </>
            ) : (
              <Button type="button" data-autofocus loading={submitting} onClick={() => void submit("fresh")}>
                Confirm close
              </Button>
            )}
            <Button type="button" variant="ghost" disabled={submitting} onClick={closeConfirm}>
              Cancel
            </Button>
          </div>
        </div>
      </InlineDialog>

      <UnsavedChangesModal
        open={showExitModal}
        onSaveDraft={canSaveDraft ? () => {
          setShowExitModal(false);
          const live = takeUiLease();
          void persistDayCloseDraft().then(() => { if (live()) leave(); }, (e: unknown) => { if (live()) toast.error(extractError(e)); });
        } : undefined}
        onDiscard={() => {
          setShowExitModal(false);
          const live = takeUiLease();
          void discardDayCloseDraft().then(() => { if (live()) leave(); });
        }}
        onCancel={() => setShowExitModal(false)}
      />
    </div>
  );
}
