import { useEffect, useMemo, useReducer, useRef, useState, useSyncExternalStore, type RefObject } from "react";
import type { DemoPlatform } from "../help/demonstrations";
import { isGamepadButton, switchKeyFromEvent, switchKeyTypes } from "../help/keyAvailability";
import type { SwitchController } from "./useSwitches";

/** The action that ends a pause for typing left behind. */
export const resumeSwitchesLabel = "Resume switches";

// The hook instances that own a pause or have a request on its way, across
// the app. A pause one of them owns is not left behind for another, such as
// Switches showing behind the setup guide, or Home.
const owners = new Set<object>();
const ownerListeners = new Set<() => void>();
function setOwning(owner: object, owning: boolean) {
  if (owners.has(owner) === owning) return;
  if (owning) owners.add(owner);
  else owners.delete(owner);
  for (const listener of ownerListeners) listener();
}
function subscribeToOwners(listener: () => void) {
  ownerListeners.add(listener);
  return () => {
    ownerListeners.delete(listener);
  };
}
/** Switches are paused for typing with no field owning the pause: one left behind, such as after a failed resume. */
export function useTypingPauseLeftOver(paused: boolean) {
  const owned = useSyncExternalStore(subscribeToOwners, () => owners.size > 0);
  return paused && !owned;
}

/**
 * Where a pause for typing stands for the open field.
 * - `unneeded`: nothing is open, or no saved switch uses a key that types.
 * - `on`: switches pause while the field has focus; `paused` says whether
 *   they are paused now.
 * - `off`: switches stay on: the person chose to keep them (`kept`), the
 *   window lost focus and has not had it back (`kept` too), or a gamepad
 *   switch is saved (`gamepad`): gamepad switches stop with the others and
 *   cannot be held to resume, so pausing waits to be asked for.
 * - `refused`: a pause was refused, so switches are still on.
 */
export type TypingPauseStatus =
  | { kind: "unneeded" }
  | { kind: "on"; paused: boolean }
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
  /** End this field's pause now, before something that needs switch control, such as learning a key. */
  release: () => void;
  /** End a pause no field owns: one left behind. */
  resumeLeftOver: () => void;
  /** A pause or resume request is on its way. */
  changing: boolean;
  /** Switches are paused but not by this field, with nothing on its way: a pause left behind, to offer a way out of. */
  leftOver: boolean;
};

type State = {
  /** The field that had focus, as the field was then named. */
  focusedField: string | null;
  /** A pause request is on its way. */
  pausing: boolean;
  /** Resume requests on their way. */
  resuming: number;
  /** This hook started the pause that is on, or on its way. */
  owned: boolean;
  /** Counts releases from event handlers; see the effect below. */
  epoch: number;
  keptFor: string | null;
  /** Asked to pause though a gamepad switch is saved. */
  askedFor: string | null;
  refusal: { field: string; reason: string } | null;
  /** The backend ended a pause this hook owned, which it does only when the window loses focus. */
  awaitingFocus: boolean;
  lastField: string | null;
  lastReady: boolean;
};
type PauseEvent =
  | { type: "field"; field: string | null }
  | { type: "ready"; ready: boolean }
  | { type: "focused"; field: string | null; windowFocused: boolean }
  | { type: "windowFocus" }
  | { type: "pausing" }
  | { type: "paused"; refusal: { field: string; reason: string } | null }
  | { type: "resuming" }
  | { type: "resumed" }
  | { type: "released"; epoch: number }
  | { type: "keep"; field: string }
  | { type: "pause"; field: string }
  | { type: "endedByBackend" };

function reduce(state: State, event: PauseEvent): State {
  switch (event.type) {
    case "field":
      // Closing the field, or opening another, forgets the choices and any
      // refusal. Opening one is done in this window, so it has focus.
      return { ...state, lastField: event.field, focusedField: null, keptFor: null, askedFor: null, refusal: null, awaitingFocus: event.field === null ? state.awaitingFocus : false };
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
    case "pausing":
      return { ...state, pausing: true, owned: true };
    case "paused":
      return event.refusal ? { ...state, pausing: false, owned: false, refusal: event.refusal } : { ...state, pausing: false };
    case "resuming":
      return { ...state, owned: false, resuming: state.resuming + 1 };
    case "resumed":
      return { ...state, resuming: state.resuming - 1 };
    case "released":
      return { ...state, owned: false, epoch: event.epoch };
    case "keep":
      return state.keptFor === event.field ? state : { ...state, keptFor: event.field };
    case "pause":
      return { ...state, keptFor: null, refusal: null, awaitingFocus: false, askedFor: event.field };
    case "endedByBackend":
      return state.awaitingFocus ? state : { ...state, awaitingFocus: true };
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

function snapshotFocusedField(): FieldSnapshot | null {
  const field = document.activeElement;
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

type Hold = { key: string; timer: ReturnType<typeof setTimeout> };
// Keys that make the next key a shortcut.
const shortcutModifiers = ["Control", "Alt", "Meta", "OS"];

/**
 * While switches are paused, a switch on a keyboard key reaches this window
 * as an ordinary key. Holding one for `holdMs` calls `onResume`: that is how
 * someone with only switches gets them back.
 *
 * Presses act as keys do: they type, or Tab leaves the field, which ends the
 * pause anyway. A press with Ctrl, Alt or Command is a shortcut, not a
 * switch, and cancels any hold: macOS sends no release for a key pressed
 * with Command, so Command+V on a V switch would otherwise become a hold.
 *
 * When a hold resumes, what switch keys typed is put back, once: the field
 * as it was when the pause began if nothing but switch keys were pressed
 * since (so taps that replaced a selected suggestion are undone too), or as
 * it was when the hold began. Nothing is restored after that, so text typed
 * later, such as with the scanning keyboard, is never wiped. The held key's
 * auto-repeat and release are swallowed until it is released, so it cannot
 * type more or press a focused button.
 */
function useHoldToResume(paused: boolean, keys: ReadonlySet<string>, holdMs: number, platform: DemoPlatform | undefined, onResume: () => void) {
  const latest = useRef({ paused, keys, holdMs, platform, onResume });
  latest.current.paused = paused;
  latest.current.keys = keys;
  latest.current.holdMs = holdMs;
  latest.current.platform = platform;
  latest.current.onResume = onResume;
  // What the field held when the pause began, while only switch keys have
  // been pressed since.
  const pauseStart = useRef<FieldSnapshot | null>(null);
  useEffect(() => {
    pauseStart.current = paused ? snapshotFocusedField() : null;
  }, [paused]);
  useEffect(() => {
    let hold: Hold | null = null;
    // The key whose hold resumed switches, until it is released.
    let swallowing: string | null = null;
    // A switch key is down, so the next edit is its typing.
    let switchKeyDown = false;
    // Any other edit (a paste from the menu, a drop, an input method) is
    // someone typing: keep it.
    const edited = () => {
      if (switchKeyDown) switchKeyDown = false;
      else pauseStart.current = null;
    };
    const end = () => {
      if (hold) clearTimeout(hold.timer);
      hold = null;
    };
    const stop = () => {
      end();
      swallowing = null;
    };
    const down = (event: KeyboardEvent) => {
      if (event.ctrlKey || event.altKey || event.metaKey || shortcutModifiers.includes(event.key)) {
        stop();
        pauseStart.current = null;
        return;
      }
      const key = switchKeyFromEvent(event, latest.current.platform);
      if (key === swallowing || key === hold?.key) {
        if (event.repeat) {
          event.preventDefault();
          return;
        }
        // A fresh press: its release never reached this window.
        stop();
      }
      if (!latest.current.keys.has(key)) {
        // Someone is typing with other keys: keep what they typed.
        pauseStart.current = null;
        return;
      }
      switchKeyDown = true;
      if (hold || event.repeat || !latest.current.paused) return;
      // Taken before the key's own typing lands.
      const undo = pauseStart.current ?? snapshotFocusedField();
      hold = {
        key,
        timer: setTimeout(() => {
          hold = null;
          // The pause may have ended another way during the hold.
          if (!latest.current.paused) return;
          swallowing = key;
          latest.current.onResume();
          switchKeyDown = true;
          if (undo) restoreField(undo);
          switchKeyDown = false;
        }, latest.current.holdMs),
      };
    };
    const up = (event: KeyboardEvent) => {
      switchKeyDown = false;
      const key = switchKeyFromEvent(event, latest.current.platform);
      if (key === swallowing) {
        event.preventDefault();
        swallowing = null;
      } else if (key === hold?.key) {
        end();
      }
    };
    window.addEventListener("keydown", down, true);
    window.addEventListener("keyup", up, true);
    window.addEventListener("input", edited, true);
    window.addEventListener("blur", stop);
    document.addEventListener("visibilitychange", stop);
    return () => {
      stop();
      window.removeEventListener("keydown", down, true);
      window.removeEventListener("keyup", up, true);
      window.removeEventListener("input", edited, true);
      window.removeEventListener("blur", stop);
      document.removeEventListener("visibilitychange", stop);
    };
  }, []);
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
 * `keepSwitches`, or by holding a switch, which works with nothing but a
 * switch. When a gamepad switch is saved, nothing pauses unless asked:
 * gamepad switches would stop too and cannot be held to resume.
 *
 * This only ever ends a pause it started (or one the person asks to end),
 * and never touches Pause listening, so a manual pause stays paused.
 */
export function usePauseSwitchesForTyping({ controller, field, fieldRef, ready, active = true, platform }: {
  controller: SwitchController;
  /** What is open for typing, such as the switch being edited, or null. Choices last until it changes. */
  field: string | null;
  /** The text field typed in. */
  fieldRef: RefObject<HTMLElement | null>;
  /** The field can take typing now; false while, for example, a key is being learned. */
  ready: boolean;
  /** The field is in front, not covered by another view such as the setup guide. Only the active one pauses, watches holds and offers to end a pause left behind. */
  active?: boolean;
  platform?: DemoPlatform;
}): TypingPause {
  const bindings = controller.settings.bindings;
  const needed = field !== null && bindings.some((binding) => switchKeyTypes(binding.key));
  const gamepad = bindings.some((binding) => isGamepadButton(binding.key));
  const [state, dispatch] = useReducer(reduce, { focusedField: null, pausing: false, resuming: 0, owned: false, epoch: 0, keptFor: null, askedFor: null, refusal: null, awaitingFocus: false, lastField: field, lastReady: ready });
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
  // The synchronous truth of `state.owned`, for event handlers and effects
  // that run before the next render.
  const owner = useRef(false);
  const epoch = useRef(0);
  const setEntry = useRef(controller.setKeyboardEntry);
  setEntry.current = controller.setKeyboardEntry;

  const [instance] = useState(() => ({}));
  // Resumes this instance sent that have not landed, and whether it has
  // unmounted: an unmounted instance keeps its claim on the pause until they
  // land, so nothing shows the pause as left behind meanwhile.
  const resumesInFlight = useRef(0);
  const unmounted = useRef(false);
  const resume = () => {
    owner.current = false;
    resumesInFlight.current += 1;
    dispatch({ type: "resuming" });
    void setEntry.current(false).then(() => {
      resumesInFlight.current -= 1;
      dispatch({ type: "resumed" });
      if (unmounted.current && resumesInFlight.current === 0) setOwning(instance, false);
    });
  };
  const release = () => {
    // A release from an event handler can land after a render commits but
    // before its effect runs. That effect's `want` predates the release, so
    // the effect checks the epoch and leaves the decision to the render the
    // release causes.
    epoch.current += 1;
    dispatch({ type: "released", epoch: epoch.current });
    // Only a pause this field owns; one left behind has its own action.
    if (owner.current) resume();
  };
  const keepSwitches = () => {
    if (field !== null) dispatch({ type: "keep", field });
    release();
  };

  const wasPaused = useRef(paused);
  useEffect(() => {
    // A pause this hook owns ended without it asking. With the window out of
    // focus, the backend ended it for that: `want` is from before, so the
    // next render decides, and pausing again waits for focus to return. The
    // pause stays owned, so that render sends a resume, which does nothing
    // if the pause really ended and corrects a stale view if it did not.
    // With the window in focus it was something else, such as a stale reply
    // or the runtime restarting: pause again now.
    const endedElsewhere = wasPaused.current && !paused && owner.current;
    wasPaused.current = paused;
    if (endedElsewhere) {
      if (!document.hasFocus()) {
        dispatch({ type: "endedByBackend" });
        return;
      }
      owner.current = false;
    }
    if (state.epoch !== epoch.current || state.pausing) return;
    if (want && !owner.current && field !== null) {
      // Owned before the request lands, so closing the field while it is in
      // flight still queues the release behind it.
      owner.current = true;
      dispatch({ type: "pausing" });
      void setEntry.current(true).then((result) => {
        const refusal = !result.ok && owner.current ? { field, reason: result.error } : null;
        if (refusal) owner.current = false;
        dispatch({ type: "paused", refusal });
      });
    } else if (!want && owner.current) {
      resume();
    }
  }, [want, paused, state.pausing, state.epoch, field]);

  const resumeOnUnmount = useRef(resume);
  resumeOnUnmount.current = resume;
  useEffect(() => () => {
    unmounted.current = true;
    if (owner.current) resumeOnUnmount.current();
    setOwning(instance, resumesInFlight.current > 0);
  }, [instance]);
  useEffect(() => {
    setOwning(instance, state.owned || state.pausing || state.resuming > 0);
  }, [instance, state.owned, state.pausing, state.resuming]);
  const leftOverHere = useTypingPauseLeftOver(paused);

  const resumeHoldMs = controller.state?.resumeHoldMs ?? 0;
  const switchKeys = useMemo(() => new Set(bindings.map((binding) => binding.key)), [bindings]);
  useHoldToResume(active && paused, switchKeys, resumeHoldMs, platform, keepSwitches);

  const pausedHere = paused && (typing || state.owned);
  const status: TypingPauseStatus = !needed
    ? { kind: "unneeded" }
    : refused !== null
      ? { kind: "refused", reason: refused }
      : pausedHere
        ? { kind: "on", paused: true }
        : kept || state.awaitingFocus
          ? { kind: "off", why: "kept" }
          : !asked
            ? { kind: "off", why: "gamepad" }
            : { kind: "on", paused: false };
  return {
    status,
    resumeHoldMs,
    pause: () => {
      if (field !== null) dispatch({ type: "pause", field });
    },
    keepSwitches,
    release,
    resumeLeftOver: () => {
      void setEntry.current(false);
    },
    changing: state.pausing || state.resuming > 0,
    leftOver: active && !typing && leftOverHere,
  };
}
