import { describe, expect, it } from "vitest";

import { recordId } from "./record-id";

describe("recordId", () => {
  it("accepts only the ids of stored records", () => {
    expect(recordId("12")).toBe(12);
    for (const text of [undefined, "", "abc", "0", "-1", "1.5", "1e3", "0x1", "9007199254740993"])
      expect(recordId(text)).toBeNull();
  });
});
