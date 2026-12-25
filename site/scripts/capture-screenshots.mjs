// Captures the app screenshots in src/assets/screenshots from the real UI.
// The UI runs in headless Chrome against a fake Tauri bridge with made-up
// data, so nothing here touches the developer's switches, pairing or input.
// See README.md for how to run it.
import puppeteer from "puppeteer-core";
import fs from "node:fs";
import path from "node:path";
import { fileURLToPath } from "node:url";

const outDir = fileURLToPath(new URL("../src/assets/screenshots/", import.meta.url));
const url = process.env.APP_URL ?? "http://127.0.0.1:5181/";
const chrome = process.env.CHROME_PATH ?? {
  win32: "C:/Program Files/Google/Chrome/Application/chrome.exe",
  darwin: "/Applications/Google Chrome.app/Contents/MacOS/Google Chrome",
}[process.platform] ?? "/usr/bin/google-chrome";
// Only the screenshots the docs use are written.
const keep = new Set(process.env.ONLY ? process.env.ONLY.split(",") : ["setup-input-access-macos", "setup-connect", "setup-connect-phone", "setup-add-switch-saved", "setup-pace", "setup-try", "setup-last-choices", "setup-ready", "home", "mouse-settings",
  "add-switch-waiting", "add-switch-learned", "switch-editor", "pairing-request", "panels", "panel-editor", "panel-chooser", "builtin-menu-editor", "panel-extras-editor", "find", "settings-categories", "other-apps"]);
fs.mkdirSync(outDir, { recursive: true });

const bridge = (platform) => {
  const settings = {
    startWithSystem: false, pointerScalePercent: 100, mouseRepeatEnabled: true,
    moveRepeatIntervalMs: 250, scrollRepeatIntervalMs: 250, mouseMovement: "smooth", mouseBlockSize: "medium", mouseRepeatAccelerationDurationMs: 1000,
    keyRepeatEnabled: true, keyRepeatIntervalMs: 250, keyRepeatInitialDelayMs: 500, scanKeyRepeatEnabled: false,
    dwellClickEnabled: false, dwellClickDelayMs: 1000, cursorOverlayEnabled: true, cursorOverlaySize: "medium",
    cursorOverlayColor: "red", cursorOverlayVisibility: "whileControlling", cursorCrosshairs: false,
    shareDiagnostics: false, autoApproveAccountDevices: true, syncSwitches: true, textSizePercent: 0,
  };
  const app = {
    bluetooth: "advertising", accessibility: platform === "macos" ? "required" : "granted", desktopId: "docs",
    pendingPairings: [], pairedDevices: [], connectedDeviceName: null, lastActivity: null, settings,
    capabilities: { platform, grid3: false, uiAccess: platform === "windows", displayNavigation: true, cursorOverlay: true },
    version: "1.0.0", diagnostics: { recentBluetooth: [], lastDisconnect: null, recentErrors: [] },
    telemetry: { consent: "undecided", available: true },
    setup: { shown: false, completed: false, autoOpenEligible: false },
    updater: { status: "current", version: null, downloadedBytes: 0, totalBytes: null, error: null, retryAction: null },
    switchKeysReleased: false,
  };
  const switches = {
    settings: { schemaVersion: 1, holdIntervalMs: 1000, bindings: [] },
    capture: { active: false, key: null, error: null }, supported: true, error: null,
    escapeHoldMs: 4000, resumeHoldMs: 3000, unavailableKeys: [],
  };
  const scanConfig = {
    controlMode: "point", startWith: "home", mouseRepeatStopEdge: "release", wordPrediction: true, predictionPosition: "above",
    keyboardLayout: "qwerty", keyboardNumberLine: false, enhancedWordPrediction: false, keyboardWaitAfterTyping: false,
    panelAvoidsPointer: false, scannerColor: "blue", mode: "line", automatic: true, speed: 2, radarSpeed: null,
    gridSize: 4, blockIntervalMs: 1000, autoSelectEnabled: false, autoSelectDelayMs: 1000,
    selectKey: "Space", nextKey: "Enter", backKey: "Backspace", pauseKey: "F8",
  };
  const scan = { config: scanConfig, enabled: true, phase: "idle", paused: false, message: "Ready.", supported: true };
  // Two made-up panels and a slice of the action library, enough for the Panels pages.
  const tile = (label, action, span = 1, color) => ({ label, action, span, showIcon: true, ...(color ? { color } : {}) });
  const panels = [
    { id: "greetings", version: 3, name: "Greetings", description: "Things I say a lot", rows: [
      [tile("Hello", { type: "text", text: "Hello, how are you?" }, 1, "blue"), tile("Thank you", { type: "text", text: "Thank you very much." }, 1, "blue"), tile("Yes", { type: "text", text: "Yes" }, 1, "green"), tile("No", { type: "text", text: "No" }, 1, "red")],
      [tile("Keyboard", { type: "openPanel", panel: "keyboard" }), tile("Writing", { type: "openCustomPanel", id: "writing" })],
      [tile("Back", { type: "back" }), tile("Close", { type: "close" })],
    ] },
    { id: "writing", version: 1, name: "Writing", description: "", rows: [
      [tile("Copy", { type: "command", command: "copy" }), tile("Paste", { type: "command", command: "paste" }), tile("Undo", { type: "command", command: "undo" })],
      [tile("Save", { type: "key", keys: ["Ctrl", "S"] }, 2), tile("Back", { type: "back" })],
    ] },
  ];
  // A few of the built-in menus, unchanged, enough to show the Home and After choosing a point groups.
  const builtins = [
    { kind: "home", name: "Home", override: null, default: { id: "builtin-home", version: 1, name: "Home", description: "", rows: [
      [tile("Point", { type: "openPanel", panel: "point" }), tile("Mouse", { type: "openPanel", panel: "mouse" }), tile("Keyboard", { type: "openPanel", panel: "keyboard" }), tile("Navigation", { type: "openPanel", panel: { menu: "navigation" } })],
      [tile("Apps and windows", { type: "openPanel", panel: { menu: "windows" } }), tile("Editing", { type: "openPanel", panel: { menu: "editing" } }), tile("Browser", { type: "openPanel", panel: { menu: "browser" } })],
      [tile("Media", { type: "openPanel", panel: { menu: "media" } }), tile("Zoom", { type: "openPanel", panel: { menu: "zoom" } }), tile("Displays", { type: "openPanel", panel: { menu: "displays" } })],
      [tile("Scanning", { type: "openPanel", panel: { menu: "scanning" } }), tile("My panels", { type: "myPanels" }), tile("Close menu", { type: "close" })],
    ] } },
    { kind: "editing", name: "Editing", override: null, default: { id: "builtin-editing", version: 1, name: "Editing", description: "", rows: [
      [tile("Copy", { type: "command", command: "copy" }), tile("Cut", { type: "command", command: "cut" }), tile("Paste", { type: "command", command: "paste" })],
      [tile("Select all", { type: "command", command: "selectAll" }), tile("Undo", { type: "command", command: "undo" }), tile("Redo", { type: "command", command: "redo" })],
      [tile("Save", { type: "command", command: "save" }), tile("Find", { type: "command", command: "find" }), tile("Dictation", { type: "command", command: "dictation" })],
      [tile("Back", { type: "back" }), tile("Close menu", { type: "close" })],
    ] } },
    { kind: "browser", name: "Browser", override: null, default: { id: "builtin-browser", version: 1, name: "Browser", description: "", rows: [
      [tile("Back", { type: "command", command: "browserBack" }), tile("Forward", { type: "command", command: "browserForward" }), tile("Reload", { type: "command", command: "reload" })],
      [tile("Tabs", { type: "openPanel", panel: { menu: "tabs" } }), tile("Address bar", { type: "command", command: "address" })],
      [tile("Back", { type: "back" }), tile("Close menu", { type: "close" })],
    ] } },
    { kind: "tabs", name: "Tabs", override: null, default: { id: "builtin-tabs", version: 1, name: "Tabs", description: "", rows: [
      [tile("New tab", { type: "command", command: "newTab" }), tile("Close tab", { type: "command", command: "closeTab" }), tile("Reopen tab", { type: "command", command: "reopenTab" })],
      [tile("Next tab", { type: "command", command: "nextTab" }), tile("Previous tab", { type: "command", command: "previousTab" })],
      [tile("Back", { type: "back" }), tile("Close menu", { type: "close" })],
    ] } },
    { kind: "mouse", name: "More clicks", override: null, default: { id: "builtin-mouse", version: 1, name: "More clicks", description: "", rows: [
      [tile("Middle click", { type: "command", command: "middleClick" }), tile("Triple click", { type: "command", command: "tripleClick" }), tile("Shift-click", { type: "command", command: "shiftClick" })],
      [tile("Ctrl-click", { type: "command", command: "ctrlClick" }), tile("Alt-click", { type: "command", command: "altClick" }), tile("Windows-click", { type: "command", command: "metaClick" })],
      [tile("Back", { type: "back" }), tile("Close menu", { type: "close" })],
    ] } },
    { kind: "displays", name: "Displays", override: null, default: { id: "builtin-displays", version: 1, name: "Displays", description: "", rows: [
      [tile("Next display", { type: "display", next: true }), tile("Previous display", { type: "display", next: false })],
      [tile("Back", { type: "back" }), tile("Close menu", { type: "close" })],
    ] } },
  ];
  // Each built-in panel's colour, as the app sends it; Home's tiles wear the colour of what they open.
  const menuColors = { navigation: "blue", mouse: "green", editing: "orange", windows: "purple", browser: "pink", tabs: "pink", media: "red", zoom: "yellow", displays: "yellow", scanning: "grey" };
  const opening = (action) => action.type !== "openPanel" ? undefined
    : action.panel === "keyboard" ? "blue" : action.panel === "mouse" || action.panel === "point" ? "green"
    : typeof action.panel === "object" ? menuColors[action.panel.menu] : undefined;
  for (const menu of builtins) {
    menu.color = menuColors[menu.kind] ?? null;
    if (menu.kind === "home") for (const cell of menu.default.rows.flat()) { const color = opening(cell.action); if (color) cell.color = color; }
  }
  // The mouse panel and the keyboard, the keyboard with a row added below its keys.
  const key = (label, weight = 1) => ({ label, weight });
  const page = (label, weight, page = "other") => ({ label, weight, page });
  const keys = (labels, weight = 1) => labels.split("").map((label) => key(label, weight));
  const extras = [
    { target: "mouse", name: "Mouse panel", title: "Mouse", color: "green", rows: [], columns: [], fixed: [
      ["Left click", "Right click", "Double click", "Start drag"].map((label) => key(label)),
      ["↖", "↑", "↗", "Scroll up"].map((label) => key(label)),
      ["←", "Radar", "→"].map((label) => key(label)),
      ["↙", "↓", "↘", "Scroll down"].map((label) => key(label)),
      [key("Home", 0.64), page("Movement", 0.84, "current"), page("Speed and more", 1.04), key("Keyboard", 0.84), key("Close", 0.64)],
    ] },
    { target: "keyboard", name: "Keyboard", title: "Keyboard", color: "blue", rows: [[tile("Hello", { type: "text", text: "Hello, how are you?" }, 2), tile("My panels", { type: "myPanels" })]], columns: [[tile("Hi", { type: "text", text: "Hi there" }), tile("Pause", { type: "pause" })]], fixed: [
      [key("⇥", 1.6), ...keys("qwertyuiop"), key("⌫", 1.9)],
      [key("Caps lock", 1.6), ...keys("asdfghjkl'"), key("↩", 1.9)],
      [key("⬆", 1.6), ...keys("zxcvbnm,./")],
      [key("Ctrl", 1.6), key("Alt", 1.6), key("Space", 4), key("Windows", 1.6), key("Dictation", 1.5)],
      [key("Close keyboard", 1.5), page("Letters", 1.3, "current"), page("Navigation", 1.3), page("Symbols", 1.3), key("Show numbers", 1.5), key("Position", 1.5), key("Use simple QWERTY", 1.5)],
    ] },
  ];
  const icons = {
    key: "Keyboard", text: "TextCursorInput", "key.Enter": "CornerDownLeft",
    "command.copy": "Copy", "command.paste": "ClipboardPaste", "command.undo": "Undo2",
    "command.switchNext": "ArrowRightToLine", "command.playPause": "Play", "click.left": "MousePointer2",
    "panel.open": "PanelsTopLeft", "panel.list": "LayoutGrid", back: "ArrowLeft", close: "X", pause: "Pause",
    "panel.keyboard": "Keyboard", "panel.mouse": "Mouse", "panel.point": "Crosshair", "panel.switchify": "AppWindow",
    "menu.home": "House", "menu.mouse": "MousePointerClick", "menu.editing": "Pencil", "menu.windows": "AppWindow",
    "menu.moveWindow": "MoveDiagonal", "menu.browser": "Globe", "menu.tabs": "PanelsTopLeft", "menu.zoom": "ZoomIn",
    "menu.media": "Music", "menu.displays": "Monitor", "menu.scanning": "ScanLine", "menu.navigation": "Move",
    "menu.shutDown": "Power", "menu.restart": "RotateCw", "menu.power": "Power",
  };
  const entry = (id, name, category, categoryLabel, action, keywords = [], parameter) => ({ id, name, icon: icons[id], category, categoryLabel, keywords, action, needsPoint: false, ...(parameter ? { parameter } : {}) });
  const actions = [
    entry("key", "Press keys", "typing", "Typing", { type: "key", keys: [] }, ["shortcut"], { kind: "keys", min: 1, max: 4 }),
    entry("text", "Type text", "typing", "Typing", { type: "text", text: "" }, ["phrase"], { kind: "text", maxChars: 200 }),
    entry("key.Enter", "Enter", "typing", "Typing", { type: "key", keys: ["Enter"] }, ["return"]),
    entry("command.copy", "Copy", "editing", "Editing", { type: "command", command: "copy" }, ["clipboard"]),
    entry("command.paste", "Paste", "editing", "Editing", { type: "command", command: "paste" }, ["clipboard"]),
    entry("command.undo", "Undo", "editing", "Editing", { type: "command", command: "undo" }),
    entry("command.switchNext", "Switch app forward", "windows", "Apps and windows", { type: "command", command: "switchNext" }, ["alt tab"]),
    entry("command.playPause", "Play / pause", "media", "Media", { type: "command", command: "playPause" }, ["music"]),
    entry("click.left", "Left click", "mouse", "Mouse", { type: "click", button: "left", count: 1 }),
    entry("panel.open", "Open a panel", "panels", "Panels and menus", { type: "openCustomPanel", id: "" }, ["link", "keyboard", "menu"], { kind: "panel", choices: [
      ["panel.keyboard", "Keyboard", "keyboard"], ["panel.mouse", "Mouse", "mouse"], ["panel.point", "Point", "point"], ["panel.switchify", "Switchify", "switchify"],
      ...["home", "mouse", "editing", "windows", "moveWindow", "browser", "tabs", "zoom", "media", "displays", "scanning", "navigation", "shutDown", "restart", "power"].map((menu) => [`menu.${menu}`, { mouse: "More clicks", windows: "Apps and windows", moveWindow: "Move window", shutDown: "Shut down" }[menu] ?? menu[0].toUpperCase() + menu.slice(1), { menu }]),
    ].map(([id, name, panel]) => ({ id, name, icon: icons[id], action: { type: "openPanel", panel } })) }),
    entry("panel.list", "Open my panels", "panels", "Panels and menus", { type: "myPanels" }),
    entry("back", "Back", "panels", "Panels and menus", { type: "back" }),
    entry("close", "Close panel", "panels", "Panels and menus", { type: "close" }),
    entry("pause", "Pause scanning", "scanning", "Scanning", { type: "pause" }),
  ];
  const callbacks = new Map();
  const listeners = new Map();
  let nextId = 1;
  const clone = (v) => structuredClone(v);
  const emit = (event, payload) => {
    for (const id of listeners.get(event) ?? []) callbacks.get(id)?.({ event, id, payload });
  };
  const fake = {
    app, switches, scan, emit,
    pushApp() { emit("app-state-changed", clone(app)); },
    pushSwitches() { emit("switches-changed", clone(switches)); },
  };
  window.__fake = fake;
  window.__TAURI_EVENT_PLUGIN_INTERNALS__ = { unregisterListener: () => undefined };
  window.__TAURI_INTERNALS__ = {
    metadata: { currentWindow: { label: "main" }, currentWebview: { label: "main" } },
    transformCallback(cb) { const id = nextId++; callbacks.set(id, cb); return id; },
    unregisterCallback(id) { callbacks.delete(id); },
    convertFileSrc: (p) => p,
    async invoke(cmd, args = {}) {
      switch (cmd) {
        case "plugin:event|listen": {
          const list = listeners.get(args.event) ?? [];
          list.push(args.handler); listeners.set(args.event, list); return args.handler;
        }
        case "plugin:event|unlisten": return null;
        case "get_app_state": case "check_accessibility": case "mark_setup_shown": case "check_for_updates":
          return clone(app);
        case "save_settings": Object.assign(app.settings, args.settings); return clone(app);
        case "complete_setup": app.setup = { shown: true, completed: true, autoOpenEligible: false }; return clone(app);
        case "approve_pairing": case "reject_pairing": return clone(app);
        case "get_switches": return clone(switches);
        case "save_switches": switches.settings = args.settings; switches.capture = { active: false, key: null, error: null }; return clone(switches);
        case "begin_switch_capture": switches.capture = { active: true, key: null, error: null }; return clone(switches);
        case "cancel_switch_capture": switches.capture = { active: false, key: null, error: null }; return clone(switches);
        case "set_switch_keyboard_entry": switches.keyboardEntry = args.active; return clone(switches);
        case "get_point_scan": case "set_keyboard_layout": return clone(scan);
        case "configure_point_scan": Object.assign(scan.config, args.config ?? {}); return clone(scan);
        case "list_custom_panels": return clone(panels);
        case "list_builtin_panels": return clone(builtins);
        case "save_builtin_panel": case "reset_builtin_panel": return { outcome: "done", list: clone(builtins) };
        case "list_panel_extras": case "save_panel_extras": return clone(extras);
        case "save_custom_panel": return { outcome: "done", list: clone(panels) };
        case "list_outside_changes": return { panels: {}, menus: {} };
        case "get_command_line_tool": return { included: true, installed: false, folder: "C:\\Program Files\\Switchify PC", reachable: true };
        case "get_panel_actions": return clone(actions);
        case "check_panel_action": return "";
        case "get_account": case "get_account_status":
          return { available: true, signedIn: false, email: null, pendingEmail: null, keychainUnavailable: false };
        case "get_settings_sync": return { status: "off", lastSyncedAt: null, message: null };
        case "take_navigation_request": return null;
        // Practice mid-scan, with the highlight on its way to the setup guide's goal.
        case "begin_switch_practice": case "get_switch_practice":
          return { active: true, source: "This computer", message: "Select received. Highlight moves among the practice blocks.", input: "Head switch", action: "select", completed: 0, lastChoice: null, automatic: true,
            blocks: [1, 2, 3, 4, 5, 6].map((n) => ({ id: String(n - 1), label: `Block ${n}`, selected: n === 2 })) };
        default: return null;
      }
    },
  };
};

const browser = await puppeteer.launch({
  executablePath: chrome,
  headless: true,
  args: ["--hide-scrollbars", "--font-render-hinting=none"],
});

const defaultViewport = { width: 1100, height: 760, deviceScaleFactor: 2 };

async function open(platform, viewport = {}) {
  const page = await browser.newPage();
  await page.setViewport({ ...defaultViewport, ...viewport });
  await page.emulateMediaFeatures([
    { name: "prefers-color-scheme", value: "light" },
    { name: "prefers-reduced-motion", value: "reduce" },
  ]);
  await page.evaluateOnNewDocument(bridge, platform);
  await page.goto(url, { waitUntil: "networkidle0" });
  await page.waitForSelector("nav");
  return page;
}

const pause = (ms = 400) => new Promise((r) => setTimeout(r, ms));
async function click(page, text, selector = "button") {
  const handle = await page.waitForFunction((sel, t) =>
    [...document.querySelectorAll(sel)].find((el) => !el.closest("[inert]") && !el.closest("[hidden]") &&
      (el.getAttribute("aria-label") === t || el.textContent.trim() === t)), { timeout: 5000 }, selector, text);
  await handle.asElement().click();
  await pause();
}
async function shot(page, name, selector) {
  if (!keep.has(name)) return;
  // A click leaves the pointer where it was, hovering whatever has taken that place since.
  await page.mouse.move(0, 0);
  await pause(600);
  const file = path.join(outDir, `${name}.png`);
  if (selector) {
    const el = await page.waitForSelector(selector);
    await el.screenshot({ path: file });
  } else {
    await page.screenshot({ path: file });
  }
  console.log("wrote", file);
}
async function fake(page, fn, ...args) { await page.evaluate(fn, ...args); await pause(); }

const headSwitch = { id: "head", name: "Head switch", key: "Space", pressAction: "select", holdActions: [] };

// Setup guide
for (const platform of ["windows", "macos"]) {
  const page = await open(platform, { height: 1000 });
  await click(page, "Help");
  await click(page, "Open setup guide");
  await shot(page, `setup-input-access-${platform}`, ".setup-dialog");
  if (platform === "windows") {
    // The connection choices name themselves with their bold line, not their whole text.
    await click(page, "Switchify on my Android phone or tablet", ".setup-connection strong");
    await click(page, "Next");
    await shot(page, "setup-connect-phone", ".setup-dialog");
    await click(page, "Back");
    await click(page, "A switch on this computer", ".setup-connection strong");
    await shot(page, "setup-connect", ".setup-dialog");
    await click(page, "Next");
    // Reduced motion is emulated, so the demo starts paused on the first item.
    await shot(page, "setup-pace", ".setup-dialog");
    await click(page, "Next");
    await click(page, "Start with system");
    await click(page, "Don’t share");
    await shot(page, "setup-last-choices", ".setup-dialog");
    await click(page, "Next");
    await shot(page, "setup-add-switch-empty", ".setup-dialog");
    await fake(page, (s) => { window.__fake.switches.settings.bindings = [s]; window.__fake.pushSwitches(); }, headSwitch);
    await shot(page, "setup-add-switch-saved", ".setup-dialog");
    await click(page, "Next");
    await click(page, "Start practice");
    await shot(page, "setup-try", ".setup-dialog");
    await click(page, "Finish");
    await shot(page, "setup-ready", ".setup-dialog");
  }
  await page.close();
}

// Switches page
{
  const page = await open("windows", { height: 1600 });
  await click(page, "Switches");
  await shot(page, "switches-empty", "main");
  await click(page, "Add switch");
  await page.setViewport(defaultViewport);
  await shot(page, "add-switch-waiting");
  await page.setViewport({ ...defaultViewport, height: 1600 });
  await fake(page, () => { window.__fake.switches.capture = { active: false, key: "Space", error: null }; window.__fake.pushSwitches(); });
  await page.type('input[aria-label="New switch name"]', "Head switch");
  await shot(page, "add-switch-learned", ".switch-row[data-open]");
  await page.close();
}
{
  const page = await open("windows", { height: 1600 });
  await fake(page, (s) => {
    window.__fake.switches.settings.bindings = [s, { id: "foot", name: "Foot pedal", key: "F13", pressAction: "next", holdActions: ["back", "stop"] }];
    window.__fake.pushSwitches();
  }, { ...headSwitch, holdActions: ["openKeyboard", "pause"] });
  await click(page, "Switches");
  await shot(page, "switches-saved", "main");
  await click(page, "Edit Head switch");
  await shot(page, "switch-editor", ".switch-row[data-open]");
  await page.close();
}

// Panels and the editor
{
  const page = await open("windows", { height: 900 });
  await click(page, "Panels");
  await page.waitForSelector('#builtin-heading');
  await shot(page, "panels", "main");
  await page.setViewport({ ...defaultViewport, width: 1440, height: 1350 });
  await click(page, "Greetings, 8 tiles");
  await click(page, "Row 1, tile 1: Hello, Type \"Hello, how are you?\", blue");
  await shot(page, "panel-editor", "main");
  await click(page, "Row 2, tile 2: Writing, Open Writing");
  await click(page, "Panel to open: Writing. Change");
  await shot(page, "panel-chooser", ".panel-chooser");
  await page.close();
}
{
  const page = await open("windows", { width: 1500, height: 1000 });
  await click(page, "Panels");
  await click(page, "Home, not changed");
  await shot(page, "builtin-menu-editor", "main");
  await page.close();
}
{
  const page = await open("windows", { width: 1600, height: 1100 });
  await click(page, "Panels");
  await click(page, "Keyboard, 1 extra row and 1 column");
  await shot(page, "panel-extras-editor", "main");
  await page.close();
}

// Home and pairing
{
  const page = await open("windows", { height: 1540 });
  await fake(page, (s) => { window.__fake.switches.settings.bindings = [s]; window.__fake.app.setup.completed = true; window.__fake.pushSwitches(); window.__fake.pushApp(); }, headSwitch);
  await shot(page, "home");
  await page.setViewport({ ...defaultViewport, height: 1025 });
  await click(page, "Mouse");
  await shot(page, "mouse-settings");
  await click(page, "Home");
  await page.setViewport(defaultViewport);
  await page.type('input[aria-label="Find a setting"]', "speed");
  await shot(page, "find");
  await click(page, "Clear search");
  await click(page, "Settings");
  await click(page, "Mobile");
  await fake(page, () => {
    window.__fake.app.pendingPairings = [{ requestId: "r1", deviceId: "d1", deviceName: "Pixel 8", verificationCode: "482913", expiresAt: Date.now() + 120000 }];
    window.__fake.pushApp();
  });
  await shot(page, "pairing-request");
  await page.close();
}

if (keep.has("settings-categories")) {
  const page = await open("windows", { width: 1280, height: 960 });
  await click(page, "Settings");
  await shot(page, "settings-categories");
  await page.close();
}

if (keep.has("other-apps")) {
  const page = await open("windows", { height: 1600 });
  await click(page, "Settings");
  await click(page, "Other apps");
  await click(page, "Let other apps edit my panels", "label");
  await page.evaluate(() => window.scrollTo(0, 0));
  await shot(page, "other-apps");
  await page.close();
}

await browser.close();
