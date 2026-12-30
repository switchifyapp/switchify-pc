import { act, renderHook, waitFor } from "@testing-library/react";
import { afterEach, beforeEach, expect, it, vi } from "vitest";
import { defaultScanPreferences } from "./preferences";
import { defaultPointScanConfig, startArea, useScanning } from "./useScanning";
import type { PointScanState } from "../types";

const mocks = vi.hoisted(() => ({ invoke: vi.fn(), listen: vi.fn() }));
vi.mock("@tauri-apps/api/core", () => ({ invoke: mocks.invoke }));
vi.mock("@tauri-apps/api/event", () => ({ listen: mocks.listen }));

const state = (config = defaultPointScanConfig): PointScanState => ({ config, supported: true, enabled: false, paused: false, phase: "idle", resumesLastMode: false, message: "" });

beforeEach(() => {
  Object.defineProperty(window, "__TAURI_INTERNALS__", { value: {}, configurable: true });
  mocks.listen.mockReset().mockResolvedValue(vi.fn());
  mocks.invoke.mockReset().mockImplementation(async (command: string, args?: { config: typeof defaultPointScanConfig }) => {
    if (command === "get_point_scan") return state();
    if (command === "configure_point_scan") return state(args!.config);
    throw new Error(command);
  });
});
afterEach(() => { delete (window as unknown as Record<string, unknown>).__TAURI_INTERNALS__; });

it("saves two changes made together, such as a setup pace, in one configuration", async () => {
  const { result } = renderHook(() => useScanning());
  await waitFor(() => expect(result.current.state).not.toBeNull());
  act(() => {
    result.current.update("blockIntervalMs", 2500);
    result.current.update("speed", 0);
  });
  await waitFor(() => expect(result.current.pending).toBe(0));
  const saves = mocks.invoke.mock.calls.filter(([command]) => command === "configure_point_scan");
  expect(saves).toHaveLength(1);
  expect(saves[0][1].config).toMatchObject({ blockIntervalMs: 2500, speed: 0 });
  expect(result.current.unsaved).toBe(false);
});

it("keeps a newer scanner event when an older keyboard layout response arrives after it", async () => {
  // The scanner waits to carry on in the mode used last while the layout is saved.
  let respond!: (state: PointScanState) => void;
  mocks.invoke.mockImplementation(async (command: string) => {
    if (command === "get_point_scan") return { ...state(), resumesLastMode: true };
    if (command === "set_keyboard_layout") return new Promise<PointScanState>((resolve) => { respond = resolve; });
    throw new Error(command);
  });
  const { result } = renderHook(() => useScanning());
  await waitFor(() => expect(result.current.state?.resumesLastMode).toBe(true));
  const event = mocks.listen.mock.calls.find(([name]) => name === "point-scan-changed")![1] as (message: { payload: PointScanState }) => void;
  act(() => result.current.chooseKeyboardLayout("commonLetters"));
  await waitFor(() => expect(respond).toBeDefined());
  // Meanwhile a scan starts, which the scanner reports in an event.
  const scanningAgain: PointScanState = { ...state({ ...defaultPointScanConfig, keyboardLayout: "commonLetters" }), enabled: true, phase: "x", resumesLastMode: false };
  act(() => event({ payload: scanningAgain }));
  // The response was made before that scan began.
  await act(async () => { respond({ ...state({ ...defaultPointScanConfig, keyboardLayout: "commonLetters" }), resumesLastMode: true }); });
  await waitFor(() => expect(result.current.pending).toBe(0));
  expect(result.current.state).toEqual(scanningAgain);
  expect(result.current.config.keyboardLayout).toBe("commonLetters");
});

it("takes the scanner's state from a keyboard layout response when no event came first", async () => {
  mocks.invoke.mockImplementation(async (command: string) => {
    if (command === "get_point_scan") return state();
    if (command === "set_keyboard_layout") return { ...state({ ...defaultPointScanConfig, keyboardLayout: "simpleQwerty" }), message: "Saved." };
    throw new Error(command);
  });
  const { result } = renderHook(() => useScanning());
  await waitFor(() => expect(result.current.state).not.toBeNull());
  act(() => result.current.chooseKeyboardLayout("simpleQwerty"));
  await waitFor(() => expect(result.current.state?.message).toBe("Saved."));
  expect(result.current.config.keyboardLayout).toBe("simpleQwerty");
});

it("names the area the start panel scans with, so Home reports its Automatic or Manual", () => {
  const starting = (controlMode: "point" | "mouse", startPanel: NonNullable<typeof defaultPointScanConfig.startPanel>) => startArea({ ...defaultPointScanConfig, startWith: "lastMode", controlMode, startPanel });
  expect(starting("point", "keyboard")).toBe("point");
  expect(starting("mouse", "mouse")).toBe("mouse");
  expect(starting("mouse", "keyboard")).toBe("keyboard");
  expect(starting("mouse", { menu: "media" })).toBe("menu");
  expect(starting("mouse", { custom: "mine" })).toBe("menu");
  // Select opens Home, which scans as a menu, whatever the last mode.
  expect(startArea({ ...defaultPointScanConfig, controlMode: "mouse", startPanel: "keyboard" })).toBe("menu");
  // A panel kept on screen is where every scan starts, whatever Select starts and the last mode say.
  const kept = (startPanel: NonNullable<typeof defaultPointScanConfig.startPanel>) => startArea({ ...defaultPointScanConfig, startWith: "home", controlMode: "point", startPanel, scanPreferences: { ...defaultScanPreferences, keepPanelOnScreen: true } });
  expect(kept("keyboard")).toBe("keyboard");
  expect(kept("mouse")).toBe("mouse");
  expect(kept({ menu: "media" })).toBe("menu");
});
