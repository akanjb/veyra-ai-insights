import { describe, expect, it } from "vitest";

import { pageFor } from "./navigation";

describe("page of a path", () => {
  it("covers pages and the detail pages of lists", () => {
    expect(pageFor("/").title).toBe("Overview");
    expect(pageFor("/cost").title).toBe("Cost");
    expect(pageFor("/projects/7").title).toBe("Projects");
    expect(pageFor("/sessions/12").title).toBe("Sessions");
  });

  it("gives an unknown path a neutral heading without filters or export", () => {
    for (const path of ["/nope", "/costly", "/cost/7", "/projectsx"]) {
      expect(pageFor(path)).toMatchObject({ to: null, title: "Page not found", scoped: false });
    }
  });
});
