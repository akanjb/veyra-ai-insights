import type { Timeline } from "./logo-motion";

/** Whether the user asked their system for less motion. */
export function prefersStill(): boolean {
  return matchMedia("(prefers-reduced-motion: reduce)").matches;
}

/**
 * Calls `frame` with the time on the timeline until its end, then `onEnd`. Nothing runs
 * afterwards. Returns a function that stops early, without calling `onEnd`.
 */
export function play(
  { end, ms }: Timeline,
  frame: (t: number) => void,
  onEnd?: () => void,
): () => void {
  const started = performance.now();
  let next = 0;
  const step = (now: number) => {
    const t = Math.min(Math.max(0, now - started) * (end / ms), end);
    frame(t);
    if (t < end) next = requestAnimationFrame(step);
    else onEnd?.();
  };
  frame(0);
  next = requestAnimationFrame(step);
  return () => {
    cancelAnimationFrame(next);
  };
}
