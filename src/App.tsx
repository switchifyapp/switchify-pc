import { Dialog, ConfirmDialog } from "./ui/Dialog";
import { FeedbackMessage, SectionHeader, WebLink } from "./ui/patterns";
import { externalUrls } from "./externalUrls";
import { Button, StatusIcon } from "./ui/controls";
import { PageIcon } from "./ui/PageIcon";
import { needsInputAccess } from "./inputAccess";
import { bluetoothLabels } from "./mobile";
import { AccessibilityCopy, SetupGuide } from "./setup/SetupGuide";
import { Demonstration, DemonstrationProvider } from "./help/Demonstration";
import { FeedbackDialog } from "./help/FeedbackDialog";
import { useCallback, useEffect, useMemo, useRef, useState, type ReactNode } from "react";
import {
  Accessibility, Bluetooth, CircleUserRound, Download,
  KeyRound, MessageSquare, Power, RefreshCw, Wrench,
} from "lucide-react";
import { api, type NavigationTarget, type ProfileExitAction } from "./api";
import type { AccountView, AppSettings, AppState, PendingPairing, ScanArea, SwitchProfile, UpdateState } from "./types";
import { applyLocalSettings, changedSettingKeys } from "./settings/diff";
import { SettingsView } from "./settings/SettingsView";
import type { MobileControls } from "./settings/MobileSection";
import { updateDescription, updateInFlight, updateLiveness, updateProgress, updateStanding, useUpdateProgress, type UpdateAction } from "./settings/UpdatesSection";
import { PanelsView } from "./panels/PanelsView";
import { usePanels } from "./panels/usePanels";
import { PanelFiles } from "./panels/PanelFiles";
import { useSwitches, type SwitchController } from "./scanning/useSwitches";
import { lastModeStart, selectOpensHome, startArea, useScanning, type ScanningController } from "./scanning/useScanning";
import { areaOptions, resolveScanPreferences } from "./scanning/preferences";
import { homeStatus } from "./homeStatus";
import { resumeSwitchesLabel, TypingPauseProvider, useTypingPauseLeftOver } from "./scanning/usePauseSwitchesForTyping";
import { BuyLicence } from "./licensing/BuyLicence";
import { switchInterfaceAdvice } from "./help/keyAvailability";
import { SwitchesSection } from "./settings/SwitchesSection";
import { ScanningSection } from "./settings/ScanningSection";
import { AlsoSee, CommonTasks, FindResults, FindTile, PageHead, RecentlyChanged, SectionStrip, useArrival, useRecent, type Jump } from "./find/Find";
import { accountCategory, mobileCategory, pageLabels, settingsCategory, type FindContext, type Page, type Target } from "./find/index";

type View = Page;

/** Marks the sidebar entry for the page on screen, for sight and for screen readers. */
const currentPage = (active: boolean) => ({ "data-active": active, "aria-current": active ? "page" as const : undefined });

/**
 * A sidebar destination. A page tile shows its name beside the icon; a segment
 * of the bottom control shows it under the icon, with a tooltip. A segment's
 * `detail` has no visible line, so it follows the visible name in the
 * accessible name and the tooltip.
 */
type NavTileProps = { active: boolean; icon: ReactNode; label: string; onClick: () => void } & (
  | { variant: "page"; utility?: string }
  | { variant: "segment"; detail?: string }
);

function navTileShape(props: NavTileProps) {
  switch (props.variant) {
    case "page": return { className: "tile tile-nav", "data-utility": props.utility };
    case "segment": {
      const named = props.detail ? `${props.label}, ${props.detail}` : undefined;
      return { className: "nav-segment", "aria-label": named, title: named ?? props.label };
    }
    default: {
      const unhandled: never = props;
      return unhandled;
    }
  }
}

function NavTile(props: NavTileProps) {
  return <Button {...navTileShape(props)} {...currentPage(props.active)} onClick={props.onClick}>
    <span className="tile-icon" aria-hidden="true">{props.icon}</span>
    <span>{props.label}</span>
  </Button>;
}

/** The main pages, in sidebar order. Help sits in the bottom segmented control with Account. */
const pages: Exclude<Page, "support">[] = ["home", "switches", "scanning", "mouse", "keyboard", "panels", "settings"];

const brandIconUrl = new URL("../src-tauri/icons/icon.png", import.meta.url).href;
function HomeView({ state, switches, scanning, navigate, ctx, jump, recent, onDisconnect, onAccessibility, onReleaseSwitchKeys }: { state: AppState; switches: SwitchController; scanning: ScanningController; navigate: (view: View) => void; ctx: FindContext; jump: Jump; recent: string[]; onDisconnect: () => void; onAccessibility: () => void; onReleaseSwitchKeys: (released: boolean) => void }) {
  const saved = switches.state?.settings.bindings ?? [];
  const hasSelect = saved.some((binding) => binding.pressAction === "select" || binding.holdActions.includes("select"));
  // The hero names the state in words, so its colour is never the only cue.
  const pausedForTyping = useTypingPauseLeftOver(!!switches.state?.keyboardEntry);
  const { title, tone, message, action } = homeStatus({ accessibility: state.accessibility, bluetooth: state.bluetooth, switchesLoaded: !!switches.state, hasSelect, error: switches.error ?? scanning.error, scanning: scanning.state, switchKeysReleased: state.switchKeysReleased, switchesPausedForTyping: pausedForTyping, startSources: { panels: ctx.panels, builtins: ctx.builtins } });
  const ready = tone === "ready";
  const mobileConnected = state.bluetooth === "connected";
  const released = state.switchKeysReleased;
  return <div className="view home-view">
    <PageHead title="Switchify PC" blurb="Control your computer with switches."
      action={<WebLink className="btn secondary" href={externalUrls.onlineGuide}>Documentation</WebLink>} />
    <section className="connection-band status-hero" aria-labelledby="home-status-title">
      <StatusIcon ok={ready ? true : tone === "attention" ? false : undefined}><PageIcon page="switches" size={26} /></StatusIcon>
      <div><h2 id="home-status-title">{title}</h2><p role="status">{message}</p></div>
      {/* Its own action first; listening paused keeps its way back even when another state wins the hero. */}
      {action === "resumeSwitches"
        ? <Button className="primary" onClick={() => { void switches.setKeyboardEntry(false); }}>{resumeSwitchesLabel}</Button>
        : released
        ? <Button className="primary" onClick={() => onReleaseSwitchKeys(false)}>Resume listening</Button>
        : <Button className={ready ? "secondary" : "primary"} onClick={() => navigate("switches")}>{hasSelect ? "Edit switches" : "Set up switches"}</Button>}
    </section>
    <CommonTasks ctx={ctx} jump={jump} />
    <section className="home-health" aria-labelledby="home-health-heading">
    <h2 id="home-health-heading">Your setup</h2>
    <section className="status-list" aria-label="Switch control status">
      {needsInputAccess(state) && <article><StatusIcon ok={false}><Accessibility size={19} /></StatusIcon><div><h3>Input access</h3><AccessibilityCopy state={state} /></div><Button className="text-button" onClick={onAccessibility}>Open Accessibility Settings</Button></article>}
      <article><StatusIcon ok={released ? undefined : hasSelect}><PageIcon page="switches" size={19} /></StatusIcon><div><h3>Saved switches</h3><p>{saved.length} saved. {released ? "Listening paused" : hasSelect ? "Select assigned" : "Select action needed"}</p></div>{saved.length > 0 && <Button className="text-button" onClick={() => onReleaseSwitchKeys(!released)}>{released ? "Resume listening" : "Pause listening"}</Button>}</article>
      <article><StatusIcon><PageIcon page="scanning" size={19} /></StatusIcon><div><h3>Scanning</h3><p>{selectOpensHome(scanning.config) ? "Select opens Home" : `Select ${lastModeStart(scanning.config, { panels: ctx.panels, builtins: ctx.builtins })}`}. {areaOptions(scanning.config, startArea(scanning.config)).automatic ? "Automatic" : "Manual"}</p></div><Button className="text-button" onClick={() => navigate("scanning")}>Change scanning</Button></article>
      {/* Remote control can pause local switches, so the way to end it stays on Home while a device is connected. */}
      {mobileConnected && <article><StatusIcon ok><PageIcon page="mobile" size={19} /></StatusIcon><div><h3>Mobile device</h3><p>{state.connectedDeviceName ?? bluetoothLabels.connected}</p></div><Button className="secondary" onClick={onDisconnect}>Disconnect</Button></article>}
    </section>
    </section>
    <RecentlyChanged ctx={ctx} jump={jump} recent={recent} />
  </div>;
}

function UpdateBanner({ update, openUpdates }: { update: UpdateState; openUpdates: () => void }) {
  if (update.status !== "available" && update.status !== "downloading" && update.status !== "readyToInstall") return null;
  const message = update.status === "available"
    ? `Switchify PC ${update.version} is available.`
    : update.status === "downloading"
      ? `Downloading Switchify PC ${update.version} — ${updateProgress(update)}`
      : `Switchify PC ${update.version} is ready to install.`;
  return <section className="update-banner" role="status" aria-label="Application update">
    <Download size={18} aria-hidden="true" />
    <p>{message}</p>
    <Button className="text-button" type="button" onClick={openUpdates}>{update.status === "downloading" ? "View progress" : "View update"}</Button>
  </section>;
}

function SupportView({ state, switches, busy, perform, openSetup, openUpdates, ctx, jump }: { state: AppState; switches: SwitchController; busy: boolean; perform: (operation: () => Promise<AppState>) => void; openSetup: () => void; openUpdates: () => void; ctx: FindContext; jump: Jump }) {
  const interfaceAdvice = switchInterfaceAdvice(state.capabilities.platform);
  const [feedback, setFeedback] = useState<{ opener: HTMLElement } | null>(null);
  return <div className="view"><PageHead title="Help" blurb={<>Set up Switchify PC and fix common problems. The full guide is at <WebLink href={externalUrls.onlineGuide}>pc.theswitchify.app</WebLink>.</>} />
    <SectionStrip page="support" ctx={ctx} jump={jump} />
    <section className="subview" data-section="setup" aria-labelledby="support-setup-heading"><SectionHeader data-setting="setup-guide" headingId="support-setup-heading" title="Setup" description="Set up your switches and optional mobile connection." action={<Button className="primary setup-launch" onClick={openSetup}><Wrench size={16} />Open setup guide</Button>} /><div className="task-list" aria-label="Setup status">
      {needsInputAccess(state) && <article data-setting="input-access"><StatusIcon ok={false}><Accessibility size={19} /></StatusIcon><div><h3>Input access</h3><AccessibilityCopy state={state} detailed /><Demonstration kind="access" /></div><Button className="secondary" disabled={busy} onClick={() => perform(() => api.checkAccessibility(true))}>Open Accessibility Settings</Button></article>}
      <article><StatusIcon><PageIcon page="switches" size={19} /></StatusIcon><div><h3>Local switches</h3><p>{switches.state?.settings.bindings.length ?? 0} configured. Open Switches to assign Select, then open Scanning to adjust movement.</p></div><Button className="secondary" onClick={() => jump({ page: "switches", section: "switches" })}>Open Switches</Button></article>
      <article><StatusIcon><Bluetooth size={19} /></StatusIcon><div><h3>Optional mobile connection</h3><p>{bluetoothLabels[state.bluetooth]}. Open Mobile settings for pairing and forwarding profiles.</p></div><Button className="secondary" onClick={() => jump({ page: "settings", section: "pairing" })}>Open Mobile settings</Button></article>
    </div></section>
    <section className="subview" data-section="fix" aria-labelledby="support-fix-heading"><SectionHeader headingId="support-fix-heading" title="Fix a problem" description="Checks and tools for when something is not working." /><div className="task-list" aria-label="Troubleshooting actions">
      <article data-setting="bluetooth"><StatusIcon><Bluetooth size={19} /></StatusIcon><div><h3>Bluetooth connection</h3><p>{bluetoothLabels[state.bluetooth]}</p></div><Button className="secondary" disabled={busy} onClick={() => perform(api.disconnectAll)}><Power size={16} />Disconnect</Button></article>
      <article data-setting="not-recognised"><StatusIcon><PageIcon page="switches" size={19} /></StatusIcon><div><h3>Switch not recognized</h3><p>{interfaceAdvice.summary} {interfaceAdvice.detail}</p><Demonstration kind="interface" /></div><Button className="secondary" onClick={() => jump({ page: "switches", section: "practice", setting: "practice" })}>Test switches</Button></article>
      <article><StatusIcon><RefreshCw size={19} /></StatusIcon><div><h3>Application update</h3><p>Switchify PC {state.version}</p></div><Button className="secondary" onClick={openUpdates}>View updates</Button></article>
      <article data-setting="diagnostics"><StatusIcon><Download size={19} /></StatusIcon><div><h3>Diagnostics</h3><p>Export sanitized health, capability, and recent event data</p></div><Button className="secondary" disabled={busy} onClick={() => perform(api.exportDiagnostics)}><Download size={16} />Export</Button></article>
      <article className="diagnostic-detail"><StatusIcon><Bluetooth size={19} /></StatusIcon><div><h3>Recent Bluetooth changes</h3><p>{state.diagnostics.recentBluetooth.length > 0 ? state.diagnostics.recentBluetooth.map((event) => event.status).join(", then ") : "No Bluetooth changes recorded yet"}</p></div></article>
      <article className="diagnostic-detail"><StatusIcon><Power size={19} /></StatusIcon><div><h3>Last disconnect</h3><p>{state.diagnostics.lastDisconnect ? `${state.diagnostics.lastDisconnect.detail ?? state.diagnostics.lastDisconnect.status}` : "No disconnect recorded yet"}</p></div></article>
      <article className="diagnostic-detail"><StatusIcon><PageIcon page="support" size={19} /></StatusIcon><div><h3>Recent errors</h3><p>{state.diagnostics.recentErrors.length > 0 ? state.diagnostics.recentErrors.map((event) => event.detail ?? event.status).join(". ") : "No recent errors"}</p></div></article>
    </div></section>
    <section className="subview" data-section="feedback" aria-labelledby="support-feedback-heading"><SectionHeader headingId="support-feedback-heading" title="Feedback" /><div className="task-list" aria-label="Feedback">
      <article data-setting="send-feedback"><StatusIcon><MessageSquare size={19} /></StatusIcon><div><h3>Send feedback</h3><p>Report a problem, ask for a feature, or share an idea.</p></div><Button className="secondary" onClick={(event) => setFeedback({ opener: event.currentTarget })}><MessageSquare size={16} />Send feedback</Button></article>
    </div></section>
    {feedback && <FeedbackDialog telemetry={state.telemetry} busy={busy} shareDiagnostics={() => perform(() => api.setTelemetryConsent(true))} onClose={() => setFeedback(null)} returnFocus={feedback.opener} />}
    <AlsoSee page="support" ctx={ctx} jump={jump} />
  </div>;
}

function PairingDialog({ requests, connectedDeviceName, busy, error, approve, reject }: {
  requests: PendingPairing[];
  error: string | null;
  connectedDeviceName: string | null;
  busy: boolean;
  approve: (requestId: string) => Promise<void>;
  reject: (requestId: string) => Promise<void>;
}) {
  const dialogRef = useRef<HTMLElement>(null);
  const actedRequest = useRef<string | null>(null);


  useEffect(() => {
    if (!actedRequest.current || requests.some((request) => request.requestId === actedRequest.current)) return;
    actedRequest.current = null;
    dialogRef.current?.querySelector<HTMLButtonElement>("button:not(:disabled)")?.focus();
  }, [requests]);

  const run = (requestId: string, operation: (id: string) => Promise<void>) => {
    actedRequest.current = requestId;
    void operation(requestId);
  };

  return <Dialog dialogRef={dialogRef} className="pairing-dialog" aria-labelledby="pairing-title">
    <header><PageIcon page="mobile" size={26} /><div><h2 id="pairing-title">Pairing requests</h2><p>Confirm each code matches Switchify for mobile.</p>{connectedDeviceName && <p className="pairing-connection">Connected to {connectedDeviceName}</p>}</div><span>{requests.length}</span></header>
    {error && <FeedbackMessage>{error}</FeedbackMessage>}
    <div className="pairing-list" aria-label="Pending pairing requests">
      {requests.map((request, index) => {
        const titleId = `pairing-request-${index}`;
        const actionDescription = `${request.deviceName}, code ${request.verificationCode}`;
        return <article key={request.requestId} aria-labelledby={titleId}>
          <div><h3 id={titleId}>{request.deviceName}</h3><p>Verification code</p></div>
          <output aria-label={`Verification code for ${request.deviceName}`}>{request.verificationCode}</output>
          <div className="pairing-actions"><Button className="secondary danger" disabled={busy} aria-label={`Reject pairing request from ${actionDescription}`} onClick={() => run(request.requestId, reject)}>Reject</Button><Button className="primary" disabled={busy} aria-label={`Accept pairing request from ${actionDescription}`} onClick={() => run(request.requestId, approve)}>Accept</Button></div>
        </article>;
      })}
    </div>
  </Dialog>;
}

export function App() {
  const switches=useSwitches();
  const scanning=useScanning();
  const [state, setState] = useState<AppState | null>(null);
  // What text fields need to pause switches while someone types, kept the
  // same between renders unless it changes. The controller is a new object
  // each render, so its parts are taken, and its setter through a ref.
  const setKeyboardEntry = useRef(switches.setKeyboardEntry);
  setKeyboardEntry.current = switches.setKeyboardEntry;
  const typingPause = useMemo(() => ({
    controller: { settings: switches.settings, state: switches.state, setKeyboardEntry: (active: boolean) => setKeyboardEntry.current(active) },
    platform: state?.capabilities.platform,
  }), [switches.settings, switches.state, state?.capabilities.platform]);
  // The one download-progress listener, owned here so the Updates section shows
  // the latest sample even when it mounts mid-download.
  const liveUpdater = useUpdateProgress(state?.updater);
  const pairingOpen = !!state?.pendingPairings.length;
  const captureActive = switches.capturing || !!switches.state?.capture.active;
  const cancelCapture = useRef(switches.cancelCapture);
  cancelCapture.current = switches.cancelCapture;
  useEffect(() => { if (pairingOpen && captureActive) void cancelCapture.current(); }, [pairingOpen, captureActive]);
  const [view, setView] = useState<View>("home");
  const customPanels = usePanels();
  const viewRef = useRef<View>("home");
  const jumpRef = useRef<Jump>(() => undefined);
  const [profiles, setProfiles] = useState<SwitchProfile[]>([]);
  const [settings, setSettings] = useState<AppSettings | null>(null);
  const [busy, setBusy] = useState(false);
  const [focusUpdates, setFocusUpdates] = useState(false);
  const [settingsSection, setSettingsSection] = useState<string | null>(null);
  // Like viewRef, the section as of the last navigation, so two jumps in a row
  // compare against where the first one went rather than the last render.
  const settingsSectionRef = useRef<string | null>(null);
  const showSettingsSection = (section: string | null) => { settingsSectionRef.current = section; setSettingsSection(section); };
  // Profiles load only while the Mobile category of Settings is open, the one place they are shown or edited.
  const mobileOpen = view === "settings" && settingsCategory(settingsSection) === mobileCategory.id;
  const [account, setAccount] = useState<AccountView | null>(null);
  const [query, setQuery] = useState("");
  const [discard, setDiscard] = useState<{ kind: "profile" | "panel"; proceed: () => void; opener: HTMLElement | null } | null>(null);
  const [arrival, setArrival] = useState<Target | null>(null);
  const [requestedArea, setRequestedArea] = useState<ScanArea | "shared" | null>(null);
  const rootRef = useRef<HTMLDivElement>(null);
  const findRef = useRef<HTMLInputElement>(null);
  const ctx = useMemo<FindContext | null>(() => state ? {
    state, settings, config: scanning.state ? scanning.config : null, scan: scanning.state, bindings: switches.state?.settings.bindings ?? null, holdIntervalMs: switches.state?.settings.holdIntervalMs ?? null, acceptMs: switches.state?.settings.acceptMs ?? null, ignoreRepeatMs: switches.state?.settings.ignoreRepeatMs ?? null,
    panels: customPanels.panels, builtins: customPanels.builtins, profiles: mobileOpen ? profiles : null, account,
  } : null, [state, settings, scanning.config, scanning.state, switches.state, customPanels.panels, customPanels.builtins, profiles, account, mobileOpen]);
  const recent = useRecent(ctx);
  // --- Update failures away from the Updates section --------------------------
  // Failed and cancelled are the updater states with something to act on that
  // the global banner deliberately leaves out: the scheduled check fails for
  // every offline user, so showing these app-wide would nag. They are surfaced
  // within Settings instead, whose Updates panel is where their status lives:
  // a marker on that tab, and a live region spoken from the other tabs. All of
  // it is owned here so it survives SettingsView unmounting between views, and
  // so the live region exists long before any text arrives in it.
  //
  // "The same failure" is the state plus the context before the backend's
  // `context: error` colon (update_failure in src-tauri/src/lib.rs): the error
  // half is transport text that can change wording from one scheduled check to
  // the next without anything the user could act on having changed.
  const settledFailure = useMemo(() => {
    if (!state || !updateStanding(state.updater.status)) return null;
    const text = updateDescription(state.updater);
    return { text, status: state.updater.status as "failed" | "cancelled", key: `${state.updater.status}:${text.split(": ")[0]}` };
  }, [state?.updater.status, state?.updater.error]);
  // The scheduled check flips a standing failure through "checking" and back.
  // Hold the last settled one through it so nothing blinks or repeats. A check
  // the user asked for is not held: whatever it returns is news.
  const [userCheck, setUserCheck] = useState(false);
  const inFlight = state ? updateInFlight(state.updater.status) && !userCheck : false;
  const [heldFailure, setHeldFailure] = useState(settledFailure);
  if (!inFlight && heldFailure !== settledFailure) setHeldFailure(settledFailure);
  const updateFailure = inFlight ? heldFailure : settledFailure;
  // Whether the Updates category is actually on screen.
  const [updatesShown, setUpdatesShown] = useState(false);
  const announcedUpdateFailure = useRef<{ key: string; text: string } | null>(null);
  const [updateNotice, setUpdateNotice] = useState("");
  useEffect(() => {
    if (!updateFailure) { announcedUpdateFailure.current = null; setUpdateNotice(""); return; }
    if (updatesShown) { announcedUpdateFailure.current = { key: updateFailure.key, text: updateFailure.text }; setUpdateNotice(""); return; }
    // Category navigation and Find can both hide Updates while on Settings.
    if (view !== "settings" || query) return;
    const announced = announcedUpdateFailure.current;
    if (updateFailure.key !== announced?.key) {
      announcedUpdateFailure.current = { key: updateFailure.key, text: updateFailure.text };
      setUpdateNotice(updateFailure.status === "failed" ? `${updateFailure.text} Open Updates in Settings to retry.` : updateFailure.text);
    } else if (announced && updateFailure.text !== announced.text) {
      // The same failure in different words is not worth an interruption, but
      // stale text must not sit there contradicting the tab's description.
      announcedUpdateFailure.current = { key: updateFailure.key, text: updateFailure.text };
      setUpdateNotice("");
    }
  }, [updateFailure, updatesShown, view, query]);
  const [setupOpen, setSetupOpen] = useState(false);
  const [error, setError] = useState<string | null>(null);
  const [profileExitRequest, setProfileExitRequest] = useState<ProfileExitAction | null>(null);
  const settingsDirty = useRef(false);
  const confirmedSettings = useRef<AppSettings | null>(null);
  const displayedSettings = useRef<AppSettings | null>(null);
  const pendingSettings = useRef<AppSettings | null>(null);
  const settingsSaveRunning = useRef(false);
  const settingsEventRevision = useRef(0);
  const locallyChangedSettings = useRef(new Set<keyof AppSettings>());
  const profileEditorDirty = useRef(false);
  // Stable, so the profile editor's dirty effect runs only when its own state changes.
  const onProfileDirtyChange = useCallback((dirty: boolean) => { profileEditorDirty.current = dirty; }, []);
  const panelEditorDirty = useRef(false);
  const autoSetupHandled = useRef(false);

  const syncState = (next: AppState) => {
    setState(next);
    if (!settingsDirty.current) {
      confirmedSettings.current = next.settings;
      displayedSettings.current = next.settings;
      setSettings(next.settings);
    } else if (!confirmedSettings.current || changedSettingKeys(confirmedSettings.current, next.settings).length > 0) {
      settingsEventRevision.current += 1;
      if (confirmedSettings.current) {
        for (const key of changedSettingKeys(confirmedSettings.current, next.settings)) {
          locallyChangedSettings.current.delete(key);
        }
      }
      confirmedSettings.current = next.settings;
      const rebased = applyLocalSettings(
        next.settings,
        displayedSettings.current ?? next.settings,
        locallyChangedSettings.current,
      );
      pendingSettings.current = rebased;
      displayedSettings.current = rebased;
      setSettings(rebased);
    }
  };

  const perform = async (operation: () => Promise<AppState>) => {
    setBusy(true); setError(null);
    try { syncState(await operation()); }
    catch (reason) { setError(String(reason)); }
    finally { setBusy(false); }
  };

  const processSettingsSaves = async () => {
    if (settingsSaveRunning.current) return;
    settingsSaveRunning.current = true;
    try {
      while (pendingSettings.current) {
        const requested = pendingSettings.current;
        const requestRevision = settingsEventRevision.current;
        pendingSettings.current = null;
        try {
          const next = await api.saveSettings(requested);
          if (requestRevision === settingsEventRevision.current) {
            confirmedSettings.current = next.settings;
            setState((current) => current ? { ...current, settings: next.settings } : next);
          }
          if (!pendingSettings.current) {
            settingsDirty.current = false;
            locallyChangedSettings.current.clear();
            const confirmed = confirmedSettings.current ?? next.settings;
            displayedSettings.current = confirmed;
            setSettings(confirmed);
          }
        } catch (reason) {
          pendingSettings.current = null;
          settingsDirty.current = false;
          locallyChangedSettings.current.clear();
          if (confirmedSettings.current) {
            displayedSettings.current = confirmedSettings.current;
            setSettings(confirmedSettings.current);
          }
          setError(String(reason));
          break;
        }
      }
    } finally {
      settingsSaveRunning.current = false;
    }
  };

  const changeSettings = (next: AppSettings) => {
    const current = displayedSettings.current;
    if (current) {
      for (const key of changedSettingKeys(current, next)) locallyChangedSettings.current.add(key);
    }
    settingsDirty.current = true;
    pendingSettings.current = next;
    displayedSettings.current = next;
    setSettings(next);
    setError(null);
    void processSettingsSaves();
  };

  const runUpdate = async (action: UpdateAction) => {
    setError(null);
    if (action === "check") setUserCheck(true);
    try {
      const operation = action === "check" ? api.checkForUpdates : action === "download" ? api.downloadUpdate : api.installUpdate;
      syncState(await operation());
    } catch (reason) { setError(String(reason)); }
    finally { if (action === "check") setUserCheck(false); }
  };

  const cancelUpdate = async () => {
    setError(null);
    try { syncState(await api.cancelUpdateDownload()); }
    catch (reason) { setError(String(reason)); }
  };

  const openSetup = () => {
    setSetupOpen(true);
    void perform(api.markSetupShown);
  };

  // The guide stays open on its ready screen; closeSetup ends it.
  const finishSetup = async (startWithSystem: boolean, shareDiagnostics: boolean) => {
    setBusy(true); setError(null);
    try {
      syncState(await api.completeSetup(startWithSystem, shareDiagnostics));
      return true;
    } catch (reason) { setError(String(reason)); return false; }
    finally { setBusy(false); }
  };
  const closeSetup = (page?: View) => {
    setSetupOpen(false);
    if (!page) return;
    selectView(page);
    // The page that opened the guide may be gone, so focus lands on the new page's
    // place in the sidebar rather than on the page body.
    requestAnimationFrame(() => document.querySelector<HTMLElement>('nav[aria-label="Pages"] [aria-current="page"]')?.focus());
  };

  const skipSetup = async () => {
    setBusy(true); setError(null);
    try {
      syncState(await api.markSetupShown());
      setSetupOpen(false);
    } catch (reason) { setError(String(reason)); }
    finally { setBusy(false); }
  };

  useEffect(() => {
    let unlisten: () => void = () => {};
    void api.state().then(syncState).catch((reason) => setError(String(reason)));
    void api.onState(syncState).then((stop) => { unlisten = stop; });
    return () => unlisten();
  }, []);

  useEffect(() => {
    let active = true;
    // Read-only: loading the account for the index must never prompt for the keychain.
    void api.accountStatus().then((view) => { if (active) setAccount(view); }).catch(() => undefined);
    const stop = api.onAccount((view) => setAccount(view));
    return () => { active = false; void stop.then((unlisten) => unlisten()); };
  }, []);

  useEffect(() => {
    let unlisten: () => void = () => {};
    let disposed = false;
    void api.onNavigateRequested((target: NavigationTarget) => {
      if (disposed) return;
      if (target === "profiles") jumpRef.current({ page: "settings", section: "profiles" });
      else selectView(target);
    }).then((stop) => {
      if (disposed) stop();
      else unlisten = stop;
    });
    return () => { disposed = true; unlisten(); };
  }, []);

  useEffect(() => {
    if (!state || autoSetupHandled.current) return;
    autoSetupHandled.current = true;
    if (state.setup.autoOpenEligible) openSetup();
  }, [state]);

  useEffect(() => {
    let unlisten: () => void = () => {};
    void api.onProfileExitRequested((action) => {
      if (profileEditorDirty.current) setProfileExitRequest(action);
      else void api.completeProfileExit().catch((reason) => setError(String(reason)));
    }).then((stop) => { unlisten = stop; });
    return () => unlisten();
  }, []);

  useEffect(() => {
    const preventUnsavedUnload = (event: BeforeUnloadEvent) => {
      if (!profileEditorDirty.current && !panelEditorDirty.current) return;
      event.preventDefault();
      event.returnValue = "";
    };
    window.addEventListener("beforeunload", preventUnsavedUnload);
    return () => window.removeEventListener("beforeunload", preventUnsavedUnload);
  }, []);

  useEffect(() => { if (mobileOpen) void api.listProfiles().then(setProfiles).catch((reason) => setError(String(reason))); }, [mobileOpen]);
  // Settings sync can change profiles from another computer; refresh the list
  // unless an edit is in progress, which a refresh would discard.
  useEffect(() => {
    if (!mobileOpen) return;
    const stop = api.onProfilesChanged(() => {
      if (!profileEditorDirty.current) void api.listProfiles().then(setProfiles).catch((reason) => setError(String(reason)));
    });
    return () => { void stop.then((unlisten) => unlisten()); };
  }, [mobileOpen]);
  // The requested destination runs only after the user accepts discarding.
  const afterDiscard = (proceed: () => void) => {
    const kind = profileEditorDirty.current ? "profile" : panelEditorDirty.current ? "panel" : null;
    if (kind) setDiscard({ kind, proceed, opener: document.activeElement instanceof HTMLElement ? document.activeElement : null });
    else proceed();
  };
  const selectView = (next: View) => {
    const open = () => { setQuery(""); if (next === "settings") showSettingsSection(null); viewRef.current = next; setView(next); };
    // Settings always reopens on its categories, which closes Mobile and any profile being edited there.
    if (next === viewRef.current && next !== "settings") { open(); return; }
    afterDiscard(open);
  };
  const changeQuery = (next: string) => {
    if (!next.trim()) { setQuery(""); return; }
    if (!query) afterDiscard(() => setQuery(next));
    else setQuery(next);
  };
  const jump: Jump = (target) => {
    const arrive = () => {
      setQuery(""); viewRef.current = target.page; setView(target.page);
      setRequestedArea(target.area ?? (target.page === "scanning" ? "shared" : null));
      if (target.page === "settings") showSettingsSection(target.section);
      setArrival(target);
    };
    // Within Settings, only a move to another category closes what is open.
    const stays = target.page === viewRef.current && (target.page !== "settings" || settingsCategory(target.section) === settingsCategory(settingsSectionRef.current));
    if (stays) arrive();
    else afterDiscard(arrive);
  };
  useArrival(rootRef, arrival, () => setArrival(null));
  // A new page starts at its top; a jump scrolls to its own target instead.
  useEffect(() => { if (!arrival && !focusUpdates) document.scrollingElement?.scrollTo?.({ top: 0 }); }, [view, query]);
  jumpRef.current = jump;
  useEffect(() => {
    const onKey = (event: KeyboardEvent) => {
      const target = event.target instanceof Element ? event.target : null;
      if (event.defaultPrevented || event.isComposing || target?.closest('[role="dialog"], [role="alertdialog"], .capture-dialog')) return;
      const shortcut = event.key.toLowerCase() === "k" && (event.ctrlKey || event.metaKey) && !event.altKey && !event.shiftKey;
      const slash = event.key === "/" && !event.ctrlKey && !event.metaKey && !event.altKey;
      if (!shortcut && !slash) return;
      if (slash && target?.closest("input, select, textarea, [contenteditable]")) return;
      event.preventDefault();
      findRef.current?.focus();
    };
    window.addEventListener("keydown", onKey);
    return () => window.removeEventListener("keydown", onKey);
  }, []);
  const openSettingsSection = (section: string, then?: () => void) => afterDiscard(() => {
    setQuery(""); viewRef.current = "settings"; setView("settings"); showSettingsSection(section); then?.();
  });
  // Account and licence live on Settings; the sidebar opens them directly.
  // Shown only once accounts are confirmed, so the sidebar never shifts in builds without them.
  const showAccount = account?.available === true;
  const accountOpen = view === "settings" && !query && settingsCategory(settingsSection) === accountCategory.id;
  const openAccount = () => openSettingsSection("account");
  const openUpdates = () => openSettingsSection("updates", () => setFocusUpdates(true));

  const saveProfile = async (profile: SwitchProfile) => {
    setBusy(true); setError(null);
    try { setProfiles(await api.saveProfile(profile)); }
    catch (reason) { throw reason; }
    finally { setBusy(false); }
  };

  const deleteProfile = async (id: string) => {
    setBusy(true); setError(null);
    try { setProfiles(await api.deleteProfile(id)); }
    catch (reason) { throw reason; }
    finally { setBusy(false); }
  };

  const cancelProfileExit = () => {
    setProfileExitRequest(null);
    void api.cancelProfileExit().catch((reason) => setError(String(reason)));
  };

  const confirmProfileExit = () => {
    setProfileExitRequest(null);
    profileEditorDirty.current = false;
    void api.completeProfileExit().catch((reason) => setError(String(reason)));
  };

  const disconnect = () => void perform(api.disconnectAll);
  const mobileControls: MobileControls = {
    profiles, saveProfile, deleteProfile,
    onProfileDirtyChange,
    nativeExitRequest: profileExitRequest, onConfirmNativeExit: confirmProfileExit, onCancelNativeExit: cancelProfileExit,
    disconnect,
    forget: (deviceId) => void perform(() => api.forgetDevice(deviceId)),
  };

  if (!state || !settings) return <div className="loading"><RefreshCw className="spin" size={24} /><span>Starting Switchify PC...</span></div>;
  const modal = setupOpen || pairingOpen || discard !== null || customPanels.transfer !== null;
  const current = ctx!;
  // Text fields anywhere below pause switches while someone types in them.
  return <TypingPauseProvider value={typingPause}><DemonstrationProvider platform={state.capabilities.platform} suspended={state.pendingPairings.length > 0 || switches.capturing || !!switches.state?.capture.active}><div ref={rootRef} className="app-shell" data-scan={scanning.config.scannerColor} data-thickness={resolveScanPreferences(scanning.config).thickness}>
    <header className="app-bar" inert={modal}>
      <div className="brand"><img className="brand-mark" src={brandIconUrl} alt="" aria-hidden="true" /><div><strong>Switchify</strong><small>PC</small></div></div>
      <nav aria-label="Pages">
        {pages.map(id => <NavTile key={id} variant="page" utility={id === "settings" ? id : undefined} active={view === id && !query && !(id === "settings" && accountOpen)} icon={<PageIcon page={id} />} label={pageLabels[id]} onClick={() => selectView(id)} />)}
        <div className="nav-utility-row">
          {showAccount && <NavTile variant="segment" active={accountOpen} icon={<CircleUserRound size={28} />} label="Account" detail={account?.signedIn && account.email ? account.email : undefined} onClick={openAccount} />}
          <NavTile variant="segment" active={view === "support" && !query} icon={<PageIcon page="support" size={28} />} label={pageLabels.support} onClick={() => selectView("support")} />
        </div>
      </nav>
    </header>
    <DemonstrationProvider platform={state.capabilities.platform} suspended={modal || switches.capturing || !!switches.state?.capture.active}><main inert={modal}>
      <div className="workspace-toolbar"><span className="workspace-location">{query ? "Find settings" : pageLabels[view]}</span><FindTile query={query} onChange={changeQuery} inputRef={findRef} shortcut={state.capabilities.platform === "macos" ? "⌘ K" : "Ctrl K"} /></div>
      {state.licence?.configured && (state.licence.status !== "licensed" || (state.licence.offlineDaysRemaining != null && state.licence.offlineDaysRemaining <= 7)) && <div className="licence-banner-wrap">
        <div className="licence-banner" data-locked={state.licence.locked ?? ["expired", "unavailable", "lease_expired", "revoked", "deactivated"].includes(state.licence.status)}>
          <KeyRound size={24} aria-hidden="true" />
          <div role="status" aria-label="Licence">
            <p className="licence-banner-message">{state.licence.message}</p>
            <p className="licence-banner-hint">Open Settings for licence options.</p>
          </div>
          {state.licence.status !== "licensed" && <div className="licence-actions">
            <Button className="primary" onClick={() => jump({ page: "settings", section: "licence" })}>Use a licence key</Button>
            <BuyLicence />
          </div>}
        </div>
      </div>}
      {error && <FeedbackMessage variant="banner" className="error-banner"><span>{error}</span><Button onClick={() => setError(null)}>Dismiss</Button></FeedbackMessage>}
      <UpdateBanner update={liveUpdater ?? state.updater} openUpdates={openUpdates} />
      <p id="settings-updates-notice" className="sr-only" aria-live={updateFailure ? updateLiveness(updateFailure.status) : "polite"} aria-atomic="true">{updateNotice}</p>
      {query ? <FindResults query={query} ctx={current} jump={jump} /> : <>
      {view === "home" && <HomeView state={state} switches={switches} scanning={scanning} navigate={selectView} ctx={current} jump={jump} recent={recent} onDisconnect={disconnect} onAccessibility={() => void perform(() => api.checkAccessibility(true))} onReleaseSwitchKeys={(released) => void perform(() => api.setSwitchKeysReleased(released))} />}
      {view === "switches" && <div className="view"><PageHead title="Switches" blurb="The switches you use to control this computer." /><SectionStrip page="switches" ctx={current} jump={jump} /><SwitchesSection mobileConnected={state.bluetooth === "connected"} platform={state.capabilities.platform} controller={switches} suspended={pairingOpen || setupOpen} /><AlsoSee page="switches" ctx={current} jump={jump} /></div>}
      {(view === "scanning" || view === "mouse" || view === "keyboard") && <div className="view" key={view}>
        <PageHead title={pageLabels[view]} blurb={view === "keyboard" ? "Choose the layout, word suggestions and how the keyboard scans." : view === "mouse" ? "Choose how the pointer moves and how the mouse panel scans." : "Choose how the highlight moves and looks."} />
        <SectionStrip page={view} ctx={current} jump={jump} />
        <ScanningSection controller={scanning} panelPage={view === "scanning" ? undefined : view} onOpenPanel={page => jump({ page, section: page === "mouse" ? "pointer" : "layout" })}
          panels={customPanels.panels} builtins={customPanels.builtins} settings={settings ?? undefined} onSettingsChange={changeSettings} requestedArea={requestedArea} onAreaOpened={() => setRequestedArea(null)} />
        <AlsoSee page={view} ctx={current} jump={jump} />
      </div>}
      {view === "panels" && <PanelsView controller={customPanels} theme={resolveScanPreferences(scanning.config).panelTheme} panelColors={resolveScanPreferences(scanning.config).panelColors} onDirtyChange={(dirty) => { panelEditorDirty.current = dirty; }} strip={<SectionStrip page="panels" ctx={current} jump={jump} />} alsoSee={<AlsoSee page="panels" ctx={current} jump={jump} />} />}
      {view === "settings" && <SettingsView section={settingsSection} onSectionChange={(next) => afterDiscard(() => showSettingsSection(next))} arriving={arrival?.page === "settings"} state={state} updater={liveUpdater ?? state.updater} settings={settings} onChange={changeSettings} chooseTelemetry={(enabled) => void perform(() => api.setTelemetryConsent(enabled))} updateAction={(action) => void runUpdate(action)} cancelUpdate={() => void cancelUpdate()} busy={busy} focusUpdates={focusUpdates} onUpdatesFocused={() => setFocusUpdates(false)} onUpdatesShown={setUpdatesShown} ctx={current} jump={jump} mobile={mobileControls} />}
      {view === "support" && <SupportView state={state} switches={switches} busy={busy} perform={(operation) => void perform(operation)} openSetup={openSetup} openUpdates={openUpdates} ctx={current} jump={jump} />}
      </>}
    </main></DemonstrationProvider>
    <PanelFiles controller={customPanels} theme={resolveScanPreferences(scanning.config).panelTheme} blocked={modal || captureActive} onImported={() => selectView("panels")} />
    {discard && <ConfirmDialog title={`Discard unsaved ${discard.kind} changes?`} description="Your changes have not been saved." action="Discard changes" returnFocus={discard.opener} onCancel={() => setDiscard(null)} onConfirm={() => {
      const proceed = discard.proceed;
      profileEditorDirty.current = false; panelEditorDirty.current = false;
      setDiscard(null); proceed();
    }} />}
    {setupOpen && <SetupGuide state={state} switches={switches} scanning={scanning} suspended={state.pendingPairings.length > 0} busy={busy} error={error} skip={skipSetup} finish={finishSetup} close={closeSetup} accessibility={() => perform(() => api.checkAccessibility(true))} />}
    {state.pendingPairings.length > 0 && <PairingDialog error={error} requests={state.pendingPairings} connectedDeviceName={state.connectedDeviceName} busy={busy} reject={(requestId) => perform(() => api.rejectPairing(requestId))} approve={(requestId) => perform(() => api.approvePairing(requestId))} />}
  </div></DemonstrationProvider></TypingPauseProvider>;
}
