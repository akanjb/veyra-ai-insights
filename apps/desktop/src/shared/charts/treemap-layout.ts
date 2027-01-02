/**
 * Where the boxes of a treemap go and what each says. Names read across, so boxes are kept
 * wider than high, and a box shows only what fits into it whole.
 */

export interface Box {
  x: number;
  y: number;
  width: number;
  height: number;
}

/** Of two ways to divide an area, side by side is for one this many times as wide as high. */
const SIDE_BY_SIDE = 1.4;
/** The least room for a name, or a name and a share, in pixels. */
const ROOM = { width: 92, height: 29 } as const;

/** Whether two parts go side by side: the way that leaves the smaller one room for its name. */
function besideEachOther({ width, height }: Box, smaller: number): boolean {
  const beside = width * smaller >= ROOM.width;
  const below = height * smaller >= ROOM.height;
  return beside === below ? width > height * SIDE_BY_SIDE : beside;
}

const sum = (values: readonly number[]) => values.reduce((total, v) => total + v, 0);

/** How many of the values, from the first, come closest to half of them all. */
function halfOf(values: readonly number[]): number {
  const half = sum(values) / 2;
  let [count, head] = [0, 0];
  for (const value of values.slice(0, -1)) {
    if (count > 0 && head + value / 2 >= half) break;
    head += value;
    count += 1;
  }
  return count;
}

/** One box per value, its area in proportion; the first, largest one at the top left. */
export function treemapBoxes(values: readonly number[], area: Box): Box[] {
  if (values.length < 2) return values.map(() => area);
  const count = halfOf(values);
  const [first, rest] = [values.slice(0, count), values.slice(count)];
  const total = sum(values);
  const part = total > 0 ? sum(first) / total : count / values.length;
  const { x, y, width, height } = area;
  const split = besideEachOther(area, Math.min(part, 1 - part))
    ? [
        { ...area, width: width * part },
        { ...area, x: x + width * part, width: width * (1 - part) },
      ]
    : [
        { ...area, height: height * part },
        { ...area, y: y + height * part, height: height * (1 - part) },
      ];
  const [a = area, b = area] = split;
  return [...treemapBoxes(first, a), ...treemapBoxes(rest, b)];
}

export interface TextFont {
  size: number;
  weight: number;
}

/** The width of a text in pixels. */
export type Measure = (text: string, font: TextFont) => number;

/** Room between a box's edge and its text. */
export const BOX_INSET = { x: 10, y: 6 } as const;
const NAME_FONT: TextFont = { size: 12.5, weight: 600 };
const SMALL_NAME_FONT: TextFont = { size: 11, weight: 600 };
export const NAME_LINE = 17;
export const VALUE_FONT: TextFont = { size: 11, weight: 500 };
export const VALUE_LINE = 15;
/** A name is cut only where at least this much of it can be read, in pixels. */
const MIN_NAME = 48;

export interface BoxLabel {
  /** `null` where the box has no room for it; the tooltip and the table have it. */
  name: { font: TextFont; width: number } | null;
  value: string | null;
}

/** What a box says: its name, smaller if need be, and the longest of the values that fits. */
export function boxLabel(
  box: Pick<Box, "width" | "height">,
  name: string,
  values: readonly string[],
  measure: Measure,
): BoxLabel {
  const width = box.width - 2 * BOX_INSET.x;
  const height = box.height - 2 * BOX_INSET.y;
  const fitting = [NAME_FONT, SMALL_NAME_FONT].find((font) => measure(name, font) <= width);
  if (height < NAME_LINE || (fitting === undefined && width < MIN_NAME))
    return { name: null, value: null };
  const value =
    height < NAME_LINE + VALUE_LINE
      ? undefined
      : values.find((text) => measure(text, VALUE_FONT) <= width);
  return { name: { font: fitting ?? SMALL_NAME_FONT, width }, value: value ?? null };
}
