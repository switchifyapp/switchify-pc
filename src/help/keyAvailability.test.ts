import { describe, expect, it } from "vitest";
import { keysNotLearned, switchInterfaceAdvice, switchKeyFromEvent, switchKeyLabel, switchKeyTypes, unavailableKeyReason } from "./keyAvailability";

describe("switchKeyLabel", () => {
  it("spells out controller buttons and leaves keys alone", () => {
    expect(switchKeyLabel("Gamepad1")).toBe("Gamepad 1");
    expect(switchKeyLabel("Gamepad8")).toBe("Gamepad 8");
    expect(switchKeyLabel("Space")).toBe("Space");
    expect(switchKeyLabel("F13")).toBe("F13");
  });
});

describe("switchKeyTypes", () => {
  it("counts keys that type or move the caret, but not function keys or gamepad buttons", () => {
    for (const key of ["Space", "Enter", "Backspace", "Tab", "ArrowLeft", "ArrowUp", "Home", "End", "Delete", "A", "Z", "0", "9"]) expect(switchKeyTypes(key)).toBe(true);
    for (const key of ["F1", "F12", "F13", "F24", "Gamepad1", "Gamepad8", "Escape", "Insert", "PageUp", "PageDown"]) expect(switchKeyTypes(key)).toBe(false);
  });
});

describe("switchKeyFromEvent", () => {
  it("names keys that read the same on every layout and platform", () => {
    for (const platform of ["windows", "macos"] as const) {
      expect(switchKeyFromEvent({ key: " ", code: "Space" }, platform)).toBe("Space");
      expect(switchKeyFromEvent({ key: "Enter", code: "Enter" }, platform)).toBe("Enter");
      expect(switchKeyFromEvent({ key: "ArrowUp", code: "ArrowUp" }, platform)).toBe("ArrowUp");
      expect(switchKeyFromEvent({ key: "Tab", code: "Tab" }, platform)).toBe("Tab");
      expect(switchKeyFromEvent({ key: "F13", code: "F13" }, platform)).toBe("F13");
    }
  });
  it("names letters and digits by layout on Windows, as its capture saves them", () => {
    // QWERTY.
    expect(switchKeyFromEvent({ key: "a", code: "KeyA" }, "windows")).toBe("A");
    expect(switchKeyFromEvent({ key: "A", code: "KeyA" }, "windows")).toBe("A");
    expect(switchKeyFromEvent({ key: "7", code: "Digit7" }, "windows")).toBe("7");
    // AZERTY: the key beside Tab types a.
    expect(switchKeyFromEvent({ key: "a", code: "KeyQ" }, "windows")).toBe("A");
    // QWERTZ: Z and Y swap.
    expect(switchKeyFromEvent({ key: "z", code: "KeyY" }, "windows")).toBe("Z");
  });
  it("never names a key that types punctuation on Windows by where it sits", () => {
    // AZERTY: a comma where QWERTY has M. Dvorak: an apostrophe where QWERTY has Q.
    expect(switchKeyFromEvent({ key: ",", code: "KeyM" }, "windows")).toBeNull();
    expect(switchKeyFromEvent({ key: "'", code: "KeyQ" }, "windows")).toBeNull();
    // A letter typed on a punctuation key.
    expect(switchKeyFromEvent({ key: "ü", code: "BracketLeft" }, "windows")).toBeNull();
  });
  it("names top-row keys by position on Windows, as their virtual keys follow it", () => {
    // AZERTY types symbols and accented letters there; a shifted digit too.
    expect(switchKeyFromEvent({ key: "&", code: "Digit1" }, "windows")).toBe("1");
    expect(switchKeyFromEvent({ key: "é", code: "Digit2" }, "windows")).toBe("2");
    expect(switchKeyFromEvent({ key: "!", code: "Digit1" }, "windows")).toBe("1");
  });
  it("names letters by position on Windows layouts that type other alphabets", () => {
    // Russian and Greek: the A key types ф and α, and its virtual key is A.
    expect(switchKeyFromEvent({ key: "ф", code: "KeyA" }, "windows")).toBe("A");
    expect(switchKeyFromEvent({ key: "α", code: "KeyA" }, "windows")).toBe("A");
    expect(switchKeyFromEvent({ key: "Ф", code: "KeyA" }, "windows")).toBe("A");
  });
  it("names letters and digits by position on macOS, as its capture saves them", () => {
    expect(switchKeyFromEvent({ key: "a", code: "KeyQ" }, "macos")).toBe("Q");
    expect(switchKeyFromEvent({ key: "z", code: "KeyY" }, "macos")).toBe("Y");
    expect(switchKeyFromEvent({ key: "&", code: "Digit1" }, "macos")).toBe("1");
  });
  it("keeps keypad digits apart from the top-row digits", () => {
    for (const platform of ["windows", "macos"] as const) {
      expect(switchKeyFromEvent({ key: "1", code: "Numpad1" }, platform)).toBe("Numpad1");
    }
  });
  it("reads keypad Enter as Enter on Windows only", () => {
    expect(switchKeyFromEvent({ key: "Enter", code: "NumpadEnter" }, "windows")).toBe("Enter");
    expect(switchKeyFromEvent({ key: "Enter", code: "NumpadEnter" }, "macos")).toBe("NumpadEnter");
  });
  it("names keypad keys with Num Lock off as the keys Windows saves them as", () => {
    expect(switchKeyFromEvent({ key: "End", code: "Numpad1" }, "windows")).toBe("End");
    expect(switchKeyFromEvent({ key: "ArrowUp", code: "Numpad8" }, "windows")).toBe("ArrowUp");
    expect(switchKeyFromEvent({ key: "Home", code: "Numpad7" }, "windows")).toBe("Home");
    expect(switchKeyFromEvent({ key: "End", code: "Numpad1" }, "macos")).toBe("Numpad1");
  });
  it("falls back to the code for anything else on macOS", () => {
    expect(switchKeyFromEvent({ key: "7", code: "Numpad7" }, "macos")).toBe("Numpad7");
    expect(switchKeyFromEvent({ key: ",", code: "Comma" }, "macos")).toBe("Comma");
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
