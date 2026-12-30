import { useEffect, useRef, useState } from "react";
import { api, hasBackend } from "../api";
import type { Binding, NamedSwitchAction, SwitchAction, SwitchSettings, SwitchState } from "../types";
export const actions = {
  select: "Select",
  openKeyboard: "Open keyboard",
  openPoint: "Open point",
  openMouse: "Open mouse",
  next: "Next",
  back: "Previous",
  reverse: "Reverse direction",
  stop: "Stop scanning",
  pause: "Pause / resume",
  hidePanel: "Hide / show panel",
  toggleMouseBlocks: "Move in blocks on / off",
  toggleAutoSelect: "Auto select on / off",
  clickAtPointer: "Left click at the pointer",
} as const satisfies Record<NamedSwitchAction, string>;
export const panelMenus = {
  home: "Home", navigation: "Navigation", mouse: "More clicks", editing: "Editing", windows: "Apps and windows", moveWindow: "Move window",
  browser: "Browser", tabs: "Tabs", zoom: "Zoom", media: "Media", displays: "Displays", scanning: "Scanning",
} as const;
/** The switch action picker's groups. Names under a heading drop the "Open" the heading already says. */
export const scanningActions = ["select", "next", "back", "reverse", "pause", "hidePanel", "stop", "toggleAutoSelect"] as const satisfies readonly NamedSwitchAction[];
export const mouseActions = ["clickAtPointer", "toggleMouseBlocks"] as const satisfies readonly NamedSwitchAction[];
export const panelActions = { openKeyboard: "Keyboard", openPoint: "Point", openMouse: "Mouse" } as const satisfies Partial<Record<NamedSwitchAction, string>>;
/** The Scanning menu reads as settings in the picker so it is not mistaken for Stop scanning. */
export const menuPickerNames: Record<keyof typeof panelMenus, string> = { ...panelMenus, scanning: "Scanning settings" };
/** Menus a switch may still be assigned from before they were retired, and what they open now. */
export const retiredMenus: Record<string, keyof typeof panelMenus> = { more: "home" };
export function menuName(menu: string): string {
  return panelMenus[(retiredMenus[menu] ?? menu) as keyof typeof panelMenus] ?? menu;
}
export function actionLabel(action: SwitchAction, panels?: { id: string; name: string }[]): string {
  if (typeof action === "string") return actions[action];
  if ("openMenu" in action) return `Open ${menuName(action.openMenu)}`;
  return `Open ${panels?.find((p) => p.id === action.openCustomPanel)?.name ?? (panels ? "custom panel (unavailable)" : "custom panel")}`;
}
/** Whether pausing or resuming switches for typing took effect, and if not, why. */
export type KeyboardEntryResult = { ok: true } | { ok: false; error: string };
/** Why a pause for typing cannot start without the app's switch control. */
export const switchControlUnavailable: KeyboardEntryResult = { ok: false, error: "Switch control is unavailable here." };
export const defaultSwitchSettings: SwitchSettings = {
  schemaVersion: 1,
  holdIntervalMs: 1000,
  bindings: [],
};
export function hasLocalInput(binding: Binding) {
  return binding.key !== "";
}
/**
 * The saved switches, or null while they are unknown: before they load, and
 * when the saved settings could not be read. The backend then reports its
 * error with an empty list, which is not a computer with no switches.
 */
export function knownSwitches(state: SwitchState | null): Binding[] | null {
  return !state || state.error ? null : state.settings.bindings;
}
/** Whether one of this computer's switches does `action`, on a press or after a hold. */
export function switchesDo(bindings: readonly Binding[], action: NamedSwitchAction) {
  return bindings.some((binding) => hasLocalInput(binding) && (binding.pressAction === action || binding.holdActions.includes(action)));
}
/** Whether this computer's switches can step a manual scan, which takes both Next and Previous. */
export function coversManualScanning(bindings: readonly Binding[]) {
  return switchesDo(bindings, "next") && switchesDo(bindings, "back");
}

export function useSwitches() {
  const [state, setState] = useState<SwitchState | null>(null);
  const [settings, setSettings] = useState(defaultSwitchSettings);
  const [pending, setPending] = useState(0);
  const [error, setError] = useState<string | null>(null);
  const [capturing, setCapturing] = useState(false);
  const model = useRef({
    settings: defaultSwitchSettings,
    revision: 0,
    saved: 0,
    pending: 0,
    state: null as SwitchState | null,
  });
  const captureRequest = useRef(0);
  const queue = useRef(Promise.resolve());
  const runtime = useRef(0);
  // The newest view received. Events and command replies are not ordered,
  // so an older view that arrives late is dropped.
  const viewRevision = useRef(0);
  const receive = (next: SwitchState) => {
    if (next.revision !== undefined) {
      if (next.revision < viewRevision.current) return;
      viewRevision.current = next.revision;
    }
    model.current.state = next;
    setState(next);
    if (
      model.current.pending === 0 &&
      model.current.revision === model.current.saved
    ) {
      model.current.settings = next.settings;
      setSettings(next.settings);
    }
  };
  useEffect(() => {
    let alive = true;
    let stop: (() => void) | undefined;
    if (!hasBackend()) {
      receive({
        settings: defaultSwitchSettings,
        capture: { active: false, key: null, error: null },
        supported: false,
        error: null,
        escapeHoldMs: 4000,
        // Nothing pauses without the backend.
        resumeHoldMs: 0,
        unavailableKeys: [],
      });
      return;
    }
    void api.onSwitches((next) => {
      runtime.current++;
      if (alive) receive(next);
    })
      .then((unlisten) => {
        if (alive) stop = unlisten;
        else unlisten();
        const stamp = runtime.current;
        return api.switches().then((next) => {
          if (alive && stamp === runtime.current) receive(next);
        });
      })
      .catch((e) => {
        if (alive) setError(String(e));
      });
    return () => {
      alive = false;
      stop?.();
    };
  }, []);
  const save = (next: SwitchSettings, revision: number) => {
    const m = model.current;
    m.pending++;
    setPending(m.pending);
    queue.current = queue.current
      .then(async () => {
        if (revision !== m.revision) return;
        setError(null);
        const stamp = runtime.current;
        const result = await api.saveSwitches(next);
        m.saved = revision;
        if (stamp === runtime.current) receive(result);
      })
      .catch((e) => setError(String(e)))
      .finally(() => {
        m.pending--;
        setPending(m.pending);
      });
  };
  const update = (next: SwitchSettings) => {
    const m = model.current;
    if (m.state?.capture.active || !m.state?.supported) return;
    m.settings = next;
    m.revision++;
    setSettings(next);
    save(next, m.revision);
  };
  // Destructive saves keep the original assignment visible until persistence succeeds.
  const remove = async (id: string) => {
    const m = model.current;
    if (m.pending || m.revision !== m.saved || m.state?.capture.active || !m.state?.supported) return false;
    const next = { ...m.settings, bindings: m.settings.bindings.filter((binding) => binding.id !== id) };
    m.pending++;
    setPending(m.pending);
    setError(null);
    try {
      const stamp = runtime.current;
      const result = await api.saveSwitches(next);
      m.settings = result.settings;
      setSettings(result.settings);
      if (stamp === runtime.current) receive(result);
      return true;
    } catch (e) {
      setError(String(e));
      return false;
    } finally {
      m.pending--;
      setPending(m.pending);
    }
  };
  const capture = async () => {
    const request = ++captureRequest.current;
    setCapturing(true);
    try {
      // Let queued saves land first so learning starts from the saved state.
      await queue.current;
      if (model.current.revision !== model.current.saved)
        throw new Error("Save switch assignments before learning. Use Retry save.");
      if (request !== captureRequest.current) return;
      setError(null);
      if (model.current.state)
        receive({
          ...model.current.state,
          capture: { active: true, key: null, error: null },
        });
      const stamp = runtime.current;
      const result = await api.beginSwitchCapture();
      if (request === captureRequest.current && stamp === runtime.current)
        receive(result);
    } catch (e) {
      setError(String(e));
      if (model.current.state)
        receive({
          ...model.current.state,
          capture: { active: false, key: null, error: String(e) },
        });
    } finally {
      setCapturing(false);
    }
  };
  const cancelCapture = async () => {
    captureRequest.current++;
    if (!hasBackend()) return;
    try {
      const stamp = runtime.current;
      const result = await api.cancelSwitchCapture();
      if (stamp === runtime.current) receive(result);
    } catch (e) {
      setError(String(e));
    }
  };
  // Queued behind saves, so learning, which waits for the queue, starts only
  // once a pause for typing has ended. It is not a save, so it does not show
  // as saving or hold up removing a switch.
  const setKeyboardEntry = (active: boolean): Promise<KeyboardEntryResult> => {
    if (!hasBackend()) return Promise.resolve(switchControlUnavailable);
    const operation = queue.current.then(async (): Promise<KeyboardEntryResult> => {
      const stamp = runtime.current;
      const result = await api.setSwitchKeyboardEntry(active);
      if (stamp === runtime.current) receive(result);
      setError(null);
      return { ok: true };
    }).catch((reason): KeyboardEntryResult => {
      const message = String(reason);
      // A refused pause leaves the switches working, so the caller explains
      // it. A failed resume leaves them paused, which needs attention here
      // and on Home.
      if (!active) setError(message);
      return { ok: false, error: message };
    });
    queue.current = operation.then(() => {});
    return operation;
  };
  return {
    state,
    settings,
    pending,
    error,
    capturing,
    update,
    remove,
    capture,
    cancelCapture,
    setKeyboardEntry,
    retry: () => save(model.current.settings, model.current.revision),
    unsaved: model.current.revision !== model.current.saved,
  };
}
export type SwitchController = ReturnType<typeof useSwitches>;
