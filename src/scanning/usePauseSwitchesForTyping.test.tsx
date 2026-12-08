import { act, render, screen, waitFor } from "@testing-library/react";
import { useRef } from "react";
import { expect, it, vi } from "vitest";
import { usePauseSwitchesForTyping, useTypingPauseLeftOver } from "./usePauseSwitchesForTyping";
import type { KeyboardEntryResult, SwitchController } from "./useSwitches";
import type { SwitchState } from "../types";

const settings = { schemaVersion: 1, holdIntervalMs: 1000, bindings: [{ id: "one", name: "Head switch", key: "Space", pressAction: "select" as const, holdActions: [] }] };
const state: SwitchState = { settings, capture: { active: false, key: null, error: null }, supported: true, keyboardEntry: false, error: null, escapeHoldMs: 4000, resumeHoldMs: 3000, unavailableKeys: [] };

// A name field with the hook, on a controller whose pause request fails
// outright rather than answering with a refusal.
function Field({ controller }: { controller: SwitchController }) {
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
  const controller = { settings, state, setKeyboardEntry } as unknown as SwitchController;
  render(<Field controller={controller} />);
  act(() => { screen.getByRole("textbox", { name: "Name" }).focus(); });
  expect(await screen.findByText("Error: The bridge is gone.")).toBeTruthy();
  expect(screen.getByText("settled")).toBeTruthy();
  expect(screen.getByText("not left over")).toBeTruthy();
  // Not asked again on its own.
  await act(async () => { await new Promise((resolve) => setTimeout(resolve, 20)); });
  expect(setKeyboardEntry).toHaveBeenCalledTimes(1);
  await waitFor(() => expect(setKeyboardEntry).toHaveBeenCalledWith(true));
});
