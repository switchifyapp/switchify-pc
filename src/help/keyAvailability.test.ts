import { describe, expect, it } from "vitest";
import { keysNotLearned, switchInterfaceAdvice, switchKeyLabel, unavailableKeyReason } from "./keyAvailability";

describe("switchKeyLabel", () => {
  it("spells out controller buttons and leaves keys alone", () => {
    expect(switchKeyLabel("Gamepad1")).toBe("Gamepad 1");
    expect(switchKeyLabel("Gamepad8")).toBe("Gamepad 8");
    expect(switchKeyLabel("Space")).toBe("Space");
    expect(switchKeyLabel("F13")).toBe("F13");
  });
});

describe("unavailableKeyReason", () => {
  it("names the Windows F12 reservation", () => {
    expect(unavailableKeyReason("F12", "windows")).toMatch(/Windows reserves F12/);
  });
  it("names the macOS function key limit", () => {
    expect(unavailableKeyReason("F21", "macos")).toMatch(/macOS has no F21 key/);
    expect(unavailableKeyReason("F24", "macos")).toMatch(/F20 or lower/);
  });
  it("does not blame the platform for keys it supports", () => {
    expect(unavailableKeyReason("F12", "macos")).toMatch(/Learn another key/);
    expect(unavailableKeyReason("F21", "windows")).toMatch(/Learn another key/);
    expect(unavailableKeyReason("Space", "windows")).toMatch(/Learn another key/);
  });
});

describe("switchInterfaceAdvice", () => {
  it("never recommends keys the platform cannot capture", () => {
    const reserved = "Mouse-click modes can't be learned. Assigned keys stay reserved while Switchify runs. If your interface can be programmed, choose";
    expect(switchInterfaceAdvice("macos")).toEqual({ about: "switch interfaces", summary: "Use your interface's keyboard or gamepad mode.", detail: `${reserved} F13 to F20 or a gamepad button.` });
    expect(switchInterfaceAdvice("windows").detail).toBe(`${reserved} F13 or higher or a gamepad button.`);
  });
});

describe("keysNotLearned", () => {
  it("warns about each platform's gap before learning", () => {
    expect(keysNotLearned("windows")).toMatch(/F12/);
    expect(keysNotLearned("macos")).toMatch(/F21 to F24/);
    expect(keysNotLearned("linux")).toBeNull();
  });
});
