// The settings index: one entry per thing a person might look for, with the
// words they might use for it, where it lives, and what it is set to now.
// Find, Home's common tasks and recently changed, each page's section strip
// and the Also see links all read from this, so there is one map of the app.
import { embed, similarity, type StaticModel } from "./semantic";
import type { AccountView, AppSettings, AppState, Binding, BuiltinPanelView, CustomPanel, PointScanConfig, PointScanState, ScanArea } from "../types";
import { actionLabel } from "../scanning/useSwitches";
import { afterSelectionLabels, keepsPanelOnScreen, lastModeName, scannerAreas, scannerCardNames, scannerCardsLabel, selectOpensHome, selectStartsLabels, startPanelLabel, startPanelTitle } from "../scanning/useScanning";
import { areaOptions, autoScanRateLabel, itemScanning, scanSettingsChange, resolveScanPreferences, itemScanningLabels, patternLabel, groupTimeLabel, hidePanelsLabel, touchPanelsLabel, keepPanelLabel, scanProgressLabel, sharedOptions } from "../scanning/preferences";
import { speedLevelLabel } from "../settings/pointerSpeedScale";
import { textSizeLabel } from "../settings/textSize";
import { effectiveUpdateChannel, updateChannelLabel, updatesConfigured } from "../settings/updateChannel";
import { formatSeconds as seconds } from "../settings/timing";
import { needsInputAccess } from "../inputAccess";

/** The pages of the app. Account and mobile connection settings live on Settings. */
export type Page = "home" | "switches" | "scanning" | "mouse" | "keyboard" | "panels" | "settings" | "support";
export const pageLabels: Record<Page, string> = { home: "Home", switches: "Switches", scanning: "Scanning", mouse: "Mouse", keyboard: scannerCardNames.keyboard, panels: "Panels", settings: "Settings", support: "Help" };

/** Somewhere to go: a page, a section on it, and optionally one setting and the scanning area it is inside. */
export type Target = { page: Page; section: string; setting?: string; area?: ScanArea };

/** Everything the index reads. Null while a part is still loading. */
export type FindContext = {
  state: AppState;
  settings: AppSettings | null;
  config: PointScanConfig | null;
  scan: PointScanState | null;
  bindings: Binding[] | null;
  holdIntervalMs: number | null;
  /** Press timing, in milliseconds. Missing or 0 is off. */
  acceptMs?: number | null;
  ignoreRepeatMs?: number | null;
  panels: CustomPanel[] | null;
  builtins: BuiltinPanelView[];
  account: AccountView | null;
};

export type Entry = {
  id: string;
  label: string;
  /** Other words people use for it, lower case. */
  words: readonly string[];
  page: Page;
  section: string;
  /** A scanning area the setting is inside, opened before jumping. */
  area?: ScanArea;
  /** What it is set to now, in words, or null while unknown. */
  value: (ctx: FindContext) => string | null;
  /** Ids of settings people often want next. */
  related?: readonly string[];
  /** Whether the setting exists on this computer. */
  when?: (ctx: FindContext) => boolean;
  /** Reports state rather than holding a choice, so a change is never the user's. */
  status?: true;
};

/** A part of a page. On Settings, `category` names the category a section sits inside when it is not a category itself. */
export type Section = { id: string; label: string; category?: SettingsCategoryId; when?: (ctx: FindContext) => boolean };

const cap = (s: string) => s.charAt(0).toUpperCase() + s.slice(1);
const bluetoothWords: Record<AppState["bluetooth"], string> = {
  initializing: "Starting Bluetooth", advertising: "Waiting for a nearby mobile device", connected: "Mobile device connected", poweredOff: "Bluetooth is off",
  unauthorized: "Bluetooth access needed", conflict: "Another Switchify PC is running", unsupported: "Bluetooth unsupported", error: "Bluetooth could not start",
};
const keyboardLayouts: Record<PointScanConfig["keyboardLayout"], string> = { qwerty: "QWERTY", simpleQwerty: "Simple QWERTY", commonLetters: "Common letters first" };

/** Whether this build has accounts. Until the account status arrives, it is assumed to, so nothing account-related flickers away. */
export const accountsAvailable = (account: AccountView | null | undefined) => account?.available !== false;

/** A category in the Settings menu. `withoutAccounts` is how it reads in builds without accounts. */
type SettingsCategory = { id: string; title: string; description: string; withoutAccounts?: { title: string; description: string } };

export const mobileCategory = { id: "mobile", title: "Mobile", description: "Optional. Control this computer from Switchify on a phone or tablet." } as const satisfies SettingsCategory;
export const accountCategory = {
  id: "account", title: "Account and licence", description: "Sign in, sync settings and manage this computer's licence.",
  withoutAccounts: { title: "Licence", description: "Manage this computer's licence." },
} as const satisfies SettingsCategory;

/** The Settings categories, in menu order. In builds without accounts, the account category holds only the licence and is named for it. */
export const settingsCategories = [
  { id: "general", title: "General", description: "Starting Switchify with your computer, and text size." },
  { id: "input", title: "Input", description: "Dwell clicking and repeating held keys." },
  { id: "privacy", title: "Privacy", description: "Choose whether to share anonymous diagnostics." },
  { id: "other-apps", title: "Other apps", description: "Let an AI agent or another app change your panels and pause switch listening." },
  { id: "updates", title: "Updates", description: "Check, download and install app updates, and choose stable or pre-release." },
  mobileCategory,
  accountCategory,
  { id: "about", title: "About", description: "App version, source code and credits." },
] as const satisfies readonly SettingsCategory[];
export type SettingsCategoryId = (typeof settingsCategories)[number]["id"];

/** A category's title and description as the menu shows them on this build. */
export const shownCategory = (category: SettingsCategory, ctx?: Pick<FindContext, "account">): { title: string; description: string } =>
  !accountsAvailable(ctx?.account) && category.withoutAccounts ? category.withoutAccounts : category;

const scanSections: Section[] = [
  { id: "pattern", label: patternLabel },
  { id: "movement", label: "Movement" }, { id: "after", label: afterSelectionLabels.legend }, { id: "appearance", label: "Appearance" },
];

const positionSection = { id: "position", label: "Panel position" };

export const sections: Record<Page, Section[]> = {
  home: [],
  switches: [{ id: "switches", label: "Your switches" }, { id: "timing", label: "Press timing" }, { id: "hold", label: "Hold timing" }, { id: "practice", label: "Practice" }],
  scanning: [
    { id: "starting", label: "Starting" }, { id: "areas", label: scannerCardsLabel }, ...scanSections,
  ],
  mouse: [
    { id: "pointer", label: "Mouse pointer" }, { id: "radar", label: "Radar" }, positionSection, ...scanSections,
  ],
  keyboard: [
    { id: "layout", label: "Layout" }, positionSection, { id: "suggestions", label: "Suggestions" },
    ...scanSections,
  ],
  panels: [{ id: "yours", label: "Your panels" }, { id: "builtin", label: "Built-in menus", when: (c) => c.builtins.length > 0 }],
  settings: [
    // Each category is a section, except Account and licence, whose two parts are its sections.
    ...settingsCategories.filter((category) => category.id !== accountCategory.id).map(({ id, title }) => ({ id, label: title })),
    { id: "connection", label: "Connection", category: mobileCategory.id }, { id: "pairing", label: "Pairing", category: mobileCategory.id }, { id: "devices", label: "Paired devices", category: mobileCategory.id },
    { id: "cursor", label: "Cursor overlay", category: mobileCategory.id, when: (c) => c.state.capabilities.cursorOverlay },
    { id: "licence", label: "Licence", category: accountCategory.id }, { id: "account", label: "Account", category: accountCategory.id, when: (c) => accountsAvailable(c.account) },
  ],
  support: [{ id: "setup", label: "Setup" }, { id: "fix", label: "Fix a problem" }, { id: "feedback", label: "Feedback" }],
};

/** A section's label on its page. */
export const sectionLabel = (page: Page, id: string) => sections[page].find((s) => s.id === id)?.label ?? "";

/** The Settings category that shows a section: the category it sits inside, or the section itself when it is a category. */
export const settingsCategory = (section: string | null): SettingsCategoryId | null => {
  if (section === null) return null;
  const id = sections.settings.find((s) => s.id === section)?.category ?? section;
  return settingsCategories.find((category) => category.id === id)?.id ?? null;
};

/** The sections of a page, or, given a Settings category, the sections inside it. */
export const sectionsOf = (page: Page, category?: SettingsCategoryId): readonly Section[] =>
  category === undefined ? sections[page] : sections[page].filter((s) => s.category === category);

const catalogue = [
  // Switches
  { id: "switch-list", label: "Your switches", words: ["key", "button", "gamepad", "add switch", "remove", "select", "next", "previous", "assign", "learn", "space", "enter", "remote switch", "mobile switches", "remote switches", "phone switches", "Android switches", "forwarding", "forward", "usb switch", "jack", "interface", "controller", "name", "edit"], page: "switches", section: "switches",
    value: (c) => c.bindings ? (c.bindings.length ? c.bindings.map((b) => `${b.name || b.key}: ${actionLabel(b.pressAction)}`).join(". ") : "None yet") : null, related: ["hold-interval", "movement", "practice"] },
  { id: "hold-interval", label: "Hold action interval", words: ["hold", "long press", "hold timing", "emergency exit", "escape", "reset"], page: "switches", section: "hold",
    value: (c) => c.holdIntervalMs == null ? null : seconds(c.holdIntervalMs), related: ["switch-list", "scan-rate"] },
  { id: "accept-time", label: "Hold before a press counts", words: ["acceptance time", "tremor", "accidental press", "bump", "too sensitive", "minimum press", "press length", "filter"], page: "switches", section: "timing",
    value: (c) => c.bindings == null ? null : c.acceptMs ? seconds(c.acceptMs) : "Off", related: ["ignore-repeat", "hold-interval"] },
  { id: "ignore-repeat", label: "Ignore presses after a press", words: ["debounce", "double press", "double selection", "bounce", "repeat press", "post acceptance delay", "selects twice"], page: "switches", section: "timing",
    value: (c) => c.bindings == null ? null : c.ignoreRepeatMs ? seconds(c.ignoreRepeatMs) : "Off", related: ["accept-time", "hold-interval"] },
  { id: "practice", label: "Test switches", words: ["practice", "try", "check my switch", "working", "safe"], page: "switches", section: "practice", status: true,
    value: () => "Try your saved switches safely", related: ["switch-list", "not-recognised"] },
  // Scanning
  { id: "select-starts", label: selectStartsLabels.legend, words: ["home menu", "first press", "start", "last mode", "what select opens", "panels mode", "panel scanning", "point scanning"], page: "scanning", section: "starting",
    value: (c) => c.config ? (keepsPanelOnScreen(c.config) ? `Not used while ${keepPanelLabel} is on` : selectOpensHome(c.config) ? selectStartsLabels.home : `${selectStartsLabels.lastMode}, ${lastModeName(c.config)}`) : null, related: ["movement", "builtin-menus"] },
  { id: "start-panel", label: startPanelLabel, words: ["start panel", "first panel", "starts on", "open first", "keyboard first", "my panel", "begin on"], page: "scanning", section: "starting",
    value: (c) => c.config ? startPanelTitle(c.config.startPanel, c.panels) : null, related: ["select-starts", "builtin-menus"] },
  { id: "keep-panel", label: keepPanelLabel, words: ["always show", "always on screen", "always visible", "stay on screen", "stays open", "pinned", "permanent panel", "computer control", "panel between scans"], page: "scanning", section: "starting",
    value: (c) => c.config ? (keepsPanelOnScreen(c.config) ? "On" : "Off") : null, related: ["start-panel", "hide-panels"] },
  { id: "advanced", label: scannerCardsLabel, words: ["menus", "keyboard speed", "mouse panel", "point scanning", "own settings", "override", "different speed", "customise", "advanced"], page: "scanning", section: "areas",
    value: (c) => {
      const config = c.config;
      if (!config) return null;
      const changes = scannerAreas.flatMap((a) => { const change = scanSettingsChange(config, a); return change ? [`${scannerCardNames[a]}: ${change}`] : []; });
      return changes.length ? changes.join(". ") : "All follow shared scan settings";
    },
    related: ["scan-rate", "item-scanning", "keyboard-layout"] },
  { id: "point-method", label: "Point scanning method", words: ["line", "grid", "line only", "grid then line", "grid size", "line speed", "point"], page: "scanning", section: "areas", area: "point",
    value: (c) => c.config ? `${c.config.mode === "grid" ? `Grid then line, ${c.config.gridSize} by ${c.config.gridSize}` : "Line only"}, speed ${c.config.speed + 1} of 5` : null, related: ["auto-select", "scan-rate"] },
  { id: "auto-select", label: "Auto select", words: ["click options", "auto click", "automatic click", "delay", "dwell", "toggle auto select"], page: "scanning", section: "areas", area: "point",
    value: (c) => c.config ? (c.config.autoSelectEnabled ? `On, after ${seconds(c.config.autoSelectDelayMs)}` : "Off") : null, related: ["point-method", "dwell"] },
  { id: "radar", label: sectionLabel("mouse", "radar"), words: ["mouse panel", "mouse scanning", "radar speed", "beam", "pointer ring", "start at pointer", "turn off radar"], page: "mouse", section: "radar",
    value: (c) => c.config?.radarStart === "off" ? "Off" : !c.config ? null : !areaOptions(c.config, "mouse").automatic ? "Manual, Next and Previous move the beam" : c.config.radarSpeed == null ? "Follows line speed" : `${c.config.radarSpeed + 1} of 5`, related: ["pointer-speed", "repeat"] },
  { id: "movement", label: "Automatic or manual scanning", words: ["auto", "manual", "step", "moves on its own", "next moves"], page: "scanning", section: "movement",
    value: (c) => c.config ? (c.config.automatic ? "Automatic" : "Manual, Next and Previous move the highlight") : null, related: ["scan-rate", "advanced", "switch-list"] },
  { id: "scan-rate", label: autoScanRateLabel, words: ["speed", "slower", "faster", "too fast", "too slow", "seconds", "interval", "time on each item", "rate", "step", "tempo", "pace", "dwell time"], page: "scanning", section: "movement",
    value: (c) => c.config ? `Every ${seconds(c.config.blockIntervalMs)}` : null, related: ["movement", "pass-limit", "advanced", "hold-interval"] },
  { id: "first-item", label: "Extra time on the first item", words: ["first item delay", "reaction time", "start delay", "more time", "first row", "first key"], page: "scanning", section: "movement",
    value: (c) => { if (!c.config) return null; const ms = resolveScanPreferences(c.config).firstItemMs; return ms ? seconds(ms) : "Off"; }, related: ["scan-rate", "group-rate"] },
  { id: "group-rate", label: groupTimeLabel, words: ["slower in groups", "item speed", "row speed", "second level", "in group rate", "slower inside"], page: "scanning", section: "movement",
    value: (c) => { if (!c.config) return null; const p = resolveScanPreferences(c.config).groupRatePercent; return p === 100 ? "Same rate" : p === 150 ? "1.5 times as long" : "Twice as long"; }, related: ["scan-rate", "first-item", "item-scanning"] },
  { id: "scan-progress", label: scanProgressLabel, words: ["progress bar", "countdown", "time left", "timer", "indicator"], page: "scanning", section: "movement",
    value: (c) => c.config ? (resolveScanPreferences(c.config).scanProgress ? "On" : "Off") : null, related: ["scan-rate", "first-item", "group-rate"] },
  { id: "scan-sound", label: "Sound while scanning", words: ["sound", "audio", "tick", "click", "beep", "hear the scan", "auditory", "noise", "audible"], page: "scanning", section: "movement",
    value: (c) => c.config ? (resolveScanPreferences(c.config).scanSound ? "On" : "Off") : null, related: ["scan-rate", "colour"] },
  { id: "after-selection", label: afterSelectionLabels.legend, words: ["keep scanning", "wait for select", "after a click", "start again from", "where i selected", "beginning"], page: "scanning", section: "after",
    value: (c) => { if (!c.config) return null; const o = sharedOptions(c.config); return `${o.nextScan === "standard" ? "Usual for each scanner" : o.nextScan === "wait" ? afterSelectionLabels.wait : afterSelectionLabels.automatic}. Start from ${o.startFrom === "standard" ? "the usual place" : o.startFrom === "selection" ? "where I selected" : "the beginning"}`; }, related: ["pass-limit", "item-scanning"] },
  { id: "direction", label: "Initial direction", words: ["forward", "reverse", "backwards", "order"], page: "scanning", section: "after",
    value: (c) => c.config ? cap(sharedOptions(c.config).direction) : null, related: ["item-scanning"] },
  { id: "pass-limit", label: "Pass limit", words: ["loops", "how many times", "stop scanning", "passes", "unlimited"], page: "scanning", section: "after",
    value: (c) => { if (!c.config) return null; const n = sharedOptions(c.config).passLimit; return n ? `${n} ${n === 1 ? "pass" : "passes"}` : "Unlimited"; }, related: ["scan-rate", "hide-panels"] },
  { id: "hide-panels", label: hidePanelsLabel, words: ["auto hide", "hide automatically", "hide panels", "minimise", "minimize", "icon", "idle", "timeout", "not using", "clear the screen", "panel in the way", "disappear"], page: "scanning", section: "after",
    value: (c) => { if (!c.config) return null; const p = resolveScanPreferences(c.config); return p.hidePanels ? `On, after ${seconds(p.hidePanelAfterMs)}` : "Off"; }, related: ["pass-limit", "panel-opacity"] },
  { id: "touch-panels", label: touchPanelsLabel, words: ["eye gaze", "eye tracker", "touchscreen", "touch screen", "tap", "click a tile", "mouse click", "head mouse", "dwell", "direct selection", "press tiles"], page: "scanning", section: "after",
    value: (c) => c.config ? (resolveScanPreferences(c.config).touchPanels ? "On" : "Off") : null, related: ["panel-position", "hide-panels"] },
  { id: "item-scanning", label: patternLabel, words: [...Object.values(itemScanningLabels), "item scanning", "groups", "rows", "row-column scanning", "row column scanning", "one item at a time", "row groups", "group scanning", "rows then items"], page: "scanning", section: "pattern",
    value: (c) => c.config ? itemScanningLabels[itemScanning(sharedOptions(c.config))] : null, related: ["advanced", "direction"] },
  { id: "colour", label: "Scanner colour", words: ["color", "highlight colour", "red", "green", "blue", "yellow", "outline", "see the highlight", "contrast", "visible"], page: "scanning", section: "appearance",
    value: (c) => c.config ? cap(c.config.scannerColor) : null, related: ["thickness", "overlay-colour", "panel-theme"] },
  { id: "thickness", label: "Highlight thickness", words: ["thin", "thick", "line", "border", "width", "hard to see"], page: "scanning", section: "appearance",
    value: (c) => c.config ? cap(sharedOptions(c.config).thickness) : null, related: ["colour", "panel-size"] },
  { id: "panel-size", label: "Panel size", words: ["bigger", "smaller", "tiles", "large", "small", "panel text", "zoom", "keyboard size"], page: "scanning", section: "appearance",
    value: (c) => c.config ? cap(resolveScanPreferences(c.config).panelSize) : null, related: ["panel-theme", "thickness", "your-panels", "text-size"] },
  { id: "panel-theme", label: "Panel theme", words: ["light", "dark", "dark mode", "light mode", "match system", "contrast", "colours"], page: "scanning", section: "appearance",
    value: (c) => c.config ? ({ system: "Match system", light: "Light", dark: "Dark" })[resolveScanPreferences(c.config).panelTheme] : null, related: ["panel-size", "colour", "panel-colours"] },
  { id: "panel-opacity", label: "Panel opacity", words: ["opaque", "transparency", "transparent", "see through", "solid", "fade", "keyboard opacity"], page: "scanning", section: "appearance",
    value: (c) => c.config ? resolveScanPreferences(c.config).panelOpacity + "%" : null, related: ["panel-theme", "panel-colours"] },
  { id: "panel-colours", label: "Colour the built-in panels", words: ["panel colours", "colour coded", "tell panels apart", "which panel", "band", "home tiles", "color"], page: "scanning", section: "appearance",
    value: (c) => c.config ? (resolveScanPreferences(c.config).panelColors ? "On" : "Off") : null, related: ["panel-theme", "your-panels"] },
  { id: "keyboard-layout", label: "Keyboard layout", words: ["qwerty", "letters", "typing", "simple", "common letters first", "on-screen keyboard", "layout"], page: "keyboard", section: "layout",
    value: (c) => c.config ? keyboardLayouts[c.config.keyboardLayout] : null, related: ["word-prediction", "panel-size"] },
  { id: "word-prediction", label: "Word prediction", words: ["abbreviations", "shortcut", "text expansion", "phrases", "suggestions", "predict", "next word", "word completion", "typing", "textslinger", "prediction position", "left of the keys", "above the keys"], page: "keyboard", section: "suggestions",
    value: (c) => c.config ? (c.config.wordPrediction ? "On" : "Off") : null, related: ["keyboard-layout"] },
  { id: "panel-position", label: "Move panels away from the pointer", words: ["panel position", "covering", "in the way", "avoid pointer"], page: "keyboard", section: "position",
    value: (c) => c.config ? (c.config.panelAvoidsPointer ? "On" : "Off") : null, related: ["panel-size"] },
  { id: "pointer-speed", label: "Pointer speed", words: ["mouse", "cursor speed", "how far the pointer moves", "slow pointer", "fast pointer", "fine tune"], page: "mouse", section: "pointer",
    value: (c) => c.settings ? `Level ${speedLevelLabel(c.settings.pointerScalePercent)} of 10` : null, related: ["repeat", "radar"] },
  { id: "move-in-blocks", label: "Move in blocks", words: ["block", "blocks", "block size", "block speed", "hop speed", "move in steps", "big moves", "smooth movement", "toggle blocks"], page: "mouse", section: "pointer",
    value: (c) => c.settings ? (c.settings.mouseMovement === "blocks" ? `On, ${c.settings.mouseBlockSize} blocks, ${c.settings.mouseBlockIntervalMs ? `every ${seconds(c.settings.mouseBlockIntervalMs)}` : "at scan speed"}` : "Off") : null, related: ["pointer-speed", "repeat"] },
  { id: "repeat", label: "Repeat mouse movement and scrolling", words: ["keep moving", "scrolling", "hold to move", "repeat timing", "stop repeating", "release", "press", "acceleration"], page: "mouse", section: "pointer",
    value: (c) => c.settings && c.config ? (c.settings.mouseRepeatEnabled ? `On, every ${seconds(c.settings.moveRepeatIntervalMs)}, stops on switch ${c.config.mouseRepeatStopEdge}` : "Off") : null, related: ["pointer-speed", "hold-interval", "key-repeat"] },
  // Panels
  { id: "your-panels", label: "Your panels", words: ["custom panel", "new panel", "build", "edit panel", "try it", "my panels", "phrase", "tiles"], page: "panels", section: "yours",
    value: (c) => c.panels ? (c.panels.map((p) => p.name).join(", ") || "None yet") : null, related: ["builtin-menus", "panel-size"] },
  { id: "builtin-menus", label: "Built-in menus and panels", words: ["home menu", "editing", "browser", "rearrange", "reset", "order of tiles", "menu tiles", "more actions", "keyboard rows"], page: "panels", section: "builtin", when: (c) => c.builtins.length > 0,
    value: (c) => { const n = c.builtins.filter((b) => b.override).length; return n ? `${n} rearranged` : "None rearranged"; }, related: ["your-panels", "select-starts"] },
  // Mobile
  { id: "connection", label: "Mobile connection", words: ["phone", "tablet", "bluetooth", "android", "remote", "connect", "disconnect", "pc control", "samsung", "pixel"], page: "settings", section: "connection", status: true,
    value: (c) => c.state.bluetooth === "connected" ? `Connected to ${c.state.connectedDeviceName ?? "a mobile device"}` : bluetoothWords[c.state.bluetooth], related: ["pairing", "devices", "overlay"] },
  { id: "pairing", label: "Connect your mobile", words: ["pair", "code", "approve", "steps", "set up phone", "google play", "install", "qr"], page: "settings", section: "pairing", status: true,
    value: () => "Three steps, and the app on Google Play", related: ["connection", "devices", "auto-approve"] },
  { id: "devices", label: "Paired devices", words: ["trusted", "forget", "remove phone", "my phone", "last connected"], page: "settings", section: "devices", status: true,
    value: (c) => `${c.state.pairedDevices.length} paired`, related: ["pairing", "auto-approve"] },
  { id: "overlay", label: "Cursor overlay", words: ["ring", "pointer ring", "show cursor", "mobile cursor", "crosshairs", "crosshair", "cursor size", "cursor appearance"], page: "settings", section: "cursor", when: (c) => c.state.capabilities.cursorOverlay,
    value: (c) => c.settings ? (c.settings.cursorOverlayEnabled ? `On, ${c.settings.cursorOverlaySize}${c.settings.cursorCrosshairs ? ", with crosshairs" : ""}` : "Off") : null, related: ["overlay-colour", "connection"] },
  { id: "overlay-colour", label: "Cursor overlay colour", words: ["ring colour", "cursor color", "red", "green", "blue", "yellow", "white"], page: "settings", section: "cursor", when: (c) => c.state.capabilities.cursorOverlay,
    value: (c) => c.settings ? cap(c.settings.cursorOverlayColor) : null, related: ["overlay", "colour"] },
  // Settings
  { id: "startup", label: "Start with system", words: ["open at login", "launch", "startup", "boot", "sign in", "autostart", "background"], page: "settings", section: "general",
    value: (c) => c.settings ? (c.settings.startWithSystem ? "On" : "Off") : null, related: ["updates"] },
  { id: "text-size", label: "Text size", words: ["text size", "font size", "bigger text", "larger text", "smaller text", "zoom", "make text bigger", "readability"], page: "settings", section: "general",
    value: (c) => c.settings ? textSizeLabel(c.settings.textSizePercent) : null, related: ["panel-size"] },
  { id: "dwell", label: "Click when I stop", words: ["dwell", "dwell click", "wait before clicking", "automatic click", "remote pointer"], page: "settings", section: "input",
    value: (c) => c.settings ? (c.settings.dwellClickEnabled ? `On, after ${seconds(c.settings.dwellClickDelayMs)}` : "Off") : null, related: ["auto-select", "repeat"] },
  { id: "key-repeat", label: "Repeat keys", words: ["held keys", "key repeat", "scanned keyboard", "backspace", "arrow keys", "delay before repeating", "key interval"], page: "settings", section: "input",
    value: (c) => c.settings ? `Scanned keyboard ${c.settings.scanKeyRepeatEnabled ? "on" : "off"}, held keys ${c.settings.keyRepeatEnabled ? "on" : "off"}` : null, related: ["repeat"] },
  { id: "privacy", label: "Anonymous diagnostics", words: ["telemetry", "privacy", "share", "data", "analytics", "error reports", "don't share"], page: "settings", section: "privacy",
    value: (c) => ({ undecided: "Not decided yet", enabled: "Sharing", disabled: "Not sharing" })[c.state.telemetry.consent], related: ["diagnostics"] },
  { id: "other-apps", label: "Let other apps edit my panels", words: ["ai agent", "agent", "other apps", "command line", "command-line tool", "cli", "terminal", "script", "automation", "switchify command", "pause from a script", "path", "therapist", "teacher"], page: "settings", section: "other-apps",
    value: (c) => c.settings ? (c.settings.otherAppsEditPanels ? "On" : "Off") : null, related: ["your-panels", "builtin-menus"] },
  { id: "updates", label: "Updates", words: ["version", "new version", "check for updates", "install", "download", "what version", "update"], page: "settings", section: "updates", status: true,
    value: (c) => `Switchify PC ${c.state.version}, ${({ unconfigured: "updates unavailable in this build", idle: "automatic checks on", checking: "checking", available: "an update is available", downloading: "downloading", readyToInstall: "ready to install", applying: "installing", current: "up to date", failed: "the last check failed", cancelled: "download cancelled" })[c.state.updater.status]}`, related: ["about", "startup", "update-channel"] },
  { id: "update-channel", label: "Update channel", words: ["channel", "pre-release", "prerelease", "release candidate", "beta", "stable", "early access", "test versions", "rc"], page: "settings", section: "updates", when: (c) => updatesConfigured(c.state.updater.status),
    value: (c) => c.settings ? updateChannelLabel(effectiveUpdateChannel(c.settings.updateChannel, c.state.version)) : null, related: ["updates"] },
  { id: "licence", label: "Licence", words: ["license", "buy", "trial", "key", "pay", "purchase", "activate", "days left", "expired", "transfer"], page: "settings", section: "licence", status: true,
    value: (c) => c.state.licence?.configured ? c.state.licence.message : "Not needed in this build", related: ["account", "about"] },
  { id: "about", label: "About Switchify PC", words: ["version", "source code", "credits", "open source", "guide", "licence"], page: "settings", section: "about", status: true,
    value: (c) => `Switchify PC ${c.state.version}`, related: ["updates"] },
  { id: "account", label: "Account and settings sync", words: ["sign in", "sign out", "google", "email", "sync", "other computers", "cloud", "log in", "delete account"], page: "settings", section: "account", when: (c) => c.account?.available !== false,
    value: (c) => c.account ? (c.account.signedIn ? `Signed in as ${c.account.email}` : c.account.googlePending ? "Waiting for Google" : c.account.pendingEmail ? "Waiting for your code" : "Not signed in") : null, related: ["sync-switches", "auto-approve", "licence"] },
  { id: "sync-switches", label: "Sync switches", words: ["sync switches", "different switch interface", "other computers", "keep switches", "switches on this computer"], page: "settings", section: "account", when: (c) => c.account?.signedIn === true,
    value: (c) => c.settings ? (c.settings.syncSwitches ? "On" : "Off") : null, related: ["account", "switch-list"] },
  { id: "auto-approve", label: "Approve phones on this account automatically", words: ["auto approve", "pairing", "same account", "without codes"], page: "settings", section: "account", when: (c) => c.account?.signedIn === true,
    value: (c) => c.settings ? (c.settings.autoApproveAccountDevices ? "On" : "Off") : null, related: ["account", "pairing"] },
  // Help
  { id: "input-access", label: "Input access", words: ["accessibility", "permission", "allow", "not working", "cannot control", "macos", "system settings"], page: "support", section: "setup", status: true,
    when: (c) => needsInputAccess(c.state),
    value: (c) => ({ granted: "Ready", required: "Permission required", unavailable: "Unavailable on this system" })[c.state.accessibility], related: ["switch-list", "not-recognised"] },
  { id: "not-recognised", label: "Switch not recognized", words: ["not working", "no response", "interface", "keyboard mode", "reserved key", "switch does nothing", "troubleshooting"], page: "support", section: "fix", status: true,
    value: () => "Use a switch interface in keyboard mode", related: ["switch-list", "practice", "input-access"] },
  { id: "diagnostics", label: "Export diagnostics", words: ["logs", "report a problem", "support", "errors", "recent errors", "health", "bluetooth changes"], page: "support", section: "fix", status: true,
    value: (c) => c.state.diagnostics.recentErrors.length ? `${c.state.diagnostics.recentErrors.length} recent errors` : "No recent errors", related: ["privacy", "updates"] },
  { id: "setup-guide", label: "Setup guide", words: ["first run", "walkthrough", "wizard", "getting started", "set up again", "onboarding"], page: "support", section: "setup", status: true,
    value: (c) => (c.state.setup.completed ? "Finished; open it again any time" : "Not finished yet"), related: ["input-access", "switch-list", "startup"] },
  { id: "bluetooth", label: "Bluetooth connection", words: ["disconnect", "bluetooth off", "turn on bluetooth", "another switchify pc", "advertising", "nearby"], page: "support", section: "fix", status: true,
    value: (c) => bluetoothWords[c.state.bluetooth], related: ["connection", "devices"] },
  { id: "send-feedback", label: "Send feedback", words: ["feedback", "bug", "report a bug", "feature request", "suggestion", "idea", "contact", "tell us"], page: "support", section: "feedback", status: true,
    value: (c) => (!c.state.telemetry.available ? "Unavailable in this build" : c.state.telemetry.consent === "enabled" ? "Ready to send" : "Needs anonymous diagnostics"), related: ["privacy", "diagnostics"] },
] as const satisfies readonly Entry[];

/** An id the index knows, so a component can only mark itself as a setting that exists. */
export type SettingId = (typeof catalogue)[number]["id"];
export const index: readonly Entry[] = catalogue;

export const entry = (id: string): Entry => index.find((e) => e.id === id)!;
export const targetOf = (e: Entry): Target => ({ page: e.page, section: e.section, setting: e.id, area: e.area });
export const available = (e: Entry, ctx: FindContext) => !e.when || e.when(ctx);
/**
 * Where an entry lives on its page: the Settings category it sits inside, named
 * as the menu names it on this build, its section, and for a setting inside a
 * scanner's card, that card. Without a context, the category reads as it does
 * with accounts.
 */
export const entryLocation = (e: Pick<Entry, "page" | "section" | "area">, ctx?: Pick<FindContext, "account">) => {
  const section = sectionLabel(e.page, e.section);
  const categoryId = e.page === "settings" ? sections.settings.find((s) => s.id === e.section)?.category : undefined;
  const category = categoryId && settingsCategories.find((c) => c.id === categoryId);
  const parent = category ? shownCategory(category, ctx).title : null;
  return [parent !== section && parent, section, e.area && scannerCardNames[e.area]].filter(Boolean).join(", ");
};

/** Entries matching a query, best first: a label that starts with the word, then one of the words people use for it, then a label containing it, then anything else that mentions it. */
/* --- Matching ------------------------------------------------------------
   Words people use interchangeably. Each group reads as its first word, on
   both the query and the index, so an entry lists one of them and matches
   all. Keep groups to everyday words; the index words carry the rest. */
const synonymGroups: readonly (readonly string[])[] = [
  ["colour", "color"],
  ["phone", "tablet", "mobile", "android", "device", "remote"],
  ["speed", "rate", "interval", "fast", "slow", "faster", "slower", "quick", "quicker", "timing"],
  ["highlight", "scanner", "outline", "marker"],
  ["switch", "button", "key"],
  ["licence", "license", "purchase", "buy", "subscription", "pay"],
  ["start", "startup", "launch", "boot", "autostart", "login"],
  ["size", "bigger", "smaller", "larger", "large", "small", "zoom"],
  ["pair", "pairing", "connect", "connection", "link"],
  ["forget", "remove", "delete", "unpair"],
  ["dark", "light", "theme"],
  ["type", "typing", "keyboard"],
];
const canonical = new Map<string, string>();
for (const group of synonymGroups) for (const word of group) canonical.set(word, group[0]);

/** Lower case, one plural stripped, then its synonym group's first word. */
export function normalise(word: string): string {
  const w = word.normalize("NFD").toLowerCase().replace(/[^a-z0-9]+/g, "");
  if (!w) return "";
  if (canonical.has(w)) return canonical.get(w)!;
  const stem = w.endsWith("ies") && w.length > 4 ? w.slice(0, -3) + "y" : w.endsWith("es") && w.length > 4 && /(ss|x|zz|ch|sh)es$/.test(w) ? w.slice(0, -2) : w.endsWith("s") && !w.endsWith("ss") && w.length > 3 ? w.slice(0, -1) : w;
  return canonical.get(stem) ?? stem;
}
const tokens = (text: string) => text.split(/[^a-zA-Z0-9]+/).map(normalise).filter(Boolean);

/** Within one edit (a typo, a missing or extra letter, two swapped letters) of each other. Short words must match exactly. */
export function close(a: string, b: string): boolean {
  if (a === b) return true;
  if (Math.min(a.length, b.length) < 4 || Math.abs(a.length - b.length) > 1) return false;
  let i = 0;
  while (i < a.length && i < b.length && a[i] === b[i]) i++;
  if (a.length === b.length) {
    // One substitution, or two neighbours swapped.
    return a.slice(i + 1) === b.slice(i + 1) || (a[i] === b[i + 1] && a[i + 1] === b[i] && a.slice(i + 2) === b.slice(i + 2));
  }
  // One letter missing from the shorter word.
  const [long, short] = a.length > b.length ? [a, b] : [b, a];
  return long.slice(i + 1) === short.slice(i);
}

type Indexed = { labelTokens: string[]; wordTokens: string[]; rawTokens: string[]; phrases: string[] };
const indexed = new Map<string, Indexed>();
function indexedOf(e: Entry): Indexed {
  let done = indexed.get(e.id);
  if (!done) {
    const raw = (text: string) => text.toLowerCase().split(/[^a-z0-9]+/).filter((w) => w.length >= 4);
    done = { labelTokens: tokens(e.label), wordTokens: [...new Set(e.words.flatMap(tokens))], rawTokens: [...new Set([e.label, ...e.words].flatMap(raw))], phrases: e.words.map((w) => w.toLowerCase()) };
    indexed.set(e.id, done);
  }
  return done;
}

/**
 * Entries matching a query, best first. Every word of the query must match
 * the entry somewhere: its label, its search words, the page and section it
 * is on, or its current value. Spelling need not be exact, and a plural or a
 * synonym counts, so "colr", "phones" and "quicker" all find their setting.
 */
export function search(query: string, ctx: FindContext): Entry[] {
  const raw = query.toLowerCase().split(/\s+/).filter(Boolean);
  if (!raw.length) return [];
  // A word with no letters or digits (punctuation, an emoji) is not a search
  // term; a query made only of those matches nothing.
  const pairs = raw.map((typed) => [typed, normalise(typed)] as const).filter(([, t]) => t);
  if (!pairs.length) return [];
  const score = (e: Entry) => {
    const { labelTokens, wordTokens, rawTokens, phrases } = indexedOf(e);
    const label = e.label.toLowerCase();
    const haystack = [label, ...phrases, pageLabels[e.page].toLowerCase(), entryLocation(e, ctx).toLowerCase(), (e.value(ctx) ?? "").toLowerCase()];
    const haystackTokens = tokens(haystack.join(" "));
    let total = 0;
    for (const [typed, t] of pairs) {
      if (label.startsWith(typed)) total += 6;
      else if (labelTokens.includes(t) || wordTokens.includes(t)) total += 5;
      else if (label.includes(typed) || phrases.some((p) => p.includes(typed))) total += 4;
      else if (labelTokens.some((w) => w.startsWith(t)) || wordTokens.some((w) => w.startsWith(t))) total += 3;
      else if (labelTokens.some((w) => close(t, w)) || wordTokens.some((w) => close(t, w)) || rawTokens.some((w) => close(typed, w))) total += 2;
      else if (haystackTokens.includes(t) || haystack.some((h) => h.includes(typed))) total += 1;
      else return 0;
      // The word as typed, not a synonym or a stem, breaks ties within a tier.
      if (phrases.includes(typed) || e.label.toLowerCase().split(/[^a-z0-9]+/).includes(typed)) total += 0.25;
    }
    // On a tie, the settings people most often come for rank first.
    return total + (commonTasks.some((task) => task.setting === e.id) ? 0.1 : 0);
  };
  return index.filter((e) => available(e, ctx)).map((e) => ({ e, s: score(e) })).filter((x) => x.s > 0).sort((a, b) => b.s - a.s).map((x) => x.e);
}

/** The tasks people most often come for, each pointing at the exact setting. */
export const commonTasks: { label: string; setting: SettingId }[] = [
  { label: "Make scanning slower or faster", setting: "scan-rate" },
  { label: "Change the highlight colour", setting: "colour" },
  { label: "Add or change a switch", setting: "switch-list" },
  { label: "Make panels bigger", setting: "panel-size" },
  { label: "Connect a phone or tablet", setting: "pairing" },
  { label: "Build a panel for a task", setting: "your-panels" },
];

/** The text that stands for an entry when matching by meaning: what it is called, what people call it, and where it lives. */
export const entryText = (e: Entry) => `${e.label}. ${e.words.join(", ")}. ${pageLabels[e.page]}, ${entryLocation(e)}.`;

/** Cached, static entry vectors. No current values or user data are embedded. */
export type SemanticIndex = { model: StaticModel; vectors: Map<string, Float32Array | null> };
export const meaningFloor = 0.35;
/** How many meaning-only matches follow the keyword hits: enough to catch the setting, few enough to scan. */
export const meaningLimit = 8;
export function prepareMeaning(model: StaticModel): SemanticIndex {
  return { model, vectors: new Map(index.map((e) => [e.id, embed(model, entryText(e))])) };
}

/** Preserve every keyword hit and its order, then add available close meanings. */
export function searchWithMeaning(query: string, ctx: FindContext, semantic?: SemanticIndex): Entry[] {
  const keyword = search(query, ctx);
  if (!semantic || !/[\p{L}\p{N}]/u.test(query)) return keyword;
  const q = embed(semantic.model, query);
  if (!q) return keyword;
  const seen = new Set(keyword.map((e) => e.id));
  const rest = index.filter((e) => !seen.has(e.id) && available(e, ctx)).map((e) => {
    const v = semantic.vectors.get(e.id);
    return { e, score: v ? similarity(q, v) : -1 };
  }).filter(({ score }) => score >= meaningFloor).sort((a, b) => b.score - a.score).slice(0, meaningLimit);
  return [...keyword, ...rest.map(({ e }) => e)];
}
