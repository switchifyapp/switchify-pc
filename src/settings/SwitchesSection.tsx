import { Dialog, ConfirmDialog } from "../ui/Dialog";
import { FeedbackMessage, FormField } from "../ui/patterns";
import { usePanels } from "../panels/usePanels";
import type { Binding, CustomPanel, RemoteSlot, SwitchAction } from "../types";
import { PageIcon } from "../ui/PageIcon";
import { IconButton, Button, Input, Select, MoreOptions } from "../ui/controls";
import { Demonstration, SwitchDemonstrations } from "../help/Demonstration";
import type { DemoPlatform } from "../help/demonstrations";
import { keysNotLearned, switchInterfaceAdvice, switchKeyLabel, unavailableKeyReason } from "../help/keyAvailability";
import { SwitchPractice } from "../scanning/SwitchPractice";
import { useEffect, useId, useLayoutEffect, useRef, useState, type ReactNode } from "react";
import { Trash2 } from "lucide-react";
import { useRemoteSwitches } from "../scanning/useRemoteSwitches";
import { resumeSwitchesLabel, usePauseSwitchesForTyping, type TypingPause } from "../scanning/usePauseSwitchesForTyping";
import {
  actionLabel,
  actions,
  mouseActions,
  panelActions,
  scanningActions,
  retiredMenus,
  menuName,
  type SwitchController,
} from "../scanning/useSwitches";
import { SettingGroup, SettingNote, TimeStepper } from "./controls";
import { MenuOptions, MyPanelOptions } from "./panelOptions";
import { formatSeconds, holdIntervalRange, switchAcceptRange, switchIgnoreRepeatRange } from "./timing";

const newId = "new";

// A new switch starts with a name, so naming it is optional: "Switch 3" when
// two switches are saved, local or remote, or the next number none is called.
export function suggestedName(names: readonly string[]) {
  const taken = new Set(names.map((name) => name.trim()));
  let number = names.length + 1;
  while (taken.has(`Switch ${number}`)) number++;
  return `Switch ${number}`;
}

// The emergency exit must outlast the longest hold list, so it grows with the
// interval. Mirrors the backend rule so the shown number matches behaviour.
// Hold actions start once a press counts, so the hold time adds to it.
export function escapeHoldMs(bindings: Binding[], holdIntervalMs: number, acceptMs = 0) {
  const longest = Math.max(0, ...bindings.map((b) => b.holdActions.length));
  return longest ? Math.max(4000, (longest + 2) * holdIntervalMs + acceptMs) : 4000;
}

function summary(binding: Binding, panels: CustomPanel[]) {
  const hold = binding.holdActions.length
    ? `Hold: ${binding.holdActions.map((a) => actionLabel(a, panels)).join(", ")}`
    : "No hold actions";
  return `${actionLabel(binding.pressAction, panels)} · ${hold}`;
}

function ActionSelect({
  label,
  value,
  onChange,
  panels,
}: {
  panels: CustomPanel[];
  label: string;
  value: SwitchAction;
  onChange: (value: SwitchAction) => void;
}) {
  const missingPanel = typeof value !== "string" && "openCustomPanel" in value && !panels.some((p) => p.id === value.openCustomPanel);
  return (
    <Select
      aria-label={label}
      value={typeof value === "string" ? value : JSON.stringify(value)}
      onChange={(e) => onChange((e.target.value.startsWith("{") ? JSON.parse(e.target.value) : e.target.value) as SwitchAction)}
    >
      <optgroup label="Scanning">
        {scanningActions.map((action) => <option key={action} value={action}>{actions[action]}</option>)}
      </optgroup>
      <optgroup label="Mouse">
        {mouseActions.map((action) => <option key={action} value={action}>{actions[action]}</option>)}
      </optgroup>
      <optgroup label="Open a panel">
        {Object.entries(panelActions).map(([action, name]) => <option key={action} value={action}>{name}</option>)}
      </optgroup>
      <optgroup label="Open a menu">
        <MenuOptions encode={(menu) => JSON.stringify({ openMenu: menu })} />
        {typeof value !== "string" && "openMenu" in value && value.openMenu in retiredMenus && <option value={JSON.stringify(value)}>{menuName(value.openMenu)}</option>}
      </optgroup>
      <MyPanelOptions panels={panels} encode={(id) => JSON.stringify({ openCustomPanel: id })} missing={missingPanel ? { value: JSON.stringify(value) } : undefined} />
    </Select>
  );
}

function KeyBadge({ value, unavailable }: { value: string; unavailable: boolean }) {
  return value ? (
    <kbd className="key-badge" data-unavailable={unavailable || undefined}>
      {switchKeyLabel(value)}
      {unavailable && <span className="sr-only"> (unavailable on this computer)</span>}
    </kbd>
  ) : (
    <span className="key-badge key-badge-empty">No key yet</span>
  );
}

// One saved switch in the list, local or forwarded from Switchify Remote: its
// summary, Edit and Remove, and its editor while open.
function SwitchRow({
  binding,
  name,
  icon,
  where,
  summary,
  unavailable,
  open,
  editorId,
  editRefs,
  editDisabled,
  removeDisabled,
  onToggle,
  onRemove,
  children,
}: {
  binding: Binding;
  name: string;
  icon: "switches" | "mobile";
  /** Where the switch is: this computer or a Remote forwarding slot. */
  where: string;
  summary: string;
  unavailable: boolean;
  open: boolean;
  editorId: string;
  editRefs: React.RefObject<Map<string, HTMLButtonElement>>;
  editDisabled: boolean;
  removeDisabled: boolean;
  onToggle: () => void;
  onRemove: () => void;
  children: ReactNode;
}) {
  return (
    <article className="switch-row" data-open={open || undefined}>
      <div className="switch-row-summary">
        <PageIcon page={icon} size={20} />
        <div>
          <h3>{name}</h3>
          <p>{where}</p>
          <p>{summary}</p>
        </div>
        <KeyBadge value={binding.key} unavailable={unavailable} />
        <Button
          type="button"
          className="secondary"
          ref={(el) => {
            if (el) editRefs.current.set(binding.id, el);
            else editRefs.current.delete(binding.id);
          }}
          aria-expanded={open}
          aria-controls={open ? editorId : undefined}
          aria-label={`${open ? "Close" : "Edit"} ${name}`}
          disabled={editDisabled}
          onClick={onToggle}
        >
          {open ? "Close" : "Edit"}
        </Button>
        <IconButton
          type="button"
          className="danger-icon"
          label={`Remove ${name}`}
          disabled={removeDisabled}
          onClick={onRemove}
        >
          <Trash2 size={18} />
        </IconButton>
      </div>
      {open && children}
    </article>
  );
}

const keepSwitchesLabel = "Use my switches to type";
// The status line, and while pausing applies the way out, stay mounted: the
// line so a screen reader announces each change, and the button because
// moving to it takes focus from the name, which ends the pause.
function TypingPauseControl({ typing, onPause }: { typing: TypingPause; onPause: () => void }) {
  const { status } = typing;
  let message: string;
  let control: ReactNode = null;
  switch (status.kind) {
    case "unneeded":
      // With no switches yet there is nothing to explain.
      message = status.switchesSaved ? "None of your switches types, so they stay on while you name it." : "";
      break;
    case "on":
      message = status.releaseToResume
        ? "Release the switch to use your switches."
        : status.paused
          ? "Switches paused while you name this switch."
          : status.windowInactive ? "Switches pause once Switchify PC is the active window." : "";
      control = <>
        <p className="setting-note">Switches pause while you type a name here. To type with your switches instead, choose {keepSwitchesLabel}, or hold a switch for {formatSeconds(typing.resumeHoldMs)} and release it.</p>
        <Button type="button" className="secondary" onClick={typing.keepSwitches}>{keepSwitchesLabel}</Button>
      </>;
      break;
    case "off":
    case "refused":
      message = status.kind === "refused"
        ? `Your switches are still on. ${status.reason}`
        : status.why === "gamepad"
          ? "Your switches stay on here, because your gamepad switches would stop too. Keys your switches use will not type."
          : "Your switches are on, so their keys will not type here.";
      control = <Button type="button" className="secondary" onClick={onPause}>Pause switches to type</Button>;
      break;
    default: {
      const unhandled: never = status;
      return unhandled;
    }
  }
  return <div className="switch-typing">
    <p role="status">{message}</p>
    {control}
  </div>;
}

function SwitchEditor({
  id,
  panels,
  binding,
  isNew,
  disabled,
  holdIntervalMs,
  acceptMs = 0,
  unavailable,
  keyError,
  unavailableReason,
  onChange,
  onLearn,
  onDone,
  onRemove,
  nameRef,
  remote,
  typing,
}: {
  panels: CustomPanel[];
  typing: TypingPause;
  id?: string;
  binding: Binding;
  isNew: boolean;
  disabled: boolean;
  holdIntervalMs: number;
  /** Hold actions start once a press counts. */
  acceptMs?: number;
  unavailable: boolean;
  keyError: string | null;
  /** Why the saved key cannot be used on this computer, when `unavailable`. */
  unavailableReason?: string;
  onChange: (next: Binding) => void;
  onLearn: () => void;
  onDone: () => void;
  onRemove: () => void;
  nameRef: React.RefObject<HTMLInputElement | null>;
  /** Present for a switch forwarded from Switchify Remote: its slot and the
   *  slots it could move to. Remote switches have a default name, so a new
   *  one can be saved unnamed. */
  remote?: { slot: number; free: number[]; onSlot: (slot: number) => void };
}) {
  const name = binding.name || (remote ? `Remote switch ${remote.slot + 1}` : "this switch");
  const keyErrorId = useId();
  const canSave = !isNew || (!!binding.key && (!!binding.name.trim() || !!remote));
  const move = (index: number, delta: number) => {
    const holdActions = [...binding.holdActions];
    [holdActions[index], holdActions[index + delta]] = [
      holdActions[index + delta],
      holdActions[index],
    ];
    onChange({ ...binding, holdActions });
  };
  const [chosen, setChosen] = useState<number | null>(null);
  const [showHow, setShowHow] = useState(false);
  const identityId = useId();
  const actionsId = useId();
  const holdId = useId();
  const howId = useId();
  const tilesRef = useRef<HTMLUListElement>(null);
  const holds = binding.holdActions;
  const holdAt = (index: number) => formatSeconds(acceptMs + holdIntervalMs * (index + 1));
  const holdName = (index: number) => actionLabel(holds[index], panels);
  // A tile or the add tile takes focus once the list has rendered.
  const focusTile = (index: number) => requestAnimationFrame(() => {
    const tiles = tilesRef.current?.querySelectorAll<HTMLButtonElement>("button");
    tiles?.[Math.min(index, tiles.length - 1)]?.focus();
  });
  const panelRef = useRef<HTMLDivElement>(null);
  // The panel's Action list takes focus when a new hold opens, and when a
  // move disables the button that was pressed, so focus is never dropped.
  const focusAction = (always: boolean) => requestAnimationFrame(() => {
    const active = document.activeElement as HTMLButtonElement | null;
    if (always || !active || active.disabled || !panelRef.current?.contains(active))
      panelRef.current?.querySelector("select")?.focus();
  });
  const choose = (index: number | null) => setChosen(index);
  const selected = chosen !== null && chosen < holds.length ? chosen : null;
  return (
    <fieldset id={id} className="switch-editor" disabled={disabled}>
      <section className="switch-editor-section" aria-labelledby={identityId}>
        <div className="switch-editor-heading">
          <h3 id={identityId}>This switch</h3>
          <Button type="button" className="text-button" aria-expanded={showHow} aria-controls={showHow ? howId : undefined} onClick={() => setShowHow(!showHow)}>
            {showHow ? "Hide how-to" : "Show me how"}
          </Button>
        </div>
        {showHow && <div id={howId} className="switch-editor-how">
          {!remote && <Demonstration kind="learn" />}<Demonstration kind="select" />
        </div>}
        <div className="switch-identity">
          {remote ? (
            <label className="field">
              <span>Remote switch</span>
              <Select
                aria-label={`Remote switch number for ${name}`}
                value={remote.slot}
                onChange={(e) => remote.onSlot(Number(e.target.value))}
              >
                {[remote.slot, ...remote.free]
                  .sort((a, b) => a - b)
                  .map((slot) => (
                    <option key={slot} value={slot}>
                      Switch {slot + 1} on the Forwarding screen
                    </option>
                  ))}
              </Select>
            </label>
          ) : (
            <div className="field">
              <span>Key</span>
              <div className="key-row">
                <KeyBadge value={binding.key} unavailable={unavailable} />
                <Button
                  type="button"
                  className="secondary"
                  aria-label={`${binding.key ? "Change key" : "Learn key"} for ${name}`}
                  aria-describedby={keyError || unavailable ? keyErrorId : undefined}
                  onClick={onLearn}
                >
                  {binding.key ? "Change key" : "Learn key"}
                </Button>
              </div>
            </div>
          )}
          <FormField label="Name">{(field) => <Input {...field}
              ref={nameRef}
              aria-label={isNew ? "New switch name" : `Name for ${switchKeyLabel(binding.key)}`}
              value={binding.name}
              maxLength={64}
              placeholder="Head switch, foot pedal, sip..."
              onChange={(e) => onChange({ ...binding, name: e.target.value })}
            />}</FormField>
        </div>
        {!remote && (keyError || unavailable) && (
          <FeedbackMessage variant="inline" className="field-error" id={keyErrorId}>
            {keyError ?? unavailableReason ??
              "This key is unavailable on this computer. Learn another key."}
          </FeedbackMessage>
        )}
        <TypingPauseControl typing={typing} onPause={() => { typing.pause(); nameRef.current?.focus(); }} />
      </section>
      <section className="switch-editor-section" aria-labelledby={actionsId}>
        <h3 id={actionsId}>What it does</h3>
        <label className="field">
          <span>Press and release</span>
          <ActionSelect
            panels={panels}
            label={isNew ? "New switch action" : `Normal action for ${name}`}
            value={binding.pressAction}
            onChange={(pressAction) => onChange({ ...binding, pressAction })}
          />
        </label>
        <div className="field hold-actions">
          <span id={holdId}>Hold</span>
          <ul className="hold-tiles" ref={tilesRef} aria-labelledby={holdId}>
            {holds.map((action, index) => (
              <li key={index}>
                <Button
                  type="button"
                  className="hold-tile"
                  aria-pressed={selected === index}
                  aria-label={`Hold ${holdAt(index)}: ${actionLabel(action, panels)}`}
                  onClick={() => choose(selected === index ? null : index)}
                >
                  <span className="hold-tile-when">Hold {holdAt(index)}</span>
                  <span className="hold-tile-action">{actionLabel(action, panels)}</span>
                </Button>
              </li>
            ))}
            {holds.length < 32 && (
              <li>
                <Button
                  type="button"
                  className="hold-tile hold-tile-add"
                  aria-label={`Add a hold for ${holdAt(holds.length)} to ${name}`}
                  onClick={() => {
                    onChange({ ...binding, holdActions: [...holds, "next"] });
                    choose(holds.length);
                    focusAction(true);
                  }}
                >
                  + Add a hold for {holdAt(holds.length)}
                </Button>
              </li>
            )}
          </ul>
          {selected !== null && (
            <div className="hold-panel" ref={panelRef} role="group" aria-label={`Hold action ${selected + 1}: hold ${holdAt(selected)}`}>
              <div className="hold-panel-heading">
                <strong>Hold {holdAt(selected)}: {holdName(selected)}</strong>
                <Button type="button" className="secondary" onClick={() => { choose(null); focusTile(selected); }}>Close</Button>
              </div>
              <label className="field">
                <span>Action</span>
                <ActionSelect
                  panels={panels}
                  label={`Hold action ${selected + 1} for ${name}`}
                  value={holds[selected]}
                  onChange={(value) =>
                    onChange({ ...binding, holdActions: holds.map((a, i) => (i === selected ? value : a)) })
                  }
                />
              </label>
              <div className="hold-panel-actions">
                <Button type="button" className="secondary" disabled={selected === 0}
                  aria-label={`Move earlier: hold action ${selected + 1}`}
                  onClick={() => { move(selected, -1); choose(selected - 1); focusAction(false); }}>
                  Move earlier
                </Button>
                <Button type="button" className="secondary" disabled={selected === holds.length - 1}
                  aria-label={`Move later: hold action ${selected + 1}`}
                  onClick={() => { move(selected, 1); choose(selected + 1); focusAction(false); }}>
                  Move later
                </Button>
                <Button type="button" className="secondary danger"
                  aria-label={`Remove hold action ${selected + 1}`}
                  onClick={() => {
                    onChange({ ...binding, holdActions: holds.filter((_, i) => i !== selected) });
                    choose(null);
                    focusTile(selected);
                  }}>
                  Remove
                </Button>
              </div>
            </div>
          )}
          <SettingNote {...(holds.length
            ? { about: "changing hold actions", summary: "Keep holding to step through; release runs the action shown.", detail: "Choose a hold to change, move or remove it." }
            : { about: "adding hold actions", summary: "Holding pauses the scan highlight.", detail: "Add actions to offer them one by one while held; Mouse repeat follows the Stop repeating choice under Scanning, Mouse pointer instead." })} />
        </div>
      </section>
      <div className="switch-editor-footer">
        <Button
          type="button"
          className="primary"
          disabled={!canSave}
          onClick={onDone}
        >
          {isNew ? "Save switch" : "Done"}
        </Button>
        <Button
          type="button"
          className="secondary danger"
          aria-label={isNew ? "Cancel new switch" : `Remove switch: ${name}`}
          onClick={onRemove}
        >
          {isNew ? "Cancel" : "Remove switch"}
        </Button>
      </div>
    </fieldset>
  );
}

// Keep focus off actionable controls throughout learning, including pre-held
// releases and keys outside the native supported set. Losing main-window focus
// cancels learning; Escape is handled by native capture.
function CaptureDialog({ name, platform, onCancel, returnFocus }: { name: string; platform?: DemoPlatform; onCancel: () => void; returnFocus: HTMLElement | null }) {
  const notLearned = keysNotLearned(platform);
  const titleId = useId();
  const bodyId = useId();
  return (
    <Dialog className="capture-dialog" captureKeyboard aria-labelledby={titleId} aria-describedby={bodyId} returnFocus={returnFocus}>
        <PageIcon page="switches" size={40} />
        <h2 id={titleId}>Press and release your switch</h2>
        <p id={bodyId}>
          Learning your switch for {name}. Nothing else responds until a switch
          press is learned. Press Escape to cancel, or click Cancel capture with
          the mouse.{notLearned && ` ${notLearned}`}
        </p>
        <Button type="button" className="secondary" tabIndex={-1} onClick={onCancel}>
          Cancel capture
        </Button>
    </Dialog>
  );
}

function SwitchConfirmation({ title, action, busy, error, cancel, confirm }: { title: string; action: string; busy: boolean; error: string | null; cancel: () => void; confirm: () => void }) {
  return <ConfirmDialog title={title} action={action} busy={busy} error={error ? `${error} Your switch is still available. Try again or keep it.` : null} cancelLabel="Keep switch" onCancel={cancel} onConfirm={confirm} />;
}

/** `compact` is the setup guide's version: the switch list and editing, without remote slots, timing or help. */
export function SwitchesSection({ controller, onDraftChange, suspended = false, mobileConnected, platform, compact = false }: { controller: SwitchController; onDraftChange?: (draft: boolean) => void; suspended?: boolean; mobileConnected?: boolean; platform?: DemoPlatform; compact?: boolean }) {
  const panels = usePanels();
  const { settings, state, pending, unsaved } = controller;
  const [draft, setDraft] = useState<Binding | null>(null);
  // A draft with a slot is a remote switch; it never learns a key.
  const [confirmation, setConfirmation] = useState<{ kind: "local" | "remote" | "draft"; id: string; index?: number; name: string } | null>(null);
  const [confirmBusy, setConfirmBusy] = useState(false);
  const [confirmError, setConfirmError] = useState<string | null>(null);
  const opener = useRef<HTMLElement | null>(null);
  const captureOpener = useRef<HTMLElement | null>(null);
  const initialDraft = useRef<Binding | null>(null);
  const requestRemoval = (kind: "local" | "remote" | "draft", binding: Binding, index?: number) => {
    opener.current = document.activeElement instanceof HTMLElement ? document.activeElement : null;
    setConfirmError(null);
    setConfirmation({ kind, id: binding.id, index, name: binding.name || (kind === "remote" ? `Remote switch ${(index ?? 0) + 1}` : "this switch") });
  };
  const [draftSlot, setDraftSlot] = useState<number | null>(null);
  useEffect(() => { onDraftChange?.(draft !== null); }, [draft, onDraftChange]);
  const remote = useRemoteSwitches();
  const slots = remote.config?.slots ?? [];
  const remoteRows = slots
    .map((slot, index) => ({ slot, index }))
    .filter(({ slot }) => slot.pressAction !== null);
  const hasSwitches = settings.bindings.length > 0 || remoteRows.length > 0;
  const freeSlots = slots
    .map((slot, index) => (slot.pressAction === null ? index : -1))
    .filter((index) => index >= 0);
  const remoteId = (index: number) => `remote-${index + 1}`;
  const remoteBinding = (slot: RemoteSlot, index: number): Binding => ({
    id: remoteId(index),
    name: slot.name ?? "",
    key: `Remote ${index + 1}`,
    pressAction: slot.pressAction ?? "select",
    holdActions: slot.holdActions,
  });
  const setSlot = (index: number, slot: RemoteSlot | null) =>
    remote.update(
      slots.map((s, i) =>
        i === index ? (slot ?? { pressAction: null, holdActions: [] }) : s,
      ),
    );
  const slotFrom = (binding: Binding): RemoteSlot => ({
    pressAction: binding.pressAction,
    holdActions: binding.holdActions,
    ...(binding.name.trim() ? { name: binding.name.trim() } : {}),
  });
  const moveSlot = (from: number, to: number) => {
    if (from === to || slots[to]?.pressAction !== null) return;
    remote.update(
      slots.map((s, i) =>
        i === to ? slots[from] : i === from ? { pressAction: null, holdActions: [] } : s,
      ),
    );
    // The row is keyed by its number, so it remounts; keep focus on it.
    focusAfter.current = remoteId(to);
    setExpanded(remoteId(to));
  };
  const [expanded, setExpanded] = useState<string | null>(null);
  const [target, setTarget] = useState<string | null>(null);
  // A key error belongs to the row that was learning when it happened, not to
  // whichever row is open later; the backend keeps its last capture error
  // until the next capture begins, so it is consumed once here.
  const [rowError, setRowError] = useState<{ id: string; message: string } | null>(null);
  // A refused capture sets both the general error and the capture error; the
  // key field already shows the latter, even after a later view (such as a
  // pause for typing) clears the capture error, so the band only carries
  // save errors.
  const error =
    controller.error && controller.error !== state?.capture.error && controller.error !== rowError?.message
      ? controller.error
      : null;
  const nameRef = useRef<HTMLInputElement>(null);
  const focusName = useRef(false);
  // Collapsing unmounts the button that was clicked, which would drop focus to
  // the page. Remember where focus should land and move it after the render.
  const editRefs = useRef(new Map<string, HTMLButtonElement>());
  const addRef = useRef<HTMLButtonElement>(null);
  const addRemoteRef = useRef<HTMLButtonElement>(null);
  const focusAfter = useRef<string | null>(null);
  // Consume the handoff only after its DOM commit. A pending passive effect
  // from the previous render can otherwise focus an Add button just before it
  // unmounts, consuming the handoff and leaving focus on the document body.
  useLayoutEffect(() => {
    if (!focusAfter.current) return;
    const id = focusAfter.current;
    focusAfter.current = null;
    // Fall through past controls that are unmounted or disabled: while a new
    // switch is being drafted the Add buttons are not rendered, so focus lands
    // on the draft's name field instead.
    const target = id === newId ? null : editRefs.current.get(id);
    const enabled = (el: HTMLElement | null) => (el && !(el as HTMLButtonElement).disabled ? el : null);
    (target ?? enabled(addRef.current) ?? enabled(addRemoteRef.current) ?? nameRef.current)?.focus();
  });
  const cancel = useRef(controller.cancelCapture);
  cancel.current = controller.cancelCapture;
  useEffect(
    () => () => {
      void cancel.current();
    },
    [],
  );
  useEffect(() => {
    if (
      controller.capturing ||
      !target ||
      !state?.capture.key ||
      state.capture.active
    )
      return;
    const key = state.capture.key;
    if (settings.bindings.some((b) => b.key === key && b.id !== target)) {
      setRowError({ id: target, message: "That key already belongs to another switch." });
      setTarget(null);
      return;
    }
    if (target === newId) {
      setDraft((d) => (d ? { ...d, key } : d));
      focusName.current = true;
    } else
      controller.update({
        ...settings,
        bindings: settings.bindings.map((b) =>
          b.id === target ? { ...b, key } : b,
        ),
      });
    setTarget(null);
  }, [state?.capture.key, state?.capture.active, target, settings, controller]);
  const capturing = controller.capturing || !!state?.capture.active;
  // A capture that ends without a key, whether refused or cancelled by focus
  // loss, must release its target; otherwise the backend's remembered key from
  // an earlier capture could be assigned to this row by a later view.
  useEffect(() => {
    if (capturing || !target || !state || state.capture.key) return;
    if (state.capture.error) setRowError({ id: target, message: state.capture.error });
    setTarget(null);
  }, [capturing, target, state]);
  const disabled = !state?.supported || !!state.error || capturing;
  // Switches pause while a name field has focus, so a switch with a key
  // that types does not run its action instead. Opening an editor to change
  // what a switch does leaves them on.
  // Remote switches are edited whatever the local switches' state.
  const editingRemote = expanded?.startsWith("remote-") || (expanded === newId && draftSlot !== null);
  const typing = usePauseSwitchesForTyping({
    controller,
    field: expanded,
    fieldRef: nameRef,
    // Not while the editor is disabled or a key is learned, nor until a
    // learned key has been applied.
    // A new remote switch has no key to learn, so it is ready at once.
    ready: (editingRemote || !disabled) && target === null && !suspended && (expanded !== newId || editingRemote || !!draft?.key),
    active: !suspended,
    // A new switch's learned key is not saved yet, but it is the switch the
    // person just pressed.
    fieldKey: expanded === newId && draftSlot === null ? draft?.key || null : null,
    platform,
  });
  // A learned key arrives while the editor is disabled; focus the name once the
  // fieldset is enabled again so a new switch can be named straight away. Its
  // suggested name is selected, so typing replaces it.
  useEffect(() => {
    if (!disabled && focusName.current) {
      focusName.current = false;
      nameRef.current?.focus();
      nameRef.current?.select();
    }
  }, [disabled]);
  const edit = (binding: Binding) =>
    controller.update({
      ...settings,
      bindings: settings.bindings.map((b) =>
        b.id === binding.id ? binding : b,
      ),
    });
  const learn = (id: string) => {
    captureOpener.current = document.activeElement instanceof HTMLElement ? document.activeElement : null;
    // Queued ahead of learning, which waits for it: learning needs switch control.
    typing.release();
    setRowError(null);
    setTarget(id);
    void controller.capture();
  };
  const startAdd = () => {
    setDraftSlot(null);
    initialDraft.current = { id: newId, name: suggestedName(switchNames), key: "", pressAction: "select", holdActions: [] };
    setDraft(initialDraft.current);
    setExpanded(newId);
    learn(newId);
  };
  const switchNames = [...settings.bindings.map((binding) => binding.name), ...remoteRows.map(({ slot }) => slot.name ?? "")];
  const startAddRemote = () => {
    const slot = freeSlots[0];
    if (slot === undefined) return;
    setDraftSlot(slot);
    initialDraft.current = { id: newId, name: suggestedName(switchNames), key: `Remote ${slot + 1}`, pressAction: "select", holdActions: [] };
    setDraft(initialDraft.current);
    setExpanded(newId);
    // The Add buttons unmount while drafting; the name field takes focus.
    focusAfter.current = newId;
  };
  const cancelAdd = () => {
    setDraft(null);
    setDraftSlot(null);
    setExpanded(null);
    setRowError(null);
    focusAfter.current = newId;
    if (target === newId) {
      setTarget(null);
      void controller.cancelCapture();
    }
  };
  const cancelConfirmation = () => {
    setConfirmation(null);
    // The portal restores the background before focus returns to its opener.
    requestAnimationFrame(() => { if (opener.current?.isConnected) opener.current.focus(); });
  };
  const confirmRemoval = async () => {
    if (!confirmation || confirmBusy) return;
    if (confirmation.kind === "draft") { setConfirmation(null); cancelAdd(); return; }
    setConfirmBusy(true);
    setConfirmError(null);
    const removed = confirmation.kind === "local" ? await controller.remove(confirmation.id) : await remote.remove(confirmation.index!);
    setConfirmBusy(false);
    if (removed) {
      if (expanded === confirmation.id) setExpanded(null);
      setConfirmation(null);
      focusAfter.current = newId;
    }
    else setConfirmError("Could not remove the switch.");
  };
  const add = () => {
    if (!draft) return;
    if (draftSlot !== null) {
      setSlot(draftSlot, slotFrom(draft));
      setDraft(null);
      setDraftSlot(null);
      setExpanded(null);
      focusAfter.current = newId;
      return;
    }
    if (!draft.name.trim() || !draft.key) return;
    controller.update({
      ...settings,
      bindings: [
        ...settings.bindings,
        { ...draft, id: crypto.randomUUID(), name: draft.name.trim() },
      ],
    });
    setDraft(null);
    setExpanded(null);
    focusAfter.current = newId;
  };
  // Press timing applies to local switches only.
  const escapeMs = Math.max(
    escapeHoldMs(settings.bindings, settings.holdIntervalMs, settings.acceptMs ?? 0),
    escapeHoldMs(remoteRows.map(({ slot, index }) => remoteBinding(slot, index)), settings.holdIntervalMs),
  );
  const listId = useId();
  const interfaceNote = switchInterfaceAdvice(platform);
  const captureName =
    target === newId
      ? "the new switch"
      : (settings.bindings.find((b) => b.id === target)?.name ?? "this switch");
  const errorFor = (id: string) => (rowError?.id === id ? rowError.message : null);
  // Shown in the empty state or above the remote rows, never both at once.
  const addRemoteSwitch = (
    <div className="switch-list-actions">
      <Button
        type="button"
        className="secondary"
        ref={addRemoteRef}
        disabled={!remote.config || !freeSlots.length}
        onClick={startAddRemote}
      >
        Add remote switch
      </Button>
    </div>
  );
  return (
    <>
      {panels.error && <FeedbackMessage>Panel choices could not be loaded: {panels.error}</FeedbackMessage>}
      {typing.leftOver && <div role="status" className="setting-note">
        Switches are paused for typing.
        <Button type="button" className="secondary" onClick={typing.resumeLeftOver}>{resumeSwitchesLabel}</Button>
      </div>}
      {confirmation && !suspended && <SwitchConfirmation title={confirmation.kind === "draft" ? "Discard this new switch?" : `Remove ${confirmation.name}?`} action={confirmation.kind === "draft" ? "Discard switch" : "Remove switch"} busy={confirmBusy} error={confirmError} cancel={cancelConfirmation} confirm={() => void confirmRemoval()} />}
      {capturing && target && !suspended && (
        <CaptureDialog
          returnFocus={captureOpener.current}
          name={captureName}
          platform={platform}
          onCancel={() => {
            setTarget(null);
            void controller.cancelCapture();
          }}
        />
      )}
      <SettingGroup
        title="Your switches"
        section="switches"
        setting="switch-list"
      >
        <div className="switch-toolbar">
        <p className="setting-note switch-status" role="status">
          {pending || remote.pending
            ? "Saving switches..."
            : unsaved || remote.unsaved
              ? "Switch assignments have unsaved changes."
              : "Saved automatically."}
        </p>
        {/* One fixed place in every state, so focus survives switches loading. */}
        {!draft && <Button className="primary" ref={addRef} disabled={disabled || settings.bindings.length >= 128} onClick={startAdd}>Add switch</Button>}
        </div>
        {remote.error && (
          <div className="dialog-error switch-error" role="alert">
            <span>{remote.error}</span>
            <Button
              type="button"
              className="secondary"
              disabled={!!remote.pending}
              onClick={remote.retry}
            >
              Retry save
            </Button>
          </div>
        )}
        {(error || state?.error) && (
          <div className="dialog-error switch-error" role="alert">
            <span>{error || state?.error}</span>
            {error && unsaved && (
              <Button
                type="button"
                className="secondary"
                disabled={disabled || !!pending}
                onClick={controller.retry}
              >
                Retry save
              </Button>
            )}
          </div>
        )}
        {!hasSwitches && !draft ? (
          <div className="empty-state switch-empty">
            <PageIcon page="switches" size={28} />
            <h3>No switches yet</h3>
            <p>
              Choose Add switch, then press the switch you use to choose
              things. Automatic scanning needs a Select switch. Manual
              scanning also needs Next and Previous.
            </p>
            {!compact && addRemoteSwitch}
          </div>
        ) : (
          <div className="switch-list" id={listId}>
            {settings.bindings.map((binding) => {
              const open = expanded === binding.id;
              const name = binding.name || "Unnamed switch";
              const unavailable = !!state?.unavailableKeys.includes(binding.key);
              return (
                <SwitchRow
                  key={binding.id}
                  binding={binding}
                  name={name}
                  icon="switches"
                  where="On this computer"
                  summary={summary(binding, panels.panels ?? [])}
                  unavailable={unavailable}
                  open={open}
                  editorId={`${listId}-${binding.id}`}
                  editRefs={editRefs}
                  editDisabled={disabled || !!draft}
                  removeDisabled={disabled || !!pending || unsaved}
                  onToggle={() => {
                    setRowError(null);
                    setExpanded(open ? null : binding.id);
                  }}
                  onRemove={() => requestRemoval("local", binding)}
                >
                    <SwitchEditor
                  panels={panels.panels ?? []}
                      typing={typing}
                      id={`${listId}-${binding.id}`}
                      binding={binding}
                      isNew={false}
                      disabled={disabled}
                      holdIntervalMs={settings.holdIntervalMs}
                      acceptMs={settings.acceptMs ?? 0}
                      unavailable={unavailable}
                      unavailableReason={unavailable ? unavailableKeyReason(binding.key, platform) : undefined}
                      keyError={errorFor(binding.id)}
                      onChange={edit}
                      onLearn={() => learn(binding.id)}
                      onDone={() => {
                        focusAfter.current = binding.id;
                        setExpanded(null);
                      }}
                      onRemove={() => requestRemoval("local", binding)}
                      nameRef={nameRef}
                    />
                </SwitchRow>
              );
            })}
            {!compact && <MoreOptions label="Mobile switches" attention={!!remote.error || remote.unsaved || expanded?.startsWith("remote-") === true}>
            {!draft && addRemoteSwitch}
            {remoteRows.map(({ slot, index }) => {
              const binding = remoteBinding(slot, index);
              const open = expanded === binding.id;
              const name = binding.name || `Remote switch ${index + 1}`;
              return (
                <SwitchRow
                  key={binding.id}
                  binding={binding}
                  name={name}
                  icon="mobile"
                  where={`Remote forwarding slot ${index + 1}`}
                  summary={summary(binding, panels.panels ?? [])}
                  unavailable={false}
                  open={open}
                  editorId={`${listId}-${binding.id}`}
                  editRefs={editRefs}
                  editDisabled={!!draft}
                  removeDisabled={!!remote.pending || remote.unsaved}
                  onToggle={() => setExpanded(open ? null : binding.id)}
                  onRemove={() => requestRemoval("remote", binding, index)}
                >
                    <SwitchEditor
                      panels={panels.panels ?? []}
                      typing={typing}
                      id={`${listId}-${binding.id}`}
                      binding={binding}
                      isNew={false}
                      disabled={false}
                      holdIntervalMs={settings.holdIntervalMs}
                      unavailable={false}
                      keyError={null}
                      onChange={(next) => setSlot(index, slotFrom(next))}
                      onLearn={() => {}}
                      onDone={() => {
                        focusAfter.current = binding.id;
                        setExpanded(null);
                      }}
                      onRemove={() => requestRemoval("remote", binding, index)}
                      nameRef={nameRef}
                      remote={{ slot: index, free: freeSlots, onSlot: (to) => moveSlot(index, to) }}
                    />
                </SwitchRow>
              );
            })}
            </MoreOptions>}
            {draft && (
              <article className="switch-row" data-open>
                <div className="switch-row-summary">
                  {draftSlot === null ? <PageIcon page="switches" size={20} /> : <PageIcon page="mobile" size={20} />}
                  <div>
                    <h3>{draftSlot === null ? "New switch" : "New remote switch"}</h3>
                    <p>
                      {draftSlot !== null
                        ? "Choose its number and actions, then save."
                        : draft.key
                          ? "Name it and choose its actions, then save."
                          : "Learn its key first."}
                    </p>
                  </div>
                </div>
                <SwitchEditor
                      panels={panels.panels ?? []}
                  typing={typing}
                  binding={draft}
                  isNew
                  disabled={draftSlot === null && disabled}
                  holdIntervalMs={settings.holdIntervalMs}
                  acceptMs={draftSlot === null ? settings.acceptMs ?? 0 : 0}
                  unavailable={false}
                  keyError={errorFor(newId)}
                  onChange={setDraft}
                  onLearn={() => learn(newId)}
                  onDone={add}
                  onRemove={() => {
                    if (JSON.stringify(draft) === JSON.stringify(initialDraft.current)) cancelAdd();
                    else requestRemoval("draft", draft);
                  }}
                  nameRef={nameRef}
                  remote={
                    draftSlot === null
                      ? undefined
                      : {
                          slot: draftSlot,
                          free: freeSlots.filter((s) => s !== draftSlot),
                          onSlot: (slot) => {
                            setDraftSlot(slot);
                            setDraft({ ...draft, key: `Remote ${slot + 1}` });
                          },
                        }
                  }
                />
              </article>
            )}

          </div>
        )}
        {!compact && <SwitchPractice disabled={!!state?.keyboardEntry || typing.changing || capturing || !!pending || unsaved || !!remote.pending || remote.unsaved || !!draft || suspended} />}
      </SettingGroup>
      {compact && <SettingNote {...interfaceNote} />}
      {!compact && <MoreOptions label="More options">
      <SettingGroup
        section="timing"
        title="Press timing"
        description="Ignore presses that are too short or too soon."
      >
        <TimeStepper
          setting="accept-time"
          label="Hold before a press counts"
          range={switchAcceptRange}
          zeroLabel="Off"
          disabled={disabled}
          value={settings.acceptMs ?? 0}
          onChange={(acceptMs) => controller.update({ ...settings, acceptMs })}
          note={{ about: "holding before a press counts", summary: "A press released sooner than this does nothing." }}
        />
        <TimeStepper
          setting="ignore-repeat"
          label="Ignore presses after a press"
          range={switchIgnoreRepeatRange}
          zeroLabel="Off"
          disabled={disabled}
          value={settings.ignoreRepeatMs ?? 0}
          onChange={(ignoreRepeatMs) => controller.update({ ...settings, ignoreRepeatMs })}
          note={{ about: "ignoring presses", summary: "After a press that counts, further presses within this time do nothing." }}
        />
        <SettingNote summary="These apply to switches connected to this computer." />
      </SettingGroup>
      <SettingGroup
        section="hold"
        setting="hold-interval"
        title="Hold timing"
        description="How long a switch is held before each hold action is offered."
      >
        <div className="repeat-options">
          <TimeStepper
            label="Hold action interval"
            range={holdIntervalRange}
            disabled={disabled}
            value={settings.holdIntervalMs}
            onChange={(holdIntervalMs) =>
              controller.update({ ...settings, holdIntervalMs })
            }
          />
          {/* A live time, so it stays in view. */}
          <p className="setting-note">Holding any switch for {formatSeconds(escapeMs)} resets the scan.</p>
        </div>
      </SettingGroup>
      <MoreOptions label="Switch help">
        <div className="switch-source-summary">
          {/* Live status, not a help note. */}
          <p className="setting-note">{!state ? "Loading local switch configuration..." : settings.bindings.length === 0
            ? "No local switches configured. Use Add switch to learn a switch."
            : `${settings.bindings.length} local ${settings.bindings.length === 1 ? "switch configured" : "switches configured"}.`}</p>
          <p className="setting-note" role="status">{mobileConnected === true
            ? "Mobile device connected."
            : mobileConnected === false
              ? "No mobile device connected."
              : "Mobile connection status is unavailable here."}</p>
          <SettingNote about="remote assignments" summary="Remote assignments are numbered slots, not detected switches."
            detail="A mobile connection does not confirm that they match your physical switches, or that a switch press works. The supplied presets can be changed or removed." />
        </div>
        <SettingNote {...interfaceNote} />
        <SettingNote about="switches" summary="Press and release a switch to run its action."
          detail="Hold it to step through its hold actions instead. Movement freezes while a switch is held. Escape resets the scan. Remote switches are numbered as on the Forwarding screen in Switchify Remote." />
        <SwitchDemonstrations />
      </MoreOptions>
      </MoreOptions>}
    </>
  );
}
