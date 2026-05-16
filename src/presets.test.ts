import { describe, expect, it } from "vitest";
import { buildResolutionRequest } from "./presets";

describe("buildResolutionRequest", () => {
  it("maps iPad presets to virtual display requests", () => {
    expect(buildResolutionRequest("ipad_11", 60)).toEqual({
      width: 2388,
      height: 1668,
      refresh_rate: 60,
      position: "right",
    });
  });
});
