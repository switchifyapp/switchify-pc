import type { AppState, PointScanState } from "./types";
import { keptPanelName, lastModeStart, nextStart, selectOpensHome, type ScanningController, type StartPanelSources } from "./scanning/useScanning";
import { hasLocalInput, switchesDo, type SwitchController } from "./scanning/useSwitches";
import { resumeSwitchesLabel, useTypingPauseLeftOver } from "./scanning/usePauseSwitchesForTyping";

export type HomeTone = "ready" | "attention" | "neutral";
/** The action the hero offers for its state, when it has one of its own. */
export type HomeAction = "resumeSwitches";
export type HomeStatus = { title: string; tone: HomeTone; message: string; action?: HomeAction };

export type HomeStatusInput = {
  accessibility: AppState["accessibility"];
  bluetooth: AppState["bluetooth"];
  /** False until the switch settings have loaded. */
  switchesLoaded: boolean;
  hasSelect: boolean;
  /** How a saved switch reaches Select: on a press, or only by holding until Select is offered. A press unless said. */
  selectBy?: "press" | "hold";
  error: string | null;
  scanning: PointScanState | null;
  /** The switch keys were handed back to other applications from the tray or Home. */
  switchKeysReleased?: boolean;
  /** Switches are paused for typing in Switchify PC, by no field that is open: a pause left behind. */
  switchesPausedForTyping?: boolean;
  /** The user's panels and the built-in menus, so the start panel is named, or Home when Home opens in its place. */
  startSources?: StartPanelSources;
};

/** How a switch that has Select only as a hold action reaches it, or whatever is offered in its place. */
const holdUntilOffered = (offered = "Select") => `Hold your Select switch until ${offered} is offered, then release it`;

// One ordered list of cases, so the title, tone and message always describe
// the same state. Amber ("attention") is only for something a person can fix
// here; states outside their control, or still loading, stay neutral.
export function homeStatus({ accessibility, bluetooth, switchesLoaded, hasSelect, selectBy = "press", error, scanning, switchKeysReleased = false, switchesPausedForTyping = false, startSources }: HomeStatusInput): HomeStatus {
  // A pause left behind stops every switch, and only its own action ends it,
  // so it comes first; an error is still named with it.
  if (switchesPausedForTyping) return { title: "Paused for typing", tone: "attention", message: `${error ? `${error} ` : ""}Your switches are paused for typing in Switchify PC. Choose ${resumeSwitchesLabel} to use them again.`, action: "resumeSwitches" };
  if (error) return { title: "Switch control needs attention", tone: "attention", message: error };
  if (accessibility === "required") return { title: "Finish setting up", tone: "attention", message: "Allow input access to control this computer." };
  if (accessibility === "unavailable") return { title: "Input access unavailable", tone: "neutral", message: "Input access is unavailable on this system." };
  if (!scanning) return { title: "Switch control", tone: "neutral", message: "Loading switch control..." };
  if (!scanning.supported) return { title: "Switch control unavailable", tone: "neutral", message: scanning.message };
  const keptPanel = keptPanelName(scanning.config, startSources);
  // With no scan under way the kept panel is not on screen: it could not be shown, and the scanner's message says why.
  const keptPanelMissing = scanning.enabled && !!keptPanel && scanning.phase === "idle";
  if (scanning.remote) return { title: "Remote in control", tone: "neutral", message: `${keptPanelMissing ? `${scanning.message} ` : ""}Remote controls scanning. Use the switches in Remote; PC Escape stops the session.` };
  // With the phone's switches turned down nothing scans, so the reason is added and the status asks for attention.
  if (bluetooth === "connected") return { title: "Paused for mobile", tone: scanning.phoneRefused ? "attention" : "neutral", message: `Local scanning is paused while a mobile device is connected.${scanning.phoneRefused ? ` ${scanning.phoneRefused}` : ""}` };
  if (switchKeysReleased) return { title: "Listening paused", tone: "neutral", message: "Your switch keys work as normal keys in other apps. Choose Resume listening to scan again." };
  if (!switchesLoaded) return { title: "Switch control", tone: "neutral", message: "Loading switch control..." };
  if (!hasSelect) return { title: "Finish setting up", tone: "attention", message: "Add a switch with the Select action to begin scanning." };
  // A short press of a switch that has Select only on a hold runs its press action, so the hold is what reaches Select.
  const holdSelect = selectBy === "hold";
  // Any switch brings back a panel that shrank unused, so how Select is reached does not matter.
  if (scanning.phase === "panelShrunk") return { title: "Panel shrunk", tone: "neutral", message: "The open panel shrank to an icon while you were not using your switches. Press any switch to bring it back, unless it opens a panel or stops scanning." };
  if (scanning.phase === "panelHidden") return { title: "Panel hidden", tone: "neutral", message: holdSelect ? `${holdUntilOffered()} to bring the panel back.` : "Press Select to bring the panel back." };
  if (scanning.paused) return { title: "Paused", tone: "neutral", message: "Scanning is paused. Use your Pause / resume switch to continue." };
  if (keptPanelMissing) return { title: "Switch control", tone: "neutral", message: scanning.message };
  if (scanning.enabled && keptPanel) return { title: "Ready", tone: "ready", message: `Switchify PC keeps ${keptPanel} on screen between scans. Use your switches to scan it.` };
  // A panel that waits scans only once Select reaches it: after a tile or a setting that waits, its pass limit, or an action that failed.
  const panelWaits = scanning.phase === "menuSuspended" || scanning.phase === "keyboardSuspended" || scanning.phase === "mouseSuspended";
  if (scanning.enabled && panelWaits) return { title: "Waiting for Select", tone: "neutral", message: `The panel on screen is waiting. ${holdSelect ? `${holdUntilOffered()} to scan the panel.` : "Press Select to scan it."}` };
  // Select chooses in a scan that is under way, so how to start one is said only to a scanner that waits.
  if (scanning.enabled && scanning.phase !== "idle") return { title: "Scan under way", tone: "ready", message: "Switchify PC is scanning. Use your switches to control it." };
  // After an action Select carries on in the mode used last, whatever it is set to start.
  const opensHome = selectOpensHome(nextStart(scanning.config, scanning.resumesLastMode));
  if (scanning.enabled && holdSelect) return { title: "Ready", tone: "ready", message: `${holdUntilOffered()}. Select ${opensHome ? "opens Home, where you choose what to control" : lastModeStart(scanning.config, startSources)}.` };
  if (scanning.enabled) return { title: "Ready", tone: "ready", message: opensHome ? "Press and release your Select switch to open Home, then choose what to control." : `Press and release your Select switch: it ${lastModeStart(scanning.config, startSources)}.` };
  return { title: "Switch control", tone: "neutral", message: scanning.message };
}

/**
 * Home's status for the app as it is now, with the saved switches it was
 * worked out from. Home shows it, and the setup guide's last screen passes on
 * its message, so the two cannot disagree.
 */
export function useHomeStatus(state: AppState, switches: SwitchController, scanning: ScanningController, startSources: StartPanelSources) {
  const saved = switches.state?.settings.bindings.filter(hasLocalInput) ?? [];
  const selectOnPress = saved.some((binding) => binding.pressAction === "select");
  const hasSelect = switchesDo(saved, "select");
  const switchesPausedForTyping = useTypingPauseLeftOver(!!switches.state?.keyboardEntry);
  return { saved, hasSelect, ...homeStatus({ accessibility: state.accessibility, bluetooth: state.bluetooth, switchesLoaded: !!switches.state, hasSelect, selectBy: selectOnPress ? "press" : "hold", error: switches.error ?? scanning.error, scanning: scanning.state, switchKeysReleased: state.switchKeysReleased, switchesPausedForTyping, startSources }) };
}
