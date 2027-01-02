/**
 * Identity colours, the single place they are assigned (docs/planning/03-ux.md §1):
 * a provider always has the same hue, models are tints within their provider's hue, and a
 * provider's own application has its hue too. Other categories take the remaining palette
 * slots in order.
 */
import type { ChartTheme } from "./theme";

/** Palette slots reserved for providers; slots 1–3 in tokens.css. */
const PROVIDER_SLOTS: Readonly<Record<string, number>> = { anthropic: 0, openai: 1, google: 2 };
/** First slot for non-provider categories, so they never look like a provider. */
const CATEGORY_START = 3;
/**
 * How far the `rank`-th colour of one hue moves toward the surface colour: in ever smaller
 * steps up to {@link MAX_TINT}, so later ones still differ and stay visible.
 */
const MAX_TINT = 0.75;
const tintAt = (rank: number) => MAX_TINT * (1 - 0.65 ** rank);

/** Red, green and blue (0–255) of `#rrggbb`. */
const channels = (hex: string) => [1, 3, 5].map((i) => Number.parseInt(hex.slice(i, i + 2), 16));

/** `hex` mixed toward `toward` by `amount` (0–1). */
export function tint(hex: string, amount: number, toward: string): string {
  const [a, b] = [channels(hex), channels(toward)];
  if (a.some(Number.isNaN) || b.some(Number.isNaN)) return hex;
  return `#${a
    .map((c, i) =>
      Math.round(c + ((b[i] ?? c) - c) * amount)
        .toString(16)
        .padStart(2, "0"),
    )
    .join("")}`;
}

/**
 * The colour of the `index`-th non-provider category (application, project, …); once the
 * palette is used up, tints of it.
 */
export function categoryColor(theme: ChartTheme, index: number): string {
  const slots = theme.data.length - CATEGORY_START;
  const base = theme.data[CATEGORY_START + (index % slots)] ?? theme.accent;
  return tint(base, tintAt(Math.floor(index / slots)), theme.surface);
}

/** The identity hue of a provider; unknown providers take category slots. */
export function providerColor(
  theme: ChartTheme,
  provider: string | null,
  fallbackIndex = 0,
): string {
  const slot = provider === null ? undefined : PROVIDER_SLOTS[provider];
  return slot === undefined
    ? categoryColor(theme, fallbackIndex)
    : (theme.data[slot] ?? theme.accent);
}

/** The applications providers make themselves, with the slot of their provider. */
const APP_SLOTS: Readonly<Record<string, number>> = { "claude-code": 0, codex: 1, "gemini-cli": 2 };

/** The colours of applications by key, in the given order (most used first). */
export function appColors(theme: ChartTheme, apps: readonly string[]): Map<string, string> {
  const others = apps.filter((app) => APP_SLOTS[app] === undefined);
  return new Map(
    apps.map((app) => {
      const own = theme.data[APP_SLOTS[app] ?? -1];
      return [app, own ?? categoryColor(theme, others.indexOf(app))];
    }),
  );
}

/** The colour of the `rank`-th largest of some groups: the more use, the stronger. */
export function rankedColor(theme: ChartTheme, rank: number): string {
  const [, ...ramp] = theme.seq;
  return ramp.at(-(rank + 1)) ?? ramp[0] ?? theme.accent;
}

interface ModelRef {
  id: string;
  provider: string | null;
}

/** Identifies a model in {@link modelColors}: two providers can offer the same one. */
export function modelKey({ id, provider }: ModelRef): string {
  return `${provider ?? ""}/${id}`;
}

/**
 * Colours for models by {@link modelKey}, in the given order (most used first): the first
 * model of a provider takes its pure hue, later ones progressively lighter tints of it.
 */
export function modelColors(theme: ChartTheme, models: readonly ModelRef[]): Map<string, string> {
  const seen = new Map<string, number>();
  const colors = new Map<string, string>();
  for (const [index, model] of models.entries()) {
    const key = modelKey(model);
    if (colors.has(key)) continue;
    const family = model.provider ?? "unknown";
    const rank = seen.get(family) ?? 0;
    seen.set(family, rank + 1);
    const base = providerColor(theme, model.provider, index);
    colors.set(key, tint(base, tintAt(rank), theme.surface));
  }
  return colors;
}

/** Neutral colour for "Other" and unknown groups. */
export function otherColor(theme: ChartTheme): string {
  return theme.other;
}

/** Relative luminance (WCAG) of a `#rrggbb` colour. */
function luminance(hex: string): number {
  const [r = 0, g = 0, b = 0] = channels(hex).map((channel) => {
    const c = channel / 255;
    return c <= 0.03928 ? c / 12.92 : ((c + 0.055) / 1.055) ** 2.4;
  });
  return 0.2126 * r + 0.7152 * g + 0.0722 * b;
}

const DARK_TEXT = "#0b0d11";
const LIGHT_TEXT = "#ffffff";

/** The WCAG contrast ratio of two colours. */
function contrast(a: string, b: string): number {
  const [low = 0, high = 0] = [luminance(a), luminance(b)].sort((x, y) => x - y);
  return (high + 0.05) / (low + 0.05);
}

/** Dark or light text, whichever reads better on `background` (labels inside data marks). */
export function readableOn(background: string): string {
  return contrast(DARK_TEXT, background) > contrast(LIGHT_TEXT, background)
    ? DARK_TEXT
    : LIGHT_TEXT;
}
