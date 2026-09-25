const displayFormatter = new Intl.DateTimeFormat("en-IN", {
  day: "2-digit",
  month: "short",
  year: "numeric",
});

export function formatDateForDisplay(date: string | number | Date | null | undefined): string {
  if (date === null || date === undefined || date === "") return "—";
  const d = new Date(date);
  if (isNaN(d.getTime())) return "—";
  return displayFormatter.format(d);
}

/**
 * Today's date in the user's local timezone, formatted as `YYYY-MM-DD`.
 *
 * Use this whenever a transaction date is recorded — the backend's
 * `chrono::Local::now()` runs in the SERVER's timezone (often UTC on a dev
 * box), which produces a date that's wrong for the user. Sending the
 * browser's local date keeps the invoice aligned with the day the user
 * perceives themselves to be working in.
 */
export function todayLocalYyyymmdd(): string {
  const d = new Date();
  const yyyy = d.getFullYear();
  const mm = String(d.getMonth() + 1).padStart(2, "0");
  const dd = String(d.getDate()).padStart(2, "0");
  return `${yyyy}-${mm}-${dd}`;
}

/** True for a real calendar date (YYYY-MM-DD) that is today or earlier, local. */
export function isPastOrToday(ymd: string): boolean {
  if (!/^\d{4}-\d{2}-\d{2}$/.test(ymd)) return false;
  const [y, m, d] = ymd.split("-").map(Number);
  const date = new Date(y, m - 1, d);
  return date.getMonth() === m - 1 && date.getDate() === d && ymd <= todayLocalYyyymmdd();
}

/** 1 April of the current Indian financial year, local. */
export function fyStartLocal(): string {
  const d = new Date();
  return `${d.getMonth() >= 3 ? d.getFullYear() : d.getFullYear() - 1}-04-01`;
}

/** Shift today's date by `daysBack` days (positive = past) in local timezone. */
export function shiftDaysLocal(daysBack: number): string {
  const d = new Date();
  d.setDate(d.getDate() - daysBack);
  return todayLocalYyyymmddFrom(d);
}

function todayLocalYyyymmddFrom(d: Date): string {
  const yyyy = d.getFullYear();
  const mm = String(d.getMonth() + 1).padStart(2, "0");
  const dd = String(d.getDate()).padStart(2, "0");
  return `${yyyy}-${mm}-${dd}`;
}

// Spelled out: ICU now renders en-IN/en-GB September as "Sept".
export const SHORT_MONTHS = ["Jan", "Feb", "Mar", "Apr", "May", "Jun", "Jul", "Aug", "Sep", "Oct", "Nov", "Dec"];

/** List-cell timestamp, local time: "24 Sep 18:31"; the year is added when it is not this year. */
export function formatDateTime(ms: number): string {
  const d = new Date(ms);
  if (isNaN(d.getTime())) return "—";
  return `${dayMonth(d)} ${hhmm(d)}`;
}

/** Detail-page form, always with the year: "24 Sep 2026, 18:31". "—" when invalid. */
export function formatDateTimeFull(ms: number): string {
  const d = new Date(ms);
  if (isNaN(d.getTime())) return "—";
  return `${d.getDate()} ${SHORT_MONTHS[d.getMonth()]} ${d.getFullYear()}, ${hhmm(d)}`;
}

function hhmm(d: Date): string {
  return `${String(d.getHours()).padStart(2, "0")}:${String(d.getMinutes()).padStart(2, "0")}`;
}

/** A local `YYYY-MM-DD` date as "1 Sep"; the year is added when it is not this year. */
export function formatYyyymmdd(ymd: string): string {
  const [y, m, d] = ymd.split("-").map(Number);
  const date = new Date(y, m - 1, d);
  return isNaN(date.getTime()) ? "—" : dayMonth(date);
}

function dayMonth(d: Date): string {
  const year = d.getFullYear() === new Date().getFullYear() ? "" : ` ${d.getFullYear()}`;
  return `${d.getDate()} ${SHORT_MONTHS[d.getMonth()]}${year}`;
}
