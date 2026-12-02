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
  /** Other apps on this computer, such as the switchify command-line tool, may read and change panels. */
  otherAppsEditPanels: boolean;
};

export type PlatformCapabilities = {
  platform: "windows" | "macos" | "linux";
  grid3: boolean;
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
};

export type SwitchBinding = {
  switchId: number;
  type: "none" | "key" | "mouseButton" | "shortcut" | "mouseClick" | "scroll" | "media";
  value?: string;
  keys?: string[];
  clickCount?: number;
};

export type SwitchProfile = {
  id: string;
  version: number;
  name: string;
  provider: "mapped" | "grid3";
  builtIn: boolean;
  bindings: SwitchBinding[];
};

/** A built-in menu a custom panel tile can open. Matches `scan_menu::Kind`. */
export type MenuKind =
  | "home" | "more" | "navigation" | "mouse" | "editing" | "windows" | "moveWindow" | "browser" | "tabs"
  | "zoom" | "media" | "displays" | "scanning" | "power" | "shutDown" | "restart";

export type BuiltInPanel = "keyboard" | "mouse" | "point" | "switchify" | { menu: MenuKind };

/** What selecting a tile on a custom panel does. Matches `panel_actions::PanelAction`. */
export type PanelAction =
  | { type: "key"; keys: string[]; repeat?: boolean }
  | { type: "text"; text: string }
  | { type: "command"; command: string }
  | { type: "setting"; setting: string | { keyboardLayout: "qwerty" | "simpleQwerty" | "commonLetters" } }
  | { type: "click"; button: "left" | "right" | "middle"; count: number }
  | { type: "scroll"; direction: "up" | "down" | "left" | "right" }
  | { type: "openPanel"; panel: BuiltInPanel }
  | { type: "openCustomPanel"; id: string }
  | { type: "myPanels" }
  | { type: "pause" }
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
export type PanelChoice = { id: string; name: string; action: PanelAction; aliases?: PanelAction[] };

/** One row of the action library. `parameter` is set when the action needs a value first. */
export type PanelActionEntry = {
  id: string;
  name: string;
  category: PanelActionCategory;
  categoryLabel: string;
  keywords: string[];
  action: PanelAction;
  parameter?: PanelActionParameter;
  needsPoint: boolean;
};

/** One tile on a custom panel. */
export type PanelCell = {
  label: string;
  action: PanelAction;
  /** Width in units of a normal tile, 1 to 4. */
  span: number;
  /** A colour for the tile's face. Left out for the usual face. */
  color?: TileColor;
};

/** The colours a tile can be given. Each has a shade for dark panels and one for light panels. */
export type TileColor = "red" | "orange" | "yellow" | "green" | "blue" | "purple" | "pink" | "grey";

/** A user-built panel. The backend owns `version`. */
export type CustomPanel = {
  id: string;
  version: number;
  name: string;
  description: string;
  rows: PanelCell[][];
};

/** When another app last changed each panel or menu that still stands as it left it, in milliseconds since 1970. */
export type OutsideChanges = { panels: Record<string, number>; menus: Record<string, number> };

/** What to do with the command-line tool: put it where a terminal finds it, or take it away. */
export type CommandLineToolChange = "add" | "remove";

/** The switchify command-line tool: whether this build has it and whether a terminal finds it. */
export type CommandLineToolView = { included: boolean; installed: boolean; folder: string | null; reachable: boolean };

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

/** One of a native panel's built-in keys, as a picture of the panel draws it. */
export type PictureCell = { label: string; weight: number };

/** The Mouse panel or the Keyboard as the Panels page shows it: its keys, the
 *  rows the user added below them and the columns beside them. */
export type PanelExtrasView = {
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
  pendingEmail: string | null;
  keychainUnavailable: boolean;
};

export type SyncStatus = "off" | "syncing" | "upToDate" | "needsChoice" | "updateRequired" | "error";

export type SyncView = {
  status: SyncStatus;
  lastSyncedAt: number | null;
  message: string | null;
};
