import { useState, type ReactNode } from "react";
import { Button } from "../ui/controls";
import { Demonstration } from "../help/Demonstration";
import { WebLink } from "../ui/patterns";
import { externalUrls } from "../externalUrls";
import { type ScanningController, validSwitches } from "../scanning/useScanning";
import { ScannerPreferences, type PanelPage } from "./ScannerPreferences";
import { sectionLabel } from "../find/index";
import { areaOptions } from "../scanning/preferences";
import { PointerSection } from "./PointerSection";
import { OptionGroup, type SettingsUpdate } from "./controls";
import type { AppSettings, Binding, BuiltinPanelView, CustomPanel, ScanArea } from "../types";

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
  const mouse = areaOptions(scanning.config, "mouse");
  return <PointerSection settings={settings} update={update} title={sectionLabel("mouse", "pointer")} description="Pointer speed and repeat." section="pointer" manualScanRateMs={mouse.automatic ? undefined : mouse.intervalMs}>
    <OptionGroup legend="Stop repeating" value={scanning.config.mouseRepeatStopEdge ?? "release"} disabled={!scanning.state?.supported || !!scanning.pending}
      options={[{ value: "press" as const, label: "On switch press" }, { value: "release" as const, label: "On switch release" }]}
      onChange={value => scanning.update("mouseRepeatStopEdge", value)}
      note={{ about: "stopping repeats", summary: "Applies to mouse movement, scrolling, repeating keys and held keys.", detail: `Including keys forwarded by Remote. On switch release keeps repeating while you hold the switch. Stopping does not run the switch's own action. If you press a second switch while one is held, the first one decides. ${sectionLabel("switches", "timing")} never holds back a stop, so a press too short or too soon to count still stops it.` }} />
    {feedback}
  </PointerSection>;
}

export function ScanningSection({ controller, panelPage, onOpenPanel, panels = null, builtins = [], settings, onSettingsChange, requestedArea, onAreaOpened, switches = null }: { controller: ScanningController; panelPage?: PanelPage; onOpenPanel?: (page: PanelPage) => void; panels?: CustomPanel[] | null; builtins?: BuiltinPanelView[]; settings?: AppSettings; onSettingsChange?: (next: AppSettings) => void; requestedArea?: ScanArea | "shared" | null; onAreaOpened?: () => void; switches?: Binding[] | null }) {
  const { state, config } = controller;
  const [savedFrom, setSavedFrom] = useState<SavedFrom>("settings");
  // The same controller, noting where each change came from.
  const changesFrom = (origin: SavedFrom): ScanningController => ({
    ...controller,
    update: (key, value) => { setSavedFrom(origin); controller.update(key, value); },
    chooseKeyboardLayout: layout => { setSavedFrom(origin); controller.chooseKeyboardLayout(layout); },
  });
  const feedback = <SaveFeedback controller={controller} />;
  const stopped = !state?.enabled;
  const feedbackHere = savedFrom === "settings";
  const conflict = !validSwitches(config);
  return <div className="scanner-settings">
    {(stopped || feedbackHere || conflict) && <div className="scanner-status">
      {stopped && <p role="status">{state?.message ?? "Loading point scan..."}</p>}
      {feedbackHere && feedback}
      {conflict && <p role="alert">Each switch action needs a different key. Escape is reserved for cancel.</p>}
    </div>}
    <ScannerPreferences panelPage={panelPage} onOpenPanel={onOpenPanel} controller={changesFrom("settings")} panels={panels} builtins={builtins} requestedArea={requestedArea} onAreaOpened={onAreaOpened} switches={switches}
      pointer={settings && onSettingsChange ? <PointerSettings settings={settings} onSettingsChange={onSettingsChange} scanning={changesFrom("pointer")} feedback={savedFrom === "pointer" && feedback} /> : null} />
    <p className="setting-note"><WebLink href={externalUrls.scanningGuide}>How scanning works</WebLink></p>
    {!panelPage && <><Demonstration kind="grid" /><Demonstration kind="line" /><Demonstration kind="hold" /></>}
  </div>;
}
