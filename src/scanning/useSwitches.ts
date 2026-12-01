import { useEffect, useRef, useState } from "react";
import { invoke } from "@tauri-apps/api/core";
import { listen } from "@tauri-apps/api/event";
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
  toggleMouseBlocks: "Move in blocks on / off",
  toggleAutoSelect: "Auto select on / off",
  clickAtPointer: "Left click at the pointer",
} as const;
export type SwitchAction = keyof typeof actions | { openMenu: import("../types").MenuKind } | { openCustomPanel: string };
export const panelMenus = {
  home: "Home", navigation: "Navigation", mouse: "More clicks", editing: "Editing", windows: "Apps and windows", moveWindow: "Move window",
  browser: "Browser", tabs: "Tabs", zoom: "Zoom", media: "Media", displays: "Displays", scanning: "Scanning",
} as const;
/** The switch action picker's groups. Names under a heading drop the "Open" the heading already says. */
export const scanningActions = ["select", "next", "back", "reverse", "pause", "stop", "toggleAutoSelect"] as const satisfies readonly (keyof typeof actions)[];
export const mouseActions = ["clickAtPointer", "toggleMouseBlocks"] as const satisfies readonly (keyof typeof actions)[];
export const panelActions = { openKeyboard: "Keyboard", openPoint: "Point", openMouse: "Mouse" } as const satisfies Partial<Record<keyof typeof actions, string>>;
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
export type Binding = {
  id: string;
  name: string;
  key: string;
  pressAction: SwitchAction;
  holdActions: SwitchAction[];
};
export type SwitchSettings = {
  schemaVersion: number;
  holdIntervalMs: number;
  /** A press released sooner than this is ignored. Missing means off. */
  acceptMs?: number;
  /** Presses this soon after the last press that counted are ignored. Missing means off. */
  ignoreRepeatMs?: number;
  bindings: Binding[];
};
export type SwitchState = {
  settings: SwitchSettings;
  capture: { active: boolean; key: string | null; error: string | null };
  supported: boolean;
  keyboardEntry?: boolean;
  error: string | null;
  escapeHoldMs: number;
  unavailableKeys: string[];
};
export const defaultSwitchSettings: SwitchSettings = {
  schemaVersion: 1,
  holdIntervalMs: 1000,
  bindings: [],
};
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
  const receive = (next: SwitchState) => {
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
    if (!("__TAURI_INTERNALS__" in window)) {
      receive({
        settings: defaultSwitchSettings,
        capture: { active: false, key: null, error: null },
        supported: false,
        error: null,
        escapeHoldMs: 4000,
        unavailableKeys: [],
      });
      return;
    }
    void listen<SwitchState>("switches-changed", (e) => {
      runtime.current++;
      if (alive) receive(e.payload);
    })
      .then((unlisten) => {
        if (alive) stop = unlisten;
        else unlisten();
        const stamp = runtime.current;
        return invoke<SwitchState>("get_switches").then((next) => {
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
        const result = await invoke<SwitchState>("save_switches", {
          settings: next,
        });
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
      const result = await invoke<SwitchState>("save_switches", { settings: next });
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
      const result = await invoke<SwitchState>("begin_switch_capture");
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
    if (!("__TAURI_INTERNALS__" in window)) return;
    try {
      const stamp = runtime.current;
      const result = await invoke<SwitchState>("cancel_switch_capture");
      if (stamp === runtime.current) receive(result);
    } catch (e) {
      setError(String(e));
    }
  };
  const setKeyboardEntry = (active: boolean): Promise<boolean> => {
    if (!("__TAURI_INTERNALS__" in window)) return Promise.resolve(false);
    const m = model.current;
    m.pending++;
    setPending(m.pending);
    const operation = queue.current.then(async () => {
      setError(null);
      const stamp = runtime.current;
      const result = await invoke<SwitchState>("set_switch_keyboard_entry", { active });
      if (stamp === runtime.current) receive(result);
      return true;
    }).catch((reason) => {
      setError(String(reason));
      return false;
    }).finally(() => {
      m.pending--;
      setPending(m.pending);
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
