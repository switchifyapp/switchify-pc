export type BluetoothState = "initializing" | "advertising" | "connected" | "poweredOff" | "unauthorized" | "conflict" | "unsupported" | "error";
export type PendingPairing = { requestId: string; deviceId: string; deviceName: string; verificationCode: string; expiresAt: number };
export type PairedDevice = { deviceId: string; deviceName: string; pairedAt: number; lastSeenAt: number | null };
export type Activity = { kind: "info" | "success" | "error"; message: string };
export type DiagnosticEvent = { sequence: number; timestamp: number; category: string; status: string; detail?: string };
export type DiagnosticSummary = {
  recentBluetooth: DiagnosticEvent[];
  lastDisconnect: DiagnosticEvent | null;
  recentErrors: DiagnosticEvent[];
};
export type TelemetryState = { consent: "undecided" | "enabled" | "disabled"; available: boolean };
/** Mirrors `FeedbackKind` in src-tauri/src/telemetry/feedback.rs. */
export type FeedbackKind = "bugReport" | "featureRequest" | "suggestion" | "other";
/** Mirrors `Feedback` in src-tauri/src/telemetry/feedback.rs. */
export type Feedback = { kind: FeedbackKind; message: string; contactEmail: string | null };
export type UpdateStatus = "unconfigured" | "idle" | "checking" | "available" | "downloading" | "readyToInstall" | "applying" | "current" | "failed" | "cancelled";
export type UpdateState = {
  status: UpdateStatus;
  version: string | null;
  downloadedBytes: number;
  totalBytes: number | null;
  error: string | null;
  retryAction: "check" | "download" | "install" | null;
};
// Throttled byte counts sent on the `update-progress` event while downloading.
export type UpdateProgress = Pick<UpdateState, "downloadedBytes" | "totalBytes">;

export type AppSettings = {
  startWithSystem: boolean;
  pointerScalePercent: number;
  mouseRepeatEnabled: boolean;
  moveRepeatIntervalMs: number;
  scrollRepeatIntervalMs: number;
  mouseMovement: "smooth" | "blocks";
  mouseBlockSize: "small" | "medium" | "large";
  /** Milliseconds between repeating block hops, or 0 to hop at the mouse panel's scan speed. */
  mouseBlockIntervalMs: number;
  mouseRepeatAccelerationDurationMs: number;
  keyRepeatEnabled: boolean;
  keyRepeatIntervalMs: number;
  keyRepeatInitialDelayMs: number;
  scanKeyRepeatEnabled: boolean;
  dwellClickEnabled: boolean;
  dwellClickDelayMs: number;
  cursorOverlayEnabled: boolean;
  cursorOverlaySize: "small" | "medium" | "large";
  cursorOverlayColor: "red" | "green" | "blue" | "yellow" | "white";
  cursorOverlayVisibility: "onInput" | "whileControlling";
  cursorCrosshairs: boolean;
  shareDiagnostics: boolean;
  autoApproveAccountDevices: boolean;
  syncSwitches: boolean;
  /** Main window text size as a percentage, or 0 to match the system. */
  textSizePercent: number;
  /** Other apps on this computer, such as the switchify command-line tool, may read and change panels and abbreviations, and pause switch listening. */
  otherAppsEditPanels: boolean;
  /** Stable releases only, or pre-releases too; null follows the running build. Kept on this computer. */
  updateChannel: UpdateChannel | null;
};

export type UpdateChannel = "stable" | "prerelease";

export type PlatformCapabilities = {
  platform: "windows" | "macos" | "linux";
  uiAccess: boolean;
  displayNavigation: boolean;
  cursorOverlay: boolean;
};

export type LicenceView = { configured: boolean; status: string; daysRemaining: number; licenceId: string | null; message: string; storageWarning: boolean; offlineDaysRemaining?: number | null; lastCheckedAt?: number | null; canTransfer?: boolean; locked?: boolean };

export type AppState = {
  licence?: LicenceView;
  bluetooth: BluetoothState;
  accessibility: "granted" | "required" | "unavailable";
  desktopId: string;
  pendingPairings: PendingPairing[];
  pairedDevices: PairedDevice[];
  connectedDeviceName: string | null;
  lastActivity: Activity | null;
  settings: AppSettings;
  capabilities: PlatformCapabilities;
  version: string;
  diagnostics: DiagnosticSummary;
  telemetry: TelemetryState;
  setup: { shown: boolean; completed: boolean; autoOpenEligible: boolean };
  updater: UpdateState;
  /** The switch keys were handed back to other applications for this run. */
  switchKeysReleased: boolean;
  listeningResumesAtMs: number | null;
};

/** A built-in menu a custom panel tile can open. Matches `scan_menu::Kind`. */
export type MenuKind =
  | "home" | "more" | "navigation" | "mouse" | "editing" | "windows" | "moveWindow" | "browser" | "tabs"
  | "zoom" | "media" | "displays" | "scanning" | "power" | "shutDown" | "restart";

export type BuiltInPanel = "keyboard" | "mouse" | "point" | "switchify" | { menu: MenuKind };

/** A built-in menu Panel scanning can start on: Home or a menu a switch can open, less More clicks and Displays. Matches `point_scan::StartPanel::validate`. */
export type StartMenu = Exclude<MenuKind, "more" | "mouse" | "displays" | "power" | "shutDown" | "restart">;
/** The panel Panel scanning starts on: a built-in panel or menu, or one of the user's panels by id. Matches `point_scan::StartPanel`. */
export type StartPanel = "mouse" | "keyboard" | { menu: StartMenu } | { custom: string };

/** What selecting a tile on a custom panel does. Matches `panel_actions::PanelAction`. */
export type PanelAction =
  | { type: "sequence"; steps: PanelAction[] }
  | { type: "key"; keys: string[]; repeat?: boolean; hold?: boolean }
  | { type: "text"; text: string }
  | { type: "command"; command: string }
  | { type: "setting"; setting: string | { keyboardLayout: "qwerty" | "simpleQwerty" | "commonLetters" } }
  | { type: "click"; button: "left" | "right" | "middle"; count: number }
  | { type: "scroll"; direction: "up" | "down" | "left" | "right" }
  | { type: "openPanel"; panel: BuiltInPanel }
  | { type: "openCustomPanel"; id: string }
  | { type: "myPanels" }
  | { type: "prediction" }
  | { type: "predictions" }
  | { type: "pause" }
  | { type: "hidePanel" }
  | { type: "reverse" }
  | { type: "display"; next: boolean }
  | { type: "back" }
  | { type: "close" };

export type PanelActionCategory =
  | "typing" | "editing" | "windows" | "browser" | "media" | "mouse"
  | "panels" | "scanning" | "power";

export type PanelActionParameter =
  | { kind: "keys"; min: number; max: number }
  | { kind: "text"; maxChars: number }
  | { kind: "panel"; choices: PanelChoice[] };

/** A built-in panel or menu a tile can open. `name` is also the tile's default label. Matches `panel_actions::PanelChoice`. */
export type PanelChoice = { id: string; name: string; icon?: string; action: PanelAction; aliases?: PanelAction[] };

/** One row of the action library. `parameter` is set when the action needs a value first. */
export type PanelActionEntry = {
  id: string;
  name: string;
  icon?: string;
  category: PanelActionCategory;
  categoryLabel: string;
  keywords: string[];
  action: PanelAction;
  parameter?: PanelActionParameter;
  needsPoint: boolean;
};

/** One tile on a custom panel. */
export type PanelCell = {
  /** Kept for compatibility with versions that let users hide icons. */
  showIcon?: boolean;
  label: string;
  action: PanelAction;
  /** Width in units of a normal tile, 1 to 4. */
  span: number;
  /** A colour for the tile's face. Left out for the usual face. */
  color?: TileColor;
};

/** The colours a tile can be given. Each has a shade for dark panels and one for light panels. */
export type TileColor = "red" | "orange" | "yellow" | "green" | "blue" | "purple" | "pink" | "grey";

export type PanelImportMode = "copies" | "update";

export type PanelReview = {
  token: string;
  panels: CustomPanel[];
  roots: string[];
  originalNames: string[];
  matches: (Pick<CustomPanel, "id" | "name"> | null)[];
  copyLimit: string | null;
};

/** A user-built panel. The backend owns `version`. */
export type CustomPanel = {
  id: string;
  version: number;
  name: string;
  description: string;
  rows: PanelCell[][];
};

/** What a save, delete or reset from the panel editor came to, with the list as it stands now either way.
 *  `changed`: the panel or menu changed, or was deleted, after the editor opened it, so nothing was changed. */
export type EditorOutcome<T> = { outcome: "done"; list: T } | { outcome: "changed"; list: T };

/** When another app last changed each panel or menu that still stands as it left it, in milliseconds since 1970. */
export type OutsideChanges = { panels: Record<string, number>; menus: Record<string, number>; extras?: Record<string, number> };

/** What to do with the command-line tool: put it where a terminal finds it, or take it away. */
export type CommandLineToolChange = "add" | "remove";

/** Whether a terminal finds the command-line tool, and who put it there: Switchify PC, which can take it away again, or the user, outside Switchify PC. */
export type CommandLineToolInstalled = "no" | "byApp" | "outside";

/** The switchify command-line tool: whether this build has it and whether a terminal finds it. */
export type CommandLineToolView = { included: boolean; installed: CommandLineToolInstalled; folder: string | null; reachable: boolean };

/** A built-in menu as the Panels page shows it: as shipped, and as rearranged if it was. */
export type BuiltinPanelView = {
  /** The menu's name in the backend, such as "home" or "editing". */
  kind: string;
  name: string;
  /** The colour the menu shows on its band when built-in colours are on. */
  color?: TileColor | null;
  default: CustomPanel;
  override: CustomPanel | null;
};

/** One of a native panel's built-in keys, as a picture of the panel draws it.
 *  `page` is set on the page keys, "current" on the page the picture shows. */
export type PictureCell = { label: string; weight: number; page?: "current" | "other" };

/** The Mouse panel or the Keyboard as the Panels page shows it: its keys, the
 *  rows the user added below them and the columns beside them. */
export type PanelExtrasView = {
  revision?: string;
  target: "mouse" | "keyboard";
  name: string;
  /** The name on the panel's band, which a picture of the panel shows. */
  title: string;
  /** The colour the panel shows on its band when built-in colours are on. */
  color?: TileColor | null;
  fixed: PictureCell[][];
  rows: PanelCell[][];
  /** Each column runs down the right of the keys from the top row. */
  columns: PanelCell[][];
};

/** A page the editor can try in the scanner. */
export type TrialTarget = { kind: "panel"; id: string } | { kind: "menu"; menu: string } | { kind: "native"; panel: "mouse" | "keyboard" };

export type AccountView = {
  available: boolean;
  signedIn: boolean;
  email: string | null;
  googlePending: boolean;
  googleError?: string;
  pendingEmail: string | null;
  keychainUnavailable: boolean;
};

export type SyncStatus = "off" | "syncing" | "upToDate" | "needsChoice" | "updateRequired" | "error";

export type SyncView = {
  status: SyncStatus;
  lastSyncedAt: number | null;
  message: string | null;
};

/** A switch action that needs no value. The scanning module gives each one a label. */
export type NamedSwitchAction =
  | "select" | "openKeyboard" | "openPoint" | "openMouse" | "next" | "back" | "reverse" | "stop" | "pause" | "hidePanel"
  | "toggleMouseBlocks" | "toggleAutoSelect" | "clickAtPointer";

export type SwitchAction = NamedSwitchAction | { openMenu: MenuKind } | { openCustomPanel: string };

export type Binding = {
  id: string;
  name: string;
  /** Only a migrated mobile assignment can still be waiting for a key. */
  key: string;
  useWithAndroid?: boolean;
  pressAction: SwitchAction;
  holdActions: SwitchAction[];
};

export type SwitchSettings = {
  schemaVersion: number;
  holdIntervalMs: number;
  /** A press released sooner than this is ignored. Missing means off. */
  acceptMs?: number;
  /** Presses this soon after the last press that counted are ignored. Missing means off. */
  ignoreRepeatMs?: number;
  bindings: Binding[];
};

export type SwitchState = {
  settings: SwitchSettings;
  capture: { active: boolean; key: string | null; error: string | null };
  supported: boolean;
  keyboardEntry?: boolean;
  /** Rises with every view the backend makes; a lower one arrived late. */
  revision?: number;
  /** How long a switch is held, while switches are paused for typing, to use them again. */
  resumeHoldMs: number;
  error: string | null;
  escapeHoldMs: number;
  unavailableKeys: string[];
};

type PracticeBlock = { id: string; label: string; selected: boolean };

export type PracticeView = { active: boolean; source: string; message: string; input: string; action: SwitchAction | null; completed: number; lastChoice?: string | null; automatic?: boolean; stopped?: boolean; blocks: PracticeBlock[] };

export type ModifierOverlaySnapshot = {
  revision: number;
  labels: string[];
};

export type ScannerColor = "red" | "green" | "blue" | "yellow";
export type PanelSize = "small" | "medium" | "large";
/** Light or dark panels. `system` follows the computer's setting. */
export type PanelTheme = "system" | "light" | "dark";
export type ScanArea = "point" | "menu" | "keyboard" | "mouse";

export type ScanOptions = {
  automatic: boolean;
  intervalMs: number;
  direction: "forward" | "reverse";
  passLimit: number;
  pattern: "grouped" | "linear";
  /** Splits long rows into groups. Saved beside `pattern` so older versions still read it; only used with `grouped`. */
  rowGroups: boolean;
  color: ScannerColor;
  thickness: "thin" | "standard" | "thick";
  /** `standard` is what each scanner has always done. */
  nextScan: "standard" | "automatic" | "wait";
  startFrom: "standard" | "beginning" | "selection";
};

export type ScanPreferences = Pick<ScanOptions, "direction" | "passLimit" | "pattern" | "thickness">
  & { panelSize?: PanelSize; panelOpacity?: number; panelTheme?: PanelTheme;
    /** Built-in panels wear their own colour on their band and on Home's tiles as shipped. Missing means on. */
    panelColors?: boolean;
    /** Extra time on the first item after scanning starts or enters a group. Shared by every scanner; missing means off. */
    firstItemMs?: number;
    /** Each step inside a group, as a percentage of the scan rate. Missing means 100, the same rate. */
    groupRatePercent?: number;
    scanProgress?: boolean;
    /** A short tick each time the highlight moves. Shared by every scanner; missing means off. */
    scanSound?: boolean;
    /** An open panel shrinks to its icon when no switch is used for `hidePanelAfterMs`. Shared by every panel; missing means off. */
    hidePanels?: boolean;
    /** How long an open panel goes without a switch before it shrinks, in milliseconds. Kept while `hidePanels` is off; missing means 30 seconds. */
    hidePanelAfterMs?: number;
    /** A touch or mouse click on a tile of a menu or the keyboard chooses it. Shared by those panels; missing means off. */
    touchPanels?: boolean;
    /** The panel Panel scanning starts on shows whenever scanning is ready, waiting for Select, and comes back when a scan ends. Missing means off. */
    keepPanelOnScreen?: boolean } & Partial<Pick<ScanOptions, "nextScan" | "startFrom" | "rowGroups">> & Record<ScanArea, Partial<ScanOptions>>;

export type KeyboardLayout = "qwerty" | "simpleQwerty" | "commonLetters";

export type PointScanConfig = {
  controlMode: "point" | "mouse";
  /** What Select opens when scanning starts afresh. Older saved state may lack it; the runtime then opens Home. */
  startWith?: "home" | "lastMode";
  /** The panel Panel scanning starts on. Older saved state may lack it; Panel scanning then starts on the Mouse panel. */
  startPanel?: StartPanel;
  mouseRepeatStopEdge: "press" | "release";
  scanPreferences?: ScanPreferences;
  wordPrediction: boolean;
  predictionPosition: "above" | "left" | "tile";
  keyboardLayout: KeyboardLayout;
  /** Set with the scanned keyboard's Show numbers key; a settings save leaves it as it is. */
  keyboardNumberLine: boolean;
  keyboardWaitAfterTyping: boolean;
  panelAvoidsPointer: boolean;
  scannerColor: ScannerColor;
  mode: "line" | "grid";
  automatic: boolean;
  speed: number;
  /** The radar's speed on the line speed scale. Null, or missing in older saved state, follows `speed`. */
  radarSpeed?: number | null;
  radarStart: 'area' | 'pointer' | 'off';
  gridSize: number;
  blockIntervalMs: number;
  autoSelectEnabled: boolean;
  autoSelectDelayMs: number;
  selectKey: string;
  nextKey: string;
  backKey: string;
  pauseKey: string;
};

export type PointScanState = {
  remote?: boolean;
  /** The next Select starts the mode used last whatever Select is set to start, because the scan before it ended with an action. */
  resumesLastMode: boolean;
  config: PointScanConfig;
  enabled: boolean;
  phase: "panelHidden" | "panelShrunk" | "autoSelecting" | "idle" | "row" | "rowEscape" | "cell" | "x" | "y" | "menu" | "menuSuspended" | "dragDestination" | "dragConfirmation" | "executing" | "keyboard" | "keyboardSuspended" | "keyboardOpening" | "keyboardRepeating" | "mouse" | "mouseSuspended" | "mouseMoving" | "mouseScrolling" | "mouseRadar";
  paused: boolean;
  message: string;
  supported: boolean;
  /** Why the connected phone's scanning is off, when this computer turned down the switches it chose. */
  phoneRefused?: string | null;
};

export type Abbreviation = { shortcut: string; text: string; version: number };
export type AbbreviationResult = {
  entries: Abbreviation[];
  limits: { maxEntries: number; maxShortcut: number; maxText: number };
};
export type AbbreviationAction =
  | { kind: "list" }
  | { kind: "create"; shortcut: string; text: string }
  | { kind: "update"; shortcut: string; newShortcut: string; text: string; ifVersion: number }
  | { kind: "delete"; shortcut: string; ifVersion: number };
