import { describe, expect, it } from "vitest";
import { alignClass } from "./DataList";

describe("DataList alignClass", () => {
  it("right-aligns flex cells with justify-end", () => {
    expect(alignClass("right")).toContain("justify-end");
    expect(alignClass("right")).toContain("tabular-nums");
  });
  it("centers flex cells with justify-center", () => {
    expect(alignClass("center")).toContain("justify-center");
  });
});
