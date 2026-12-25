import { act, fireEvent, render, screen } from "@testing-library/react";
import { afterEach, expect, it, vi } from "vitest";
import { PatternOptions } from "./PatternOptions";

afterEach(() => {
  vi.useRealTimers();
  vi.unstubAllGlobals();
});

it.each([false, true])("shows the path to L and resets with reduced motion set to %s", reduced => {
  vi.useFakeTimers();
  vi.stubGlobal("matchMedia", () => ({ matches: reduced, addEventListener: vi.fn(), removeEventListener: vi.fn() }));
  const change = vi.fn();
  render(<PatternOptions value="grouped" disabled={false} onChange={change} />);
  const button = (name: string) => screen.getByRole("button", { name });
  const choices = ["Linear scanning", "Row scanning", "Row and group scanning"].map(button);
  expect(choices[0]).toHaveAccessibleDescription("Scan one item at a time.");
  expect(choices[1]).toHaveAccessibleDescription("Select a row, then an item.");
  expect(choices[2]).toHaveAccessibleDescription(/Select a row, then a group, then an item/);
  const lit = () => choices.map(choice => Array.from(choice.querySelectorAll('[data-lit="true"]'), cell => cell.textContent).join(""));
  const start = reduced ? "Next example step" : "Show examples";
  const idle = ["L", "HIJKLMN", "KL"];
  expect(lit()).toEqual(idle);
  fireEvent.click(button(start));
  const rows = ["ABCDEFG", "HIJKLMN"];
  const row = [...rows, ..."HIJKL"];
  const group = [...rows, "HIJ", "KL", "K", "L"];
  for (const [index, letter] of [..."ABCDEFGHIJKL"].entries()) {
    expect(lit()).toEqual([letter, row[index] ?? "L", group[index] ?? "L"]);
    if (reduced) {
      expect(vi.getTimerCount()).toBe(0);
      fireEvent.click(button(start));
    } else {
      act(() => vi.advanceTimersToNextTimer());
    }
  }
  expect(lit()).toEqual(idle);
  expect(button(start)).toBeEnabled();
  expect(change).not.toHaveBeenCalled();
});
