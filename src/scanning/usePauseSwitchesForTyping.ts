import { createContext, useContext, useEffect, useMemo, useReducer, useRef, useState, useSyncExternalStore, type RefObject } from "react";
import type { DemoPlatform } from "../help/demonstrations";
import { isGamepadButton, switchKeyFromEvent, switchKeyTypes } from "../help/keyAvailability";
import { canonicalKey, modifierKeys } from "../panels/actions";
import { defaultSwitchSettings, hasLocalInput, switchControlUnavailable, type KeyboardEntryResult, type SwitchController } from "./useSwitches";
import { focusCameFromKeyboard, useFocusSource } from "./focusSource";

/** The action that ends a pause for typing left behind. */
export const resumeSwitchesLabel = "Resume switches";

/**
 * Who holds the pause: one claim per field, the single record of whether it
 * asked for a pause (`wants`, its latest request) and how many of its
 * requests are still on their way. A field holds the pause while it wants
 * one or has a request on its way, so its own resume landing can never look
 * like the pause ending elsewhere, and a pause any field holds is never shown
 * as left behind, on Switches behind the setup guide or on Home.
 */
type Claim = {
  wants: boolean;
  inFlight: number;
  latest: number;
  /** The backend has shown the pause since this field asked for it. */
  confirmed: boolean;
  /** The field has gone; its claim ends once its requests land. */
  closing: boolean;
  /**
   * Its latest resume was not sent because another field wanted the pause,
   * and no resume has gone out since. If that field's pause is then refused,
   * this resume is sent after all, so a pause is never left with no field
   * holding it.
   */
  owed: boolean;
};
const claims = new Map<object, Claim>();
const claimListeners = new Set<() => void>();
let requests = 0;
function claimsChanged() {
  for (const listener of claimListeners) listener();
}
function subscribeToClaims(listener: () => void) {
  claimListeners.add(listener);
  return () => {
    claimListeners.delete(listener);
  };
}
function claimOf(owner: object) {
  let claim = claims.get(owner);
  if (!claim) {
    claim = { wants: false, inFlight: 0, latest: 0, confirmed: false, closing: false, owed: false };
    claims.set(owner, claim);
  }
  return claim;
}
const holds = (claim: Claim | undefined) => !!claim && (claim.wants || claim.inFlight > 0);
// A closed field's claim is kept until its requests land and nothing is owed.
const finished = (claim: Claim) => claim.closing && !holds(claim) && !claim.owed;
function anyHolds() {
  for (const claim of claims.values()) if (holds(claim)) return true;
  return false;
}
function anotherWants(owner: object | null) {
  for (const [other, claim] of claims) if (other !== owner && claim.wants) return true;
  return false;
}
/** A resume has gone out, so no resume is owed any more. */
function resumeSent() {
  for (const [owner, claim] of claims) {
    claim.owed = false;
    if (finished(claim)) claims.delete(owner);
  }
}
/** After a refused pause: when no field wants the pause, send a resume that was owed. */
function payOwedResume(send: Send) {
  if (anotherWants(null)) return;
  for (const [owner, claim] of claims) {
    if (claim.owed) {
      void request(owner, false, send);
      return;
    }
  }
}
type Send = (active: boolean) => Promise<KeyboardEntryResult>;
/**
 * Asks for a pause or a resume as `owner`. `refused` hears a refusal of its
 * latest request before anyone sees the claim change, so no render asks again
 * in between. A resume is never sent while another field wants the pause.
 * One from an effect (`afterEffects`) waits until the other effects of its
 * commit have run: when focus moves between fields, each field asks in its
 * own effect, children first, so the field focus moved to may only ask for
 * its pause after this resume, which would otherwise end it. A deferred
 * resume is dropped if this field asked again in the meantime.
 */
function request(owner: object, active: boolean, send: Send, { refused, afterEffects = false }: { refused?: (reason: string) => void; afterEffects?: boolean } = {}) {
  const claim = claimOf(owner);
  const id = ++requests;
  // Whatever this field asks now replaces a resume it was owed.
  claim.owed = false;
  claim.wants = active;
  claim.latest = id;
  claim.inFlight += 1;
  if (!active) claim.confirmed = false;
  claimsChanged();
  const skipped = Promise.resolve<KeyboardEntryResult>({ ok: true });
  const resume = () => {
    if (claim.latest !== id) return skipped;
    if (anotherWants(owner)) {
      claim.owed = true;
      return skipped;
    }
    resumeSent();
    return send(false);
  };
  const sent = active ? send(true) : afterEffects ? Promise.resolve().then(resume) : resume();
  // A send that fails outright is a refusal, and is no longer on its way.
  const settled = sent.catch((reason: unknown): KeyboardEntryResult => ({ ok: false, error: String(reason) }));
  return settled.then((result) => {
    claim.inFlight -= 1;
    const latest = claim.latest === id;
    if (active && !result.ok && latest) {
      claim.wants = false;
      refused?.(result.error);
      payOwedResume(send);
    }
    if (finished(claim)) claims.delete(owner);
    claimsChanged();
  });
}
function openClaim(owner: object) {
  claimOf(owner).closing = false;
}
function closeClaim(owner: object, send: Send) {
  const claim = claims.get(owner);
  if (!claim) return;
  claim.closing = true;
  if (claim.wants) void request(owner, false, send);
  else if (finished(claim)) claims.delete(owner);
  claimsChanged();
}
/** Switches are paused for typing with no field holding the pause: one left behind, such as after a failed resume. */
export function useTypingPauseLeftOver(paused: boolean) {
  const held = useSyncExternalStore(subscribeToClaims, anyHolds);
  return paused && !held;
}

/**
 * Where a pause for typing stands for the open field.
 * - `unneeded`: nothing is open, or no saved switch uses a key that types;
 *   `switchesSaved` says whether there are any switches at all.
 * - `on`: switches pause while the field has focus; `paused` says whether
 *   they are paused now, `releaseToResume` that a switch has been held long
 *   enough for its release to bring them back, and `windowInactive` that
 *   they wait for Switchify PC to be the active window.
 * - `off`: switches stay on: the person chose to keep them (`kept`), the
 *   window lost focus and has not had it back (`kept` too), or a gamepad
 *   switch is saved (`gamepad`): gamepad switches stop with the others and
 *   cannot be held to resume, so pausing waits to be asked for.
 * - `refused`: a pause was refused, so switches are still on.
 */
export type TypingPauseStatus =
  | { kind: "unneeded"; switchesSaved: boolean }
  | { kind: "on"; paused: boolean; releaseToResume: boolean; windowInactive: boolean }
  | { kind: "off"; why: "kept" | "gamepad" }
  | { kind: "refused"; reason: string };

export type TypingPause = {
  status: TypingPauseStatus;
  /** How long a switch is held, while paused, to use switches again. */
  resumeHoldMs: number;
  /** Pause switches while the field has focus, after they were kept on or refused. */
  pause: () => void;
  /** Keep switches on for this field, and end any pause now. */
  keepSwitches: () => void;
  /** Put focus back in the text field that last had it, such as after choosing to pause again. */
  refocus: () => void;
  /** End this field's pause, and one left behind, before something that needs switch control, such as learning a key. */
  release: () => void;
  /** End a pause no field holds: one left behind. */
  resumeLeftOver: () => void;
  /** A pause or resume request is on its way. */
  changing: boolean;
  /** A text field in the open `field` has had focus since it opened, so a form nobody has typed in can leave its controls out. */
  engaged: boolean;
  /** Switches are paused but no field holds the pause: one left behind, to offer a way out of. */
  leftOver: boolean;
};

type State = {
  /** The field that had focus, as the field was then named. */
  focusedField: string | null;
  /** The field that has had focus since it opened. */
  engagedFor: string | null;
  /** Counts releases from event handlers; see the effect below. */
  epoch: number;
  keptFor: string | null;
  /** Asked to pause though a gamepad switch is saved. */
  askedFor: string | null;
  refusal: { field: string; reason: string } | null;
  /** The backend ended this field's pause while the window was out of focus. */
  awaitingFocus: boolean;
  /** A held switch has been down long enough for its release to resume. */
  armed: boolean;
  lastField: string | null;
  lastReady: boolean;
};
type PauseEvent =
  | { type: "field"; field: string | null }
  | { type: "ready"; ready: boolean }
  | { type: "focused"; field: string | null; windowFocused: boolean }
  | { type: "windowFocus" }
  | { type: "refused"; field: string; reason: string }
  | { type: "released"; epoch: number }
  | { type: "keep"; field: string }
  | { type: "pause"; field: string }
  | { type: "endedOutOfFocus" }
  | { type: "armed"; armed: boolean };

function reduce(state: State, event: PauseEvent): State {
  switch (event.type) {
    case "field":
      // Closing the field, or opening another, forgets the choices and any
      // refusal. Opening one is done in this window, so it has focus.
      return { ...state, lastField: event.field, focusedField: null, engagedFor: null, keptFor: null, askedFor: null, refusal: null, armed: false, awaitingFocus: event.field === null ? state.awaitingFocus : false };
    case "ready":
      // A refusal is tried again each time the field becomes ready, such as
      // once a key has been learned: learning is one reason it is refused.
      return { ...state, lastReady: event.ready, refusal: event.ready ? null : state.refusal };
    case "focused": {
      // Focus moving into the field shows the window has focus again.
      const awaitingFocus = event.field !== null && event.windowFocused ? false : state.awaitingFocus;
      const engagedFor = event.field ?? state.engagedFor;
      if (state.focusedField === event.field && state.awaitingFocus === awaitingFocus && state.engagedFor === engagedFor) return state;
      return { ...state, focusedField: event.field, awaitingFocus, engagedFor };
    }
    case "windowFocus":
      if (state.refusal === null && !state.awaitingFocus) return state;
      return { ...state, refusal: null, awaitingFocus: false };
    case "refused":
      return { ...state, refusal: { field: event.field, reason: event.reason } };
    case "released":
      return { ...state, epoch: event.epoch };
    case "keep":
      return state.keptFor === event.field ? state : { ...state, keptFor: event.field };
    case "pause":
      return { ...state, keptFor: null, refusal: null, awaitingFocus: false, askedFor: event.field };
    case "endedOutOfFocus":
      return state.awaitingFocus ? state : { ...state, awaitingFocus: true };
    case "armed":
      return state.armed === event.armed ? state : { ...state, armed: event.armed };
    default: {
      const unhandled: never = event;
      return unhandled;
    }
  }
}

/**
 * Whether the window has focus, and a callback for each time it regains it:
 * a window focus event, or the page becoming visible with focus (a hidden
 * window shown again may not report focus itself).
 */
export function useWindowFocus(onFocus: () => void) {
  const [focused, setFocused] = useState(() => document.hasFocus());
  const latest = useRef(onFocus);
  latest.current = onFocus;
  useEffect(() => {
    const focus = () => {
      setFocused(true);
      latest.current();
    };
    const blur = () => setFocused(false);
    const visibility = () => {
      if (document.visibilityState === "visible" && document.hasFocus()) focus();
      else if (document.visibilityState === "hidden") blur();
    };
    window.addEventListener("focus", focus);
    window.addEventListener("blur", blur);
    document.addEventListener("visibilitychange", visibility);
    return () => {
      window.removeEventListener("focus", focus);
      window.removeEventListener("blur", blur);
      document.removeEventListener("visibilitychange", visibility);
    };
  }, []);
  return focused;
}

type TextField = HTMLInputElement | HTMLTextAreaElement;
// Inputs that take typing. Key recorders are read-only text inputs; see
// `pausesFor`.
const typedInputTypes = new Set(["text", "search", "email", "number", "tel", "url", "password"]);
function isTextField(element: EventTarget | null): element is TextField {
  return element instanceof HTMLTextAreaElement || (element instanceof HTMLInputElement && typedInputTypes.has(element.type));
}
/** `element` when it is a text field that is, or sits inside, `area`. */
function textFieldIn(area: HTMLElement | null, element: EventTarget | null): TextField | null {
  return area !== null && element instanceof Node && area.contains(element) && isTextField(element) ? element : null;
}
/**
 * Whether focus in `field` pauses switches. A key recorder (a read-only
 * field) only does when it was reached from the keyboard: pausing is what
 * lets it record a key a switch also uses, but a switch user who reached it
 * by scanning would otherwise have their next switch press recorded.
 */
function pausesFor(field: TextField) {
  return !field.readOnly || focusCameFromKeyboard();
}
/** The first field in `area` that takes typing, or `area` itself when it is one. */
function firstWritableField(area: HTMLElement | null): TextField | null {
  if (isTextField(area)) return area;
  const fields = area ? Array.from(area.querySelectorAll("input, textarea")) : [];
  return fields.find((field): field is TextField => isTextField(field) && !field.readOnly && !field.disabled) ?? null;
}
/** The text field typed in: the one in `area` that has focus, or `area` itself when it is one. */
function typedField(area: HTMLElement | null): TextField | null {
  return textFieldIn(area, document.activeElement) ?? (isTextField(area) ? area : null);
}

/**
 * Reports which field has focus as `onFocused(field)`, or null when focus is
 * elsewhere. Focus in any text field in `fieldRef` counts, so moving between
 * the fields of one form keeps the pause. Returns the text field that last
 * had focus. Native listeners, since focus that a closing dialog hands back
 * arrives during React's commit, where component focus handlers miss it.
 */
function useFieldFocus(fieldRef: RefObject<HTMLElement | null>, field: string | null, onFocused: (field: string | null) => void) {
  const lastFocused = useRef<TextField | null>(null);
  const latest = useRef({ field, onFocused });
  latest.current.field = field;
  latest.current.onFocused = onFocused;
  useEffect(() => {
    const moved = (event: FocusEvent) => {
      const into = textFieldIn(fieldRef.current, event.type === "focusin" ? event.target : event.relatedTarget);
      if (into) lastFocused.current = into;
      latest.current.onFocused(into && pausesFor(into) ? latest.current.field : null);
    };
    document.addEventListener("focusin", moved);
    document.addEventListener("focusout", moved);
    return () => {
      document.removeEventListener("focusin", moved);
      document.removeEventListener("focusout", moved);
    };
  }, [fieldRef]);
  return lastFocused;
}

type FieldSnapshot = { field: TextField; value: string; start: number | null; end: number | null };

// Only ever the field typed in, never whatever else has focus. Never a
// read-only field, such as a key recorder: its value is set by its own
// code, and writing to it would disagree with what it recorded.
function snapshotOf(field: TextField | null): FieldSnapshot | null {
  if (!field || field.readOnly) return null;
  return { field, value: field.value, start: field.selectionStart, end: field.selectionEnd };
}

// Puts back what switch keys typed. Set through the element's own value
// setter and an input event, so a React-controlled field sees the change.
function restoreField({ field, value, start, end }: FieldSnapshot) {
  if (!field.isConnected || field.value === value) return;
  Object.getOwnPropertyDescriptor(Object.getPrototypeOf(field), "value")?.set?.call(field, value);
  field.dispatchEvent(new Event("input", { bubbles: true }));
  if (start !== null && end !== null) field.setSelectionRange(start, end);
}

// A key pressed with one of these is a shortcut, not a switch. Shift is not:
// it types capitals.
const shortcutModifiers = modifierKeys.filter((key) => key !== "Shift");
function isShortcut(event: KeyboardEvent) {
  const pressed = canonicalKey(event.key);
  return event.ctrlKey || event.altKey || event.metaKey || (pressed !== null && shortcutModifiers.includes(pressed));
}

/** How long an automatic pause waits for typing with other keys before it gives switches back. */
export const idleResumeMs = 20000;

type Hold = { key: string; timer: ReturnType<typeof setTimeout>; armed: boolean; undo: FieldSnapshot | null };

/**
 * The ways out of a pause that need nothing but a switch, while this field
 * holds the pause (`on`). The listeners are only there while it is on.
 *
 * Hold: while paused, a switch on a keyboard key reaches the window as an
 * ordinary key. Held for `holdMs`, it arms (`onArmed(true)`, so the editor
 * can say to release it), and its release brings switches back
 * (`onResume`). Resuming on the release means the switch is up by the time
 * capture starts again. Presses act as keys do until the hold arms: they
 * type, repeat, or Tab leaves the field, which ends the pause anyway. Some
 * interfaces send fresh presses rather than repeats while a switch is held;
 * presses of the same key with no release between are one hold. Once armed,
 * repeats are swallowed, and so is the release. A key pressed with Ctrl, Alt
 * or Command is a shortcut and cancels a hold: macOS sends no release for a
 * key pressed with Command, so Command+V on a V switch would otherwise arm.
 * Blur and the page hiding cancel a hold too.
 *
 * Idle: an `automatic` pause that sees no typing with other keys within
 * `idleResumeMs` gives switches back too, for an interface that cannot hold
 * a key down. Typing a key known not to be a switch, or a paste, shows a
 * keyboard typist and cancels it; a key that cannot be identified does not.
 *
 * Either way, what switch keys typed is put back: the field as it was when
 * the pause began if nothing but switch keys changed it since (so taps that
 * replaced a selected suggestion are undone), or as it was when the hold
 * began. Any other edit, such as a paste, counts as typing and is kept.
 * Someone typing with a keyboard who holds a key that is also a switch past
 * the hold time gets the same: their switches come back on release, and that
 * key's typing is undone.
 */
function useSwitchOnlyExits({ on, automatic, fieldRef, keys, holdMs, platform, onArmed, onResume }: {
  on: boolean;
  automatic: boolean;
  fieldRef: RefObject<HTMLElement | null>;
  keys: ReadonlySet<string>;
  holdMs: number;
  platform: DemoPlatform | undefined;
  onArmed: (armed: boolean) => void;
  onResume: () => void;
}) {
  const latest = useRef({ keys, holdMs, platform, onArmed, onResume });
  latest.current.keys = keys;
  latest.current.holdMs = holdMs;
  latest.current.platform = platform;
  latest.current.onArmed = onArmed;
  latest.current.onResume = onResume;
  useEffect(() => {
    if (!on) return;
    // What the field held when the pause began, while only switch keys have
    // changed it since.
    let pauseStart = snapshotOf(typedField(fieldRef.current));
    // Someone typed with something other than a switch key, so nothing is
    // put back. Kept apart from `pauseStart` being null, which is also what
    // a pause that began in a key recorder starts with.
    let typedWithOtherKeys = false;
    let hold: Hold | null = null;
    // A switch key is down, so the next edit is its typing.
    let switchKeyDown = false;
    let idle: ReturnType<typeof setTimeout> | undefined;
    const resume = (undo: FieldSnapshot | null) => {
      clearTimeout(idle);
      latest.current.onResume();
      switchKeyDown = true;
      if (undo) restoreField(undo);
      switchKeyDown = false;
    };
    if (automatic) idle = setTimeout(() => resume(pauseStart), idleResumeMs);
    // Someone typed with something other than a switch key.
    const typedOtherwise = () => {
      typedWithOtherKeys = true;
      pauseStart = null;
      clearTimeout(idle);
    };
    const cancel = () => {
      if (!hold) return;
      clearTimeout(hold.timer);
      if (hold.armed) latest.current.onArmed(false);
      hold = null;
    };
    // Moving to another field of the same form starts afresh there, so a
    // restore never touches a field left behind.
    const moved = (event: FocusEvent) => {
      const into = textFieldIn(fieldRef.current, event.target);
      if (into && !typedWithOtherKeys && pauseStart?.field !== into) pauseStart = snapshotOf(into);
    };
    const edited = () => {
      if (switchKeyDown) switchKeyDown = false;
      else typedOtherwise();
    };
    const down = (event: KeyboardEvent) => {
      if (isShortcut(event)) {
        cancel();
        typedOtherwise();
        return;
      }
      const key = switchKeyFromEvent(event, latest.current.platform);
      // A key that cannot be told apart from a switch never counts as typing
      // with other keys: it could be the only switch someone has.
      switchKeyDown = key === null || latest.current.keys.has(key);
      if (key === null) return;
      if (!latest.current.keys.has(key)) {
        typedOtherwise();
        return;
      }
      if (hold?.key === key) {
        // Still held: a repeat, or a fresh press from an interface that
        // sends them while a switch is held. Once armed, they would keep
        // typing.
        if (hold.armed) event.preventDefault();
        return;
      }
      if (hold) return;
      const started: Hold = {
        key,
        armed: false,
        // Taken before the key's own typing lands.
        undo: pauseStart ?? snapshotOf(typedField(fieldRef.current)),
        timer: setTimeout(() => {
          started.armed = true;
          latest.current.onArmed(true);
        }, latest.current.holdMs),
      };
      hold = started;
    };
    const up = (event: KeyboardEvent) => {
      switchKeyDown = false;
      if (!hold || switchKeyFromEvent(event, latest.current.platform) !== hold.key) return;
      const { armed, undo } = hold;
      cancel();
      if (!armed) return;
      event.preventDefault();
      resume(undo);
    };
    window.addEventListener("keydown", down, true);
    window.addEventListener("keyup", up, true);
    window.addEventListener("input", edited, true);
    document.addEventListener("focusin", moved);
    window.addEventListener("blur", cancel);
    document.addEventListener("visibilitychange", cancel);
    return () => {
      cancel();
      clearTimeout(idle);
      window.removeEventListener("keydown", down, true);
      window.removeEventListener("keyup", up, true);
      window.removeEventListener("input", edited, true);
      document.removeEventListener("focusin", moved);
      window.removeEventListener("blur", cancel);
      document.removeEventListener("visibilitychange", cancel);
    };
  }, [on, automatic, fieldRef]);
}

type TypingFieldOptions = {
  /** What is open for typing, such as the switch being edited, or null. Choices last until it changes. */
  field: string | null;
  /** The text field typed in, or a form around several: focus in any text field inside it counts. */
  fieldRef: RefObject<HTMLElement | null>;
  /** The field can take typing now (the default); false while, for example, a key is being learned. */
  ready?: boolean;
  /** The field is in front, not covered by another view such as the setup guide. Only the active one pauses, watches holds and offers to end a pause left behind. */
  active?: boolean;
  /** A switch key the field has learned but not saved yet. The person just pressed it as their switch, so holding it resumes like a saved one, and pressing it is not typing with other keys. */
  fieldKey?: string | null;
};
/** What pausing needs from switch control. */
export type TypingController = Pick<SwitchController, "settings" | "state" | "setKeyboardEntry">;

/**
 * Pauses switches while the person types in a field in this window, so a
 * switch on Space or a letter types instead of running its action. Pausing
 * is automatic while `fieldRef` has focus in the open `field`, when it is
 * `ready` and the window has focus. It ends when focus leaves the field, the
 * field closes, the window loses focus, or the component unmounts, and
 * returns when focus comes back to the field.
 *
 * Someone who types with their switches can keep them on with
 * `keepSwitches`, or by holding a switch and releasing it, which works with
 * nothing but a switch. When a gamepad switch is saved, nothing pauses
 * unless asked: gamepad switches would stop too and cannot be held.
 *
 * This only ever ends a pause it holds (or one left behind, when asked), and
 * never touches Pause listening, so a manual pause stays paused.
 */
export function usePauseSwitchesForTyping({ controller, field, fieldRef, ready = true, active = true, fieldKey = null, platform }: TypingFieldOptions & {
  controller: TypingController;
  platform?: DemoPlatform;
}): TypingPause {
  const bindings = useMemo(() => controller.settings.bindings.filter(hasLocalInput), [controller.settings.bindings]);
  const needed = field !== null && bindings.some((binding) => switchKeyTypes(binding.key));
  const gamepad = bindings.some((binding) => isGamepadButton(binding.key));
  const [state, dispatch] = useReducer(reduce, { focusedField: null, engagedFor: null, epoch: 0, keptFor: null, askedFor: null, refusal: null, awaitingFocus: false, armed: false, lastField: field, lastReady: ready });
  if (field !== state.lastField) dispatch({ type: "field", field });
  if (ready !== state.lastReady) dispatch({ type: "ready", ready });
  const focused = useWindowFocus(() => dispatch({ type: "windowFocus" }));
  useFocusSource();
  const lastFocused = useFieldFocus(fieldRef, field, (focusedField) => dispatch({ type: "focused", field: focusedField, windowFocused: document.hasFocus() }));
  const typing = field !== null && state.focusedField === field;
  const paused = !!controller.state?.keyboardEntry;
  const kept = field !== null && state.keptFor === field;
  const asked = !gamepad || (field !== null && state.askedFor === field);
  const refused = field !== null && state.refusal?.field === field ? state.refusal.reason : null;
  const want = active && needed && typing && ready && focused && asked && !state.awaitingFocus && !kept && refused === null;

  const [owner] = useState(() => ({}));
  const holdsPause = useSyncExternalStore(subscribeToClaims, () => holds(claims.get(owner)));
  const inFlight = useSyncExternalStore(subscribeToClaims, () => claims.get(owner)?.inFlight ?? 0);
  const leftOverHere = useTypingPauseLeftOver(paused);
  const setEntry = useRef(controller.setKeyboardEntry);
  setEntry.current = controller.setKeyboardEntry;
  const send: Send = (on) => setEntry.current(on);
  useEffect(() => {
    openClaim(owner);
    return () => closeClaim(owner, (on) => setEntry.current(on));
  }, [owner]);

  const epoch = useRef(0);
  const release = () => {
    // A release from an event handler can land after a render commits but
    // before its effect runs. That effect's `want` predates the release, so
    // the effect checks the epoch and leaves the decision to the render the
    // release causes.
    epoch.current += 1;
    dispatch({ type: "released", epoch: epoch.current });
    if (claims.get(owner)?.wants) void request(owner, false, send);
    else if (leftOverHere) void send(false);
  };
  const keepSwitches = () => {
    if (field !== null) dispatch({ type: "keep", field });
    release();
  };

  useEffect(() => {
    const claim = claims.get(owner);
    if (!claim || state.epoch !== epoch.current) return;
    if (paused && claim.wants) claim.confirmed = true;
    // This field's pause ended without it asking: none of its requests are on
    // their way, so it is not its own resume landing. Out of focus, the
    // backend ended it for that, and pausing again waits for focus; the
    // claim is kept, so a resume is sent, which also corrects a stale view.
    // In focus it was something else, such as a stale reply or the runtime
    // starting again: pause again now.
    if (!paused && claim.wants && claim.confirmed && claim.inFlight === 0) {
      claim.confirmed = false;
      if (!document.hasFocus()) {
        dispatch({ type: "endedOutOfFocus" });
        return;
      }
      claim.wants = false;
    }
    if (want && !claim.wants && field !== null) {
      void request(owner, true, send, { refused: (reason) => dispatch({ type: "refused", field, reason }) });
    } else if (!want && claim.wants) {
      void request(owner, false, send, { afterEffects: true });
    }
  }, [owner, want, paused, state.epoch, field, holdsPause]);

  const resumeHoldMs = controller.state?.resumeHoldMs ?? 0;
  const switchKeys = useMemo(() => new Set([...bindings.map((binding) => binding.key), ...(fieldKey ? [fieldKey] : [])]), [bindings, fieldKey]);
  useSwitchOnlyExits({
    on: active && paused && holdsPause,
    // A pause asked for (with a gamepad switch saved) waits to be ended.
    automatic: !gamepad,
    fieldRef,
    keys: switchKeys,
    holdMs: resumeHoldMs,
    platform,
    onArmed: (armed) => dispatch({ type: "armed", armed }),
    onResume: keepSwitches,
  });

  const pausedHere = paused && (typing || holdsPause);
  const status: TypingPauseStatus = !needed
    ? { kind: "unneeded", switchesSaved: bindings.length > 0 }
    : refused !== null
      ? { kind: "refused", reason: refused }
      : pausedHere
        ? { kind: "on", paused: true, releaseToResume: state.armed, windowInactive: false }
        : kept || state.awaitingFocus
          ? { kind: "off", why: "kept" }
          : !asked
            ? { kind: "off", why: "gamepad" }
            : { kind: "on", paused: false, releaseToResume: false, windowInactive: !focused };
  return {
    status,
    resumeHoldMs,
    pause: () => {
      if (field !== null) dispatch({ type: "pause", field });
    },
    keepSwitches,
    refocus: () => {
      // The field typed in last, unless it has gone or focusing it would not
      // pause (a key recorder, when the choice was made with a pointer).
      const last = lastFocused.current;
      (last && last.isConnected && fieldRef.current?.contains(last) && pausesFor(last) ? last : firstWritableField(fieldRef.current))?.focus();
    },
    release,
    resumeLeftOver: () => {
      void send(false);
    },
    changing: inFlight > 0,
    engaged: field !== null && state.engagedFor === field,
    leftOver: active && !typing && leftOverHere,
  };
}

// Outside the app, such as a screen tested on its own, no switch is saved,
// so nothing pauses.
const noSwitchControl: TypingController = {
  settings: defaultSwitchSettings,
  state: null,
  setKeyboardEntry: () => Promise.resolve(switchControlUnavailable),
};
const TypingPauseContext = createContext<{ controller: TypingController; platform?: DemoPlatform }>({ controller: noSwitchControl });
/** Gives the text fields below it the app's switch control, so they can pause switches while someone types. */
export const TypingPauseProvider = TypingPauseContext.Provider;

/** `usePauseSwitchesForTyping` with the switch control from `TypingPauseProvider`. */
export function useTypingPauseField(options: TypingFieldOptions): TypingPause {
  const { controller, platform } = useContext(TypingPauseContext);
  return usePauseSwitchesForTyping({ ...options, controller, platform });
}
