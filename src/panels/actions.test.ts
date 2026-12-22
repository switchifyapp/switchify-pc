import { describe, expect, it } from "vitest";
import { actionIcon, actionProblem, canChain, canonicalKey, chordFromEvent, defaultLabel, describeAction, keyAction, keysRepeat, panelProblems, repeatProblem, searchActions } from "./actions";
import type { CustomPanel, PanelActionEntry } from "../types";

const catalogue: PanelActionEntry[] = [
  { id: "command.copy", name: "Copy", category: "editing", categoryLabel: "Editing", keywords: ["clipboard", "ctrl c"], action: { type: "command", command: "copy" }, needsPoint: false },
  { id: "command.switchNext", name: "Switch app forward", category: "windows", categoryLabel: "Apps and windows", keywords: ["alt tab", "application"], action: { type: "command", command: "switchNext" }, needsPoint: false },
  { id: "key", name: "Press keys", category: "typing", categoryLabel: "Typing", keywords: ["shortcut"], action: { type: "key", keys: [] }, parameter: { kind: "keys", min: 1, max: 4 }, needsPoint: false },
];

const panel = (id: string, name: string): CustomPanel => ({ id, version: 1, name, description: "", rows: [[{ label: "Back", action: { type: "back" }, span: 1 }]] });

describe("panel action helpers", () => {
  it("matches key presets in every mode and falls back to generic keys and text", () => {
    const entries: PanelActionEntry[] = [
      { ...catalogue[2], icon: "Keyboard" },
      { ...catalogue[0], action: { type: "key", keys: ["ArrowUp"] }, icon: "ArrowUp" },
      { ...catalogue[0], action: { type: "text", text: "" }, parameter: { kind: "text", maxChars: 200 }, icon: "TextCursorInput" },
    ];
    for (const mode of ["once", "repeat", "hold"] as const) {
      expect(actionIcon(keyAction(["ArrowUp"], mode), entries)).toBe("ArrowUp");
    }
    expect(actionIcon(keyAction(["Ctrl", "ArrowUp"], "repeat"), entries)).toBe("Keyboard");
    expect(actionIcon({ type: "text", text: "Hello" }, entries)).toBe("TextCursorInput");
    expect(actionIcon({ type: "sequence", steps: entries.map((entry) => entry.action) }, entries)).toBe("ListOrdered");
  });

  it("uses the native click icons for imported combinations outside the library", () => {
    const entries: PanelActionEntry[] = [
      { ...catalogue[0], action: { type: "click", button: "left", count: 2 }, icon: "MousePointerClick" },
      { ...catalogue[0], action: { type: "click", button: "right", count: 1 }, icon: "Mouse" },
    ];
    expect(actionIcon({ type: "click", button: "middle", count: 1 }, entries)).toBe("MousePointerClick");
    expect(actionIcon({ type: "click", button: "right", count: 3 }, entries)).toBe("Mouse");
  });

  it("names keys the backend can press and rejects the rest", () => {
    expect(canonicalKey(" ")).toBe("Space");
    expect(canonicalKey("a")).toBe("A");
    expect(canonicalKey("Control")).toBe("Ctrl");
    expect(canonicalKey("é")).toBeNull();
    expect(canonicalKey("ı")).toBeNull();
    expect(canonicalKey("ſ")).toBeNull();
    expect(canonicalKey("=")).toBeNull();
    expect(chordFromEvent({ key: "s", ctrlKey: true, altKey: false, shiftKey: false, metaKey: false })).toEqual(["Ctrl", "S"]);
    expect(chordFromEvent({ key: "Control", ctrlKey: true, altKey: false, shiftKey: false, metaKey: false })).toBeNull();
    expect(chordFromEvent({ key: "!", code: "Digit1", ctrlKey: false, altKey: false, shiftKey: true, metaKey: false })).toEqual(["Shift", "1"]);
    expect(chordFromEvent({ key: "Tab", ctrlKey: false, altKey: false, shiftKey: false, metaKey: false })).toEqual(["Tab"]);
  });

  it("lets only a lone navigation key repeat, as the backend does", () => {
    for (const keys of [["Tab"], ["Shift", "Tab"], ["Ctrl", "Backspace"], ["ArrowDown"], ["PageUp"]]) expect(keysRepeat(keys)).toBe(true);
    for (const keys of [["Enter"], ["Space"], ["A"], ["Alt", "Tab"], ["Meta", "ArrowLeft"], ["ArrowUp", "ArrowDown"]]) expect(keysRepeat(keys)).toBe(false);
    expect(keyAction(["Tab"], "repeat")).toEqual({ type: "key", keys: ["Tab"], repeat: true });
    expect(keyAction(["Tab"], "once")).toEqual({ type: "key", keys: ["Tab"] });
    expect(keyAction(["Enter"], "repeat")).toEqual({ type: "key", keys: ["Enter"] });
  });

  it("only offers chaining for a single middle click", () => {
    for (const count of [1, 2, 3]) {
      expect(canChain({ type: "click", button: "middle", count })).toBe(count === 1);
      expect(canChain({ type: "click", button: "left", count })).toBe(true);
    }
  });

  it("reports what stops an action from being saved", () => {
    const panels = [panel("a", "A"), panel("b", "B")];
    expect(actionProblem({ type: "key", keys: [] }, panels, "a")).toMatch(/Press the keys/);
    expect(actionProblem({ type: "key", keys: ["Ctrl", "Shift"] }, panels, "a")).toMatch(/Add a key/);
    expect(actionProblem({ type: "key", keys: ["Ctrl", "S"] }, panels, "a")).toBeNull();
    expect(actionProblem({ type: "key", keys: ["Ctrl", "S"], repeat: true }, panels, "a")).toBe(repeatProblem);
    expect(actionProblem({ type: "key", keys: ["Tab"], repeat: true }, panels, "a")).toBeNull();
    expect(actionProblem({ type: "text", text: "" }, panels, "a")).toMatch(/Type the text/);
    expect(actionProblem({ type: "text", text: "\u0000" }, panels, "a")).toMatch(/control characters/);
    expect(actionProblem({ type: "text", text: "x".repeat(201) }, panels, "a")).toMatch(/200 characters/);
    expect(actionProblem({ type: "openCustomPanel", id: "" }, panels, "a")).toMatch(/Choose the panel/);
    expect(actionProblem({ type: "openCustomPanel", id: "a" }, panels, "a")).toMatch(/cannot open itself/);
    expect(actionProblem({ type: "openCustomPanel", id: "zzz" }, panels, "a")).toMatch(/no longer exists/);
    expect(actionProblem({ type: "openCustomPanel", id: "b" }, panels, "a")).toBeNull();
    expect(actionProblem({ type: "back" }, panels, "a")).toBeNull();
  });

  it("labels and describes actions like the backend", () => {
    const panels = [panel("b", "Board")];
    expect(defaultLabel({ type: "key", keys: ["Ctrl", "S"] }, catalogue, panels)).toBe("Ctrl+S");
    expect(defaultLabel({ type: "text", text: "Good morning everyone" }, catalogue, panels)).toBe("Good morning");
    expect(defaultLabel({ type: "command", command: "copy" }, catalogue, panels)).toBe("Copy");
    expect(defaultLabel({ type: "openCustomPanel", id: "b" }, catalogue, panels)).toBe("Board");
    expect(defaultLabel({ type: "close" }, catalogue, panels)).toBe("Close");
    expect(defaultLabel({ type: "myPanels" }, catalogue, panels)).toBe("My panels");
    expect(defaultLabel({ type: "setting", setting: { keyboardLayout: "simpleQwerty" } }, catalogue, panels)).toBe("Simple QWERTY");
    const open: PanelActionEntry[] = [{ id: "panel.open", name: "Open a panel", category: "panels", categoryLabel: "Panels and menus", keywords: [], action: { type: "openCustomPanel", id: "" }, parameter: { kind: "panel", choices: [{ id: "menu.editing", name: "Editing", action: { type: "openPanel", panel: { menu: "editing" } } }] }, needsPoint: false }];
    expect(defaultLabel({ type: "openPanel", panel: { menu: "editing" } }, open, panels)).toBe("Editing");
    expect(describeAction({ type: "openPanel", panel: { menu: "editing" } }, open, panels)).toBe("Open Editing");
    // A saved alias names the panel it opens.
    const home: PanelActionEntry[] = [{ ...open[0], parameter: { kind: "panel", choices: [{ id: "menu.home", name: "Home", icon: "House", action: { type: "openPanel", panel: { menu: "home" } }, aliases: [{ type: "openPanel", panel: { menu: "more" } }] }] } }];
    expect(defaultLabel({ type: "openPanel", panel: { menu: "more" } }, home, panels)).toBe("Home");
    expect(actionIcon({ type: "openPanel", panel: { menu: "more" } }, home)).toBe("House");
    // Names come from the catalogue alone; without it the tile is just a panel.
    expect(defaultLabel({ type: "openPanel", panel: { menu: "editing" } }, [], panels)).toBe("Panel");
    expect(describeAction({ type: "key", keys: ["Ctrl", "ArrowUp"] }, catalogue, panels)).toBe("Press Ctrl + Up Arrow");
    expect(describeAction({ type: "text", text: "Hi" }, catalogue, panels)).toBe('Type "Hi"');
    expect(describeAction({ type: "openCustomPanel", id: "b" }, catalogue, panels)).toBe("Open Board");
    expect(describeAction({ type: "click", button: "left", count: 3 }, [], panels)).toBe("Click the left button 3 times");
    expect(describeAction({ type: "click", button: "middle", count: 1 }, [], panels)).toBe("Click the middle button once");
  });

  it("searches every word across name, category and keywords", () => {
    expect(searchActions(catalogue, "").length).toBe(3);
    expect(searchActions(catalogue, "CLIPBOARD").map((entry) => entry.id)).toEqual(["command.copy"]);
    expect(searchActions(catalogue, "alt tab").map((entry) => entry.id)).toEqual(["command.switchNext"]);
    expect(searchActions(catalogue, "apps forward").map((entry) => entry.id)).toEqual(["command.switchNext"]);
    expect(searchActions(catalogue, "nothing here")).toEqual([]);
  });

  it("finds every problem on a panel by field", () => {
    const other = panel("other", "Taken");
    const draft: CustomPanel = {
      id: "me", version: 1, name: " taken ", description: "",
      rows: [
        [{ label: "", action: { type: "back" }, span: 1 }, { label: "Keys", action: { type: "key", keys: [] }, span: 1 }],
        [],
      ],
    };
    const problems = panelProblems(draft, [other, draft]);
    expect(problems.name).toBe("Panel names must be unique.");
    expect(problems["tile-0-0"]).toBe("Give the tile a label.");
    expect(problems["tile-0-1"]).toMatch(/Press the keys/);
    expect(problems["row-1"]).toMatch(/Add a tile/);
    expect(Object.keys(panelProblems(panel("ok", "Ok"), [other]))).toEqual([]);
    // A built-in menu keeps its way out; Home keeps Close; its name need not be unique.
    const home: CustomPanel = { id: "builtin-home", version: 1, name: "Taken", description: "", rows: [[{ label: "Back", action: { type: "back" }, span: 1 }]] };
    expect(panelProblems(home, [other], "home").rows).toMatch(/Home keeps a Close/);
    expect(panelProblems(home, [other], "home").name).toBeUndefined();
    const closes = { ...home, rows: [[{ label: "Close menu", action: { type: "close" as const }, span: 1 }]] };
    expect(panelProblems(closes, [], "home").rows).toMatch(/Home keeps Scanning/);
    expect(panelProblems({ ...closes, rows: [[...closes.rows[0], { label: "Scanning", action: { type: "openPanel" as const, panel: { menu: "scanning" as const } }, span: 1 }]] }, [], "home").rows).toBeUndefined();
    expect(panelProblems({ ...home, rows: [[{ label: "Copy", action: { type: "command", command: "copy" }, span: 1 }]] }, [], "editing").rows).toMatch(/Back or Close/);
    expect(Object.keys(panelProblems(home, [], "editing"))).toEqual([]);
  });
});
