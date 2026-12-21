import { openUrl } from "@tauri-apps/plugin-opener";
import { invoke } from "@tauri-apps/api/core";
import { listen, type UnlistenFn } from "@tauri-apps/api/event";
import type { AccountView, AppSettings, AppState, Feedback, BuiltinPanelView, CommandLineToolChange, CommandLineToolView, CustomPanel, EditorOutcome, KeyboardLayout, LicenceView, ModifierOverlaySnapshot, OutsideChanges, PanelAction, PanelActionEntry, PanelCell, PanelExtrasView, PanelImportMode, PanelReview, PointScanConfig, PointScanState, PracticeView, RemoteConfig, SwitchProfile, SwitchSettings, SwitchState, SyncView, TileColor, TrialTarget, UpdateProgress } from "./types";

/** Whether this window runs in the app. A plain browser build has no backend. */
export const hasBackend = () => "__TAURI_INTERNALS__" in window;

export type { UnlistenFn };
export type ProfileExitAction = "hide" | "quit";
export type NavigationTarget = "home" | "settings" | "profiles";

/** No panel or menu changed by another app, as the page has in a plain browser and before it loads. */
export const noOutsideChanges: OutsideChanges = { panels: {}, menus: {} };

/** A build without the command-line tool, such as the page in a plain browser. */
export const noCommandLineTool: CommandLineToolView = { included: false, installed: "no", folder: null, reachable: true };

export const browserState: AppState = {
  bluetooth: "initializing",
  accessibility: "required",
  desktopId: "browser",
  pendingPairings: [],
  pairedDevices: [],
  connectedDeviceName: null,
  lastActivity: null,
  settings: {
    startWithSystem: false, pointerScalePercent: 100, mouseRepeatEnabled: true,
    moveRepeatIntervalMs: 250, scrollRepeatIntervalMs: 250, mouseMovement: "smooth", mouseBlockSize: "medium", mouseBlockIntervalMs: 0,
    mouseRepeatAccelerationDurationMs: 1000,
    keyRepeatEnabled: true, keyRepeatIntervalMs: 250, keyRepeatInitialDelayMs: 500,
    scanKeyRepeatEnabled: false,
    dwellClickEnabled: false, dwellClickDelayMs: 1000,
    cursorOverlayEnabled: true, cursorOverlaySize: "medium", cursorOverlayColor: "red",
    cursorOverlayVisibility: "whileControlling",
    cursorCrosshairs: false, shareDiagnostics: false, autoApproveAccountDevices: true, syncSwitches: true, textSizePercent: 0, otherAppsEditPanels: false, updateChannel: null,
  },
  capabilities: {
    platform: navigator.userAgent.includes("Mac") ? "macos" : "windows",
    grid3: false, uiAccess: false, displayNavigation: false, cursorOverlay: true,
  },
  version: __APP_VERSION__,
  diagnostics: { recentBluetooth: [], lastDisconnect: null, recentErrors: [] },
  telemetry: { consent: "undecided", available: true },
  setup: { shown: false, completed: false, autoOpenEligible: true },
  updater: { status: "unconfigured", version: null, downloadedBytes: 0, totalBytes: null, error: null, retryAction: null },
  switchKeysReleased: false,
};

const emptyBindings = () => Array.from({ length: 8 }, (_, index) => ({
  switchId: index + 1,
  type: "none" as const,
}));

// Plain browser builds have no backend, so the account is shown as unavailable.
const browserAccount: AccountView = { available: false, signedIn: false, email: null, googlePending: false, pendingEmail: null, keychainUnavailable: false };
const accountCall = (command: string, args?: Record<string, unknown>) => hasBackend()
  ? invoke<AccountView>(command, args)
  : Promise.resolve(structuredClone(browserAccount));

let browserPanels: CustomPanel[] = [];
// A few of the built-in menus, enough for a plain browser to show the page.
const browserTile = (label: string, action: PanelAction) => ({ label, action, span: 1 });
const browserBuiltinDefaults: BuiltinPanelView[] = [
  { kind: "home", name: "Home", override: null, default: { id: "builtin-home", version: 1, name: "Home", description: "", rows: [
    [browserTile("Point", { type: "openPanel", panel: "point" }), browserTile("Mouse", { type: "openPanel", panel: "mouse" }), browserTile("Keyboard", { type: "openPanel", panel: "keyboard" }), browserTile("Navigation", { type: "openPanel", panel: { menu: "navigation" } })],
    [browserTile("Apps and windows", { type: "openPanel", panel: { menu: "windows" } }), browserTile("Editing", { type: "openPanel", panel: { menu: "editing" } }), browserTile("Browser", { type: "openPanel", panel: { menu: "browser" } })],
    [browserTile("Media", { type: "openPanel", panel: { menu: "media" } }), browserTile("Zoom", { type: "openPanel", panel: { menu: "zoom" } }), browserTile("Displays", { type: "openPanel", panel: { menu: "displays" } })],
    [browserTile("Scanning", { type: "openPanel", panel: { menu: "scanning" } }), browserTile("My panels", { type: "myPanels" }), browserTile("Close menu", { type: "close" })],
  ] } },
  { kind: "editing", name: "Editing", override: null, default: { id: "builtin-editing", version: 1, name: "Editing", description: "", rows: [
    [browserTile("Copy", { type: "command", command: "copy" }), browserTile("Cut", { type: "command", command: "cut" }), browserTile("Paste", { type: "command", command: "paste" })],
    [browserTile("Select all", { type: "command", command: "selectAll" }), browserTile("Undo", { type: "command", command: "undo" }), browserTile("Redo", { type: "command", command: "redo" })],
    [browserTile("Save", { type: "command", command: "save" }), browserTile("Find", { type: "command", command: "find" }), browserTile("Dictation", { type: "command", command: "dictation" })],
    [browserTile("Back", { type: "back" }), browserTile("Close menu", { type: "close" })],
  ] } },
  { kind: "browser", name: "Browser", override: null, default: { id: "builtin-browser", version: 1, name: "Browser", description: "", rows: [
    [browserTile("Back", { type: "command", command: "browserBack" }), browserTile("Forward", { type: "command", command: "browserForward" }), browserTile("Reload", { type: "command", command: "reload" })],
    [browserTile("Tabs", { type: "openPanel", panel: { menu: "tabs" } }), browserTile("Address bar", { type: "command", command: "address" })],
    [browserTile("Back", { type: "back" }), browserTile("Close menu", { type: "close" })],
  ] } },
  { kind: "tabs", name: "Tabs", override: null, default: { id: "builtin-tabs", version: 1, name: "Tabs", description: "", rows: [
    [browserTile("New tab", { type: "command", command: "newTab" }), browserTile("Close tab", { type: "command", command: "closeTab" }), browserTile("Reopen tab", { type: "command", command: "reopenTab" })],
    [browserTile("Next tab", { type: "command", command: "nextTab" }), browserTile("Previous tab", { type: "command", command: "previousTab" })],
    [browserTile("Back", { type: "back" }), browserTile("Close menu", { type: "close" })],
  ] } },
  { kind: "mouse", name: "More clicks", override: null, default: { id: "builtin-mouse", version: 1, name: "More clicks", description: "", rows: [
    [browserTile("Middle click", { type: "command", command: "middleClick" }), browserTile("Triple click", { type: "command", command: "tripleClick" }), browserTile("Shift-click", { type: "command", command: "shiftClick" })],
    [browserTile("Ctrl-click", { type: "command", command: "ctrlClick" }), browserTile("Alt-click", { type: "command", command: "altClick" }), browserTile("Windows-click", { type: "command", command: "metaClick" })],
    [browserTile("Back", { type: "back" }), browserTile("Close menu", { type: "close" })],
  ] } },
  { kind: "displays", name: "Displays", override: null, default: { id: "builtin-displays", version: 1, name: "Displays", description: "", rows: [
    [browserTile("Next display", { type: "display", next: true }), browserTile("Previous display", { type: "display", next: false })],
    [browserTile("Back", { type: "back" }), browserTile("Close menu", { type: "close" })],
  ] } },
];
// As shipped, each menu has its own colour and Home's tiles wear the colour of the panel they open.
const browserMenuColors: Record<string, TileColor> = { navigation: "blue", mouse: "green", editing: "orange", windows: "purple", moveWindow: "purple", browser: "pink", tabs: "pink", media: "red", zoom: "yellow", displays: "yellow", scanning: "grey" };
const browserOpeningColor = (action: PanelAction): TileColor | undefined => action.type !== "openPanel" ? undefined
  : action.panel === "keyboard" ? "blue" : action.panel === "mouse" || action.panel === "point" ? "green"
  : typeof action.panel === "object" ? browserMenuColors[action.panel.menu] : undefined;
for (const menu of browserBuiltinDefaults) {
  menu.color = browserMenuColors[menu.kind] ?? null;
  if (menu.kind === "home") for (const cell of menu.default.rows.flat()) { const color = browserOpeningColor(cell.action); if (color) cell.color = color; }
}
let browserBuiltins: BuiltinPanelView[] = structuredClone(browserBuiltinDefaults);
// The mouse panel's and the keyboard's keys, enough for a plain browser to draw them.
const browserKey = (label: string, weight = 1) => ({ label, weight });
const browserKeys = (labels: string, weight = 1) => labels.split("").map((label) => browserKey(label, weight));
const browserExtrasDefaults: PanelExtrasView[] = [
  { target: "mouse", name: "Mouse panel", title: "Mouse", color: "green", rows: [], columns: [], fixed: [
    ["Left click", "Right click", "Double click", "Start drag"].map((label) => browserKey(label)),
    ["↖", "↑", "↗", "Scroll up"].map((label) => browserKey(label)),
    ["←", "Radar", "→"].map((label) => browserKey(label)),
    ["↙", "↓", "↘", "Scroll down"].map((label) => browserKey(label)),
    [browserKey("Home", 0.64), browserKey("Movement •", 0.84), browserKey("Speed and more", 1.04), browserKey("Keyboard", 0.84), browserKey("Close", 0.64)],
  ] },
  { target: "keyboard", name: "Keyboard", title: "Keyboard", color: "blue", rows: [], columns: [], fixed: [
    [browserKey("⇥", 1.6), ...browserKeys("qwertyuiop"), browserKey("⌫", 1.9)],
    [browserKey("Caps lock", 1.6), ...browserKeys("asdfghjkl'"), browserKey("↩", 1.9)],
    [browserKey("⬆", 1.6), ...browserKeys("zxcvbnm,./")],
    [browserKey("Ctrl", 1.6), browserKey("Alt", 1.6), browserKey("Space", 4), browserKey("Windows", 1.6), browserKey("Dictation", 1.5)],
    [browserKey("Close keyboard", 1.5), browserKey("Letters •", 1.3), browserKey("Navigation", 1.3), browserKey("Numbers", 1.3), browserKey("Symbols", 1.3), browserKey("Position", 1.5), browserKey("Use simple QWERTY", 1.5)],
  ] },
];
let browserExtras: PanelExtrasView[] = structuredClone(browserExtrasDefaults);
/** Tests share one module; each starts with no panels, the menus as shipped and no extra rows. */
export function resetBrowserPanels() { browserPanels = []; browserBuiltins = structuredClone(browserBuiltinDefaults); browserExtras = structuredClone(browserExtrasDefaults); }

let browserProfiles: SwitchProfile[] = [{
  id: "builtin.keyboard",
  version: 1,
  name: "Generic keyboard",
  provider: "mapped",
  builtIn: true,
  bindings: emptyBindings(),
}];

/** Subscribes to a backend event. A plain browser has no backend, so nothing arrives there. */
async function subscribe<T>(event: string, handler: (payload: T) => void): Promise<UnlistenFn> {
  if (!hasBackend()) return () => undefined;
  return listen<T>(event, (message) => handler(message.payload));
}

async function panelFileCommand<T>(command: string, args: Record<string, unknown>) {
  if (!hasBackend()) throw new Error("Open Switchify PC to import or export panels.");
  return call<T>(command, args);
}

async function call<T>(command: string, args?: Record<string, unknown>): Promise<T> {
  if (!hasBackend()) return structuredClone(browserState) as T;
  return invoke<T>(command, args);
}

/** A plain browser's answer to an editor change: made only when the saved copy is still the one the editor opened, as the backend checks. */
function browserOutcome<T>(current: boolean, change: () => void, list: () => T): Promise<EditorOutcome<T>> {
  if (current) change();
  return Promise.resolve({ outcome: current ? "done" : "changed", list: structuredClone(list()) });
}

/** The version of a menu's rearranged copy in a plain browser, or 0 as shipped. */
const browserMenuVersion = (kind: string) => browserBuiltins.find((menu) => menu.kind === kind)?.override?.version ?? 0;

/** Saves a panel the editor opened at `expectedVersion`, or (null) a new one that must not exist yet. */
function savePanelExpecting(panel: CustomPanel, expectedVersion: number | null) {
  if (hasBackend()) return call<EditorOutcome<CustomPanel[]>>("save_custom_panel", { panel, expectedVersion });
  const existing = browserPanels.find((item) => item.id === panel.id);
  return browserOutcome((existing?.version ?? null) === expectedVersion, () => {
    browserPanels = [...browserPanels.filter((item) => item.id !== panel.id), { ...structuredClone(panel), version: existing ? existing.version + 1 : 1 }];
  }, () => browserPanels);
}

export const api = {
  openUrl,
  /** Writes only on an explicit copy action; never reads clipboard contents. */
  copyText: (text: string): Promise<void> => hasBackend()
    ? call<void>("plugin:clipboard-manager|write_text", { text })
    : navigator.clipboard.writeText(text),
  state: () => call<AppState>("get_app_state"),
  approvePairing: (requestId: string) => call<AppState>("approve_pairing", { requestId }),
  rejectPairing: (requestId: string) => call<AppState>("reject_pairing", { requestId }),
  checkAccessibility: (prompt: boolean) => call<AppState>("check_accessibility", { prompt }),
  disconnectAll: () => call<AppState>("disconnect_all"),
  setSwitchKeysReleased: (released: boolean) => {
    if (hasBackend()) return call<AppState>("set_switch_keys_released", { released });
    browserState.switchKeysReleased = released;
    return Promise.resolve(structuredClone(browserState));
  },
  forgetDevice: (deviceId: string) => call<AppState>("forget_device", { deviceId }),
  saveSettings: (settings: AppSettings) => {
    if (hasBackend()) return call<AppState>("save_settings", { settings });
    browserState.settings = structuredClone(settings);
    return Promise.resolve(structuredClone(browserState));
  },
  setTelemetryConsent: (enabled: boolean) => {
    if (hasBackend()) return call<AppState>("set_telemetry_consent", { enabled });
    browserState.telemetry = { ...browserState.telemetry, consent: enabled ? "enabled" : "disabled" };
    browserState.settings.shareDiagnostics = enabled;
    return Promise.resolve(structuredClone(browserState));
  },
  /** Sends feedback written in Help once. Rejects with the message the form shows. A plain browser has nowhere to send it. */
  sendFeedback: async (feedback: Feedback): Promise<void> => {
    if (hasBackend()) await invoke<null>("send_feedback", { feedback });
  },
  markSetupShown: () => {
    if (hasBackend()) return call<AppState>("mark_setup_shown");
    browserState.setup.shown = true;
    return Promise.resolve(structuredClone(browserState));
  },
  completeSetup: (startWithSystem: boolean, shareDiagnostics: boolean) => {
    if (hasBackend()) return call<AppState>("complete_setup", { startWithSystem, shareDiagnostics });
    browserState.settings.startWithSystem = startWithSystem;
    browserState.settings.shareDiagnostics = shareDiagnostics;
    browserState.telemetry.consent = shareDiagnostics ? "enabled" : "disabled";
    browserState.setup = { shown: true, completed: true, autoOpenEligible: false };
    return Promise.resolve(structuredClone(browserState));
  },
  listProfiles: () => hasBackend()
    ? call<SwitchProfile[]>("list_switch_profiles")
    : Promise.resolve(structuredClone(browserProfiles)),
  saveProfile: (profile: SwitchProfile) => {
    if (hasBackend()) return call<SwitchProfile[]>("save_switch_profile", { profile });
    browserProfiles = [...browserProfiles.filter((item) => item.id !== profile.id), structuredClone(profile)];
    return Promise.resolve(structuredClone(browserProfiles));
  },
  deleteProfile: (profileId: string) => {
    if (hasBackend()) return call<SwitchProfile[]>("delete_switch_profile", { profileId });
    browserProfiles = browserProfiles.filter((item) => item.id !== profileId || item.builtIn);
    return Promise.resolve(structuredClone(browserProfiles));
  },
  /** The action library for custom panels, filtered by every word of `query` when given. */
  panelActions: (query?: string) => hasBackend()
    ? call<PanelActionEntry[]>("get_panel_actions", { query: query ?? null })
    : Promise.resolve([]),
  /** Validates an action built from a template and returns its default tile label. */
  checkPanelAction: (action: PanelAction) => hasBackend()
    ? invoke<string>("check_panel_action", { action })
    : Promise.resolve(action.type),
  reviewPanelExport: (ids: string[]) => panelFileCommand<PanelReview>("review_panel_export", { ids }),
  savePanelExport: (token: string) => panelFileCommand<boolean>("save_panel_export", { token }),
  reviewPanelImport: (queued: boolean) => panelFileCommand<PanelReview | null>("review_panel_import", { queued }),
  confirmPanelImport: (token: string, mode: PanelImportMode) => panelFileCommand<PanelReview | null>("confirm_panel_import", { token, mode }),
  cancelPanelTransfer: (token: string) => panelFileCommand<void>("cancel_panel_transfer", { token }),
  panelFilePending: () => hasBackend() ? call<boolean>("panel_file_pending") : Promise.resolve(false),
  onPanelFileOpen: (handler: () => void) => subscribe("panel-file-open", handler),
  listPanels: () => hasBackend()
    ? call<CustomPanel[]>("list_custom_panels")
    : Promise.resolve(structuredClone(browserPanels)),
  /** Adds a new panel, which must not exist yet. */
  createPanel: (panel: CustomPanel) => savePanelExpecting(panel, null),
  /** Saves a panel the editor opened at `expectedVersion`; nothing changes if it moved on since. */
  savePanel: (panel: CustomPanel, expectedVersion: number) => savePanelExpecting(panel, expectedVersion),
  /** Deletes a panel the editor opened at `expectedVersion`; one already gone counts as deleted. */
  deletePanel: (panelId: string, expectedVersion: number) => {
    if (hasBackend()) return call<EditorOutcome<CustomPanel[]>>("delete_custom_panel", { panelId, expectedVersion });
    const saved = browserPanels.find((item) => item.id === panelId);
    return browserOutcome(saved === undefined || saved.version === expectedVersion, () => { browserPanels = browserPanels.filter((item) => item.id !== panelId); }, () => browserPanels);
  },
  /** The built-in menus, as shipped and as rearranged. */
  listBuiltinPanels: () => hasBackend()
    ? call<BuiltinPanelView[]>("list_builtin_panels")
    : Promise.resolve(structuredClone(browserBuiltins)),
  /** Saves a menu the editor opened at `expectedVersion`, 0 as shipped. */
  saveBuiltinPanel: (kind: string, panel: CustomPanel, expectedVersion: number) => {
    if (hasBackend()) return call<EditorOutcome<BuiltinPanelView[]>>("save_builtin_panel", { kind, panel, expectedVersion });
    const version = browserMenuVersion(kind);
    return browserOutcome(version === expectedVersion, () => { browserBuiltins = browserBuiltins.map((menu) => menu.kind === kind ? { ...menu, override: { ...structuredClone(panel), version: version + 1 } } : menu); }, () => browserBuiltins);
  },
  /** Puts back as shipped a menu the editor opened at `expectedVersion`; one already as shipped counts as put back. */
  resetBuiltinPanel: (kind: string, expectedVersion: number) => {
    if (hasBackend()) return call<EditorOutcome<BuiltinPanelView[]>>("reset_builtin_panel", { kind, expectedVersion });
    const version = browserMenuVersion(kind);
    return browserOutcome(version === expectedVersion || version === 0, () => { browserBuiltins = browserBuiltins.map((menu) => menu.kind === kind ? { ...menu, override: null } : menu); }, () => browserBuiltins);
  },
  /** The mouse panel and the keyboard with the rows added below their keys. */
  listPanelExtras: () => hasBackend()
    ? call<PanelExtrasView[]>("list_panel_extras")
    : Promise.resolve(browserExtras.map((view) => ({ ...structuredClone(view), revision: JSON.stringify([view.rows, view.columns]) }))),
  savePanelExtras: (target: string, rows: PanelCell[][], columns: PanelCell[][], expectedRevision?: string) => {
    if (hasBackend()) return call<PanelExtrasView[]>("save_panel_extras", { target, rows, columns, expectedRevision });
    const current = browserExtras.find((view) => view.target === target);
    if (expectedRevision !== undefined && expectedRevision !== JSON.stringify([current?.rows ?? [], current?.columns ?? []])) return Promise.reject("These extra tiles changed while you were editing. Your changes have not been saved. Reopen this panel to load the latest tiles before editing again.");
    browserExtras = browserExtras.map((view) => view.target === target ? { ...view, rows: structuredClone(rows), columns: structuredClone(columns) } : view);
    return api.listPanelExtras();
  },
  /** Panels and menus another app changed, for the Panels page. */
  listOutsideChanges: () => hasBackend()
    ? call<OutsideChanges>("list_outside_changes")
    : Promise.resolve({ ...noOutsideChanges }),
  getCommandLineTool: () => hasBackend()
    ? call<CommandLineToolView>("get_command_line_tool")
    : Promise.resolve({ ...noCommandLineTool }),
  setCommandLineTool: (change: CommandLineToolChange) => hasBackend()
    ? call<CommandLineToolView>("set_command_line_tool", { change })
    : Promise.resolve({ ...noCommandLineTool }),
  /** Opens a panel in the scanner and puts the window away. */
  tryPanel: (target: TrialTarget) => hasBackend()
    ? call<void>("try_panel", { target })
    : Promise.resolve(),
  onOutsideChanges: (handler: () => void) => subscribe("outside-changes-changed", () => handler()),
  onPanelsChanged: (handler: () => void) => subscribe("custom-panels-changed", () => handler()),
  completeProfileExit: () => hasBackend()
    ? invoke<void>("complete_profile_exit")
    : Promise.resolve(),
  cancelProfileExit: () => hasBackend()
    ? invoke<void>("cancel_profile_exit")
    : Promise.resolve(),
  checkForUpdates: () => call<AppState>("check_for_updates"),
  downloadUpdate: () => call<AppState>("download_update"),
  cancelUpdateDownload: () => call<AppState>("cancel_update_download"),
  installUpdate: () => call<AppState>("install_update"),
  exportDiagnostics: () => call<AppState>("export_diagnostics"),
  account: () => accountCall("get_account"),
  /** The account without re-reading the keychain, for background views. */
  accountStatus: () => accountCall("get_account_status"),
  signInWithGoogle: () => accountCall("sign_in_with_google"),
  requestSignInCode: (email: string) => accountCall("request_sign_in_code", { email }),
  verifySignInCode: (code: string) => accountCall("verify_sign_in_code", { code }),
  cancelSignIn: () => accountCall("cancel_sign_in"),
  signOut: () => accountCall("sign_out"),
  deleteAccount: () => accountCall("delete_account"),
  settingsSync: () => hasBackend()
    ? invoke<SyncView>("get_settings_sync")
    : Promise.resolve<SyncView>({ status: "off", lastSyncedAt: null, message: null }),
  syncSettingsNow: () => invoke<SyncView>("sync_settings_now"),
  resolveSettingsSync: (choice: "local" | "cloud") => invoke<SyncView>("resolve_settings_sync", { choice }),
  onSettingsSync: (handler: (view: SyncView) => void) => subscribe<SyncView>("settings-sync-changed", handler),
  onProfilesChanged: (handler: () => void) => subscribe("switch-profiles-changed", () => handler()),
  onAccount: (handler: (account: AccountView) => void) => subscribe<AccountView>("account-changed", handler),
  onState: (handler: (state: AppState) => void) => subscribe<AppState>("app-state-changed", handler),
  onUpdateProgress: (handler: (progress: UpdateProgress) => void) => subscribe<UpdateProgress>("update-progress", handler),
  onProfileExitRequested: (handler: (action: ProfileExitAction) => void) => subscribe<ProfileExitAction>("profile-exit-requested", handler),
  // Switch practice. Callers check practiceAvailable() first.
  beginSwitchPractice: (remote: boolean) => invoke<PracticeView>("begin_switch_practice", { remote }),
  switchPractice: () => invoke<PracticeView>("get_switch_practice"),
  endSwitchPractice: () => invoke<void>("end_switch_practice"),
  // Switches forwarded from Switchify Remote.
  remoteSwitches: () => invoke<RemoteConfig>("get_remote_switches"),
  saveRemoteSwitches: (config: RemoteConfig) => invoke<RemoteConfig>("save_remote_switches", { config }),
  onRemoteSwitchesChanged: (handler: () => void) => subscribe("remote-switches-changed", () => handler()),
  // Point scan.
  pointScan: () => invoke<PointScanState>("get_point_scan"),
  configurePointScan: (config: PointScanConfig) => invoke<PointScanState>("configure_point_scan", { config }),
  setKeyboardLayout: (layout: KeyboardLayout) => invoke<PointScanState>("set_keyboard_layout", { layout }),
  onPointScan: (handler: (state: PointScanState) => void) => subscribe<PointScanState>("point-scan-changed", handler),
  // Local switches and learning a new switch.
  switches: () => invoke<SwitchState>("get_switches"),
  saveSwitches: (settings: SwitchSettings) => invoke<SwitchState>("save_switches", { settings }),
  beginSwitchCapture: () => invoke<SwitchState>("begin_switch_capture"),
  cancelSwitchCapture: () => invoke<SwitchState>("cancel_switch_capture"),
  setSwitchKeyboardEntry: (active: boolean) => invoke<SwitchState>("set_switch_keyboard_entry", { active }),
  onSwitches: (handler: (state: SwitchState) => void) => subscribe<SwitchState>("switches-changed", handler),
  // The modifier overlay window.
  modifierOverlayReady: () => invoke<ModifierOverlaySnapshot>("modifier_overlay_ready"),
  presentModifierOverlay: (revision: number) => invoke<void>("modifier_overlay_present", { revision }),
  onModifierOverlay: (handler: (snapshot: ModifierOverlaySnapshot) => void) => subscribe<ModifierOverlaySnapshot>("modifier-overlay-changed", handler),
  // Licence, including switch-only recovery while the licence is locked.
  checkLicence: () => invoke<LicenceView>("check_licence"),
  transferLicence: () => invoke<LicenceView>("transfer_licence"),
  redeemLicence: (key: string) => invoke<LicenceView>("redeem_licence", { key }),
  pasteLicence: () => invoke<LicenceView>("paste_licence"),
  removeLicence: () => invoke<LicenceView>("remove_licence"),
  setLicenceRecovery: (active: boolean) => invoke<void>("set_licence_recovery", { active }),
  onLicenceRecoverySelect: (handler: () => void) => subscribe("licence-recovery-select", () => handler()),
  onNavigateRequested: async (handler: (target: NavigationTarget) => void): Promise<UnlistenFn> => {
    if (!hasBackend()) return () => undefined;
    const takePending = async () => {
      const target = await invoke<NavigationTarget | null>("take_navigation_request");
      if (target) handler(target);
    };
    const unlisten = await listen<NavigationTarget>("navigate-requested", () => { void takePending(); });
    await takePending();
    return unlisten;
  },
};
