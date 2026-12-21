import { Bluetooth, Trash2 } from "lucide-react";
import { SectionHeader } from "../ui/patterns";
import { IconButton, Button, StatusIcon } from "../ui/controls";
import { PageIcon } from "../ui/PageIcon";
import { bluetoothDescriptions, bluetoothLabels, MobileInstallCards } from "../mobile";
import type { AppSettings, AppState } from "../types";
import { CursorSection } from "./CursorSection";
import { SettingNote, type SettingsUpdate } from "./controls";
import { AlsoSee, SectionStrip, type Jump } from "../find/Find";
import { mobileCategory, sectionLabel, type FindContext } from "../find/index";

function MobileConnection({ state, onDisconnect }: { state: AppState; onDisconnect: () => void }) {
  const bluetoothOk = state.bluetooth === "advertising" || state.bluetooth === "connected";
  // Amber only when the person can do something about it here.
  const bluetoothFixable = state.bluetooth === "poweredOff" || state.bluetooth === "unauthorized" || state.bluetooth === "conflict";
  // The status and the install and pairing cards are parts of Connection, so their headings sit below it.
  return <section className="subview" data-section="connection" data-setting="connection" aria-labelledby="mobile-connection-heading">
    <SectionHeader level={3} headingId="mobile-connection-heading" title={sectionLabel("settings", "connection")} />
    <section className="connection-band">
      <StatusIcon ok={bluetoothOk || (bluetoothFixable ? false : undefined)}><Bluetooth size={20} /></StatusIcon><div><h4>{bluetoothLabels[state.bluetooth]}</h4><p>{state.bluetooth === "connected" ? state.connectedDeviceName ?? bluetoothDescriptions.connected : bluetoothDescriptions[state.bluetooth]}</p></div>
      {state.bluetooth === "connected" && <Button className="secondary" onClick={onDisconnect}>Disconnect</Button>}
    </section>
    <SettingNote summary="Optional. Connecting a mobile device pauses local scanning." />
    <MobileInstallCards level={4} />
  </section>;
}

function DevicesView({ state, forget }: { state: AppState; forget: (id: string) => void }) {
  return <div className="subview" data-section="devices" data-setting="devices"><SectionHeader level={3} title="Paired devices" description="Mobile devices trusted by this computer" />
    {state.pairedDevices.length === 0 ? <div className="empty-state"><PageIcon page="mobile" size={28} /><h4>No paired devices</h4><p>Open Switchify on your mobile device to pair while this computer is advertising.</p></div> :
      <div className="device-list">{state.pairedDevices.map((device) => <article key={device.deviceId}><StatusIcon><PageIcon page="mobile" size={19} /></StatusIcon><div><h4>{device.deviceName}</h4><p>{device.lastSeenAt !== null ? `Last connected ${new Date(device.lastSeenAt).toLocaleString()}` : "Not connected yet"}</p></div><IconButton className="danger-icon" label={`Forget ${device.deviceName}`} onClick={() => forget(device.deviceId)}><Trash2 size={18} /></IconButton></article>)}</div>}
  </div>;
}

export type MobileControls = {
  disconnect: () => void;
  forget: (deviceId: string) => void;
};

export function MobileSection({ state, settings, update, controls, ctx, jump }: { state: AppState; settings: AppSettings; update: SettingsUpdate; controls: MobileControls; ctx: FindContext; jump: Jump }) {
  // The category heading comes first, so opening Mobile announces it, and each part sits below it.
  return <section className="mobile-settings" data-section={mobileCategory.id} aria-labelledby="settings-mobile-heading">
    <SectionHeader headingId="settings-mobile-heading" title={mobileCategory.title} description={mobileCategory.description} />
    <SectionStrip page="settings" category={mobileCategory.id} ctx={ctx} jump={jump} />
    <MobileConnection state={state} onDisconnect={controls.disconnect} />
    <DevicesView state={state} forget={controls.forget} />
    {state.capabilities.cursorOverlay && <div className="subview" data-section="cursor"><CursorSection settings={settings} update={update} /></div>}
    <AlsoSee page="settings" category={mobileCategory.id} ctx={ctx} jump={jump} />
  </section>;
}
