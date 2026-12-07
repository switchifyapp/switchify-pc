import { Button } from "../ui/controls";
import { Demonstration } from "../help/Demonstration";
import { type ScanningController, validSwitches, mouseRepeatStopInstruction, panelsDescription, afterActionDescription, afterSelectionLabels, pointDescription, selectStartsLabels, startPanelLabel } from "../scanning/useScanning";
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

/** The pointer the scanning drives: speed and repeat, with the stop-repeat edge the scanner owns. */
export function PointerSettings({ settings, onSettingsChange, scanning }: { settings: AppSettings; onSettingsChange: (next: AppSettings) => void; scanning: ScanningController }) {
  const update: SettingsUpdate = (key, value) => onSettingsChange({ ...settings, [key]: value });
  return <PointerSection settings={settings} update={update} title="Mouse pointer" description="Pointer speed and repeat for the Mouse panel and Remote." section="pointer">
    <OptionGroup legend="Stop repeating" value={scanning.config.mouseRepeatStopEdge ?? "release"} disabled={!scanning.state?.supported || !!scanning.pending}
      options={[{ value: "press" as const, label: "On switch press" }, { value: "release" as const, label: "On switch release" }]}
      onChange={value => scanning.update("mouseRepeatStopEdge", value)}
      note={{ about: "stopping repeats", summary: "Applies to mouse movement, scrolling and repeating keys.", detail: "That is movement and scrolling on the Mouse panel, and keys repeating on the scanned keyboard, including switches forwarded by Remote. On switch release keeps repeating while you hold the switch. The stop gesture ignores assigned switch actions." }} />
    <p role="status" className="setting-note">{scanning.pending ? "Saving scanning settings..." : scanning.unsaved ? "Scanning settings have unsaved changes." : "Saved automatically."}</p>
    {scanning.error && <p role="alert">{scanning.error}</p>}
    {scanning.error && scanning.unsaved && <Button type="button" className="secondary" disabled={!!scanning.pending || !validSwitches(scanning.config)} onClick={scanning.retry}>Retry save</Button>}
  </PointerSection>;
}

export function ScanningSection({ controller, panels = null, builtins = [], settings, onSettingsChange, requestedArea, onAreaOpened }: { controller: ScanningController; panels?: CustomPanel[] | null; builtins?: BuiltinPanelView[]; settings?: AppSettings; onSettingsChange?: (next: AppSettings) => void; requestedArea?: ScanArea | "shared" | null; onAreaOpened?: () => void }) {
  const { state, config, pending, error, retry, unsaved } = controller;
  return <div className="scanner-settings">
    <div className="scanner-status">
      <p role="status">{state?.enabled ? `${state.paused ? "Paused. " : ""}${phases[state.phase]}${state.phase === "mouseMoving" || state.phase === "mouseScrolling" || state.phase === "keyboardRepeating" ? `. ${mouseRepeatStopInstruction(state.config)}` : ""}.` : (state?.message ?? "Loading point scan...")}</p>
      <p role="status" className="setting-note">{pending ? "Saving scanning settings..." : unsaved ? "Scanning settings have unsaved changes." : "Saved automatically."}</p>
      {error && <p role="alert">{error}</p>}
      {error && unsaved && <Button type="button" className="secondary" disabled={!!pending || !validSwitches(config)} onClick={retry}>Retry save</Button>}
      {!validSwitches(config) && <p role="alert">Each switch action needs a different key. Escape is reserved for cancel.</p>}
    </div>
    <ScannerPreferences controller={controller} panels={panels} builtins={builtins} requestedArea={requestedArea} onAreaOpened={onAreaOpened}
      pointer={settings && onSettingsChange ? <PointerSettings settings={settings} onSettingsChange={onSettingsChange} scanning={controller} /> : null} />
    <details className="scanner-help"><summary>How scanning works</summary>
      <p>{pointDescription} It uses a moving line or grid, then opens actions for clicks, scrolling and dragging. {panelsDescription} The Mouse panel moves a visible pointer ring and offers directions, clicks, dragging, scrolling and Keyboard.</p>
      <p>Select opens Home, unless you chose {selectStartsLabels.lastMode}. Home offers Point, Mouse and Keyboard, plus every menu of commands (Apps and windows, Editing, Browser, Media, Zoom, Displays and Scanning) that act on the app in front, so you can bring the right app forward with switches instead of focusing it first. {afterActionDescription} Close menu, Stop scanning or Escape ends the session, so the next Select opens whatever {selectStartsLabels.legend} is set to. Home is also a tile in the Point action menu and on the Mouse panel.</p>
      <p>Choose Mouse from Home or the Point action menu, or give a switch Mouse, under Open a panel. Mouse has a Home tile for editing, windows, browser, media and other commands; choose Mouse on Home to come back. More clicks, on its Speed and more page, use the current pointer position. To change to Point, choose Home, then Point, or give a switch Point, under Open a panel. Close on the Mouse panel, Close menu, Stop scanning or Escape ends the session without changing your mode, so with {selectStartsLabels.lastMode}, the next Select opens the panel chosen under {startPanelLabel}.</p>
      <p>On the Mouse panel, select a direction to move with the saved pointer speed and Remote repeat settings. {mouseRepeatStopInstruction(config)} repeating and scan the panel again. If repeat is off, each selection moves one step. With Move in blocks on, each step is a block, and a repeat hops one block at a time at the Mouse panel's scan speed.</p>
      <p>Assign switch actions in the Switches page. Actions run on release; holding a switch pauses the scan highlight. During repeating Mouse movement, scrolling or keys, {config.mouseRepeatStopEdge === "press" ? "the first switch press stops the action" : "the stop switch keeps the action going until release"}; the stop gesture ignores assigned actions. Manual scanning needs Select, Next and Previous. In automatic scanning, use Select to start again after the pass limit, or after a selection that waits for Select. Usually that is after a click in Point scanning; {afterSelectionLabels.legend} changes it.</p>
      <p>The scanning keyboard offers QWERTY, Simple QWERTY, and Common letters first. Simple QWERTY keeps three letter rows with a full stop beside M. Every symbol on the main keys of a UK keyboard has its own key on the Symbols page. Choose a saved layout in Keyboard settings or cycle layouts from the keyboard footer while typing.</p>
      <p>Assigned keys stay reserved while Switchify runs. Escape resets the scan. Mobile connections pause local scanning until they end.</p>
      <p>On Windows, assigned keys remain switches with Shift, Ctrl, Alt or Windows held, even in the background. Other keys and Switchify-generated shortcuts still work normally.</p>
    </details>
    <Demonstration kind="grid" /><Demonstration kind="line" /><Demonstration kind="hold" />
  </div>;
}
