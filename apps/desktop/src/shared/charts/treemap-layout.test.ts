import { describe, expect, it } from "vitest";

import { boxLabel, treemapBoxes } from "./treemap-layout";

const area = { x: 0, y: 0, width: 560, height: 202 };
const SHARES = [38, 35, 11, 9.5, 6.5];
/** About the width of the interface font. */
const measure = (text: string, size: number) => text.length * size * 0.56;

describe("the boxes of a treemap", () => {
  it("fill the area in proportion, without overlap, the largest at the top left", () => {
    const boxes = treemapBoxes(SHARES, area);
    for (const [i, box] of boxes.entries()) {
      expect((box.width * box.height) / (560 * 202)).toBeCloseTo((SHARES[i] ?? 0) / 100, 6);
      expect(box.x + box.width).toBeLessThanOrEqual(560 + 1e-6);
      expect(box.y + box.height).toBeLessThanOrEqual(202 + 1e-6);
      for (const other of boxes.slice(i + 1)) {
        const apart =
          other.x >= box.x + box.width - 1e-6 ||
          box.x >= other.x + other.width - 1e-6 ||
          other.y >= box.y + box.height - 1e-6 ||
          box.y >= other.y + other.height - 1e-6;
        expect(apart).toBe(true);
      }
    }
    expect(boxes[0]).toMatchObject({ x: 0, y: 0 });
  });

  it("are wide enough for the names of smaller projects", () => {
    const names = ["veyra", "storefront", "docs-site", "ml-pipeline", "infra"];
    for (const width of [380, 490, 560, 820, 1300]) {
      for (const [i, box] of treemapBoxes(SHARES, { ...area, width }).entries()) {
        const name = names[i] ?? "";
        const label = boxLabel(box, name, ["4.8M · 11%", "11%"], measure);
        expect(label.name, `${name} at ${String(width)}`).not.toBeNull();
        expect(measure(name, label.name?.fontSize ?? 0)).toBeLessThanOrEqual(box.width - 20);
        expect(label.value, `value of ${name} at ${String(width)}`).not.toBeNull();
      }
    }
  });

  it("cope with no values, one and only zeros", () => {
    expect(treemapBoxes([], area)).toEqual([]);
    expect(treemapBoxes([5], area)).toEqual([area]);
    for (const box of treemapBoxes([0, 0, 0], area)) expect(box.width).toBeGreaterThan(0);
  });
});

describe("the text of a box", () => {
  const values = ["4.8M · 11%", "11%"];
  it("gives way step by step: a smaller name, a shorter value, then none", () => {
    expect(boxLabel({ width: 200, height: 80 }, "docs-site", values, measure)).toEqual({
      name: { fontSize: 12.5, width: 180 },
      value: "4.8M · 11%",
    });
    expect(boxLabel({ width: 78, height: 80 }, "docs-site", values, measure)).toEqual({
      name: { fontSize: 11, width: 58 },
      value: "11%",
    });
    expect(boxLabel({ width: 200, height: 36 }, "docs-site", values, measure).value).toBeNull();
    expect(boxLabel({ width: 40, height: 80 }, "docs-site", values, measure).name).toBeNull();
    expect(boxLabel({ width: 200, height: 20 }, "docs-site", values, measure).name).toBeNull();
  });
});
