import { act, fireEvent, render, screen, waitFor } from "@testing-library/react";
import { useRef } from "react";
import { expect, it, vi } from "vitest";
import { usePauseSwitchesForTyping, useTypingPauseLeftOver, type TypingController } from "./usePauseSwitchesForTyping";
import { TypingPauseControl } from "./TypingPauseControl";
import type { KeyboardEntryResult } from "./useSwitches";
import { settle, spaceSwitchSettings as settings, spaceSwitchState as state } from "../test-utils";

// A name field with the hook, on a controller whose pause request fails
// outright rather than answering with a refusal.
function Field({ controller }: { controller: TypingController }) {
  const name = useRef<HTMLInputElement>(null);
  const typing = usePauseSwitchesForTyping({ controller, field: "one", fieldRef: name, ready: true });
  const leftOver = useTypingPauseLeftOver(!!controller.state?.keyboardEntry);
  const status = typing.status.kind === "refused" ? typing.status.reason : typing.status.kind;
  return <>
    <input aria-label="Name" ref={name} />
    <p>{status}</p>
    <p>{typing.changing ? "changing" : "settled"}</p>
    <p>{leftOver ? "left over" : "not left over"}</p>
  </>;
}

it("treats a pause request that fails outright as a refusal, and is no longer waiting on it", async () => {
  const setKeyboardEntry = vi.fn((): Promise<KeyboardEntryResult> => Promise.reject(new Error("The bridge is gone.")));
  const controller: TypingController = { settings, state, setKeyboardEntry };
  render(<Field controller={controller} />);
  act(() => { screen.getByRole("textbox", { name: "Name" }).focus(); });
  expect(await screen.findByText("Error: The bridge is gone.")).toBeTruthy();
  expect(screen.getByText("settled")).toBeTruthy();
  expect(screen.getByText("not left over")).toBeTruthy();
  // Not asked again on its own.
  await settle(20);
  expect(setKeyboardEntry).toHaveBeenCalledTimes(1);
  await waitFor(() => expect(setKeyboardEntry).toHaveBeenCalledWith(true));
});

// A form with every kind of field, around which the hook watches focus. The
// Text field can be taken away, and the form offers the pause buttons.
function Form({ controller, withText = true }: { controller: TypingController; withText?: boolean }) {
  const form = useRef<HTMLFormElement>(null);
  const typing = usePauseSwitchesForTyping({ controller, field: "form", fieldRef: form });
  return <form ref={form}>
    {withText && <input aria-label="Text" />}
    <input aria-label="Email" type="email" />
    <input aria-label="Search" type="search" />
    <input aria-label="Number" type="number" />
    <textarea aria-label="Words" />
    <input aria-label="Key recorder" readOnly />
    <input aria-label="Choice" type="checkbox" />
    <button type="button">Action</button>
    <TypingPauseControl typing={typing} />
  </form>;
}
const answering = () => vi.fn((): Promise<KeyboardEntryResult> => Promise.resolve({ ok: true }));

it.each(["Text", "Email", "Search", "Number", "Words"])("pauses while the %s field in a form has focus", async (label) => {
  const setKeyboardEntry = answering();
  render(<Form controller={{ settings, state, setKeyboardEntry }} />);
  act(() => { screen.getByLabelText(label).focus(); });
  await waitFor(() => expect(setKeyboardEntry).toHaveBeenCalledWith(true));
  act(() => { screen.getByRole("button", { name: "Action" }).focus(); });
  await waitFor(() => expect(setKeyboardEntry).toHaveBeenLastCalledWith(false));
});

it.each(["checkbox", "button"])("leaves switches on while a %s in a form has focus", async (role) => {
  const setKeyboardEntry = answering();
  render(<Form controller={{ settings, state, setKeyboardEntry }} />);
  act(() => { screen.getByRole(role).focus(); });
  await settle();
  expect(setKeyboardEntry).not.toHaveBeenCalled();
});

it("pauses for a key recorder only when it was reached from the keyboard", async () => {
  const setKeyboardEntry = answering();
  render(<Form controller={{ settings, state, setKeyboardEntry }} />);
  const recorder = screen.getByLabelText("Key recorder");
  // Reached by a click, or a scanning click: the next switch press would be recorded, so switches stay on.
  fireEvent.pointerDown(recorder);
  act(() => { recorder.focus(); });
  await settle();
  expect(setKeyboardEntry).not.toHaveBeenCalled();
  act(() => { screen.getByRole("button", { name: "Action" }).focus(); });
  fireEvent.keyDown(window, { key: "Tab" });
  act(() => { recorder.focus(); });
  await waitFor(() => expect(setKeyboardEntry).toHaveBeenCalledWith(true));
});

it("puts focus in the first field that takes typing when the one typed in last has gone", async () => {
  const setKeyboardEntry = answering();
  const { rerender } = render(<Form controller={{ settings, state, setKeyboardEntry }} />);
  act(() => { screen.getByLabelText("Text").focus(); });
  await waitFor(() => expect(setKeyboardEntry).toHaveBeenCalledWith(true));
  const keep = screen.getByRole("button", { name: "Use my switches to type" });
  act(() => { keep.focus(); });
  fireEvent.click(keep);
  rerender(<Form controller={{ settings, state, setKeyboardEntry }} withText={false} />);
  const pause = await screen.findByRole("button", { name: "Pause switches to type" });
  act(() => { pause.focus(); });
  fireEvent.click(pause);
  expect(screen.getByLabelText("Email")).toHaveFocus();
});
