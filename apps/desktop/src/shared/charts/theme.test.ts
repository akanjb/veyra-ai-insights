import { expect, it } from "vitest";

import { tokenValue } from "./theme";

it("reads the short colours of a production build in full", () => {
  expect(tokenValue(" #fff")).toBe("#ffffff");
  expect(tokenValue("#1aF")).toBe("#11aaFF");
  expect(tokenValue(" #5b3bd8 ")).toBe("#5b3bd8");
  expect(tokenValue("rgb(255 255 255 / 0.1)")).toBe("rgb(255 255 255 / 0.1)");
});
