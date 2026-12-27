import type { CustomPanel, PanelAction, PanelActionEntry, PanelCell, PanelChoice } from "../types";

export function newTile(label = "Back", action: PanelAction = { type: "back" }): PanelCell {
  return { label, action, span: 1, showIcon: true };
}

export const maxSteps = 8;
const standaloneCommands = new Set(["volumeUp", "volumeDown", "dictation", "shutDown", "restart"]);

export function canChain(action: PanelAction) {
  switch (action.type) {
    case "key": return !action.repeat && !action.hold;
    case "command": return !standaloneCommands.has(action.command);
    case "click": return action.button !== "middle" || action.count === 1;
    case "text":
    case "scroll": return true;
    case "sequence":
    case "setting":
    case "openPanel":
    case "openCustomPanel":
    case "prediction":
    case "predictions":
    case "myPanels":
    case "hidePanel":
    case "pause":
    case "reverse":
    case "display":
    case "back":
    case "close": return false;
    default: { const unhandled: never = action; return unhandled; }
  }
}

// Rust counts Unicode scalar values. HTML maxlength counts UTF-16 code units.
export function limitCharacters(value: string, limit: number) {
  return Array.from(value).slice(0, limit).join("");
}

const maxPanelNameChars = 50;
const maxPanelDescriptionChars = 200;
export const maxLabelChars = 40;
export const maxTextChars = 200;
export const maxChordKeys = 4;
export const maxRows = 12;
/** Rows a native panel takes below its keys, so it stays on screen. */
export const maxExtraRows = 4;
/** Columns a native panel takes beside its keys, and tiles in each. */
export const maxExtraColumns = 2;
export const maxColumnTiles = 6;

/** Problems with the columns beside a native panel's keys, keyed like
 *  `panelProblems`: `columns`, `column-N` and `ctile-N-M`. */
export function columnProblems(columns: PanelCell[][], panels: CustomPanel[], self: string): Record<string, string> {
  const problems: Record<string, string> = {};
  if (columns.length > maxExtraColumns) problems.columns = `A panel takes up to ${maxExtraColumns} extra columns.`;
  columns.forEach((column, columnIndex) => {
    if (column.length === 0) problems[`column-${columnIndex}`] = "Add a tile to this column or remove the column.";
    else if (column.length > maxColumnTiles) problems[`column-${columnIndex}`] = `A column holds up to ${maxColumnTiles} tiles.`;
    column.forEach((cell, cellIndex) => {
      const problem = cellProblem(cell, panels, self);
      if (problem) problems[`ctile-${columnIndex}-${cellIndex}`] = problem;
    });
  });
  return problems;
}
export const maxTilesPerRow = 8;
export const maxSpan = 4;

export const modifierKeys = ["Ctrl", "Alt", "Shift", "Meta"];
const arrowKeys = ["ArrowUp", "ArrowDown", "ArrowLeft", "ArrowRight"];
/** Keys that type or edit text, besides letters and digits. */
export const textEditingKeys = ["Space", "Enter", "Tab", "Backspace", "Delete", ...arrowKeys, "Home", "End"];
const repeatingKeys = [...arrowKeys, "Tab", "Backspace", "Delete", "PageUp", "PageDown"];
export const repeatProblem = "Only an arrow, Tab, Backspace, Delete, Page Up or Page Down can repeat, and not with Alt or the Windows or Command key.";

/** Whether a key tile with these keys can repeat: one arrow, Tab, Backspace,
 *  Delete, Page Up or Page Down, with Shift or Ctrl at most. Mirrors
 *  `KeyPress::repeat_key`. */
export function keysRepeat(keys: string[]) {
  if (keys.includes("Alt") || keys.includes("Meta")) return false;
  const pressed = keys.filter((key) => !modifierKeys.includes(key));
  return pressed.length === 1 && repeatingKeys.includes(pressed[0]);
}

export function canHoldKey(keys: readonly string[]) {
  return keys.length === 1 && !modifierKeys.includes(keys[0]);
}

/** Omit inactive options so plain key tiles still save as before. */
export function keyAction(keys: string[], mode: "once" | "repeat" | "hold"): PanelAction {
  if (mode === "hold" && canHoldKey(keys)) return { type: "key", keys, hold: true };
  if (mode === "repeat" && keysRepeat(keys)) return { type: "key", keys, repeat: true };
  return { type: "key", keys };
}
const namedKeys = new Set([...textEditingKeys, "Escape", "PageUp", "PageDown", ...modifierKeys, ...Array.from({ length: 12 }, (_, index) => `F${index + 1}`)]);
/** Whether the backend knows a key by this name, other than a letter or digit. */
export function isNamedKey(key: string) {
  return namedKeys.has(key);
}
// The letter or top-row digit a physical key code names ("KeyA" is "A",
// "Digit1" is "1"), or null for any other key.
export function letterOrDigitFromCode(code: string): string | null {
  const bare = /^(?:Key([A-Z])|Digit([0-9]))$/.exec(code);
  return bare ? (bare[1] ?? bare[2]) : null;
}
const friendlyKeys: Record<string, string> = { ArrowUp: "Up Arrow", ArrowDown: "Down Arrow", ArrowLeft: "Left Arrow", ArrowRight: "Right Arrow", Meta: "Command / Windows" };

/** Whether a key name is a letter or digit, as the backend names them ("A", "7"). */
export function isLetterOrDigitKey(key: string) {
  return /^[A-Z0-9]$/.test(key);
}
/** The key name the backend knows for a DOM key, or null for one it cannot press. */
export function canonicalKey(key: string): string | null {
  const aliases: Record<string, string> = { " ": "Space", Esc: "Escape", Control: "Ctrl", OS: "Meta" };
  const canonical = aliases[key] ?? key;
  if (namedKeys.has(canonical)) return canonical;
  // ASCII only, before uppercasing: the Turkish dotless ı and the long ſ
  // uppercase to I and S, which are not the keys pressed.
  return /^[a-z0-9]$/i.test(canonical) ? canonical.toUpperCase() : null;
}

export function friendlyKey(key: string) {
  return friendlyKeys[key] ?? key;
}

/** A chord from a keydown: the modifiers held, then the key. A modifier on
 *  its own is not a chord yet (the key is still to come), so it is null. The
 *  physical key code stands in when Shift turned a digit into a symbol. */
export function chordFromEvent(event: { key: string; code?: string; ctrlKey: boolean; altKey: boolean; shiftKey: boolean; metaKey: boolean }): string[] | null {
  const pressed = canonicalKey(event.key) ?? (event.code ? letterOrDigitFromCode(event.code) : null);
  if (!pressed || modifierKeys.includes(pressed)) return null;
  const modifiers = [event.ctrlKey && "Ctrl", event.altKey && "Alt", event.shiftKey && "Shift", event.metaKey && "Meta"].filter((key): key is string => Boolean(key));
  return [...new Set([...modifiers, pressed])].slice(0, maxChordKeys);
}

/** Why an action cannot be saved yet, or null. Mirrors the backend's rules. */
export function actionProblem(action: PanelAction, panels: CustomPanel[], self: string): string | null {
  switch (action.type) {
    case "sequence":
      if (action.steps.length < 2 || action.steps.length > maxSteps) return `Choose between 2 and ${maxSteps} actions.`;
      for (const [index, step] of action.steps.entries()) {
        const problem = canChain(step) ? actionProblem(step, panels, self) : "This action must run on its own.";
        if (problem) return `Action ${index + 1}: ${problem}`;
      }
      return null;
    case "key":
      if (action.keys.length === 0) return "Press the keys this tile should press.";
      if (action.keys.every((key) => modifierKeys.includes(key))) return "Add a key to press with the modifiers.";
      if (action.hold && (action.repeat || !canHoldKey(action.keys))) return "Hold one key on its own with Repeat turned off.";
      if (action.repeat && !keysRepeat(action.keys)) return repeatProblem;
      return null;
    case "text": {
      if (action.text === "") return "Type the text this tile should type.";
      const characters = Array.from(action.text);
      if (characters.some((character) => character !== "\n" && character !== "\t" && /\p{Cc}/u.test(character))) return "Text may not contain control characters.";
      if (characters.length > maxTextChars) return `Text uses ${maxTextChars} characters or fewer.`;
      return null;
    }
    case "openCustomPanel":
      if (action.id === "") return "Choose the panel this tile opens.";
      if (action.id === self) return "A panel cannot open itself.";
      if (!panels.some((panel) => panel.id === action.id)) return "That panel no longer exists.";
      return null;
    default:
      return null;
  }
}

/** The built-in panels and menus a tile can open, as the backend lists them. */
export function panelChoices(catalogue: PanelActionEntry[]): PanelChoice[] {
  for (const entry of catalogue) if (entry.parameter?.kind === "panel") return entry.parameter.choices;
  return [];
}

/** Whether the action opens this choice: its own action or a saved alias of it. */
export function choiceOpens(choice: PanelChoice, action: PanelAction) {
  return sameAction(choice.action, action) || (choice.aliases ?? []).some((alias) => sameAction(alias, action));
}

/** Whether the action opens a panel: a built-in one or one of the user's. */
export function opensPanel(action: PanelAction): action is Extract<PanelAction, { type: "openPanel" | "openCustomPanel" }> {
  return action.type === "openPanel" || action.type === "openCustomPanel";
}

function openedChoice(action: PanelAction, catalogue: PanelActionEntry[]) {
  return panelChoices(catalogue).find((choice) => choiceOpens(choice, action));
}

function catalogueEntry(action: PanelAction, catalogue: PanelActionEntry[]) {
  return catalogue.find((entry) => entry.action.type === action.type && sameAction(entry.action, action));
}

export function customPanelIcon(catalogue: PanelActionEntry[]) {
  return catalogue.find((entry) => entry.parameter?.kind === "panel")?.icon;
}

export function actionIcon(action: PanelAction, catalogue: PanelActionEntry[]) {
  switch (action.type) {
    case "sequence": return "ListOrdered";
    case "openCustomPanel": return customPanelIcon(catalogue);
    case "openPanel": return openedChoice(action, catalogue)?.icon;
    case "key": {
      const preset = catalogue.find(({ action: candidate, parameter }) =>
        !parameter && candidate.type === "key" && candidate.keys.length === action.keys.length &&
        candidate.keys.every((key, index) => key === action.keys[index]));
      return preset?.icon ?? catalogue.find((entry) => entry.parameter?.kind === "keys")?.icon;
    }
    case "text": return catalogue.find((entry) => entry.parameter?.kind === "text")?.icon;
    case "click": {
      // Files can also contain middle and triple clicks. Native tiles use
      // the right-click or double-click glyph for these extra combinations.
      const exact = catalogueEntry(action, catalogue);
      if (exact) return exact.icon;
      return catalogueEntry(action.button === "right"
        ? { type: "click", button: "right", count: 1 }
        : { type: "click", button: "left", count: 2 }, catalogue)?.icon;
    }
    default: return catalogueEntry(action, catalogue)?.icon;
  }
}

/** The name of the panel an action opens, or null when it opens none or one
 *  that no longer exists. */
export function openedPanelName(action: PanelAction, catalogue: PanelActionEntry[], panels: CustomPanel[]): string | null {
  if (action.type === "openCustomPanel") return panels.find((panel) => panel.id === action.id)?.name ?? null;
  if (action.type === "openPanel") return openedChoice(action, catalogue)?.name ?? null;
  return null;
}

/** The default tile label for an action, as the backend names it: short,
 *  since the library's names say more than fits on a tile. */
export function defaultLabel(action: PanelAction, catalogue: PanelActionEntry[], panels: CustomPanel[]): string {
  switch (action.type) {
    case "sequence": return `${action.steps.length} actions`;
    case "key": return action.keys.join("+");
    case "text": return limitCharacters(action.text.replace(/\s/g, " "), 12);
    case "openCustomPanel":
    case "openPanel": return openedPanelName(action, catalogue, panels) ?? "Panel";
    case "close": return "Close";
    case "myPanels": return "My panels";
    case "setting": {
      if (typeof action.setting === "object") return { qwerty: "QWERTY", simpleQwerty: "Simple QWERTY", commonLetters: "Common letters" }[action.setting.keyboardLayout];
      const entry = catalogueEntry(action, catalogue);
      return entry?.name ?? "Setting";
    }
    default: {
      const entry = catalogueEntry(action, catalogue);
      return entry?.name ?? action.type;
    }
  }
}

/** What a tile does, in words, for the inspector and screen readers. */
export function describeAction(action: PanelAction, catalogue: PanelActionEntry[], panels: CustomPanel[]): string {
  switch (action.type) {
    case "sequence": return action.steps.map((step) => describeAction(step, catalogue, panels)).join(", then ");
    case "click": return `Click the ${action.button} button ${action.count === 1 ? "once" : `${action.count} times`}`;
    case "key":
      if (action.hold && action.keys.length) return "Hold " + friendlyKey(action.keys[0]) + " until a switch stops it";
      return action.keys.length ? `Press ${action.keys.map(friendlyKey).join(" + ")}${action.repeat ? ", repeating until a switch is pressed" : ""}` : "Press keys (none chosen yet)";
    case "text": return action.text ? `Type "${action.text}"` : "Type text (none yet)";
    case "openCustomPanel":
    case "openPanel": {
      const name = openedPanelName(action, catalogue, panels);
      return name ? `Open ${name}` : "Open a panel (none chosen yet)";
    }
    default: return defaultLabel(action, catalogue, panels);
  }
}

export function sameAction(left: PanelAction, right: PanelAction) {
  return JSON.stringify(left) === JSON.stringify(right);
}

/** Every word of the query must match the name, category, keywords or id. */
export function searchActions(catalogue: PanelActionEntry[], query: string) {
  const words = query.toLowerCase().split(/\s+/).filter(Boolean);
  if (words.length === 0) return catalogue;
  return catalogue.filter((entry) => {
    const haystack = `${entry.name} ${entry.categoryLabel} ${entry.keywords.join(" ")} ${entry.id}`.toLowerCase();
    return words.every((word) => haystack.includes(word));
  });
}

/** Problems with the whole panel, keyed by field: `name`, `rows`, or `tile-r-c`.
 *  A built-in menu (`builtinKind` set) keeps its name and must keep a way out.
 *  Extra rows below a native panel's keys (`extras`) have no name, may be
 *  none at all, and are few. */
export function panelProblems(panel: CustomPanel, panels: CustomPanel[], builtinKind?: string, extras = false): Record<string, string> {
  const problems: Record<string, string> = {};
  const name = panel.name.trim();
  if (extras) { /* The panel's own name stays. */ }
  else if (name === "") problems.name = "Give the panel a name.";
  else if (Array.from(name).length > maxPanelNameChars) problems.name = `Panel names use ${maxPanelNameChars} characters or fewer.`;
  else if (!builtinKind && panels.some((other) => other.id !== panel.id && other.name.trim().toLowerCase() === name.toLowerCase())) problems.name = "Panel names must be unique.";
  if (!extras && !builtinKind && Array.from(panel.description.trim()).length > maxPanelDescriptionChars) {
    problems.description = `Descriptions use ${maxPanelDescriptionChars} characters or fewer.`;
  }
  if (builtinKind) {
    const actions = panel.rows.flat().map((cell) => cell.action.type);
    if (!actions.some((type) => type === "back" || type === "close")) problems.rows = "Keep a Back or Close tile so the menu can be left.";
    else if (builtinKind === "home" && !actions.includes("close")) problems.rows = "Home keeps a Close tile, which ends scanning.";
    else if (builtinKind === "home" && !panel.rows.flat().some((cell) => cell.action.type === "openPanel" && typeof cell.action.panel === "object" && cell.action.panel.menu === "scanning")) problems.rows = "Home keeps Scanning, which holds Pause and Open Switchify.";
  }
  if (extras) { if (panel.rows.length > maxExtraRows) problems.rows = `A panel takes up to ${maxExtraRows} extra rows.`; }
  else if (panel.rows.length === 0) problems.rows = "Add at least one row.";
  else if (panel.rows.length > maxRows) problems.rows = `A panel has up to ${maxRows} rows.`;
  panel.rows.forEach((row, rowIndex) => {
    if (row.length === 0) problems[`row-${rowIndex}`] = "Add a tile to this row or remove the row.";
    else if (row.length > maxTilesPerRow) problems[`row-${rowIndex}`] = `A row holds up to ${maxTilesPerRow} tiles.`;
    row.forEach((cell, cellIndex) => {
      const problem = cellProblem(cell, panels, panel.id);
      if (problem) problems[`tile-${rowIndex}-${cellIndex}`] = problem;
    });
  });
  return problems;
}

export function cellProblem(cell: PanelCell, panels: CustomPanel[], self: string): string | null {
  const label = cell.label.trim();
  if (label === "") return "Give the tile a label.";
  if (Array.from(label).length > maxLabelChars) return `Labels use ${maxLabelChars} characters or fewer.`;
  return actionProblem(cell.action, panels, self);
}
