import { describe, expect, it } from "vitest";
import { buildResolutionRequest } from "./presets";

describe("buildResolutionRequest", () => {
  it("maps tablet presets to virtual display requests", () => {
    expect(buildResolutionRequest("tablet_11", 60)).toEqual({
      width: 2388,
      height: 1668,
      refresh_rate: 60,
      position: "right",
    });
  });

  it("maps the fast preset to a low-bandwidth request", () => {
    expect(buildResolutionRequest("720p", 15)).toEqual({
      width: 1280,
      height: 720,
      refresh_rate: 15,
      position: "right",
    });
  });
});
