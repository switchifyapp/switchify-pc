
import { act, fireEvent, screen, within } from "@testing-library/react";
import { vi } from "vitest";
import { api } from "./api";
import type { AccountView, PanelActionEntry, SwitchSettings, SwitchState } from "./types";

export const panelCatalogue: PanelActionEntry[] = [
  { id: "key", name: "Press keys", category: "typing", categoryLabel: "Typing", keywords: ["shortcut"], action: { type: "key", keys: [] }, parameter: { kind: "keys", min: 1, max: 4 }, needsPoint: false },
  { id: "text", name: "Type text", icon: "TextCursorInput", category: "typing", categoryLabel: "Typing", keywords: ["phrase"], action: { type: "text", text: "" }, parameter: { kind: "text", maxChars: 200 }, needsPoint: false },
  { id: "prediction", name: "Prediction", icon: "TextCursorInput", category: "typing", categoryLabel: "Typing", keywords: ["suggestion"], action: { type: "prediction" }, needsPoint: false },
  { id: "predictions", name: "Predictions", icon: "TextCursorInput", category: "typing", categoryLabel: "Typing", keywords: ["suggestions"], action: { type: "predictions" }, needsPoint: false },
  { id: "command.copy", name: "Copy", icon: "Copy", category: "editing", categoryLabel: "Editing", keywords: ["clipboard"], action: { type: "command", command: "copy" }, needsPoint: false },
  { id: "click.left", name: "Left click", category: "mouse", categoryLabel: "Mouse", keywords: ["tap"], action: { type: "click", button: "left", count: 1 }, needsPoint: true },
  { id: "panel.open", name: "Open a panel", icon: "PanelsTopLeft", category: "panels", categoryLabel: "Panels and menus", keywords: ["link", "Keyboard", "Editing"], action: { type: "openCustomPanel", id: "" }, parameter: { kind: "panel", choices: [{ id: "panel.keyboard", name: "Keyboard", icon: "Keyboard", action: { type: "openPanel", panel: "keyboard" } }, { id: "panel.mouse", name: "Mouse", icon: "Mouse", action: { type: "openPanel", panel: "mouse" } }, { id: "menu.editing", name: "Editing", action: { type: "openPanel", panel: { menu: "editing" } } }] }, needsPoint: false },
  { id: "close", name: "Close panel", icon: "X", category: "panels", categoryLabel: "Panels and menus", keywords: [], action: { type: "close" }, needsPoint: false },
  { id: "back", name: "Back", icon: "ArrowLeft", category: "panels", categoryLabel: "Panels and menus", keywords: [], action: { type: "back" }, needsPoint: false },
];

export const signedOut: AccountView = { available: true, signedIn: false, email: null, googlePending: false, pendingEmail: null, keychainUnavailable: false };
export const signedIn: AccountView = { ...signedOut, signedIn: true, email: "me@example.com" };

type Api = typeof api;
type Subscription = { [K in keyof Api]: K extends `on${string}` ? K : never }[keyof Api];
type Handler<K extends Subscription> = Parameters<Api[K]>[0];

// Stands in for an `api.on*` subscription: the app's handler is kept and the
// returned function calls it, doing nothing until the app has subscribed.
// The spy is attached so a test can inspect or restore it.
export function captureHandler<K extends Subscription>(name: K) {
  let handler: Handler<K> | undefined;
  const spy = vi.spyOn(api, name).mockImplementation((async (next: Handler<K>) => {
    handler = next;
    return () => undefined;
  }) as never);
  const emit = (...args: Parameters<Handler<K>>) => (handler as ((...values: Parameters<Handler<K>>) => void) | undefined)?.(...args);
  return Object.assign(emit, { spy });
}

/** Opens a SettingNote's detail, found by what the note is about. */
export function showNoteDetail(about: string, container: Pick<typeof screen, "getByRole"> = screen) {
  fireEvent.click(container.getByRole("button", { name: `More about ${about}` }));
}

/** Opens one Settings category by its menu label, the way a person would: Settings in the sidebar, then the category. */
export async function openSettingsCategory(label: string, container: Pick<typeof screen, "findByRole" | "getByRole"> = screen) {
  fireEvent.click(within(await container.findByRole("navigation", { name: "Pages" })).getByRole("button", { name: "Settings" }));
  fireEvent.click(within(container.getByRole("navigation", { name: "Settings categories" })).getByRole("button", { name: label }));
}

/** Saved switches with one switch on Space, a key that types. */
export const spaceSwitchSettings: SwitchSettings = { schemaVersion: 1, holdIntervalMs: 1000, bindings: [{ id: "one", name: "Head switch", key: "Space", pressAction: "select", holdActions: [] }] };
/** Switch control listening with `spaceSwitchSettings`, not paused for typing. */
export const spaceSwitchState: SwitchState = { settings: spaceSwitchSettings, capture: { active: false, key: null, error: null }, supported: true, keyboardEntry: false, error: null, escapeHoldMs: 4000, resumeHoldMs: 3000, unavailableKeys: [] };
/** Lets pending promises and timers that are due run, inside `act`. */
export const settle = (ms = 0) => act(async () => { await new Promise((resolve) => setTimeout(resolve, ms)); });
