import type { AppSettings } from "../types";
import {
  ColourSwatches, OptionGroup, SettingGroup, Toggle, overlayVisibilityOptions, sizeOptions,
  type SettingsUpdate,
} from "./controls";

const overlayColours = ["red", "green", "blue", "yellow", "white"] as const;

export function CursorSection({ settings, update }: { settings: AppSettings; update: SettingsUpdate }) {
  return <SettingGroup level={3} setting="overlay" title="Cursor overlay" description="On-screen cursor overlay shown while a mobile device is controlling this computer.">
        <Toggle label="Show cursor overlay" checked={settings.cursorOverlayEnabled} onChange={(value) => update("cursorOverlayEnabled", value)} />
        <div className="overlay-options">
          <OptionGroup<AppSettings["cursorOverlayVisibility"]> legend="Overlay visibility" disabled={!settings.cursorOverlayEnabled} options={overlayVisibilityOptions} value={settings.cursorOverlayVisibility} onChange={(next) => update("cursorOverlayVisibility", next)}
            note={{ about: "overlay visibility", summary: "Choose when the overlay stays on screen.", detail: "On input hides shortly after pointer activity stops. While controlling stays visible until the session ends." }} />
          <OptionGroup<AppSettings["cursorOverlaySize"]> legend="Cursor size" columns="three" disabled={!settings.cursorOverlayEnabled} options={sizeOptions} value={settings.cursorOverlaySize} onChange={(next) => update("cursorOverlaySize", next)} />
          <ColourSwatches<AppSettings["cursorOverlayColor"]> setting="overlay-colour" legend="Overlay color" colours={overlayColours} disabled={!settings.cursorOverlayEnabled} value={settings.cursorOverlayColor} onChange={(next) => update("cursorOverlayColor", next)} />
          <Toggle label="Show crosshairs" disabled={!settings.cursorOverlayEnabled} checked={settings.cursorCrosshairs} onChange={(value) => update("cursorCrosshairs", value)} />
        </div>
  </SettingGroup>;
}
