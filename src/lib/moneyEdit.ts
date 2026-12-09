import { flushSync } from "react-dom";

/** MoneyInput renders a plain text field with a decimal keyboard. */
const MONEY_INPUT = 'input[type="text"][inputmode="decimal"]';

/**
 * MoneyInput keeps the typed text local and only writes it through on blur.
 * A shortcut that saves without blurring therefore reads the previous amount.
 * React batches that write-through, so the blur needs flushSync to land
 * before the save reads the state.
 */
export function commitPendingMoneyEdit(scope: HTMLElement | null): void {
  if (!scope) return;
  const active = document.activeElement;
  if (!(active instanceof HTMLElement) || !scope.contains(active)) return;
  if (!active.matches(MONEY_INPUT)) return;
  flushSync(() => active.blur());
}

/**
 * A rejected amount is never written through, so the field still holds the
 * last committed value: saving then would silently write an amount nobody
 * confirmed. MoneyInput marks rejected and restored, not-yet-confirmed edits.
 * Fields of another modal (a dialog this scope isn't part of) don't count.
 */
export function hasRejectedMoneyEdit(scope: HTMLElement | null): boolean {
  if (!scope) return false;
  const scopeDialog = scope.closest("dialog");
  for (const field of scope.querySelectorAll<HTMLInputElement>(MONEY_INPUT)) {
    if (field.getAttribute("aria-invalid") !== "true" && !field.hasAttribute("data-money-pending")) continue;
    if (field.closest("dialog") !== scopeDialog) continue;
    return true;
  }
  return false;
}
