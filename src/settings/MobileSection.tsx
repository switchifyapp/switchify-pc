import { useEffect, useRef, useState } from "react";
import { Bluetooth, Copy, Plus, Save, Trash2, X } from "lucide-react";
import { Dialog, ConfirmDialog } from "../ui/Dialog";
import { FeedbackMessage, SectionHeader, ActionRow, FormField } from "../ui/patterns";
import { IconButton, Button, Input, Select, StatusIcon } from "../ui/controls";
import { PageIcon } from "../ui/PageIcon";
import { bluetoothDescriptions, bluetoothLabels, MobileInstallCards } from "../mobile";
import type { ProfileExitAction } from "../api";
import type { AppSettings, AppState, SwitchProfile } from "../types";
import { CursorSection } from "./CursorSection";
import { SettingNote, type SettingsUpdate } from "./controls";
import { canonicalKey, friendlyKey, isLetterOrDigitKey, isNamedKey, modifierKeys } from "../panels/actions";
import { AlsoSee, SectionStrip, type Jump } from "../find/Find";
import { mobileCategory, sectionLabel, type FindContext } from "../find/index";
import { useTypingPauseField } from "../scanning/usePauseSwitchesForTyping";
import { TypingPauseControl } from "../scanning/TypingPauseControl";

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

const newProfile = (): SwitchProfile => ({
  id: crypto.randomUUID(), version: 1, name: "New profile", provider: "mapped", builtIn: false,
  bindings: Array.from({ length: 8 }, (_, index) => ({ switchId: index + 1, type: "none" })),
});

type BindingType = SwitchProfile["bindings"][number]["type"];
const bindingTypeLabels: Record<BindingType, string> = { none: "No action", key: "Key", shortcut: "Shortcut", mouseButton: "Hold mouse button", mouseClick: "Mouse click", scroll: "Scroll", media: "Media" };
const isBindingType = (value: string): value is BindingType => Object.hasOwn(bindingTypeLabels, value);
// Menu order is the labels' order.
const bindingTypes = Object.keys(bindingTypeLabels).filter(isBindingType);

function bindingLabel(binding: SwitchProfile["bindings"][number]) {
  return binding.type === "shortcut"
    ? (binding.keys ?? []).map(friendlyKey).join(" + ")
    : friendlyKey(binding.value ?? "");
}

function isValidKey(key: string) {
  return isNamedKey(key) || isLetterOrDigitKey(key);
}

function bindingSignature(binding: SwitchProfile["bindings"][number]) {
  if (binding.type === "shortcut") return JSON.stringify([binding.type, [...(binding.keys ?? [])].sort()]);
  if (binding.type === "mouseClick") return JSON.stringify([binding.type, binding.value, binding.clickCount ?? 1]);
  return JSON.stringify([binding.type, binding.value ?? null]);
}

function validateProfileDraft(draft: SwitchProfile, profiles: SwitchProfile[]) {
  const errors: Record<string, string> = {};
  const name = draft.name.trim();
  if (!name) errors.name = "Enter a profile name.";
  else if (draft.name.length > 50) errors.name = "Use 50 characters or fewer.";
  else if (profiles.some((candidate) => candidate.id !== draft.id && candidate.name.trim().toLocaleLowerCase() === name.toLocaleLowerCase())) errors.name = "Profile names must be unique.";

  const signatures = new Map<string, number>();
  for (const binding of draft.bindings) {
    const key = `binding-${binding.switchId}`;
    if (binding.type === "key" && !isValidKey(binding.value ?? "")) errors[key] = "Record a valid key.";
    if (binding.type === "shortcut") {
      const keys = binding.keys ?? [];
      if (keys.length === 0) errors[key] = "Record a shortcut.";
      else if (keys.length > 4 || keys.some((item) => !isValidKey(item)) || new Set(keys).size !== keys.length) errors[key] = "Record a valid shortcut of up to four different keys.";
      else if (keys.every((item) => modifierKeys.includes(item))) errors[key] = "Include a non-modifier key.";
    }
    if (binding.type === "none" || errors[key]) continue;
    const signature = bindingSignature(binding);
    const firstSwitch = signatures.get(signature);
    if (firstSwitch) {
      errors[key] = `This duplicates Switch ${firstSwitch}.`;
      errors[`binding-${firstSwitch}`] = `This duplicates Switch ${binding.switchId}.`;
    } else signatures.set(signature, binding.switchId);
  }
  return errors;
}

function duplicateProfile(source: SwitchProfile, profiles: SwitchProfile[]): SwitchProfile {
  const baseName = `${source.name} copy`;
  let name = baseName;
  for (let suffix = 2; profiles.some((profile) => profile.name.trim().toLocaleLowerCase() === name.toLocaleLowerCase()); suffix += 1) name = `${baseName} ${suffix}`;
  return {
    ...structuredClone(source),
    id: crypto.randomUUID(),
    version: 1,
    name,
    provider: "mapped",
    builtIn: false,
  };
}

type ProfileEditorProps = {
  profile: SwitchProfile;
  profiles: SwitchProfile[];
  /** The control that opened the editor, where focus returns on close. */
  returnFocus: HTMLElement;
  /** Where focus returns when the opener has gone, and after a delete removes it. */
  fallbackFocus: HTMLElement | null;
  onClose: () => void;
  onSave: (profile: SwitchProfile) => Promise<void>;
  onDelete: (() => Promise<void>) | null;
  onDuplicate: () => void;
  onDirtyChange: (dirty: boolean) => void;
  nativeExitRequest: ProfileExitAction | null;
  onConfirmNativeExit: () => void;
  onCancelNativeExit: () => void;
  busy: boolean;
};

function ProfileEditor({ profile, profiles, returnFocus, fallbackFocus, onClose, onSave, onDelete, onDuplicate, onDirtyChange, nativeExitRequest, onConfirmNativeExit, onCancelNativeExit, busy }: ProfileEditorProps) {
  const [draft, setDraft] = useState(profile);
  const [confirmation, setConfirmation] = useState<"discard" | "delete" | "duplicate" | "native" | null>(null);
  const [operationError, setOperationError] = useState<string | null>(null);
  const dialogRef = useRef<HTMLElement>(null);
  // Switches pause while the name or a key recorder has focus. A recorder
  // needs it most: a key a switch uses never reaches it while switches listen.
  const typing = useTypingPauseField({ field: profile.builtIn ? null : profile.id, fieldRef: dialogRef });

  const dirty = JSON.stringify(draft) !== JSON.stringify(profile);
  const errors = validateProfileDraft(draft, profiles);
  const firstError = Object.keys(errors)[0];

  useEffect(() => {
    onDirtyChange(dirty);
    return () => onDirtyChange(false);
  }, [dirty, onDirtyChange]);


  useEffect(() => {
    if (nativeExitRequest) setConfirmation("native");
  }, [nativeExitRequest]);

  const setBinding = (index: number, type: SwitchProfile["bindings"][number]["type"], value?: string, keys?: string[]) => {
    const defaults: Partial<Record<typeof type, string>> = { key: "Space", mouseButton: "left", mouseClick: "left", scroll: "down", media: "playPause" };
    const nextValue = value ?? defaults[type];
    const bindings = draft.bindings.map((binding, bindingIndex) => bindingIndex === index ? { switchId: index + 1, type, ...(nextValue ? { value: nextValue } : {}), ...(keys ? { keys } : {}), ...(type === "mouseClick" ? { clickCount: 1 } : {}) } : binding);
    setDraft({ ...draft, bindings });
  };
  const requestClose = () => dirty ? setConfirmation("discard") : onClose();
  const runSave = async () => {
    if (firstError) {
      dialogRef.current?.querySelector<HTMLElement>(`[data-error-key="${firstError}"]`)?.focus();
      return;
    }
    setOperationError(null);
    try { await onSave({ ...draft, name: draft.name.trim() }); }
    catch (reason) { setOperationError(String(reason)); dialogRef.current?.focus(); }
  };
  const runDelete = async () => {
    if (!onDelete) return;
    setOperationError(null);
    try { await onDelete(); }
    catch (reason) { setConfirmation(null); setOperationError(String(reason)); dialogRef.current?.focus(); }
  };
  const recordKey = (index: number, binding: SwitchProfile["bindings"][number], event: React.KeyboardEvent<HTMLInputElement>) => {
    event.preventDefault();
    const pressed = canonicalKey(event.key) ?? event.key;
    const modifiers = [event.ctrlKey && "Ctrl", event.altKey && "Alt", event.shiftKey && "Shift", event.metaKey && "Meta"].filter((key): key is string => Boolean(key));
    const keys = [...new Set([...modifiers, pressed])];
    setBinding(index, binding.type, binding.type === "key" ? pressed : undefined, binding.type === "shortcut" ? keys : undefined);
  };
  const confirmationTitle = confirmation === "delete" ? `Delete ${profile.name}?` : "Discard unsaved changes?";
  const confirmationCopy = confirmation === "delete" ? "This profile will no longer be available to switch sessions."
    : confirmation === "duplicate" ? "The duplicate will use the last saved version of this profile."
      : confirmation === "native" && nativeExitRequest === "quit" ? "Switchify PC will quit and your profile changes will be lost."
        : confirmation === "native" ? "The window will close and your profile changes will be lost."
          : "Your profile changes have not been saved.";
  const confirmationAction = confirmation === "delete" ? "Delete profile" : confirmation === "duplicate" ? "Discard and duplicate" : confirmation === "native" && nativeExitRequest === "quit" ? "Discard and quit" : confirmation === "native" ? "Discard and close" : "Discard changes";
  const cancelConfirmation = () => {
    if (confirmation === "native") onCancelNativeExit();
    setConfirmation(null);
  };
  const confirmAction = () => {
    if (confirmation === "delete") void runDelete();
    else if (confirmation === "duplicate") onDuplicate();
    else if (confirmation === "native") onConfirmNativeExit();
    else onClose();
  };

  // A delete removes the opener's row, so focus goes to the fallback instead.
  if (confirmation) return <ConfirmDialog title={confirmationTitle} description={confirmationCopy} action={confirmationAction} destructive={confirmation !== "duplicate"} busy={busy} returnFocus={confirmation === "delete" ? fallbackFocus : returnFocus} fallbackFocus={fallbackFocus} onCancel={cancelConfirmation} onConfirm={confirmAction} />;

  // The page behind is out of reach while editing. A press on it asks before
  // discarding, so leaving is never silently ignored.
  return <Dialog dialogRef={dialogRef} className="profile-dialog" aria-labelledby="profile-title" returnFocus={returnFocus} fallbackFocus={fallbackFocus} onEscape={requestClose} onBackdropPress={requestClose}>
    <header><div><h2 id="profile-title">{profile.builtIn ? profile.name : "Edit switch profile"}</h2><p>Map each physical switch to a desktop action.</p></div><IconButton label="Close" onClick={requestClose}><X size={18} /></IconButton></header>
    {operationError && <FeedbackMessage>{operationError}</FeedbackMessage>}
    <FormField label="Profile name" error={errors.name}>{(field) => <Input {...field} data-error-key="name" value={draft.name} maxLength={50} disabled={profile.builtIn} onChange={(event) => setDraft({ ...draft, name: event.target.value })} />}</FormField>
    <div className="binding-list">{draft.bindings.map((binding, index) => <div className="binding-row" key={binding.switchId} data-invalid={Boolean(errors[`binding-${binding.switchId}`])}>
      <strong>Switch {binding.switchId}</strong>
      <Select data-error-key={`binding-${binding.switchId}`} aria-label={`Switch ${binding.switchId} action`} aria-invalid={Boolean(errors[`binding-${binding.switchId}`])} aria-describedby={errors[`binding-${binding.switchId}`] ? `binding-${binding.switchId}-error` : undefined} value={binding.type} disabled={profile.builtIn} onChange={(event) => { const type = event.target.value; if (isBindingType(type)) setBinding(index, type); }}>
        {bindingTypes.map((type) => <option key={type} value={type}>{bindingTypeLabels[type]}</option>)}
      </Select>
      {(binding.type === "key" || binding.type === "shortcut") && <Input className="key-recorder" aria-label={`Switch ${binding.switchId} key`} placeholder="Select, then press key" value={bindingLabel(binding)} readOnly disabled={profile.builtIn} onKeyDown={(event) => recordKey(index, binding, event)} />}
      {(binding.type === "mouseButton" || binding.type === "mouseClick") && <Select aria-label={`Switch ${binding.switchId} mouse button`} value={binding.value ?? "left"} disabled={profile.builtIn} onChange={(event) => setBinding(index, binding.type, event.target.value)}><option value="left">Left</option><option value="right">Right</option><option value="middle">Middle</option></Select>}
      {binding.type === "scroll" && <Select aria-label={`Switch ${binding.switchId} scroll direction`} value={binding.value ?? "down"} disabled={profile.builtIn} onChange={(event) => setBinding(index, binding.type, event.target.value)}><option value="up">Up</option><option value="down">Down</option><option value="left">Left</option><option value="right">Right</option></Select>}
      {binding.type === "media" && <Select aria-label={`Switch ${binding.switchId} media action`} value={binding.value ?? "playPause"} disabled={profile.builtIn} onChange={(event) => setBinding(index, binding.type, event.target.value)}><option value="playPause">Play / pause</option><option value="nextTrack">Next track</option><option value="previousTrack">Previous track</option><option value="volumeUp">Volume up</option><option value="volumeDown">Volume down</option><option value="mute">Mute</option></Select>}
      {errors[`binding-${binding.switchId}`] && <span className="field-error binding-error" id={`binding-${binding.switchId}-error`}>{errors[`binding-${binding.switchId}`]}</span>}
    </div>)}</div>
    <TypingPauseControl typing={typing} />
    <footer>{onDelete && <Button className="secondary danger" disabled={busy} onClick={() => setConfirmation("delete")}><Trash2 size={16} />Delete</Button>}<Button className="secondary" disabled={busy} onClick={() => dirty ? setConfirmation("duplicate") : onDuplicate()}><Copy size={16} />Duplicate</Button><span /><Button className="secondary" onClick={requestClose}>Cancel</Button>{!profile.builtIn && <Button className="primary" disabled={busy || Boolean(firstError)} onClick={() => void runSave()}><Save size={16} />Save profile</Button>}</footer>
  </Dialog>;
}

/** The profile being edited and the control that opened its editor. */
type OpenProfileEditor = { profile: SwitchProfile; opener: HTMLButtonElement };

function ProfilesView({ profiles, platform, saveProfile, deleteProfile, onDirtyChange, nativeExitRequest, onConfirmNativeExit, onCancelNativeExit, busy }: { profiles: SwitchProfile[]; platform: AppState["capabilities"]["platform"]; saveProfile: (profile: SwitchProfile) => Promise<void>; deleteProfile: (id: string) => Promise<void>; onDirtyChange: (dirty: boolean) => void; nativeExitRequest: ProfileExitAction | null; onConfirmNativeExit: () => void; onCancelNativeExit: () => void; busy: boolean }) {
  const [editing, setEditing] = useState<OpenProfileEditor | null>(null);
  const [newProfileButton, setNewProfileButton] = useState<HTMLButtonElement | null>(null);
  // The editor's dialogs return focus as they close. Closing only the editor
  // that asked means a save finishing after Escape cannot close the next one.
  const closeEditor = (closing: OpenProfileEditor) => setEditing((current) => current === closing ? null : current);
  const openEditor = (profile: SwitchProfile, opener: HTMLButtonElement) => setEditing({ profile, opener });
  return <div className="subview" data-section="profiles" data-setting="profiles"><SectionHeader level={3} title="Switch Forwarding" description="Profiles available to physical switch sessions" action={<Button ref={setNewProfileButton} className="primary" onClick={(event) => openEditor(newProfile(), event.currentTarget)}><Plus size={16} />New profile</Button>} />
    <div className="profile-list">{profiles.map((profile) => <ActionRow className="profile-row" key={profile.id} onClick={(event) => openEditor(profile, event.currentTarget)} title={profile.name} description={profile.provider === "grid3" ? "Grid 3" : `${profile.bindings.filter((binding) => binding.type !== "none").length} mapped switches`} icon={<StatusIcon><PageIcon page="switches" size={19} /></StatusIcon>} trailing={<span>{profile.builtIn ? "Built in" : "Custom"}</span>} />)}</div>
    {platform === "macos" && <SettingNote summary="Grid 3 profiles are available on Windows only." />}
    {editing && <ProfileEditor key={editing.profile.id} profile={editing.profile} profiles={profiles} returnFocus={editing.opener} fallbackFocus={newProfileButton} busy={busy} onDirtyChange={onDirtyChange} nativeExitRequest={nativeExitRequest} onConfirmNativeExit={() => { closeEditor(editing); onConfirmNativeExit(); }} onCancelNativeExit={onCancelNativeExit} onClose={() => closeEditor(editing)} onDuplicate={() => setEditing({ ...editing, profile: duplicateProfile(editing.profile, profiles) })} onSave={async (profile) => { await saveProfile(profile); closeEditor(editing); }} onDelete={editing.profile.builtIn || !profiles.some((profile) => profile.id === editing.profile.id) ? null : async () => { await deleteProfile(editing.profile.id); closeEditor(editing); }} />}
  </div>;
}

/** What the Mobile category needs from the app: its actions, and the profile list and editor state the app owns. */
export type MobileControls = {
  profiles: SwitchProfile[];
  saveProfile: (profile: SwitchProfile) => Promise<void>;
  deleteProfile: (id: string) => Promise<void>;
  onProfileDirtyChange: (dirty: boolean) => void;
  nativeExitRequest: ProfileExitAction | null;
  onConfirmNativeExit: () => void;
  onCancelNativeExit: () => void;
  disconnect: () => void;
  forget: (deviceId: string) => void;
};

/** The Mobile category of Settings: connecting a phone or tablet, paired devices, Switch Forwarding and the cursor overlay. */
export function MobileSection({ state, settings, update, busy, controls, ctx, jump }: { state: AppState; settings: AppSettings; update: SettingsUpdate; busy: boolean; controls: MobileControls; ctx: FindContext; jump: Jump }) {
  // The category heading comes first, so opening Mobile announces it, and each part sits below it.
  return <section className="mobile-settings" data-section={mobileCategory.id} aria-labelledby="settings-mobile-heading">
    <SectionHeader headingId="settings-mobile-heading" title={mobileCategory.title} description={mobileCategory.description} />
    <SectionStrip page="settings" category={mobileCategory.id} ctx={ctx} jump={jump} />
    <MobileConnection state={state} onDisconnect={controls.disconnect} />
    <DevicesView state={state} forget={controls.forget} />
    <ProfilesView profiles={controls.profiles} platform={state.capabilities.platform} busy={busy} saveProfile={controls.saveProfile} deleteProfile={controls.deleteProfile} onDirtyChange={controls.onProfileDirtyChange} nativeExitRequest={controls.nativeExitRequest} onConfirmNativeExit={controls.onConfirmNativeExit} onCancelNativeExit={controls.onCancelNativeExit} />
    {state.capabilities.cursorOverlay && <div className="subview" data-section="cursor"><CursorSection settings={settings} update={update} /></div>}
    <AlsoSee page="settings" category={mobileCategory.id} ctx={ctx} jump={jump} />
  </section>;
}
