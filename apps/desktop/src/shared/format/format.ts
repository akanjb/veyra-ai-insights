/**
 * Number, money, ratio, duration and date formatting: the single source for the
 * dashboard (docs/planning/03-ux.md §5.1). Unknown values render as an em dash, never 0.
 */
import { numberLocale } from "./number-format";

/** Rendered for values the source did not report. */
export const MISSING = "—";

const NANO_PER_USD = 1_000_000_000;

type Num = number | null | undefined;

const isMissing = (value: Num): value is null | undefined =>
  value === null || value === undefined || Number.isNaN(value);

/** A number formatter, in the number format the user chose unless a locale is given. */
function numbers(locale: string | undefined, options: Intl.NumberFormatOptions) {
  return new Intl.NumberFormat(locale ?? numberLocale(), options);
}

/** Compact large numbers: 950, 12.4K, 3.1M, 2.05B, or 31.2L and 1.6Cr. */
export function compact(value: Num, locale?: string): string {
  if (isMissing(value)) return MISSING;
  return numbers(locale, {
    notation: "compact",
    maximumFractionDigits: Math.abs(value) >= 1_000 ? 1 : 0,
  }).format(value);
}

const BYTE_UNITS = ["KB", "MB", "GB", "TB"];

/** A size in bytes, in binary units: 512 B, 4.2 KB, 1.3 GB. */
export function bytes(value: Num, locale?: string): string {
  if (isMissing(value)) return MISSING;
  if (Math.abs(value) < 1024) return `${integer(value, locale)} B`;
  let scaled = value;
  let unit = 0;
  do {
    scaled /= 1024;
    unit += 1;
  } while (Math.abs(scaled) >= 1024 && unit < BYTE_UNITS.length);
  const number = numbers(locale, { maximumFractionDigits: 1 }).format(scaled);
  return `${number} ${BYTE_UNITS[unit - 1] ?? "TB"}`;
}

/** Full precision with grouping: 12,400,315 or 1,24,00,315. */
export function integer(value: Num, locale?: string): string {
  if (isMissing(value)) return MISSING;
  return numbers(locale, { maximumFractionDigits: 0 }).format(value);
}

/** A small number that may have a part, such as an average: 1.8, 12. */
export function decimal(value: Num, locale?: string): string {
  if (isMissing(value)) return MISSING;
  return numbers(locale, { maximumFractionDigits: 1 }).format(value);
}

/**
 * US dollars from nano-USD. API-equivalent values are estimates and get the "≈" prefix.
 * Sub-cent amounts show as "<$0.01" rather than rounding to zero.
 */
export function usd(
  nanoUsd: Num,
  options: { estimated?: boolean; compact?: boolean; locale?: string } = {},
): string {
  if (isMissing(nanoUsd)) return MISSING;
  const dollars = nanoUsd / NANO_PER_USD;
  const prefix = options.estimated === true ? "≈" : "";
  if (dollars !== 0 && Math.abs(dollars) < 0.01) return `${prefix}${dollars < 0 ? "-" : ""}<$0.01`;
  const formatter = numbers(options.locale, {
    style: "currency",
    currency: "USD",
    ...(options.compact === true && Math.abs(dollars) >= 10_000
      ? { notation: "compact", maximumFractionDigits: 1 }
      : { minimumFractionDigits: 2, maximumFractionDigits: 2 }),
  });
  return prefix + formatter.format(dollars);
}

/** A published price from micro-USD per million tokens: "$2.50 / MTok". */
export function pricePerMTok(microUsd: Num, locale?: string): string {
  if (isMissing(microUsd)) return MISSING;
  const formatter = numbers(locale, {
    style: "currency",
    currency: "USD",
    minimumFractionDigits: 2,
    maximumFractionDigits: 6,
  });
  return `${formatter.format(microUsd / 1_000_000)} / MTok`;
}

/** A price multiplier from basis points (10 000 is 1×): "0.5×", "1.25×". */
export function multiplier(basisPoints: Num, locale?: string): string {
  if (isMissing(basisPoints)) return MISSING;
  return numbers(locale, { maximumFractionDigits: 4 }).format(basisPoints / 10_000) + "×";
}

/** A 0–1 ratio as a percentage, with one decimal below 10%. */
export function percent(ratio: Num, locale?: string): string {
  if (isMissing(ratio)) return MISSING;
  const pct = ratio * 100;
  return (
    numbers(locale, {
      maximumFractionDigits: Math.abs(pct) < 10 ? 1 : 0,
    }).format(pct) + "%"
  );
}

/** A multiple, such as a reuse ratio: "2.4×". */
export function times(value: Num, locale?: string): string {
  if (isMissing(value)) return MISSING;
  return (
    numbers(locale, { minimumFractionDigits: 1, maximumFractionDigits: 1 }).format(value) + "×"
  );
}

/** A relative change with an explicit sign: "+38%", "−4.2%". */
export function change(relative: Num, locale?: string): string {
  if (isMissing(relative)) return MISSING;
  if (relative === 0) return "0%";
  const sign = relative > 0 ? "+" : "−";
  return sign + percent(Math.abs(relative), locale);
}

/** A duration: "3h 12m", "45m", "30s", "2d 4h". */
export function duration(ms: Num): string {
  if (isMissing(ms)) return MISSING;
  const seconds = Math.round(ms / 1000);
  if (seconds < 60) return `${String(seconds)}s`;
  const minutes = Math.floor(seconds / 60);
  if (minutes < 60) return `${String(minutes)}m`;
  const hours = Math.floor(minutes / 60);
  if (hours < 24) return `${String(hours)}h ${String(minutes % 60)}m`;
  return `${String(Math.floor(hours / 24))}d ${String(hours % 24)}h`;
}

const DAY_OF_YEAR = { day: "numeric", month: "short" } as const;

function calendarDay(isoDate: string, parts: Intl.DateTimeFormatOptions, locale?: string): string {
  const [y, m, d] = isoDate.split("-").map(Number);
  if (y === undefined || m === undefined || d === undefined) return isoDate;
  const format = new Intl.DateTimeFormat(locale, { ...parts, timeZone: "UTC" });
  return format.format(Date.UTC(y, m - 1, d));
}

/** A local calendar day (`YYYY-MM-DD`) as "8 Nov 2026". */
export const day = (isoDate: string, locale?: string): string =>
  calendarDay(isoDate, { ...DAY_OF_YEAR, year: "numeric" }, locale);

/** The same day as "8 Nov", where the full date is shown nearby. */
export const shortDay = (isoDate: string, locale?: string): string =>
  calendarDay(isoDate, DAY_OF_YEAR, locale);

/** The days from one to another: "8 Nov 2026 – 14 Nov 2026", or the one day. */
export const days = (from: string, until: string, locale?: string): string =>
  from === until ? day(from, locale) : `${day(from, locale)} – ${day(until, locale)}`;

/** A calendar month (`YYYY-MM`) as "November 2026". */
export function month(isoMonth: string, locale?: string): string {
  const [y, m] = isoMonth.split("-").map(Number);
  if (y === undefined || m === undefined || Number.isNaN(m)) return isoMonth;
  return new Intl.DateTimeFormat(locale, {
    month: "long",
    year: "numeric",
    timeZone: "UTC",
  }).format(Date.UTC(y, m - 1, 1));
}

/** An instant as local date and time: "8 Nov 2026, 14:32". */
export function dateTime(epochMs: number, timeZone?: string, locale?: string): string {
  return new Intl.DateTimeFormat(locale, {
    day: "numeric",
    month: "short",
    year: "numeric",
    hour: "2-digit",
    minute: "2-digit",
    ...(timeZone === undefined ? {} : { timeZone }),
  }).format(epochMs);
}

/** An instant as local time of day: "14:32:05". */
export function time(epochMs: number, timeZone?: string, locale?: string): string {
  return new Intl.DateTimeFormat(locale, {
    hour: "2-digit",
    minute: "2-digit",
    second: "2-digit",
    ...(timeZone === undefined ? {} : { timeZone }),
  }).format(epochMs);
}

/** How long ago: "just now", "12s ago", "5m ago", "3h ago", "2d ago". */
export function ago(epochMs: number, now: number = Date.now()): string {
  const seconds = Math.max(0, Math.round((now - epochMs) / 1000));
  if (seconds < 5) return "just now";
  if (seconds < 60) return `${String(seconds)}s ago`;
  const minutes = Math.floor(seconds / 60);
  if (minutes < 60) return `${String(minutes)}m ago`;
  const hours = Math.floor(minutes / 60);
  if (hours < 48) return `${String(hours)}h ago`;
  return `${String(Math.floor(hours / 24))}d ago`;
}

/** A short form of a source-scoped id ("claude-code:1f2e…:a1" → "1f2e3d4c · a1"). */
export function shortId(key: string): string {
  const [, id = key, ...rest] = key.split(":");
  return [id.slice(0, 8), ...rest].join(" · ");
}
