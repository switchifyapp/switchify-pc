import { act, fireEvent, render, screen, waitFor } from "@testing-library/react";
import { useRef, useState, type ReactNode } from "react";
import { afterEach, describe, expect, it, vi } from "vitest";
import { api } from "../api";
import { FindTile } from "../find/Find";
import { PanelEditor } from "../panels/PanelEditor";
import { AccountSection } from "../settings/AccountSection";
import { settle, spaceSwitchSettings, spaceSwitchState } from "../test-utils";
import type { AccountView, CustomPanel, PanelActionEntry } from "../types";
import { idleResumeMs, TypingPauseProvider, type TypingController } from "./usePauseSwitchesForTyping";

// Switch control with one switch on Space (or the switches in `keys`),
// recording each pause (true) and resume (false) asked for, and refusing
// pauses while `refusing` is set. Nothing reaches the real input layer.
let calls: boolean[] = [];
let keys = ["Space"];
let refusing = false;
let paused = () => false;
function FakeSwitches({ children }: { children: ReactNode }) {
  const [keyboardEntry, setKeyboardEntry] = useState(false);
  paused = () => keyboardEntry;
  const settings = { ...spaceSwitchSettings, bindings: keys.map((key, index) => ({ ...spaceSwitchSettings.bindings[0], id: `switch-${index}`, key })) };
  const controller: TypingController = {
    settings,
    state: { ...spaceSwitchState, settings, keyboardEntry },
    setKeyboardEntry: async (active) => {
      calls.push(active);
      await Promise.resolve();
      if (active && refusing) return { ok: false, error: "Switch practice is running." };
      setKeyboardEntry(active);
      return { ok: true };
    },
  };
  return <TypingPauseProvider value={{ controller }}>{children}</TypingPauseProvider>;
}

function Search() {
  const [query, setQuery] = useState("");
  const inputRef = useRef<HTMLInputElement>(null);
  return <FindTile query={query} onChange={setQuery} inputRef={inputRef} />;
}

const catalogue: PanelActionEntry[] = [
  { id: "key", name: "Press keys", category: "typing", categoryLabel: "Typing", keywords: [], action: { type: "key", keys: [] }, parameter: { kind: "keys", min: 1, max: 4 }, needsPoint: false },
  { id: "back", name: "Back", category: "panels", categoryLabel: "Panels and menus", keywords: [], action: { type: "back" }, needsPoint: false },
];
const panel: CustomPanel = { id: "greetings", version: 1, name: "Greetings", description: "", rows: [[{ label: "Back", action: { type: "back" }, span: 1 }]] };
function Editor() {
  return <PanelEditor panel={panel} panels={[panel]} theme="dark" busy={false} error={null} onClose={() => undefined} onSave={async () => undefined} onDelete={async () => undefined} onDirtyChange={() => undefined} />;
}

function renderWith(children: ReactNode, switchKeys = ["Space"]) {
  calls = [];
  keys = switchKeys;
  refusing = false;
  vi.spyOn(api, "panelActions").mockResolvedValue(catalogue);
  return render(<FakeSwitches>{children}</FakeSwitches>);
}
// Focus as a click (including a scanning click) gives it, or as a key press does.
function clickInto(element: HTMLElement) {
  fireEvent.pointerDown(element);
  act(() => element.focus());
}
function tabInto(element: HTMLElement) {
  fireEvent.keyDown(window, { key: "Tab" });
  act(() => element.focus());
}
function leaveTo(element: HTMLElement) {
  act(() => element.focus());
}
const searchBox = () => screen.getByRole("searchbox", { name: "Find a setting" });

describe("pausing switches while typing in other fields", () => {
  afterEach(() => {
    vi.useRealTimers();
    vi.restoreAllMocks();
  });

  it("pauses for the search only when it was opened from the keyboard", async () => {
    renderWith(<><Search /><button type="button">Elsewhere</button></>);
    const elsewhere = screen.getByRole("button", { name: "Elsewhere" });
    clickInto(searchBox());
    await settle();
    expect(calls).toEqual([]);
    expect(screen.queryByRole("status")).not.toBeInTheDocument();
    leaveTo(elsewhere);

    fireEvent.keyDown(window, { key: "k", ctrlKey: true });
    act(() => searchBox().focus());
    expect(await screen.findByText("Switches paused while you search.")).toBeInTheDocument();
    expect(screen.getByText("To use your switches, hold a switch for 3 s and release it, or leave this box.")).toBeInTheDocument();
    expect(screen.queryByRole("button", { name: "Use my switches to type" })).not.toBeInTheDocument();
    expect(calls).toEqual([true]);
    leaveTo(elsewhere);
    await waitFor(() => expect(calls).toEqual([true, false]));
    expect(screen.queryByRole("status")).not.toBeInTheDocument();
  });

  it("gives switches back to someone who reached the search by keyboard but only uses switches", async () => {
    vi.useFakeTimers({ toFake: ["setTimeout", "clearTimeout"] });
    renderWith(<><Search /><button type="button">Elsewhere</button></>);
    tabInto(searchBox());
    await act(async () => { await vi.advanceTimersByTimeAsync(0); });
    expect(calls).toEqual([true]);
    await act(async () => { await vi.advanceTimersByTimeAsync(idleResumeMs); });
    expect(calls).toEqual([true, false]);
    // Switches stay on for the rest of this visit, and pause again next time.
    leaveTo(screen.getByRole("button", { name: "Elsewhere" }));
    tabInto(searchBox());
    await act(async () => { await vi.advanceTimersByTimeAsync(0); });
    expect(calls).toEqual([true, false, true]);
  });

  it("keeps the pause while focus moves between the search and a panel name, either way", async () => {
    renderWith(<><Search /><Editor /><button type="button">Elsewhere</button></>);
    const name = screen.getByRole("textbox", { name: "Panel name" });
    tabInto(searchBox());
    await waitFor(() => expect(calls).toEqual([true]));
    clickInto(name);
    await settle();
    // The panel name asks for its own pause; the search's resume is never sent.
    expect(calls).toEqual([true, true]);
    tabInto(searchBox());
    await settle();
    expect(calls).toEqual([true, true, true]);
    leaveTo(screen.getByRole("button", { name: "Elsewhere" }));
    await waitFor(() => expect(calls).toEqual([true, true, true, false]));
  });

  it("keeps the pause between the fields of one form, and a choice to keep switches lasts for the form", async () => {
    renderWith(<><Editor /><button type="button">Elsewhere</button></>);
    const name = screen.getByRole("textbox", { name: "Panel name" });
    const description = screen.getByRole("textbox", { name: "Description" });
    clickInto(name);
    expect(await screen.findByText("Switches paused while you type.")).toBeInTheDocument();
    clickInto(description);
    await settle();
    expect(calls).toEqual([true]);

    const keep = screen.getByRole("button", { name: "Use my switches to type" });
    leaveTo(keep);
    fireEvent.click(keep);
    await waitFor(() => expect(calls).toEqual([true, false]));
    clickInto(name);
    await settle();
    expect(calls).toEqual([true, false]);
    expect(screen.getByText("Your switches are on, so their keys will not type here.")).toBeInTheDocument();

    const pause = screen.getByRole("button", { name: "Pause switches to type" });
    leaveTo(pause);
    fireEvent.click(pause);
    // Back in the field typed in last.
    expect(name).toHaveFocus();
    await waitFor(() => expect(calls).toEqual([true, false, true]));
  });

  it("pauses for a tile's key recorder reached from the keyboard, so it can record a key a switch uses, but not one reached by scanning", async () => {
    renderWith(<Editor />);
    fireEvent.click(screen.getByRole("button", { name: /Row 1, tile 1: Back/ }));
    fireEvent.click(await screen.findByRole("button", { name: "Press keys" }));
    const recorder = screen.getByRole("textbox", { name: "Keys" });
    clickInto(recorder);
    await settle();
    expect(calls).toEqual([]);
    leaveTo(screen.getByRole("textbox", { name: "Label" }));
    await waitFor(() => expect(calls).toEqual([true]));
    // Tab from the label keeps the pause going into the recorder.
    tabInto(recorder);
    await settle();
    expect(calls).toEqual([true]);
    expect(paused()).toBe(true);
    fireEvent.keyDown(recorder, { key: " ", code: "Space" });
    expect(recorder).toHaveValue("Space");
  });

  it("gives switches back when a form closes while paused", async () => {
    const { unmount } = renderWith(<Editor />);
    clickInto(screen.getByRole("textbox", { name: "Panel name" }));
    await waitFor(() => expect(calls).toEqual([true]));
    unmount();
    expect(calls).toEqual([true, false]);
  });

  it("pauses while the account email has focus", async () => {
    const signedOut: AccountView = { available: true, signedIn: false, email: null, googlePending: false, pendingEmail: null, keychainUnavailable: false };
    vi.spyOn(api, "account").mockResolvedValue(signedOut);
    vi.spyOn(api, "onAccount").mockResolvedValue(() => undefined);
    renderWith(<><AccountSection /><button type="button">Elsewhere</button></>);
    const email = await screen.findByRole("textbox", { name: "Email" });
    // Nothing is said before the field is used.
    expect(screen.queryByRole("button", { name: "Use my switches to type" })).not.toBeInTheDocument();
    clickInto(email);
    expect(await screen.findByText("Switches paused while you type.")).toBeInTheDocument();
    leaveTo(screen.getByRole("button", { name: "Elsewhere" }));
    await waitFor(() => expect(calls).toEqual([true, false]));
  });
  it("does not end a pause that its own field asked for again before the resume went out", async () => {
    renderWith(<><Search /><button type="button">Clear</button></>);
    tabInto(searchBox());
    await waitFor(() => expect(calls).toEqual([true]));
    // Out and straight back in, as the Clear button does, before the resume
    // from leaving has gone out.
    act(() => screen.getByRole("button", { name: "Clear" }).focus());
    act(() => searchBox().focus());
    await settle();
    expect(calls).toEqual([true, true]);
    expect(paused()).toBe(true);
  });

  it("sends a resume it left to another field when that field's pause is refused", async () => {
    renderWith(<><Search /><Editor /></>);
    tabInto(searchBox());
    await waitFor(() => expect(calls).toEqual([true]));
    refusing = true;
    clickInto(screen.getByRole("textbox", { name: "Panel name" }));
    expect(await screen.findByText("Your switches are still on. Switch practice is running.")).toBeInTheDocument();
    await waitFor(() => expect(calls).toEqual([true, true, false]));
    expect(paused()).toBe(false);
  });

  it("keeps the search's pause across switching to another app and back, and forgets keys pressed before", async () => {
    const hasFocus = vi.spyOn(document, "hasFocus");
    renderWith(<><Search /><input aria-label="Other" /></>);
    tabInto(searchBox());
    await waitFor(() => expect(calls).toEqual([true]));
    // Another app takes focus: switches come back, and the visit goes on.
    // The search keeps focus within the window, as browsers do.
    hasFocus.mockReturnValue(false);
    act(() => { fireEvent.focusOut(searchBox()); fireEvent.blur(window); });
    await waitFor(() => expect(calls).toEqual([true, false]));
    hasFocus.mockReturnValue(true);
    act(() => { fireEvent.focus(window); fireEvent.focusIn(searchBox()); });
    await waitFor(() => expect(calls).toEqual([true, false, true]));

    // A key pressed before the window lost focus does not count when the
    // search next gets focus.
    leaveTo(screen.getByRole("textbox", { name: "Other" }));
    await waitFor(() => expect(calls).toEqual([true, false, true, false]));
    fireEvent.keyDown(window, { key: "a" });
    act(() => { fireEvent.blur(window); fireEvent.focus(window); searchBox().focus(); });
    await settle();
    expect(calls).toEqual([true, false, true, false]);
  });

  it("says why the search leaves switches on when a gamepad switch is saved", async () => {
    renderWith(<Search />, ["Space", "Gamepad1"]);
    tabInto(searchBox());
    expect(await screen.findByText("Your switches stay on here, because your gamepad switches would stop too. Keys your switches use will not type.")).toBeInTheDocument();
    expect(screen.queryByRole("button", { name: "Pause switches to type" })).not.toBeInTheDocument();
    await settle();
    expect(calls).toEqual([]);
  });

  it("never writes back into a key recorder when a held switch brings switches back", async () => {
    renderWith(<Editor />);
    fireEvent.click(screen.getByRole("button", { name: /Row 1, tile 1: Back/ }));
    fireEvent.click(await screen.findByRole("button", { name: "Press keys" }));
    const recorder = screen.getByRole("textbox", { name: "Keys" });
    tabInto(recorder);
    await waitFor(() => expect(calls).toEqual([true]));
    await waitFor(() => expect(paused()).toBe(true));
    const writes = vi.fn();
    recorder.addEventListener("input", writes);
    vi.useFakeTimers({ toFake: ["setTimeout", "clearTimeout"] });
    fireEvent.keyDown(recorder, { key: " ", code: "Space" });
    expect(recorder).toHaveValue("Space");
    await act(async () => { await vi.advanceTimersByTimeAsync(3000); });
    fireEvent.keyUp(recorder, { key: " ", code: "Space" });
    await act(async () => { await vi.advanceTimersByTimeAsync(0); });
    expect(calls).toEqual([true, false]);
    // What it recorded stays: nothing is written back into it.
    expect(writes).not.toHaveBeenCalled();
    expect(recorder).toHaveValue("Space");
  });

  it("puts back what switches typed in a field moved to after a pause that began in a key recorder", async () => {
    renderWith(<Editor />);
    fireEvent.click(screen.getByRole("button", { name: /Row 1, tile 1: Back/ }));
    fireEvent.click(await screen.findByRole("button", { name: "Press keys" }));
    vi.useFakeTimers({ toFake: ["setTimeout", "clearTimeout"] });
    tabInto(screen.getByRole("textbox", { name: "Keys" }));
    await act(async () => { await vi.advanceTimersByTimeAsync(0); });
    expect(calls).toEqual([true]);
    const label = screen.getByRole<HTMLInputElement>("textbox", { name: "Label" });
    const before = label.value;
    leaveTo(label);
    // A switch key types into the label, then nothing else is pressed.
    fireEvent.keyDown(label, { key: " ", code: "Space" });
    fireEvent.input(label, { target: { value: `${before} ` } });
    expect(label).toHaveValue(`${before} `);
    fireEvent.keyUp(label, { key: " ", code: "Space" });
    await act(async () => { await vi.advanceTimersByTimeAsync(idleResumeMs); });
    expect(calls).toEqual([true, false]);
    expect(label).toHaveValue(before);
  });

  it("ends the search's visit when focus moved elsewhere while the window was in the background", async () => {
    const hasFocus = vi.spyOn(document, "hasFocus");
    renderWith(<><Search /><input aria-label="Other" /></>);
    tabInto(searchBox());
    await waitFor(() => expect(calls).toEqual([true]));
    hasFocus.mockReturnValue(false);
    act(() => { fireEvent.focusOut(searchBox()); fireEvent.blur(window); });
    await waitFor(() => expect(calls).toEqual([true, false]));
    // Focus lands elsewhere before the window comes back.
    act(() => screen.getByRole("textbox", { name: "Other" }).focus());
    hasFocus.mockReturnValue(true);
    act(() => { fireEvent.focus(window); });
    // A click into the search later is a new visit, and leaves switches on.
    clickInto(searchBox());
    await settle();
    expect(calls).toEqual([true, false]);
  });

  it("keeps the pause from the email to the code when signing in", async () => {
    const signedOut: AccountView = { available: true, signedIn: false, email: null, googlePending: false, pendingEmail: null, keychainUnavailable: false };
    vi.spyOn(api, "account").mockResolvedValue(signedOut);
    vi.spyOn(api, "onAccount").mockResolvedValue(() => undefined);
    vi.spyOn(api, "requestSignInCode").mockResolvedValue({ ...signedOut, pendingEmail: "me@example.com" });
    renderWith(<AccountSection />);
    const email = await screen.findByRole("textbox", { name: "Email" });
    clickInto(email);
    await waitFor(() => expect(paused()).toBe(true));
    fireEvent.change(email, { target: { value: "me@example.com" } });
    fireEvent.click(screen.getByRole("button", { name: "Email me a code" }));
    const code = await screen.findByRole("textbox", { name: "Code from the email" });
    await waitFor(() => expect(code).toHaveFocus());
    await settle();
    expect(calls).not.toContain(false);
    expect(paused()).toBe(true);
  });

});
