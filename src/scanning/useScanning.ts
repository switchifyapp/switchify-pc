import { useEffect, useRef, useState } from "react";
import { api, hasBackend } from "../api";
import { defaultScanPreferences, resolveScanPreferences } from "./preferences";
import { menuName } from "./useSwitches";
import type { BuiltinPanelView, CustomPanel, KeyboardLayout, PointScanConfig, PointScanState, ScanArea, ScannerColor, StartPanel } from "../types";
const scannerColorList = ["red", "green", "blue", "yellow"] as const satisfies readonly ScannerColor[];
/** `never` while a `ScannerColor` is missing from the list, so the colour picker cannot silently drop one. */
type EveryScannerColor = [Exclude<ScannerColor, (typeof scannerColorList)[number]>] extends [never] ? typeof scannerColorList : never;
export const scannerColors: EveryScannerColor = scannerColorList;
/** Select is set to open Home, not the last mode. After an action it carries on in the mode used last whatever this says: `nextStart` covers that. */
export function selectOpensHome(config: PointScanConfig) {
  return config.startWith !== "lastMode";
}
/** The settings as the next Select reads them. After an action it carries on in the mode used last, whatever Select is set to start, until a scan ends with nothing chosen or scanning stops: the scanner says when. */
export function nextStart(config: PointScanConfig, resumesLastMode: boolean | undefined): PointScanConfig {
  return resumesLastMode ? { ...config, startWith: "lastMode" } : config;
}
/** Point scanning and the mouse panel, as their settings cards and the start panel picker name them. */
export const modeCardNames = { point: "Point scanning", mouse: "Mouse panel" } as const satisfies Record<PointScanConfig["controlMode"], string>;
/** The two modes' names: Point scanning, or Panel scanning, where panels stay open between actions. */
export const modeNames = { point: modeCardNames.point, mouse: "Panel scanning" } as const satisfies Record<PointScanConfig["controlMode"], string>;
/** The start panel setting, named the same in the control, Find and help. */
export const startPanelLabel = `${modeNames.mouse} starts on`;
/** The user's panels, as loaded. */
type NamedPanels = readonly Pick<CustomPanel, "id" | "name" | "rows">[] | null | undefined;
/** A tile on the panel leads back to Home, as a start panel needs: Back or Home. Matches `CustomPanel::leads_home`. */
export function leadsHome(panel: Pick<CustomPanel, "rows">) {
  return panel.rows.flat().some(({ action }) => action.type === "back"
    || (action.type === "openPanel" && typeof action.panel === "object" && (action.panel.menu === "home" || action.panel.menu === "more")));
}
/** A tile leaves the panel: one that leads Home, or Close. Without one, scanning adds Back. Matches `CustomPanel::has_a_way_out`. */
export function hasAWayOut(panel: Pick<CustomPanel, "rows">) {
  return leadsHome(panel) || panel.rows.flat().some(({ action }) => action.type === "close");
}
/** The start panel stays on screen between scans, so every scan starts on it whatever Select starts says. Matches `Config::keeps_panel_on_screen`. */
export function keepsPanelOnScreen(config: PointScanConfig) {
  return resolveScanPreferences(config).keepPanelOnScreen;
}
/** The scanning area a scan starts in: Home's menus, the point scan, or the start panel's. */
export function startArea(config: PointScanConfig): ScanArea {
  if (!keepsPanelOnScreen(config)) {
    if (selectOpensHome(config)) return "menu";
    if (config.controlMode === "point") return "point";
  }
  const panel = config.startPanel ?? "mouse";
  return panel === "mouse" || panel === "keyboard" ? panel : "menu";
}
/** The start panel as the setting holds it: "Mouse panel", "Media", or the name of one of the user's panels. Until the panels load, a panel of theirs is "your panel". */
export function startPanelTitle(panel: StartPanel | undefined, panels?: NamedPanels): string {
  if (panel === undefined || panel === "mouse") return modeCardNames.mouse;
  if (panel === "keyboard") return "Keyboard";
  if ("menu" in panel) return menuName(panel.menu);
  if (!panels) return "your panel";
  return panels.find((p) => p.id === panel.custom)?.name ?? "Custom panel unavailable";
}
/** What a start panel may be built from: the user's panels, and the built-in menus as they are arranged. Either is missing until it loads. */
export type StartPanelSources = { panels?: NamedPanels; builtins?: readonly Pick<BuiltinPanelView, "kind" | "default" | "override">[] | null };
/** Select opens the start panel itself rather than Home in its place, which it does for a panel that was deleted or a page with no way back to Home. Matches `Workflow::start_page_ready`. Until its document loads, it is taken to open. */
export function startPanelOpens(panel: StartPanel | undefined, { panels, builtins }: StartPanelSources = {}): boolean {
  if (panel === undefined || typeof panel === "string") return true;
  if ("menu" in panel) {
    // Home always has a way to Pause: it keeps Scanning.
    if (panel.menu === "home") return true;
    const view = builtins?.find((b) => b.kind === panel.menu);
    return !view || leadsHome(view.override ?? view.default);
  }
  if (!panels) return true;
  const found = panels.find((p) => p.id === panel.custom);
  return !!found && leadsHome(found);
}
/** What Select opens for the start panel, as a sentence names it: "the Mouse panel", "the keyboard", its title, or Home in its place. */
export function startPanelName(panel: StartPanel | undefined, sources: StartPanelSources = {}): string {
  if (panel === undefined || panel === "mouse") return `the ${modeCardNames.mouse}`;
  if (panel === "keyboard") return "the keyboard";
  return startPanelOpens(panel, sources) ? startPanelTitle(panel, sources.panels) : menuName("home");
}
/** The panel kept on screen between scans, as a sentence names it: "the Mouse panel", "the keyboard", its title, or Home in its place. Null when no panel is kept there. */
export function keptPanelName(config: PointScanConfig, sources?: StartPanelSources): string | null {
  return keepsPanelOnScreen(config) ? startPanelName(config.startPanel, sources) : null;
}
/** The After a selection setting and its options, named the same in the control, Find and help. */
export const afterSelectionLabels = { legend: "After a selection", automatic: "Keep scanning", wait: "Wait for Select" } as const;
/** The Select starts setting and its options, named the same in the control, Find and help. */
export const selectStartsLabels = { legend: "Select starts", home: "Home menu", lastMode: "Last mode used" } as const;
/** The section holding each scanner's settings card, named the same in Find and on the page. */
export const scannerCardsLabel = "Settings for each part";
/** Each scanner's settings card, named the same on the page, in Find and in tests. */
export const scannerCardNames = { ...modeCardNames, menu: "Menus", keyboard: "Keyboard" } as const satisfies Record<ScanArea, string>;
/** The scanners with a settings card, in the order the page shows them. */
export const scannerAreas = ["point", "mouse", "menu", "keyboard"] as const satisfies readonly ScanArea[];
export function lastModeName(config: PointScanConfig) {
  return modeNames[config.controlMode];
}
/** What Select brings up when it continues in the last mode, for "Select …" sentences. */
export function lastModeStart(config: PointScanConfig, sources?: StartPanelSources) {
  return config.controlMode === "point" ? `starts ${modeNames.point}` : `opens ${startPanelName(config.startPanel, sources)}`;
}
type OutsideField = {
  get: (config: PointScanConfig) => unknown;
  set: (config: PointScanConfig, value: unknown) => PointScanConfig;
};
const topLevel = (key: "autoSelectEnabled" | "speed" | "mode" | "blockIntervalMs"): OutsideField => ({
  get: (config) => config[key],
  set: (config, value) => ({ ...config, [key]: value }),
});
/**
 * Values that change outside the settings form: Auto select from a switch,
 * and the scan rate, line speed and Line/Grid from the Scanning menu. An
 * unsaved form takes a change to one of these, so its next save does not
 * undo it.
 */
const outsideFields: OutsideField[] = [
  topLevel("autoSelectEnabled"),
  topLevel("speed"),
  topLevel("mode"),
  topLevel("blockIntervalMs"),
  {
    // The menu's own scan rate, when it has one.
    get: (config) => config.scanPreferences?.menu?.intervalMs,
    set: (config, value) => {
      if (typeof value !== "number") return config;
      const preferences = config.scanPreferences ?? defaultScanPreferences;
      return { ...config, scanPreferences: { ...preferences, menu: { ...preferences.menu, intervalMs: value } } };
    },
  },
];
/** The form with every outside change in `next` that is not an echo of the save in flight. */
function withOutsideChanges(
  form: PointScanConfig,
  next: PointScanConfig,
  previous: PointScanConfig,
  inFlight: PointScanConfig | null,
) {
  return outsideFields.reduce((merged, field) => {
    const value = field.get(next);
    const changed = value !== field.get(previous) && (!inFlight || value !== field.get(inFlight));
    return changed ? field.set(merged, value) : merged;
  }, form);
}
export const defaultPointScanConfig: PointScanConfig = {
  controlMode: "point",
  startWith: "home",
  startPanel: "mouse",
  mouseRepeatStopEdge: "release",
  wordPrediction: true,
  predictionPosition: "above",
  keyboardLayout: "qwerty",
  keyboardNumberLine: false,
  keyboardWaitAfterTyping: false,
  panelAvoidsPointer: false,
  scannerColor: "blue",
  mode: "line",
  automatic: true,
  speed: 2,
  radarSpeed: null,
  radarStart: 'area',
  gridSize: 4,
  blockIntervalMs: 1000,
  autoSelectEnabled: false,
  autoSelectDelayMs: 1000,
  selectKey: "Space",
  nextKey: "Enter",
  backKey: "Backspace",
  pauseKey: "F8",
};

export function validSwitches(config: PointScanConfig) {
  return (
    new Set([
      config.selectKey,
      config.nextKey,
      config.backKey,
      config.pauseKey,
      "Escape",
    ]).size === 5
  );
}
// App owns this hook so changing tabs or views never drops edits or stops a scan.
// Scanning has no toggle: the backend arms it whenever the saved switches allow
// and reports why not through the view's message.
export function useScanning() {
  const [state, setState] = useState<PointScanState | null>(null);
  const [config, setConfig] = useState(defaultPointScanConfig);
  const [pending, setPending] = useState(0);
  const [error, setError] = useState<string | null>(null);
  const model = useRef({
    config: defaultPointScanConfig,
    revision: 0,
    saved: 0,
    pending: 0,
    supported: false,
    latestRuntime: null as PointScanState | null,
    /** The config of the save in flight, so its echo is not taken for an outside change. */
    inFlight: null as PointScanConfig | null,
  });
  const queue = useRef(Promise.resolve());
  const runtimeRevision = useRef(0);
  useEffect(() => {
    let alive = true;
    let stop: (() => void) | undefined;
    const receive = (next: PointScanState) => {
      if (!alive) return;
      const previous = model.current.latestRuntime;
      model.current.supported = next.supported;
      model.current.latestRuntime = next;
      setState(next);
      if (
        model.current.pending === 0 &&
        model.current.revision === model.current.saved
      ) {
        model.current.config = next.config;
        setConfig(next.config);
      } else if (previous) {
        const merged = withOutsideChanges(model.current.config, next.config, previous.config, model.current.inFlight);
        if (merged !== model.current.config) {
          model.current.config = merged;
          setConfig(merged);
        }
      }
    };
    if (!hasBackend()) {
      receive({
        config: defaultPointScanConfig,
        enabled: false,
        phase: "idle",
        paused: false,
        supported: false,
        resumesLastMode: false,
        message: "Open the desktop app to use point scan.",
      });
      return;
    }
    void api.onPointScan((next) => {
      runtimeRevision.current++;
      receive(next);
    })
      .then((unlisten) => {
        if (alive) stop = unlisten;
        else unlisten();
        const revision = runtimeRevision.current;
        return api.pointScan().then((next) => {
          if (revision === runtimeRevision.current) receive(next);
        });
      })
      .catch((reason) => {
        if (alive) setError(String(reason));
      });
    return () => {
      alive = false;
      stop?.();
    };
  }, []);
  const enqueue = (work: () => Promise<void>) => {
    model.current.pending++;
    setPending(model.current.pending);
    queue.current = queue.current
      .then(work)
      .catch((reason) => setError(String(reason)))
      .finally(() => {
        model.current.pending--;
        setPending(model.current.pending);
        const latest = model.current.latestRuntime;
        if (model.current.pending === 0 && model.current.revision === model.current.saved && latest) {
          model.current.config = latest.config;
          setConfig(latest.config);
        }
      });
  };
  const save = (revision: number) =>
    enqueue(async () => {
      if (revision !== model.current.revision) return;
      setError(null);
      const runtime = runtimeRevision.current;
      // The form as it is now: the edit plus any outside change made while
      // this save waited in the queue.
      const next = model.current.config;
      model.current.inFlight = next;
      let result: PointScanState;
      try {
        result = await api.configurePointScan(next);
      } finally {
        model.current.inFlight = null;
      }
      model.current.saved = revision;
      if (runtime === runtimeRevision.current) {
        setState(result);
        model.current.latestRuntime = result;
      }
      if (revision === model.current.revision) {
        model.current.config = result.config;
        setConfig(result.config);
      }
    });
  const update = <K extends keyof PointScanConfig>(
    key: K,
    value: PointScanConfig[K],
  ) => {
    const m = model.current;
    if (!m.supported) return;
    const next = { ...m.config, [key]: value };
    m.config = next;
    m.revision++;
    setConfig(next);
    setError(null);
    if (validSwitches(next)) save(m.revision);
  };
  const retry = () => {
    if (validSwitches(model.current.config))
      save(model.current.revision);
  };
  const chooseKeyboardLayout = (layout: KeyboardLayout) => {
    enqueue(async () => {
      setError(null);
      const runtime = runtimeRevision.current;
      const result = await api.setKeyboardLayout(layout);
      // An event that arrived while this waited is newer than the response,
      // so the scanner's state stays as the event left it.
      if (runtime === runtimeRevision.current) {
        setState(result);
        model.current.latestRuntime = result;
      }
      const next = model.current.revision === model.current.saved
        ? result.config
        : { ...model.current.config, keyboardLayout: result.config.keyboardLayout };
      model.current.config = next;
      setConfig(next);
    });
  };
  return {
    state,
    config,
    pending,
    error,
    update,
    chooseKeyboardLayout,
    retry,
    unsaved: model.current.revision !== model.current.saved,
  };
}
export type ScanningController = ReturnType<typeof useScanning>;
