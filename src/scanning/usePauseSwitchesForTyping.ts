import { useEffect, useMemo, useReducer, useRef, useState, useSyncExternalStore, type RefObject } from "react";
import type { DemoPlatform } from "../help/demonstrations";
import { isGamepadButton, switchKeyFromEvent, switchKeyTypes } from "../help/keyAvailability";
import { canonicalKey, modifierKeys } from "../panels/actions";
import type { KeyboardEntryResult, SwitchController } from "./useSwitches";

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
    claim = { wants: false, inFlight: 0, latest: 0, confirmed: false, closing: false };
    claims.set(owner, claim);
  }
  return claim;
}
const holds = (claim: Claim | undefined) => !!claim && (claim.wants || claim.inFlight > 0);
function anyHolds() {
  for (const claim of claims.values()) if (holds(claim)) return true;
  return false;
}
type Send = (active: boolean) => Promise<KeyboardEntryResult>;
/**
 * Asks for a pause or a resume as `owner`. `refused` hears a refusal of its
 * latest request before anyone sees the claim change, so no render asks again
 * in between.
 */
function request(owner: object, active: boolean, send: Send, refused?: (reason: string) => void) {
  const claim = claimOf(owner);
  const id = ++requests;
  claim.wants = active;
  claim.latest = id;
  claim.inFlight += 1;
  if (!active) claim.confirmed = false;
  claimsChanged();
  // A send that fails outright is a refusal, and is no longer on its way.
  const settled = send(active).catch((reason: unknown): KeyboardEntryResult => ({ ok: false, error: String(reason) }));
  return settled.then((result) => {
    claim.inFlight -= 1;
    const latest = claim.latest === id;
    if (active && !result.ok && latest) {
      claim.wants = false;
      refused?.(result.error);
    }
    if (claim.closing && !holds(claim)) claims.delete(owner);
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
  else if (!holds(claim)) claims.delete(owner);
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
  /** End this field's pause, and one left behind, before something that needs switch control, such as learning a key. */
  release: () => void;
  /** End a pause no field holds: one left behind. */
  resumeLeftOver: () => void;
  /** A pause or resume request is on its way. */
  changing: boolean;
  /** Switches are paused but no field holds the pause: one left behind, to offer a way out of. */
  leftOver: boolean;
};

type State = {
  /** The field that had focus, as the field was then named. */
  focusedField: string | null;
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
      return { ...state, lastField: event.field, focusedField: null, keptFor: null, askedFor: null, refusal: null, armed: false, awaitingFocus: event.field === null ? state.awaitingFocus : false };
    case "ready":
      // A refusal is tried again each time the field becomes ready, such as
      // once a key has been learned: learning is one reason it is refused.
      return { ...state, lastReady: event.ready, refusal: event.ready ? null : state.refusal };
    case "focused": {
      // Focus moving into the field shows the window has focus again.
      const awaitingFocus = event.field !== null && event.windowFocused ? false : state.awaitingFocus;
      if (state.focusedField === event.field && state.awaitingFocus === awaitingFocus) return state;
      return { ...state, focusedField: event.field, awaitingFocus };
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
function useWindowFocus(onFocus: () => void) {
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

/**
 * Reports which field has focus as `onFocused(field)`, or null when focus is
 * elsewhere. Native listeners, since focus that a closing dialog hands back
 * arrives during React's commit, where component focus handlers miss it.
 */
function useFieldFocus(fieldRef: RefObject<HTMLElement | null>, field: string | null, onFocused: (field: string | null) => void) {
  const latest = useRef({ field, onFocused });
  latest.current.field = field;
  latest.current.onFocused = onFocused;
  useEffect(() => {
    const moved = (event: FocusEvent) => {
      const into = event.type === "focusin" ? event.target : event.relatedTarget;
      latest.current.onFocused(into !== null && into === fieldRef.current ? latest.current.field : null);
    };
    document.addEventListener("focusin", moved);
    document.addEventListener("focusout", moved);
    return () => {
      document.removeEventListener("focusin", moved);
      document.removeEventListener("focusout", moved);
    };
  }, [fieldRef]);
}

type TextField = HTMLInputElement | HTMLTextAreaElement;
type FieldSnapshot = { field: TextField; value: string; start: number | null; end: number | null };

// Only ever the field typed in, never whatever else has focus.
function snapshotOf(field: HTMLElement | null): FieldSnapshot | null {
  if (!(field instanceof HTMLInputElement || field instanceof HTMLTextAreaElement)) return null;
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
    let pauseStart = snapshotOf(fieldRef.current);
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
      pauseStart = null;
      clearTimeout(idle);
    };
    const cancel = () => {
      if (!hold) return;
      clearTimeout(hold.timer);
      if (hold.armed) latest.current.onArmed(false);
      hold = null;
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
        undo: pauseStart ?? snapshotOf(fieldRef.current),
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
    window.addEventListener("blur", cancel);
    document.addEventListener("visibilitychange", cancel);
    return () => {
      cancel();
      clearTimeout(idle);
      window.removeEventListener("keydown", down, true);
      window.removeEventListener("keyup", up, true);
      window.removeEventListener("input", edited, true);
      window.removeEventListener("blur", cancel);
      document.removeEventListener("visibilitychange", cancel);
    };
  }, [on, automatic, fieldRef]);
}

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
export function usePauseSwitchesForTyping({ controller, field, fieldRef, ready, active = true, fieldKey = null, platform }: {
  controller: SwitchController;
  /** What is open for typing, such as the switch being edited, or null. Choices last until it changes. */
  field: string | null;
  /** The text field typed in. */
  fieldRef: RefObject<HTMLElement | null>;
  /** The field can take typing now; false while, for example, a key is being learned. */
  ready: boolean;
  /** The field is in front, not covered by another view such as the setup guide. Only the active one pauses, watches holds and offers to end a pause left behind. */
  active?: boolean;
  /** A switch key the field has learned but not saved yet. The person just pressed it as their switch, so holding it resumes like a saved one, and pressing it is not typing with other keys. */
  fieldKey?: string | null;
  platform?: DemoPlatform;
}): TypingPause {
  const bindings = controller.settings.bindings;
  const needed = field !== null && bindings.some((binding) => switchKeyTypes(binding.key));
  const gamepad = bindings.some((binding) => isGamepadButton(binding.key));
  const [state, dispatch] = useReducer(reduce, { focusedField: null, epoch: 0, keptFor: null, askedFor: null, refusal: null, awaitingFocus: false, armed: false, lastField: field, lastReady: ready });
  if (field !== state.lastField) dispatch({ type: "field", field });
  if (ready !== state.lastReady) dispatch({ type: "ready", ready });
  const focused = useWindowFocus(() => dispatch({ type: "windowFocus" }));
  useFieldFocus(fieldRef, field, (focusedField) => dispatch({ type: "focused", field: focusedField, windowFocused: document.hasFocus() }));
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
      void request(owner, true, send, (reason) => dispatch({ type: "refused", field, reason }));
    } else if (!want && claim.wants) {
      void request(owner, false, send);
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
    release,
    resumeLeftOver: () => {
      void send(false);
    },
    changing: inFlight > 0,
    leftOver: active && !typing && leftOverHere,
  };
}
