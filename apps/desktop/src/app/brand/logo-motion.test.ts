import { describe, expect, it } from "vitest";

import icon from "../../../../../src-tauri/app-icon.svg?raw";
import {
  AT_REST,
  OPENING_TIMELINE,
  SIDEBAR_TIMELINE,
  openingAt,
  poseAt,
  type LogoPose,
} from "./logo-motion";

const ends = (stroke: LogoPose["left"]) =>
  `M${String(stroke.x2)} ${String(stroke.y2)} L${String(stroke.x1)} ${String(stroke.y1)}`;

describe("the logo's motion", () => {
  it("starts and ends with the logo", () => {
    expect(AT_REST.folded).toBe(true);
    for (const { end } of [SIDEBAR_TIMELINE, OPENING_TIMELINE]) {
      const last = poseAt(end);
      expect(last.left).toEqual(AT_REST.left);
      expect(last.bars).toEqual(AT_REST.bars);
      expect(last.folded).toBe(true);
    }
  });

  it("splits the right arm into three rising bars in between", () => {
    const { bars, folded, shadow } = poseAt(1700);
    expect(folded).toBe(false);
    expect(shadow).toBeCloseTo(0);
    expect(bars.every((bar) => bar.x1 === bar.x2)).toBe(true);
    const tops = bars.map((bar) => bar.y2);
    expect(tops).toEqual([...tops].sort((a, b) => b - a));
  });

  it("rests as the app icon is drawn", () => {
    expect(icon).toContain(ends(AT_REST.left));
    const arm = AT_REST.bars.at(-1);
    expect(arm && icon.includes(`M${String(arm.x1)} ${String(arm.y1)} L${String(arm.x2)}`)).toBe(
      true,
    );
  });

  it("shows the name only while the logo is in the centre", () => {
    expect(openingAt(0)).toEqual({ enter: 0, name: 0, flight: 0 });
    expect(openingAt(3300)).toEqual({ enter: 1, name: 1, flight: 0 });
    expect(openingAt(OPENING_TIMELINE.end)).toEqual({ enter: 1, name: 0, flight: 1 });
  });
});
