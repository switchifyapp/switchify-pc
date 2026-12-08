import { useState, type ReactNode } from "react";
import { Button } from "../ui/controls";
import { Demonstration } from "../help/Demonstration";
import { WebLink } from "../ui/patterns";
import { externalUrls } from "../externalUrls";
import { type ScanningController, validSwitches, mouseRepeatStopInstruction } from "../scanning/useScanning";
import { ScannerPreferences } from "./ScannerPreferences";
import { PointerSection } from "./PointerSection";
import { OptionGroup, type SettingsUpdate } from "./controls";
import type { AppSettings, BuiltinPanelView, CustomPanel, ScanArea } from "../types";

const phases = {
  keyboard: "Choose a keyboard row, then a key",
  keyboardSuspended: "Select to resume the keyboard",
  keyboardOpening: "Opening the keyboard",
  keyboardRepeating: "Repeating a key",
  mouse: "Choose a mouse control",
  mouseSuspended: "Select to resume the mouse",
  mouseMoving: "Moving pointer",
  mouseScrolling: "Scrolling",
  mouseRadar: "Choose an area, then a direction, then a distance, to move the pointer",
  idle: "Ready to begin",
  autoSelecting: "Waiting to click. Press a switch for the action menu",
  menu: "Choose an action at the selected point",
  menuSuspended: "Select to resume the action menu",
  dragDestination: "Choose drag destination",
  dragConfirmation: "Confirm drag",
  executing: "Performing drag",
  row: "Choose a row",
  cell: "Choose a cell",
  rowEscape: "Select to return to rows",
  x: "Choose the horizontal position",
  y: "Choose the vertical position",
};

/** Where the last scanning change came from, so its save status and any error sit beside it. */
type SavedFrom = "settings" | "pointer";

/** Saving progress, a failed save and its retry, for the scanning settings. */
function SaveFeedback({ controller }: { controller: ScanningController }) {
  const { config, pending, error, retry, unsaved } = controller;
  return <>
    <p role="status" className="setting-note">{pending ? "Saving scanning settings..." : unsaved ? "Scanning settings have unsaved changes." : "Saved automatically."}</p>
    {error && <p role="alert">{error}</p>}
    {error && unsaved && <Button type="button" className="secondary" disabled={!!pending || !validSwitches(config)} onClick={retry}>Retry save</Button>}
  </>;
}

/** The pointer the scanning drives: speed and repeat, with the stop-repeat edge the scanner owns. */
function PointerSettings({ settings, onSettingsChange, scanning, feedback }: { settings: AppSettings; onSettingsChange: (next: AppSettings) => void; scanning: ScanningController; feedback: ReactNode }) {
  const update: SettingsUpdate = (key, value) => onSettingsChange({ ...settings, [key]: value });
  return <PointerSection settings={settings} update={update} title="Mouse pointer" description="Pointer speed and repeat." section="pointer">
    <OptionGroup legend="Stop repeating" value={scanning.config.mouseRepeatStopEdge ?? "release"} disabled={!scanning.state?.supported || !!scanning.pending}
      options={[{ value: "press" as const, label: "On switch press" }, { value: "release" as const, label: "On switch release" }]}
      onChange={value => scanning.update("mouseRepeatStopEdge", value)}
      note={{ about: "stopping repeats", summary: "Applies to mouse movement, scrolling and repeating keys.", detail: "Including keys forwarded by Remote. On switch release keeps repeating while you hold the switch. Stopping does not run the switch's own action." }} />
    {feedback}
  </PointerSection>;
}

export function ScanningSection({ controller, panels = null, builtins = [], settings, onSettingsChange, requestedArea, onAreaOpened }: { controller: ScanningController; panels?: CustomPanel[] | null; builtins?: BuiltinPanelView[]; settings?: AppSettings; onSettingsChange?: (next: AppSettings) => void; requestedArea?: ScanArea | "shared" | null; onAreaOpened?: () => void }) {
  const { state, config } = controller;
  const [savedFrom, setSavedFrom] = useState<SavedFrom>("settings");
  // The same controller, noting where each change came from.
  const changesFrom = (origin: SavedFrom): ScanningController => ({
    ...controller,
    update: (key, value) => { setSavedFrom(origin); controller.update(key, value); },
    chooseKeyboardLayout: layout => { setSavedFrom(origin); controller.chooseKeyboardLayout(layout); },
  });
  const feedback = <SaveFeedback controller={controller} />;
  return <div className="scanner-settings">
    <div className="scanner-status">
      <p role="status">{state?.enabled ? `${state.paused ? "Paused. " : ""}${phases[state.phase]}${state.phase === "mouseMoving" || state.phase === "mouseScrolling" || state.phase === "keyboardRepeating" ? `. ${mouseRepeatStopInstruction(state.config)}` : ""}.` : (state?.message ?? "Loading point scan...")}</p>
      {savedFrom === "settings" && feedback}
      {!validSwitches(config) && <p role="alert">Each switch action needs a different key. Escape is reserved for cancel.</p>}
    </div>
    <ScannerPreferences controller={changesFrom("settings")} panels={panels} builtins={builtins} requestedArea={requestedArea} onAreaOpened={onAreaOpened}
      pointer={settings && onSettingsChange ? <PointerSettings settings={settings} onSettingsChange={onSettingsChange} scanning={changesFrom("pointer")} feedback={savedFrom === "pointer" && feedback} /> : null} />
    <p className="setting-note"><WebLink href={externalUrls.scanningGuide}>How scanning works</WebLink></p>
    <Demonstration kind="grid" /><Demonstration kind="line" /><Demonstration kind="hold" />
  </div>;
}
