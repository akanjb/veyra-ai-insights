/** How numbers are grouped and shortened: 16,000,000 and 16M, or 1,60,00,000 and 1.6Cr. */
import { createPreference } from "../preference";

/** "system" follows the region set in the operating system. */
export type NumberFormat = "system" | "international" | "indian";

const LOCALE: Readonly<Record<NumberFormat, string | undefined>> = {
  system: undefined,
  international: "en-US",
  indian: "en-IN",
};

export const numberFormat = createPreference<NumberFormat>(
  "veyra.number-format",
  ["system", "international", "indian"],
  "system",
);

/** The locale numbers are written in; `undefined` is the system's. */
export function numberLocale(): string | undefined {
  return LOCALE[numberFormat.get()];
}
