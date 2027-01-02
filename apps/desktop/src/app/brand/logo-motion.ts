/**
 * The logo as numbers, and how they move. The logo is two thick folded arms (the ribbon).
 * When Veyra opens, the left arm straightens and the right one splits into three rising
 * bars, which then fold back into the ribbon. Everything here is a pure function of time;
 * `logo-mark.tsx` draws the result.
 */

/** A round-capped line from its foot (x1, y1) to its top (x2, y2), on a 1024 grid. */
interface Stroke {
  x1: number;
  y1: number;
  x2: number;
  y2: number;
  width: number;
  /** The direction of its gradient: x1, y1, x2, y2. */
  gradient: readonly [number, number, number, number];
  /** The gradient's colours, as `#rrggbb`, with their offsets. */
  stops: readonly (readonly [colour: string, offset: number])[];
}

/** One moment of the logo. */
export interface LogoPose {
  left: Stroke;
  /** The three bars. They lie exactly on each other while they form the ribbon's right arm. */
  bars: readonly Stroke[];
  /** Whether the bars lie on each other, so that only the last one needs drawing. */
  folded: boolean;
  /** Strength of the shadow that the right arm casts on the left one. */
  shadow: number;
  /** Strength of the glow behind the arms. */
  glow: number;
}

const LEFT_ARM: Stroke = {
  x1: 512,
  y1: 724,
  x2: 284,
  y2: 310,
  width: 190,
  gradient: [250, 230, 560, 800],
  stops: [
    ["#a78bfa", 0],
    ["#7270e4", 0.5],
    ["#3b36c9", 1],
  ],
};

const LEFT_LINE: Stroke = {
  x1: 429,
  y1: 724,
  x2: 237,
  y2: 300,
  width: 132,
  gradient: [201, 250, 451, 780],
  stops: [
    ["#ffffff", 0],
    ["#dce1ff", 0.5],
    ["#b9c2ff", 1],
  ],
};

const RIGHT_ARM: Stroke = {
  x1: 512,
  y1: 724,
  x2: 740,
  y2: 310,
  width: 190,
  gradient: [790, 230, 470, 800],
  stops: [
    ["#5eead4", 0],
    ["#38bdf8", 0.45],
    ["#5b5ff0", 1],
  ],
};

/** An upright bar whose gradient runs from just above its top to just below its foot. */
function bar(x: number, top: number, gradientTop: number, stops: Stroke["stops"]): Stroke {
  return { x1: x, y1: 740, x2: x, y2: top, width: 100, gradient: [x, gradientTop, x, 790], stops };
}

const BARS: readonly Stroke[] = [
  bar(563, 598, 560, [
    ["#6366f1", 0],
    ["#5452dd", 0.5],
    ["#4338ca", 1],
  ]),
  bar(683, 450, 420, [
    ["#38bdf8", 0],
    ["#4282ef", 0.5],
    ["#4f46e5", 1],
  ]),
  bar(803, 284, 250, [
    ["#5eead4", 0],
    ["#38bdf8", 0.5],
    ["#4f46e5", 1],
  ]),
];

const SHADOW = 0.55;
const GLOW = 0.45;

const lerp = (from: number, to: number, p: number) => from + (to - from) * p;

const clamp = (value: number) => Math.min(1, Math.max(0, value));

const ease = (p: number) => (p < 0.5 ? 4 * p ** 3 : 1 - (-2 * p + 2) ** 3 / 2);

/** How far a move that starts at `start` and takes `length` has come at time `t`, eased. */
const progress = (t: number, start: number, length: number) => ease(clamp((t - start) / length));

function blend(from: string, to: string, p: number): string {
  const channel = (hex: string, i: number) => Number.parseInt(hex.slice(i, i + 2), 16);
  const mixed = [1, 3, 5].map((i) => Math.round(lerp(channel(from, i), channel(to, i), p)));
  return `#${mixed.map((value) => value.toString(16).padStart(2, "0")).join("")}`;
}

function between(from: Stroke, to: Stroke, p: number): Stroke {
  const [x1, y1, x2, y2] = from.gradient;
  return {
    x1: lerp(from.x1, to.x1, p),
    y1: lerp(from.y1, to.y1, p),
    x2: lerp(from.x2, to.x2, p),
    y2: lerp(from.y2, to.y2, p),
    width: lerp(from.width, to.width, p),
    gradient: [
      lerp(x1, to.gradient[0], p),
      lerp(y1, to.gradient[1], p),
      lerp(x2, to.gradient[2], p),
      lerp(y2, to.gradient[3], p),
    ],
    stops: from.stops.map(([colour, offset], i) => {
      const [nextColour, nextOffset] = to.stops[i] ?? [colour, offset];
      return [blend(colour, nextColour, p), lerp(offset, nextOffset, p)];
    }),
  };
}

/** The logo at time `t`: the ribbon until 450, the rising bars around 1700, then the ribbon. */
export function poseAt(t: number): LogoPose {
  const last = BARS.length - 1;
  // The tallest bar leaves first and comes back last.
  const moved = BARS.map(
    (_, i) => progress(t, 450 + (last - i) * 90, 800) - progress(t, 2050 + i * 90, 750),
  );
  const furthest = Math.max(...moved);
  return {
    left: between(LEFT_ARM, LEFT_LINE, progress(t, 450, 850) - progress(t, 2150, 800)),
    bars: BARS.map((to, i) => between(RIGHT_ARM, to, moved[i] ?? 0)),
    folded: furthest < 0.0005,
    shadow: SHADOW * (1 - furthest),
    // One soft pulse as the ribbon closes again.
    glow: GLOW + 0.3 * Math.sin(Math.PI * clamp((t - 2850) / 700)),
  };
}

/** The logo itself. */
export const AT_REST: LogoPose = poseAt(0);

/** A drawn timeline of `end` units that plays for `ms` milliseconds. */
export interface Timeline {
  end: number;
  ms: number;
}

/** The sidebar's logo, each time Veyra opens. */
export const SIDEBAR_TIMELINE: Timeline = { end: 3000, ms: 4200 };
/** The large opening screen: the same moves, then the flight into the sidebar. */
export const OPENING_TIMELINE: Timeline = { end: 4200, ms: 4000 };

/** What the opening screen shows around the logo, each from 0 to 1. */
export interface OpeningPose {
  /** The logo appearing. */
  enter: number;
  /** The name appearing below it. */
  name: number;
  /** The logo on its way from the centre into the sidebar. */
  flight: number;
}

export function openingAt(t: number): OpeningPose {
  const flight = progress(t, 3450, 750);
  return {
    enter: progress(t, 0, 450),
    // The name is gone before the logo reaches the sidebar's own name.
    name: progress(t, 2800, 450) * Math.max(0, 1 - flight * 4),
    flight,
  };
}
