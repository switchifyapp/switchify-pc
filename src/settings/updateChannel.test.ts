import { describe, expect, it } from "vitest";
import { effectiveUpdateChannel, updateChannelLabel } from "./updateChannel";

describe("update channel", () => {
  it("follows the running build until one is chosen", () => {
    expect(effectiveUpdateChannel(null, "1.25.1")).toBe("stable");
    expect(effectiveUpdateChannel(null, "1.26.0-rc.1")).toBe("prerelease");
    expect(effectiveUpdateChannel(null, "1.26.0+build-7")).toBe("stable");
    expect(effectiveUpdateChannel("stable", "1.26.0-rc.1")).toBe("stable");
    expect(effectiveUpdateChannel("prerelease", "1.25.1")).toBe("prerelease");
  });

  it("names each channel", () => {
    expect(updateChannelLabel("stable")).toBe("Stable");
    expect(updateChannelLabel("prerelease")).toBe("Pre-release");
  });
});
