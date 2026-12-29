import { useEffect, useId, useRef, useState } from "react";
import { Accessibility, Bluetooth, CircleCheck } from "lucide-react";
import { Dialog } from "../ui/Dialog";
import { FeedbackMessage, WebLink } from "../ui/patterns";
import { externalUrls } from "../externalUrls";
import { Button, StatusIcon } from "../ui/controls";
import { PageIcon } from "../ui/PageIcon";
import { needsInputAccess } from "../inputAccess";
import { Demonstration } from "../help/Demonstration";
import { SwitchesSection } from "../settings/SwitchesSection";
import { hasLocalInput, type SwitchController } from "../scanning/useSwitches";
import type { ScanningController, StartPanelSources } from "../scanning/useScanning";
import { useHomeStatus } from "../homeStatus";
import { SettingNote } from "../settings/controls";
import { diagnosticsDescription } from "../settings/privacy";
import { inSeconds } from "../settings/timing";
import { PaceStep } from "./PaceStep";
import { TryItStep } from "./TryItStep";
import { usePractice } from "../scanning/SwitchPractice";
import { areaOptions } from "../scanning/preferences";
import { bluetoothDescriptions, bluetoothLabels, bluetoothUnavailable, MobileInstallCards } from "../mobile";
import type { AppState } from "../types";
import type { Page } from "../find/index";

export function AccessibilityCopy({ state, detailed = false }: { state: AppState; detailed?: boolean }) {
  if (state.accessibility === "granted") return <p>Ready</p>;
  if (state.accessibility === "unavailable") return <p>Unavailable on this system</p>;
  if (!detailed || state.capabilities.platform !== "macos") return <p>Permission required</p>;
  // A stale entry from an older build looks turned on but grants nothing, so
  // the way out stays one press away for anyone the first line does not help.
  return <SettingNote summary="Turn on “Switchify PC” in Accessibility. Status updates automatically." about="fixing access" moreLabel="Still not working?"
    detail="If Switchify PC is already on, select the Switchify PC row, click Remove, come back to Switchify PC, open Accessibility Settings again and turn on the new Switchify PC entry." />;
}

/** How the person reaches this computer: a switch plugged into it, or Switchify on a phone or tablet. */
type Connection = "computer" | "phone";
type Step = "access" | "connect" | "pace" | "choices" | "switch" | "phone" | "try";
const titles: Record<Step, string> = {
  access: "Input access", connect: "How will you connect?", pace: "Scanning pace", choices: "Last choices",
  switch: "Add your switch", phone: "Connect your phone", try: "Try it",
};

/** What the person still has to do before Next moves on, or null when nothing is missing. */
function missingChoice(step: Step, { connected, hasSwitch, paired, startup, diagnostics }: {
  connected: boolean; hasSwitch: boolean; paired: boolean; startup: boolean; diagnostics: boolean;
}): string | null {
  switch (step) {
    case "connect": return connected ? null : "Choose how you will connect first.";
    case "switch": return hasSwitch ? null : "Add and save a switch first, or choose Set up switches later.";
    case "phone": return paired ? null : "Pair your phone or tablet first, or choose Pair later.";
    case "choices":
      if (!startup && !diagnostics) return "Choose how Switchify starts and whether to share diagnostics.";
      if (!startup) return "Choose Start with system or Start manually.";
      return diagnostics ? null : "Choose whether to share diagnostics.";
    case "access": case "pace": case "try": return null;
    default: {
      const unhandled: never = step;
      return unhandled;
    }
  }
}

export function SetupGuide({ state, switches, scanning, startSources, suspended, busy, error, skip, finish, close, accessibility }: {
  state: AppState;
  busy: boolean;
  error: string | null;
  skip: () => Promise<void>;
  /** Saves the last choices; true once setup is complete. */
  finish: (startWithSystem: boolean, shareDiagnostics: boolean) => Promise<boolean>;
  /** Closes the guide, opening `page` if given. */
  close: (page?: Page) => void;
  accessibility: () => Promise<void>;
  switches: SwitchController;
  scanning: ScanningController;
  /** The user's panels and the built-in menus, so the last screen names the panel a scan starts on. */
  startSources: StartPanelSources;
  suspended: boolean;
}) {
  const inputAccessRequired = needsInputAccess(state);
  const phoneUnavailable = bluetoothUnavailable(state.bluetooth);
  // Reopened after setup, the guide starts from what is already there.
  const hasSwitch = !!switches.state?.settings.bindings.some(hasLocalInput);
  const home = useHomeStatus(state, switches, scanning, startSources);
  const [chosen, setConnection] = useState<Connection | null>(() =>
    hasSwitch ? "computer" : state.pairedDevices.length && !phoneUnavailable ? "phone" : null);
  // A phone choice no longer counts once Bluetooth cannot be used.
  const connection = chosen === "phone" && phoneUnavailable ? null : chosen;
  useEffect(() => { if (hasSwitch) setConnection(current => current ?? "computer"); }, [hasSwitch]);
  // On a computer the quick choices come first, so adding a switch, the hardest
  // step, is last, with Try it straight after it. The phone path keeps its order.
  const steps: Step[] = [...(inputAccessRequired ? ["access" as const] : []), "connect",
    ...(connection === "phone" ? ["phone" as const, "try" as const, "choices" as const] : ["pace" as const, "choices" as const, "switch" as const, "try" as const])];
  const [requestedStep, setRequestedStep] = useState<Step>(() => inputAccessRequired ? "access" : "connect");
  // The step where Next was pressed with something still missing, so the guide says what.
  const [explainedStep, setExplainedStep] = useState<Step | null>(null);
  const setStep = (target: Step) => { setExplainedStep(null); setRequestedStep(target); };
  // Clearing the status first makes a screen reader say it again when Next is pressed again.
  const explain = (target: Step) => { setExplainedStep(null); window.setTimeout(() => setExplainedStep(target), 0); };
  // Permission can arrive while this guide is open. Move straight on without
  // losing saved choices.
  // A step can also leave the list, such as the phone step when Bluetooth stops
  // working; the guide then asks again how the person will connect.
  const step = requestedStep === "access" && !inputAccessRequired ? "connect" : steps.includes(requestedStep) ? requestedStep : "connect";
  const index = steps.indexOf(step);
  useEffect(() => {
    if (!inputAccessRequired && requestedStep === "access") setRequestedStep("connect");
  }, [inputAccessRequired, requestedStep]);
  // Reopened after setup, the last choices start from what was saved.
  const [savedChoices] = useState(() => ({
    startup: state.setup.completed ? state.settings.startWithSystem : null,
    diagnostics: state.setup.completed && state.telemetry.consent !== "undecided" ? state.telemetry.consent === "enabled" : null,
  }));
  const [startupChoice, setStartupChoice] = useState<boolean | null>(savedChoices.startup);
  const [diagnosticsChoice, setDiagnosticsChoice] = useState<boolean | null>(savedChoices.diagnostics);
  const practice = usePractice();
  const dialogRef = useRef<HTMLElement>(null);
  const [switchDraft, setSwitchDraft] = useState(false);
  const capturing = switches.capturing || !!switches.state?.capture.active;
  // Switch saving holds the guide only on the switch step, where it can be retried;
  // elsewhere, an earlier failed save must not trap someone in the guide.
  const switchBusy = step === "switch" && (capturing || !!switches.pending || switches.unsaved || switchDraft);
  const paired = state.pairedDevices.length > 0;
  const missing = missingChoice(step, { connected: connection !== null, hasSwitch, paired, startup: startupChoice !== null, diagnostics: diagnosticsChoice !== null });
  const last = index === steps.length - 1;
  // Setup is saved before the ready screen, so closing it any way keeps the choices.
  const [ready, setReady] = useState(false);
  const finishSetup = async () => {
    // Last choices come before the switch step, so this only guards against a gap in that order.
    if (startupChoice === null || diagnosticsChoice === null) { setStep("choices"); explain("choices"); return; }
    // Practice holds the switches, so it ends before setup is saved and the guide moves on.
    if (practice.open) await practice.close();
    if (await finish(startupChoice, diagnosticsChoice)) setReady(true);
  };
  // Leaving switches for later in a reopened guide saves nothing the person did not change.
  const setUpSwitchesLater = () => startupChoice === savedChoices.startup && diagnosticsChoice === savedChoices.diagnostics ? setReady(true) : void finishSetup();
  // Next stays available so pressing it can say what is missing instead of doing nothing.
  const next = () => missing ? explain(step) : last ? void finishSetup() : setStep(steps[index + 1]);
  const guidanceId = useId();
  const escapeSeconds = switches.state ? inSeconds(switches.state.escapeHoldMs) : 4;
  const navigationGuidance = !switchBusy ? null : capturing
    ? "Finish capturing a switch or cancel capture before continuing."
    : switches.pending
      ? "Wait for your switch changes to finish saving before continuing."
      : switches.unsaved
        ? "Your switch changes have not saved. Retry saving before continuing."
        : "Save or cancel the new switch before continuing.";
  const guidance = navigationGuidance ?? (busy ? "Please wait while setup saves your changes." : explainedStep === step ? missing : null);

  useEffect(() => { if (!suspended && !capturing) dialogRef.current?.focus(); }, [step, ready, suspended]);

  // Switches that have not loaded, or could not be, are not an empty list: only Home's status says which.
  const switchesKnown = !!switches.state;
  // With a switch on this computer the last screen passes on Home's status. Until that is Ready, something is left to do or to wait for.
  const homeWaits = connection !== "phone" && (hasSwitch || !switchesKnown) && home.tone !== "ready";
  if (ready) return <Dialog dialogRef={dialogRef} className="setup-dialog" backdropClassName="setup-backdrop" suspended={suspended} onEscape={() => close()} aria-labelledby="setup-title" aria-describedby={hasSwitch ? `${guidanceId}-ready ${guidanceId}-stop` : `${guidanceId}-ready`}>
    <header><div><span>Setup guide</span><h2 id="setup-title">You’re ready</h2></div></header>
    <div className="setup-progress" aria-hidden="true" style={{ gridTemplateColumns: `repeat(${steps.length}, 1fr)` }}>{steps.map(id => <span key={id} data-active />)}</div>
    <div className="setup-content setup-ready">
      {/* Home's status can change while this screen is open, such as when switch capture starts, so a change is announced. */}
      <div className="setup-ready-intro"><p className="setup-ready-lead" id={`${guidanceId}-ready`} aria-live="polite">{!homeWaits && <CircleCheck size={28} aria-hidden="true" />}{connection === "phone"
        ? paired ? "Open PC control in Switchify on your phone to start." : "Pair your phone in Settings under Mobile when you are ready, then open PC control in Switchify."
        // What Select will do depends on the scanning settings saved when a switch is added, so Home says it then.
        : switchesKnown && !hasSwitch ? "Add a switch in Switches when you are ready. Home then says how to start scanning."
        // Anything but Ready may name a control that is on Home, so the guide says whose words these are.
        : homeWaits ? `Home says: ${home.message}` : home.message}</p>
      {hasSwitch && <p id={`${guidanceId}-stop`}>To stop scanning, press <strong>Escape</strong> or hold any switch for {escapeSeconds} seconds.</p>}</div>
      <h3 id={`${guidanceId}-next`}>Next steps</h3>
      <div className="task-list" role="group" aria-labelledby={`${guidanceId}-next`}>
        <article><PageIcon page="scanning" size={24} /><div><h4>Adjust scanning</h4><p>Speed, colour and more.</p></div><Button className="secondary" onClick={() => close("scanning")}>Open Scanning</Button></article>
        <article><PageIcon page="panels" size={24} /><div><h4>Make a panel</h4><p>Tiles for phrases, keys and actions.</p></div><Button className="secondary" onClick={() => close("panels")}>Open Panels</Button></article>
        <article><PageIcon page="support" size={24} /><div><h4>Get help</h4><p>Fix problems or reopen this guide.</p></div><Button className="secondary" onClick={() => close("support")}>Open Help</Button></article>
      </div>
    </div>
    <footer><span /><Button className="primary" onClick={() => close()}>Start using Switchify PC</Button></footer>
  </Dialog>;

  return <Dialog dialogRef={dialogRef} className="setup-dialog" backdropClassName="setup-backdrop" suspended={suspended} active={!capturing} data-switch-step={step === "switch"} aria-labelledby="setup-title">
    <header><div><span>Setup guide</span><h2 id="setup-title">{titles[step]}</h2></div><strong aria-label={`Step ${index + 1} of ${steps.length}`}>{index + 1} / {steps.length}</strong></header>
    <div className="setup-progress" aria-hidden="true" style={{ gridTemplateColumns: `repeat(${steps.length}, 1fr)` }}>{steps.map((id, i) => <span key={id} data-active={i <= index} />)}</div>
    {error && <FeedbackMessage>{error}</FeedbackMessage>}
    <div className="setup-content">
      {step === "access" && <div className="setup-statuses">
        {needsInputAccess(state) && <article><StatusIcon ok={false}><Accessibility size={19} /></StatusIcon><div><h3>Input access</h3><AccessibilityCopy state={state} detailed /><Demonstration kind="access" /></div><Button className="secondary" disabled={busy} onClick={() => void accessibility()}>Open Accessibility Settings</Button></article>}
      </div>}
      {step === "connect" && <div>
        <p>You can set up both, and change this later.</p>
        <div className="setup-choices setup-connection" role="group" aria-label="How you will connect">
          <Button className="secondary" aria-pressed={connection === "computer"} aria-labelledby={`${guidanceId}-computer-name`} aria-describedby={`${guidanceId}-computer`} onClick={() => setConnection("computer")}>
            <PageIcon page="switches" size={28} /><span><strong id={`${guidanceId}-computer-name`}>A switch on this computer</strong><small id={`${guidanceId}-computer`}>Through a switch interface or USB switch.</small></span>
          </Button>
          <Button className="secondary" disabled={phoneUnavailable} aria-pressed={connection === "phone"} aria-labelledby={`${guidanceId}-phone-name`} aria-describedby={`${guidanceId}-phone`} onClick={() => setConnection("phone")}>
            <PageIcon page="mobile" size={28} /><span><strong id={`${guidanceId}-phone-name`}>Switchify on my Android phone or tablet</strong><small id={`${guidanceId}-phone`}>{phoneUnavailable ? `Not available: ${bluetoothDescriptions[state.bluetooth]}` : "Pair over Bluetooth to control this computer."}</small></span>
          </Button>
        </div>
      </div>}
      {step === "switch" && <SwitchesSection compact mobileConnected={state.bluetooth === "connected"} platform={state.capabilities.platform} controller={switches} onDraftChange={setSwitchDraft} suspended={suspended} />}
      {step === "phone" && <div className="setup-phone">
        <div className="setup-phone-status" role="status"><StatusIcon ok={paired || undefined}><Bluetooth size={19} /></StatusIcon><div>
          <h3>{paired ? `Paired with ${state.pairedDevices[0].deviceName}` : bluetoothLabels[state.bluetooth]}</h3>
          <p>{paired ? "You can pair more devices later in Settings under Mobile." : bluetoothDescriptions[state.bluetooth]}</p>
        </div></div>
        <MobileInstallCards attributes={false} level={3} />
      </div>}
      {step === "pace" && <PaceStep scanning={scanning} suspended={suspended} />}
      {step === "try" && <TryItStep practice={practice} hasSwitch={hasSwitch} phone={connection === "phone"} automatic={areaOptions(scanning.config, "menu").automatic} escapeSeconds={escapeSeconds} suspended={suspended} />}
      {step === "choices" && <div className="setup-last-choices">
        <section aria-labelledby={`${guidanceId}-startup`}><h3 id={`${guidanceId}-startup`}>When should Switchify PC start?</h3><p>It can start quietly when you sign in.</p><div className="setup-choices" role="group" aria-label="Start with system choice"><Button className="secondary" aria-pressed={startupChoice === true} onClick={() => setStartupChoice(true)}>Start with system</Button><Button className="secondary" aria-pressed={startupChoice === false} onClick={() => setStartupChoice(false)}>Start manually</Button></div><Demonstration kind="startup" /></section>
        <section aria-labelledby={`${guidanceId}-diagnostics`}><h3 id={`${guidanceId}-diagnostics`}>Share anonymous diagnostics?</h3><p>{diagnosticsDescription}</p><div className="setup-choices" role="group" aria-label="Anonymous diagnostics choice"><Button className="secondary" disabled={!state.telemetry.available} aria-pressed={diagnosticsChoice === true} onClick={() => setDiagnosticsChoice(true)}>Share diagnostics</Button><Button className="secondary" aria-pressed={diagnosticsChoice === false} onClick={() => setDiagnosticsChoice(false)}>Don’t share</Button></div><WebLink className="setup-privacy" href={externalUrls.privacyPolicy}>Privacy policy</WebLink></section>
      </div>}
    </div>
    <p id={guidanceId} className="setup-navigation-guidance" role="status">{guidance}</p>
    <footer>
      <Button className="text-button" disabled={busy || switchBusy} onClick={() => void skip()}>Skip setup for now</Button>
      {step === "switch" && !hasSwitch && <Button className="secondary" disabled={busy || switchBusy} onClick={setUpSwitchesLater}>Set up switches later</Button>}
      {step === "phone" && !paired && <Button className="secondary" disabled={busy} onClick={() => setStep(steps[index + 1])}>Pair later</Button>}
      <span />
      <Button className="secondary" disabled={busy || switchBusy || index === 0} onClick={() => setStep(steps[index - 1])}>Back</Button>
      <Button className="primary" aria-describedby={guidance ? guidanceId : undefined} disabled={busy || switchBusy} onClick={next}>{last ? "Finish" : "Next"}</Button>
    </footer>
  </Dialog>;
}
