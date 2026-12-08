import { StrictMode, useLayoutEffect, type ReactElement, type ReactNode } from "react";
import {
  act,
  cleanup,
  fireEvent,
  render,
  screen,
  waitFor,
  within,
} from "@testing-library/react";
import { beforeEach, afterEach, it, expect, vi } from "vitest";
import { actionLabel, actions, useSwitches } from "./scanning/useSwitches";
import type { SwitchState } from "./types";
import type { DemoPlatform } from "./help/demonstrations";
import { useScanning, defaultPointScanConfig } from "./scanning/useScanning";
import { SwitchesSection, suggestedName } from "./settings/SwitchesSection";
import { idleResumeMs, useTypingPauseLeftOver } from "./scanning/usePauseSwitchesForTyping";
import { ScanningSection } from "./settings/ScanningSection";
const mocks = vi.hoisted(() => ({ invoke: vi.fn(), listen: vi.fn() }));
vi.mock("@tauri-apps/api/core", () => ({ invoke: mocks.invoke }));
vi.mock("@tauri-apps/api/event", () => ({ listen: mocks.listen }));
const initial: SwitchState = {
  settings: {
    schemaVersion: 1,
    holdIntervalMs: 1000,
    bindings: [
      {
        id: "one",
        name: "Head switch",
        key: "Space",
        pressAction: "select",
        holdActions: ["next", "stop"],
      },
    ],
  },
  capture: { active: false, key: null, error: null },
  supported: true,
  error: null,
  escapeHoldMs: 4000,
  resumeHoldMs: 3000,
  unavailableKeys: [],
};
let current: SwitchState;
type RemoteSlotFixture = { pressAction: string | null; holdActions: string[]; name?: string };
const emptySlot: RemoteSlotFixture = { pressAction: null, holdActions: [] };
const initialRemote: { schemaVersion: number; revision: number; slots: RemoteSlotFixture[] } = {
  schemaVersion: 1,
  revision: 1,
  slots: [{ pressAction: "select", holdActions: [] }, ...Array.from({ length: 7 }, () => emptySlot)],
};
let remote: typeof initialRemote;
const scan = {
  config: defaultPointScanConfig,
  enabled: false,
  phase: "idle",
  paused: false,
  message: "Scanning is off.",
  supported: true,
};
function Shell({ visible = true, mobileConnected = false, suspended = false, compact = false, platform }: { visible?: boolean; mobileConnected?: boolean; suspended?: boolean; compact?: boolean; platform?: DemoPlatform }) {
  const switches = useSwitches();
  const scanning = useScanning();
  return (
    <>
      {visible && <SwitchesSection controller={switches} mobileConnected={mobileConnected} suspended={suspended} compact={compact} platform={platform} />}
      <ScanningSection controller={scanning} />
    </>
  );
}
// Switches behind the setup guide, and the guide's switch step in front,
// sharing one controller as the app does.
function SwitchesWithGuide() {
  const switches = useSwitches();
  return (
    <>
      <SwitchesSection controller={switches} suspended />
      <section aria-label="Setup guide"><SwitchesSection controller={switches} compact /></section>
    </>
  );
}
// The backend's state is whatever it last sent, so later commands answer from it.
function event(next: SwitchState) {
  current = next;
  act(() =>
    mocks.listen.mock.calls.find(([name]) => name === "switches-changed")![1]({
      payload: next,
    }),
  );
}
beforeEach(() => {
  current = structuredClone(initial);
  remote = structuredClone(initialRemote);
  Object.defineProperty(window, "__TAURI_INTERNALS__", {
    configurable: true,
    value: {},
  });
  mocks.listen.mockReset().mockResolvedValue(vi.fn());
  mocks.invoke.mockReset().mockImplementation(async (command, args) => {
    switch (command) {
      case "set_switch_keyboard_entry":
        current = { ...current, keyboardEntry: args.active };
        return current;
      case "list_custom_panels":
        return [{ id: "greetings", name: "Greetings", version: 1, description: "", rows: [] }];
      case "list_builtin_panels": case "list_panel_extras": return [];
      case "get_switches":
        return current;
      case "save_switches":
        current = { ...current, settings: args.settings };
        return current;
      case "begin_switch_capture":
        current = {
          ...current,
          capture: { active: true, key: null, error: null },
        };
        return current;
      case "cancel_switch_capture":
        current = {
          ...current,
          capture: { active: false, key: null, error: null },
        };
        return current;
      case "get_remote_switches":
        return structuredClone(remote);
      case "save_remote_switches":
        remote = { ...args.config, revision: remote.revision + 1 };
        return remote;
      case "get_point_scan":
        return scan;
      case "configure_point_scan":
        return { ...scan, ...args };
    }
  });
});
afterEach(async () => {
  // Unmounting resumes switches. Let those commands land in this test, so
  // they are never counted in, or change the backend state of, the next.
  cleanup();
  await act(async () => { await new Promise((resolve) => setTimeout(resolve, 20)); });
  Reflect.deleteProperty(window, "__TAURI_INTERNALS__");
});
// Overrides only the next call of one command, so the automatic pause for
// typing does not take a failure meant for something else.
function nextCall(command: string, answer: (args: Record<string, unknown>) => Promise<unknown>) {
  const invoke = mocks.invoke.getMockImplementation()!;
  let used = false;
  mocks.invoke.mockImplementation((name, args) => {
    if (name !== command || used) return invoke(name, args);
    used = true;
    return answer(args);
  });
}
const revealMobile = async () => {
  const button = await screen.findByRole("button", { name: "Mobile switches" });
  if (button.getAttribute("aria-expanded") !== "true") fireEvent.click(button);
};
const open = (name: string) =>
  fireEvent.click(screen.getByRole("button", { name: `Edit ${name}` }));
it("shows each switch as a summary row and expands one to edit", async () => {
  render(<Shell />);
  await screen.findByRole("heading", { name: "Head switch" });
  expect(screen.getByText("Select · Hold: Next, Stop scanning")).toBeTruthy();
  expect(screen.queryByLabelText("Name for Space")).toBeNull();
  open("Head switch");
  expect(screen.getByLabelText("Name for Space")).toBeTruthy();
  expect(
    screen.getByRole("button", { name: "Close Head switch" }).getAttribute("aria-expanded"),
  ).toBe("true");
  fireEvent.click(screen.getByRole("button", { name: "Done" }));
  expect(screen.queryByLabelText("Name for Space")).toBeNull();
});
it("starts learning when a switch is added and commits only after a key, with a suggested name", async () => {
  render(<Shell />);
  await screen.findByRole("heading", { name: "Head switch" });
  fireEvent.click(screen.getByRole("button", { name: "Add switch" }));
  await screen.findByRole("button", { name: "Cancel capture" });
  expect(mocks.invoke).toHaveBeenCalledWith("begin_switch_capture");
  expect(screen.getByRole("button", { name: "Save switch" })).toBeDisabled();
  event({ ...current, capture: { active: false, key: "Enter", error: null } });
  await screen.findByText("Enter");
  // Named already, and selected so typing replaces the suggestion.
  const name = screen.getByLabelText<HTMLInputElement>("New switch name");
  // One local and one remote switch are saved.
  expect(name).toHaveValue("Switch 3");
  await waitFor(() => expect(name).toHaveFocus());
  expect([name.selectionStart, name.selectionEnd]).toEqual([0, "Switch 3".length]);
  expect(screen.getByRole("button", { name: "Save switch" })).toBeEnabled();
  fireEvent.change(name, { target: { value: "  " } });
  expect(screen.getByRole("button", { name: "Save switch" })).toBeDisabled();
  fireEvent.change(screen.getByLabelText("New switch name"), {
    target: { value: "Foot switch" },
  });
  expect(mocks.invoke.mock.calls.some(([c]) => c === "save_switches")).toBe(
    false,
  );
  fireEvent.click(screen.getByRole("button", { name: "Save switch" }));
  await waitFor(() => expect(current.settings.bindings).toHaveLength(2));
  expect(current.settings.bindings[1]).toMatchObject({
    name: "Foot switch",
    key: "Enter",
    pressAction: "select",
  });
  expect(screen.queryByLabelText("New switch name")).toBeNull();
});
it("rejects a learned duplicate without changing the existing switch", async () => {
  render(<Shell />);
  await screen.findByRole("heading", { name: "Head switch" });
  fireEvent.click(screen.getByRole("button", { name: "Add switch" }));
  await screen.findByRole("button", { name: "Cancel capture" });
  event({ ...current, capture: { active: false, key: "Space", error: null } });
  await screen.findByText("That key already belongs to another switch.");
  expect(current.settings.bindings).toHaveLength(1);
});
it("reorders hold actions and reflects the saved order in the summary", async () => {
  render(<Shell />);
  await screen.findByRole("heading", { name: "Head switch" });
  open("Head switch");
  let finish!: (v: SwitchState) => void;
  nextCall("save_switches", () =>
    new Promise<SwitchState>((r) => {
      finish = r;
    }),
  );
  // Choosing the second hold opens its panel, which moves it earlier.
  fireEvent.click(screen.getByRole("button", { name: "Hold 2 s: Stop scanning" }));
  expect(screen.getByRole("button", { name: "Hold 2 s: Stop scanning" })).toHaveAttribute("aria-pressed", "true");
  expect(screen.getByRole("button", { name: "Move later: hold action 2" })).toBeDisabled();
  fireEvent.click(
    screen.getByRole("button", { name: "Move earlier: hold action 2" }),
  );
  await waitFor(() => expect(finish).toBeTypeOf("function"));
  expect(screen.getByText("Saving switches...")).toBeTruthy();
  await act(async () =>
    finish({
      ...current,
      settings: {
        ...current.settings,
        bindings: [
          { ...current.settings.bindings[0], holdActions: ["stop", "next"] },
        ],
      },
    }),
  );
  expect(screen.getByText("Select · Hold: Stop scanning, Next")).toBeTruthy();
  expect(screen.getByLabelText("Normal action for Head switch")).toBeEnabled();
});
it("edits hold actions from a panel opened by choosing their tile", async () => {
  render(<Shell />);
  await screen.findByRole("heading", { name: "Head switch" });
  open("Head switch");
  expect(screen.queryByRole("group", { name: /^Hold action \d/ })).toBeNull();

  // Choosing a tile opens its panel; choosing it again closes it.
  const first = screen.getByRole("button", { name: "Hold 1 s: Next" });
  fireEvent.click(first);
  const panel = screen.getByRole("group", { name: "Hold action 1: hold 1 s" });
  expect(within(panel).getByText("Hold 1 s: Next")).toBeTruthy();
  expect(within(panel).getByRole("button", { name: "Move earlier: hold action 1" })).toBeDisabled();
  fireEvent.click(first);
  expect(screen.queryByRole("group", { name: "Hold action 1: hold 1 s" })).toBeNull();

  // Close puts focus back on the tile.
  fireEvent.click(first);
  fireEvent.click(within(screen.getByRole("group", { name: "Hold action 1: hold 1 s" })).getByRole("button", { name: "Close" }));
  await waitFor(() => expect(screen.getByRole("button", { name: "Hold 1 s: Next" })).toHaveFocus());

  // A new hold opens ready to change.
  fireEvent.click(screen.getByRole("button", { name: "Add a hold for 3 s to Head switch" }));
  await waitFor(() => expect(current.settings.bindings[0].holdActions).toEqual(["next", "stop", "next"]));
  expect(screen.getByRole("group", { name: "Hold action 3: hold 3 s" })).toBeTruthy();
  expect(screen.getByLabelText("Hold action 3 for Head switch")).toHaveValue("next");
  await waitFor(() => expect(screen.getByLabelText("Hold action 3 for Head switch")).toHaveFocus());

  // A move that reaches the end disables its button, so focus goes to the action.
  fireEvent.click(screen.getByRole("button", { name: "Move earlier: hold action 3" }));
  await waitFor(() => expect(current.settings.bindings[0].holdActions).toEqual(["next", "next", "stop"]));
  screen.getByRole("button", { name: "Move earlier: hold action 2" }).focus();
  fireEvent.click(screen.getByRole("button", { name: "Move earlier: hold action 2" }));
  await waitFor(() => expect(screen.getByLabelText("Hold action 1 for Head switch")).toHaveFocus());
  expect(screen.getByRole("button", { name: "Move earlier: hold action 1" })).toBeDisabled();
  fireEvent.click(screen.getByRole("button", { name: "Move later: hold action 1" }));
  fireEvent.click(screen.getByRole("button", { name: "Move later: hold action 2" }));
  await waitFor(() => expect(current.settings.bindings[0].holdActions).toEqual(["next", "stop", "next"]));

  // Removing it closes the panel and leaves focus on the tiles.
  fireEvent.click(screen.getByRole("button", { name: "Remove hold action 3" }));
  await waitFor(() => expect(current.settings.bindings[0].holdActions).toEqual(["next", "stop"]));
  expect(screen.queryByRole("group", { name: /^Hold action 3/ })).toBeNull();
  await waitFor(() => expect(screen.getByRole("button", { name: "Add a hold for 3 s to Head switch" })).toHaveFocus());
});

it("keeps the switch demonstrations behind Show me how", async () => {
  render(<Shell />);
  await screen.findByRole("heading", { name: "Head switch" });
  open("Head switch");
  const how = screen.getByRole("button", { name: "Show me how" });
  const editor = how.closest("fieldset")!;
  expect(how).toHaveAttribute("aria-expanded", "false");
  expect(within(editor).queryByRole("button", { name: /^Show me how: / })).toBeNull();
  fireEvent.click(how);
  expect(within(editor).getByRole("button", { name: "Hide how-to" })).toHaveAttribute("aria-expanded", "true");
  expect(within(editor).getAllByRole("button", { name: /^Show me how: / })).toHaveLength(2);
});

it("shows hold timing computed from the interval", async () => {
  render(<Shell />);
  await screen.findByRole("heading", { name: "Head switch" });
  open("Head switch");
  const holds = screen.getByRole("list", { name: "Hold" });
  expect(within(holds).getAllByRole("button").map((tile) => tile.getAttribute("aria-label"))).toEqual([
    "Hold 1 s: Next",
    "Hold 2 s: Stop scanning",
    "Add a hold for 3 s to Head switch",
  ]);
  expect(within(holds).getByRole("button", { name: "Add a hold for 3 s to Head switch" })).toHaveTextContent("+ Add a hold for 3 s");
  fireEvent.click(screen.getAllByRole("button", { name: "More options" })[0]);
  const interval = screen.getByRole("group", { name: "Hold action interval" });
  expect(within(interval).getByRole("status", { name: "Hold action interval" })).toHaveTextContent("1 s");
  for (let i = 0; i < 20; i++) {
    fireEvent.click(within(interval).getByRole("button", { name: "Increase hold action interval by 0.05 seconds" }));
    await waitFor(() => expect(current.settings.holdIntervalMs).toBe(1050 + i * 50));
  }
  expect(within(interval).getByRole("status", { name: "Hold action interval" })).toHaveTextContent("2 s");
  await screen.findByRole("button", { name: "Hold 2 s: Next" });
  expect(screen.getByRole("button", { name: "Hold 4 s: Stop scanning" })).toBeTruthy();
  await screen.findByText("Holding any switch for 8 s resets the scan.");
});
it("preserves failed switch edits until a retry succeeds", async () => {
  render(<Shell />);
  await screen.findByRole("heading", { name: "Head switch" });
  open("Head switch");
  nextCall("save_switches", () => Promise.reject("Disk full"));
  fireEvent.change(screen.getByLabelText("Name for Space"), {
    target: { value: "New name" },
  });
  await screen.findByText("Disk full");
  expect(screen.getByLabelText("Name for Space")).toHaveValue("New name");
  expect(screen.getByText("Switch assignments have unsaved changes.")).toBeTruthy();
  fireEvent.click(screen.getByRole("button", { name: "Retry save" }));
  await waitFor(() =>
    expect(current.settings.bindings[0].name).toBe("New name"),
  );
});
it("does not reuse an old learned key when starting another capture", async () => {
  current = { ...current, capture: { active: false, key: "F2", error: null } };
  render(<Shell />);
  await screen.findByRole("heading", { name: "Head switch" });
  open("Head switch");
  fireEvent.click(
    screen.getByRole("button", { name: "Change key for Head switch" }),
  );
  await screen.findByRole("button", { name: "Cancel capture" });
  expect(current.settings.bindings[0].key).toBe("Space");
  event({ ...current, capture: { active: false, key: "F3", error: null } });
  await waitFor(() => expect(current.settings.bindings[0].key).toBe("F3"));
});
it("cancels learning when the panel unmounts and retains pending edits", async () => {
  const view = render(<Shell />);
  await screen.findByRole("heading", { name: "Head switch" });
  open("Head switch");
  fireEvent.click(
    screen.getByRole("button", { name: "Change key for Head switch" }),
  );
  await screen.findByRole("button", { name: "Cancel capture" });
  view.rerender(<Shell visible={false} />);
  await waitFor(() =>
    expect(mocks.invoke).toHaveBeenCalledWith("cancel_switch_capture"),
  );
  expect(current.capture.active).toBe(false);
});
it("holds focus in a modal and swallows keys while learning", async () => {
  render(<Shell />);
  await screen.findByRole("heading", { name: "Head switch" });
  open("Head switch");
  fireEvent.click(
    screen.getByRole("button", { name: "Change key for Head switch" }),
  );
  const dialog = await screen.findByRole("dialog", {
    name: "Press and release your switch",
  });
  expect(document.activeElement).toBe(dialog);
  expect(screen.getByText(/Learning your switch for Head switch/)).toBeTruthy();
  const up = new KeyboardEvent("keyup", { key: " ", bubbles: true, cancelable: true });
  screen.getByRole("button", { name: "Cancel capture" }).dispatchEvent(up);
  expect(up.defaultPrevented).toBe(true);
  expect(mocks.invoke).not.toHaveBeenCalledWith("cancel_switch_capture");
  event({ ...current, capture: { active: false, key: "F3", error: null } });
  await waitFor(() => expect(screen.queryByRole("dialog")).toBeNull());
  await waitFor(() => expect(current.settings.bindings[0].key).toBe("F3"));
});
it.each(["learned", "cancelled"])("returns focus to Learn key after capture is %s", async (outcome) => {
  render(<Shell />);
  await screen.findByRole("heading", { name: "Head switch" });
  open("Head switch");
  const learn = screen.getByRole("button", { name: "Change key for Head switch" });
  learn.focus(); fireEvent.click(learn);
  await screen.findByRole("dialog", { name: "Press and release your switch" });
  expect(learn).toBeDisabled();
  current = { ...current, capture: { active: false, key: outcome === "learned" ? "F3" : null, error: null } };
  await act(async () => event(current));
  await waitFor(() => { expect(learn).toBeEnabled(); expect(learn).toHaveFocus(); });
});
it("keeps a refused capture's error on its own row and releases the target", async () => {
  render(<Shell />);
  await screen.findByRole("heading", { name: "Head switch" });
  open("Head switch");
  nextCall("begin_switch_capture", () => Promise.reject("Focus Switchify PC before learning a switch."));
  fireEvent.click(
    screen.getByRole("button", { name: "Change key for Head switch" }),
  );
  await screen.findByText("Focus Switchify PC before learning a switch.");
  expect(screen.queryByRole("dialog")).toBeNull();
  // A later view carrying a remembered key must not land on the refused row.
  event({ ...current, capture: { active: false, key: "F9", error: null } });
  await waitFor(() => expect(mocks.invoke.mock.calls.filter(([c]) => c === "save_switches")).toHaveLength(0));
  expect(current.settings.bindings[0].key).toBe("Space");
  fireEvent.click(screen.getByRole("button", { name: "Close Head switch" }));
  fireEvent.click(screen.getByRole("button", { name: "Add switch" }));
  await screen.findByRole("dialog");
  expect(screen.queryByText("Focus Switchify PC before learning a switch.")).toBeNull();
});
it("returns focus to the row after Done and to Add switch after saving a new one", async () => {
  render(<Shell />);
  await screen.findByRole("heading", { name: "Head switch" });
  open("Head switch");
  fireEvent.click(screen.getByRole("button", { name: "Done" }));
  expect(document.activeElement).toBe(screen.getByRole("button", { name: "Edit Head switch" }));
  fireEvent.click(screen.getByRole("button", { name: "Add switch" }));
  await screen.findByRole("dialog");
  // The backend reports the finished capture from then on, including in the save reply.
  current = { ...current, capture: { active: false, key: "Enter", error: null } };
  event(current);
  await screen.findByText("Enter");
  fireEvent.change(screen.getByLabelText("New switch name"), { target: { value: "Foot" } });
  fireEvent.click(screen.getByRole("button", { name: "Save switch" }));
  await waitFor(() => expect(current.settings.bindings).toHaveLength(2));
  expect(document.activeElement).toBe(screen.getByRole("button", { name: "Add switch" }));
});
it("rejects a duplicate learned onto an existing switch and says so on that row", async () => {
  render(<Shell />);
  await screen.findByRole("heading", { name: "Head switch" });
  fireEvent.click(screen.getByRole("button", { name: "Add switch" }));
  await screen.findByRole("dialog");
  current = { ...current, capture: { active: false, key: "Enter", error: null } };
  event(current);
  await screen.findByText("Enter");
  fireEvent.change(screen.getByLabelText("New switch name"), { target: { value: "Foot" } });
  fireEvent.click(screen.getByRole("button", { name: "Save switch" }));
  await waitFor(() => expect(current.settings.bindings).toHaveLength(2));
  fireEvent.click(await screen.findByRole("button", { name: "Edit Foot" }));
  fireEvent.click(screen.getByRole("button", { name: "Change key for Foot" }));
  await screen.findByRole("dialog");
  event({ ...current, capture: { active: false, key: "Space", error: null } });
  await screen.findByText("That key already belongs to another switch.");
  expect(current.settings.bindings[1].key).toBe("Enter");
  expect(screen.getByLabelText("Change key for Foot").getAttribute("aria-describedby")).toBeTruthy();
});
it("announces an unavailable key in the collapsed row", async () => {
  render(<Shell />);
  await screen.findByRole("heading", { name: "Head switch" });
  event({ ...current, unavailableKeys: ["Space"] });
  await screen.findByText(/unavailable on this computer/);
});
it("keeps focus in the draft when another switch is removed while adding", async () => {
  render(<Shell />);
  await screen.findByRole("heading", { name: "Head switch" });
  fireEvent.click(screen.getByRole("button", { name: "Add switch" }));
  await screen.findByRole("dialog");
  current = { ...current, capture: { active: false, key: "Enter", error: null } };
  event(current);
  await screen.findByText("Enter");
  fireEvent.click(screen.getByRole("button", { name: "Remove Head switch" }));
  fireEvent.click(screen.getByRole("button", { name: "Remove switch" }));
  await waitFor(() => expect(current.settings.bindings).toHaveLength(0));
  await waitFor(() => expect(document.activeElement).toBe(screen.getByLabelText("New switch name")));
});
it("lists remote switches with local ones and edits them in place", async () => {
  render(<Shell />);
  await revealMobile();
  await screen.findByRole("heading", { name: "Remote switch 1" });
  expect(screen.getByText("Remote 1")).toBeTruthy();
  open("Remote switch 1");
  expect(screen.queryByRole("button", { name: /^(Change|Learn) key for/ })).toBeNull();
  fireEvent.change(screen.getByLabelText("Normal action for Remote switch 1"), { target: { value: "next" } });
  await waitFor(() => expect(remote.slots[0].pressAction).toBe("next"));
  fireEvent.change(screen.getByLabelText("Name for Remote 1"), { target: { value: "Chin" } });
  await waitFor(() => expect(remote.slots[0].name).toBe("Chin"));
  await screen.findByRole("heading", { name: "Chin" });
  fireEvent.click(screen.getByRole("button", { name: "Add a hold for 1 s to Chin" }));
  await waitFor(() => expect(remote.slots[0].holdActions).toEqual(["next"]));
  expect(mocks.invoke.mock.calls.some(([c]) => c === "save_switches")).toBe(false);
});
it("adds a remote switch into the next free slot and can move it", async () => {
  render(<Shell />);
  await revealMobile();
  await screen.findByRole("heading", { name: "Remote switch 1" });
  fireEvent.click(screen.getByRole("button", { name: "Add remote switch" }));
  expect(screen.queryByRole("dialog")).toBeNull();
  // Suggested a name no switch has: one local and one remote are saved.
  expect(screen.getByRole("textbox", { name: "New switch name" })).toHaveValue("Switch 3");
  const slot = screen.getByLabelText("Remote switch number for Switch 3");
  expect(slot).toHaveValue("1");
  fireEvent.change(slot, { target: { value: "3" } });
  fireEvent.click(screen.getByRole("button", { name: "Save switch" }));
  await waitFor(() => expect(remote.slots[3].pressAction).toBe("select"));
  expect(remote.slots[3].name).toBe("Switch 3");
  expect(remote.slots[1].pressAction).toBeNull();
  await screen.findByRole("heading", { name: "Switch 3" });
  open("Switch 3");
  fireEvent.change(screen.getByLabelText("Remote switch number for Switch 3"), { target: { value: "1" } });
  await waitFor(() => expect(remote.slots[1].pressAction).toBe("select"));
  expect(remote.slots[3].pressAction).toBeNull();
  expect(screen.getByRole("button", { name: "Close Switch 3" })).toBeTruthy();
  expect(document.activeElement).toBe(screen.getByRole("button", { name: "Close Switch 3" }));
});
it("removes a remote switch and surfaces a failed remote save with retry", async () => {
  render(<Shell />);
  await revealMobile();
  await screen.findByRole("heading", { name: "Remote switch 1" });
  mocks.invoke.mockImplementationOnce(async () => {
    throw "Remote save failed";
  });
  fireEvent.click(screen.getByRole("button", { name: "Remove Remote switch 1" }));
  fireEvent.click(screen.getByRole("button", { name: "Remove switch" }));
  await screen.findByText(/Could not remove the switch/);
  expect(remote.slots[0].pressAction).toBe("select");
  expect(screen.getByRole("heading", { name: "Remote switch 1" })).toBeInTheDocument();
  fireEvent.click(screen.getByRole("button", { name: "Remove switch" }));
  await waitFor(() => expect(remote.slots[0].pressAction).toBeNull());
  expect(screen.queryByRole("heading", { name: "Remote switch 1" })).toBeNull();
});

const entryCalls = () =>
  mocks.invoke.mock.calls.filter(([command]) => command === "set_switch_keyboard_entry").map(([, args]) => args.active);
const paused = () => waitFor(() => expect(current.keyboardEntry).toBe(true));
const resumed = () => waitFor(() => expect(current.keyboardEntry).toBe(false));
// Lets queued commands and effects run, to show that nothing else is sent.
const settle = () => act(async () => { await new Promise((resolve) => setTimeout(resolve, 20)); });
// Pause listening belongs to the tray and Home; the switch editor never touches it.
const expectListeningUntouched = () =>
  expect(mocks.invoke).not.toHaveBeenCalledWith("set_switch_keys_released", expect.anything());
// Learning starts once queued commands, such as a resume, have run; a key
// sent before then would be overtaken by the start.
const learning = async () => {
  await screen.findByRole("dialog", { name: "Press and release your switch" });
  await waitFor(() => expect(mocks.invoke).toHaveBeenCalledWith("begin_switch_capture"));
  await settle();
};
const holdMs = initial.resumeHoldMs;
const pausedNote = "Switches paused while you name this switch.";
const keptNote = "Your switches are on, so their keys will not type here.";
const leftOverNote = "Switches are paused for typing.";
// Renders Switches once its switches have loaded and can be edited.
async function renderLoaded(ui: ReactElement) {
  const view = render(ui);
  await waitFor(() => expect(screen.getByRole("button", { name: "Add switch" })).toBeEnabled());
  return view;
}
const withSwitches = (keys: string[]) => {
  current.settings.bindings = keys.map((key) => ({ id: key, name: `Switch on ${key}`, key, pressAction: "select", holdActions: [] }));
};
// Moves focus into or out of a name field, as a click or Tab would.
const nameField = (label = "Name for Space") => screen.getByRole<HTMLInputElement>("textbox", { name: label });
const enterName = (label?: string) => act(() => { nameField(label).focus(); });
const leaveName = (label?: string) => act(() => { nameField(label).blur(); });
// Opens a switch's editor and goes into its name field.
async function editName(row = "Head switch", label = "Name for Space") {
  fireEvent.click(await screen.findByRole("button", { name: `Edit ${row}` }));
  enterName(label);
  return nameField(label);
}
// The backend ends a pause when the window loses focus, which this page may
// not hear about: the window is out of focus while its view arrives.
function backendEndsPauseOutOfFocus() {
  const hasFocus = vi.spyOn(document, "hasFocus").mockReturnValue(false);
  event({ ...current, keyboardEntry: false });
  hasFocus.mockRestore();
}
// Holds a key for the resume time, then releases it.
function hold(target: Element, init: { key: string; code: string }, ms = holdMs) {
  vi.useFakeTimers({ toFake: ["setTimeout", "clearTimeout"] });
  try {
    fireEvent.keyDown(target, init);
    act(() => { vi.advanceTimersByTime(ms); });
  } finally {
    vi.useRealTimers();
  }
  fireEvent.keyUp(target, init);
}

it("suggests the next free switch name", () => {
  expect(suggestedName([])).toBe("Switch 1");
  expect(suggestedName(["Head"])).toBe("Switch 2");
  expect(suggestedName(["Head", "Switch 3"])).toBe("Switch 4");
  expect(suggestedName([" Switch 2 "])).toBe("Switch 3");
  // An unnamed remote switch still counts.
  expect(suggestedName(["Head", ""])).toBe("Switch 3");
});

it("leaves switches on while an editor is open, and pauses them only while the name has focus", async () => {
  await renderLoaded(<Shell />);
  fireEvent.click(await screen.findByRole("button", { name: "Edit Head switch" }));
  // A switch user changing what a switch does keeps their switches.
  fireEvent.change(screen.getByLabelText("Normal action for Head switch"), { target: { value: "next" } });
  await waitFor(() => expect(current.settings.bindings[0].pressAction).toBe("next"));
  await settle();
  expect(entryCalls()).toEqual([]);
  expect(screen.queryByText(pausedNote)).toBeNull();
  enterName();
  await paused();
  expect(await screen.findByText(pausedNote)).toBeTruthy();
  expect(screen.getByRole("button", { name: "Change key for Head switch" })).toBeEnabled();
  fireEvent.change(nameField(), { target: { value: "Big blue switch" } });
  await waitFor(() => expect(current.settings.bindings[0].name).toBe("Big blue switch"));
  leaveName();
  await resumed();
  expect(screen.queryByText(pausedNote)).toBeNull();
  expect(screen.queryByText(leftOverNote)).toBeNull();
  enterName();
  await paused();
  fireEvent.click(screen.getByRole("button", { name: "Done" }));
  await resumed();
  expect(entryCalls()).toEqual([true, false, true, false]);
  expectListeningUntouched();
});

it("pauses a new switch once its key is learned and its name takes focus, and resumes on Save", async () => {
  await renderLoaded(<Shell />);
  fireEvent.click(await screen.findByRole("button", { name: "Add switch" }));
  await screen.findByRole("button", { name: "Cancel capture" });
  await settle();
  expect(entryCalls()).toEqual([]);
  event({ ...current, capture: { active: false, key: "Enter", error: null } });
  await waitFor(() => expect(nameField("New switch name")).toHaveFocus());
  await paused();
  expect(screen.getByText(pausedNote)).toBeTruthy();
  fireEvent.click(screen.getByRole("button", { name: "Save switch" }));
  await waitFor(() => expect(current.settings.bindings).toHaveLength(2));
  expect(current.settings.bindings[1]).toMatchObject({ name: "Switch 3", key: "Enter" });
  await resumed();
  expect(entryCalls()).toEqual([true, false]);
  expectListeningUntouched();
});

it("gives switches back while a discard is asked, so it can be answered with them", async () => {
  await renderLoaded(<Shell />);
  fireEvent.click(await screen.findByRole("button", { name: "Add switch" }));
  await screen.findByRole("button", { name: "Cancel capture" });
  event({ ...current, capture: { active: false, key: "Enter", error: null } });
  await paused();
  fireEvent.change(nameField("New switch name"), { target: { value: "Second switch" } });
  expect(screen.getByText("Enter", { selector: "kbd" })).toBeTruthy();
  // The question takes focus from the name.
  fireEvent.click(screen.getByRole("button", { name: "Cancel new switch" }));
  await resumed();
  fireEvent.click(within(screen.getByRole("alertdialog")).getByRole("button", { name: "Keep switch" }));
  // Focus goes back to the name, so switches pause again.
  await waitFor(() => expect(nameField("New switch name")).toHaveFocus());
  await paused();
  fireEvent.click(screen.getByRole("button", { name: "Cancel new switch" }));
  await resumed();
  fireEvent.click(screen.getByRole("button", { name: "Discard switch" }));
  await settle();
  expect(current.settings.bindings).toHaveLength(1);
  expect(entryCalls()).toEqual([true, false, true, false]);
  expectListeningUntouched();
});

it("resumes when Tab leaves the name field", async () => {
  await renderLoaded(<Shell />);
  const name = await editName();
  await paused();
  // A Tab switch's press acts as Tab does: focus moves on, ending the pause.
  fireEvent.keyDown(name, { key: "Tab", code: "Tab" });
  leaveName();
  await resumed();
  expect(entryCalls()).toEqual([true, false]);
});

it("resumes when the editor is collapsed with its row button, without a recovery banner", async () => {
  await renderLoaded(<Shell />);
  await editName();
  await paused();
  fireEvent.click(screen.getByRole("button", { name: "Close Head switch" }));
  expect(screen.queryByText(leftOverNote)).toBeNull();
  await resumed();
  expect(screen.queryByText(leftOverNote)).toBeNull();
});

it("never offers the recovery banner for a pause this editor owns or has on its way", async () => {
  let finish: (() => void) | undefined;
  nextCall("set_switch_keyboard_entry", () => new Promise((resolve) => {
    finish = () => { current = { ...current, keyboardEntry: true }; resolve(current); };
  }));
  await renderLoaded(<Shell />);
  await editName();
  await waitFor(() => expect(finish).toBeDefined());
  // Out of the field while the pause is still on its way.
  leaveName();
  await settle();
  expect(screen.queryByText(leftOverNote)).toBeNull();
  await act(async () => finish!());
  expect(screen.queryByText(leftOverNote)).toBeNull();
  await resumed();
  expect(screen.queryByText(leftOverNote)).toBeNull();
  expect(entryCalls()).toEqual([true, false]);
});

it("resumes when Switches unmounts, including while the pause is still on its way", async () => {
  let finish: (() => void) | undefined;
  nextCall("set_switch_keyboard_entry", () => new Promise((resolve) => {
    finish = () => { current = { ...current, keyboardEntry: true }; resolve(current); };
  }));
  const view = await renderLoaded(<Shell />);
  await editName();
  await waitFor(() => expect(finish).toBeDefined());
  view.rerender(<Shell visible={false} />);
  await act(async () => finish!());
  await resumed();
  expect(entryCalls()).toEqual([true, false]);
  // Once settled, a plain unmount resumes too.
  view.rerender(<Shell />);
  await editName();
  await paused();
  view.unmount();
  await resumed();
  expect(entryCalls()).toEqual([true, false, true, false]);
  expectListeningUntouched();
});

it.each([
  "Finish practice before typing with the keyboard.",
  "Focus Switchify PC before typing with the keyboard.",
  "Stop forwarding on Remote before typing with the keyboard.",
])("keeps switches on and the name draft when the pause is refused: %s", async (reason) => {
  nextCall("set_switch_keyboard_entry", () => Promise.reject(reason));
  await renderLoaded(<Shell />);
  await editName();
  expect(await screen.findByText(`Your switches are still on. ${reason}`)).toBeTruthy();
  // Said once, beside the name, and not asked again on its own.
  expect(screen.getAllByText(reason, { exact: false })).toHaveLength(1);
  await settle();
  expect(entryCalls()).toEqual([true]);
  expect(current.keyboardEntry).toBeFalsy();
  expect(nameField()).toHaveValue("Head switch");
  expect(screen.getByRole("button", { name: "Change key for Head switch" })).toBeEnabled();
  // Asked again when chosen, back in the name field.
  fireEvent.click(screen.getByRole("button", { name: "Pause switches to type" }));
  await paused();
  expect(nameField()).toHaveFocus();
  expect(entryCalls()).toEqual([true, true]);
  expectListeningUntouched();
});

it("tries a refused pause again when the window regains focus", async () => {
  nextCall("set_switch_keyboard_entry", () => Promise.reject("Focus Switchify PC before typing with the keyboard."));
  await renderLoaded(<Shell />);
  await editName();
  await screen.findByText(/Your switches are still on/);
  fireEvent.blur(window);
  fireEvent.focus(window);
  await paused();
  expect(entryCalls()).toEqual([true, true]);
});

it("keeps its way out in place when focus moves to it, so it can be chosen", async () => {
  await renderLoaded(<Shell />);
  await editName();
  await paused();
  // Moving to the button takes focus from the name, which ends the pause.
  const keep = screen.getByRole("button", { name: "Use my switches to type" });
  act(() => { keep.focus(); });
  await resumed();
  expect(screen.getByRole("button", { name: "Use my switches to type" })).toBe(keep);
  fireEvent.click(keep);
  expect(await screen.findByText(keptNote)).toBeTruthy();
  enterName();
  await settle();
  expect(entryCalls()).toEqual([true, false]);
});

it("undoes switch taps that replaced the suggested name when a switch is then held", async () => {
  await renderLoaded(<Shell />);
  fireEvent.click(await screen.findByRole("button", { name: "Add switch" }));
  await screen.findByRole("button", { name: "Cancel capture" });
  event({ ...current, capture: { active: false, key: "Enter", error: null } });
  await paused();
  // Paused here too, not only in the backend: switch keys now reach the field.
  await screen.findByText(pausedNote);
  const name = nameField("New switch name");
  expect(name).toHaveValue("Switch 3");
  // A switch user taps Space, which replaces the selected suggestion, then holds it.
  fireEvent.keyDown(name, { key: " ", code: "Space" });
  fireEvent.change(name, { target: { value: " " } });
  fireEvent.keyUp(name, { key: " ", code: "Space" });
  fireEvent.keyDown(name, { key: " ", code: "Space" });
  fireEvent.change(name, { target: { value: "  " } });
  fireEvent.keyUp(name, { key: " ", code: "Space" });
  hold(name, { key: " ", code: "Space" });
  await resumed();
  expect(name).toHaveValue("Switch 3");
});

it("keeps a paste or other edit made without keys when a switch is then held", async () => {
  await renderLoaded(<Shell />);
  const name = await editName();
  await paused();
  await screen.findByText(pausedNote);
  // A paste from the context menu: an edit with no key behind it.
  fireEvent.input(name, { target: { value: "Pasted name" } });
  hold(name, { key: " ", code: "Space" });
  await resumed();
  expect(name).toHaveValue("Pasted name");
});

it("keeps what was typed with other keys when a switch is then held", async () => {
  await renderLoaded(<Shell />);
  const name = await editName();
  await paused();
  fireEvent.keyDown(name, { key: "q", code: "KeyQ" });
  fireEvent.change(name, { target: { value: "Head switch q" } });
  hold(name, { key: " ", code: "Space" });
  await resumed();
  expect(name).toHaveValue("Head switch q");
});

it("lets switch users keep their switches for this editor, and pause again by choice", async () => {
  await renderLoaded(<Shell />);
  await editName();
  await paused();
  fireEvent.click(screen.getByRole("button", { name: "Use my switches to type" }));
  await resumed();
  expect(screen.getByText(keptNote)).toBeTruthy();
  // The choice holds through focus changes while this editor is open.
  fireEvent.blur(window);
  fireEvent.focus(window);
  leaveName();
  enterName();
  await settle();
  expect(entryCalls()).toEqual([true, false]);
  fireEvent.click(screen.getByRole("button", { name: "Pause switches to type" }));
  await paused();
  fireEvent.click(screen.getByRole("button", { name: "Use my switches to type" }));
  await resumed();
  // A newly opened editor pauses again.
  fireEvent.click(screen.getByRole("button", { name: "Done" }));
  await editName();
  await paused();
  expect(entryCalls()).toEqual([true, false, true, false, true]);
  expectListeningUntouched();
});

it("resumes when a held switch is released, and undoes what it typed", async () => {
  await renderLoaded(<Shell />);
  const name = await editName();
  await paused();
  expect(screen.getByText(/or hold a switch for 3 s and release it/)).toBeTruthy();
  vi.useFakeTimers({ toFake: ["setTimeout", "clearTimeout"] });
  try {
    // A tap types as normal.
    fireEvent.keyDown(name, { code: "Space", key: " " });
    act(() => { vi.advanceTimersByTime(holdMs - 1); });
    fireEvent.keyUp(name, { code: "Space", key: " " });
    act(() => { vi.advanceTimersByTime(holdMs); });
    // A key no switch uses never resumes, however long it is held.
    fireEvent.keyDown(name, { code: "KeyQ", key: "q" });
    act(() => { vi.advanceTimersByTime(holdMs * 2); });
    fireEvent.keyUp(name, { code: "KeyQ", key: "q" });
    // Held: the press types and repeats as a key does until the hold time.
    fireEvent.keyDown(name, { code: "Space", key: " " });
    fireEvent.change(name, { target: { value: "Head switch " } });
    expect(fireEvent.keyDown(name, { code: "Space", key: " ", repeat: true })).toBe(true);
    act(() => { vi.advanceTimersByTime(holdMs); });
  } finally {
    vi.useRealTimers();
  }
  // Long enough: the editor says to release, repeats stop, and switches
  // stay paused until the release.
  expect(await screen.findByText("Release the switch to use your switches.")).toBeTruthy();
  expect(fireEvent.keyDown(name, { code: "Space", key: " ", repeat: true })).toBe(false);
  await settle();
  expect(entryCalls()).toEqual([true]);
  expect(current.keyboardEntry).toBe(true);
  // The release resumes, is swallowed, and puts the name back.
  expect(fireEvent.keyUp(name, { code: "Space", key: " " })).toBe(false);
  await resumed();
  expect(name).toHaveValue("Head switch");
  // Later taps are ordinary again.
  expect(fireEvent.keyDown(name, { code: "Space", key: " " })).toBe(true);
  expect(fireEvent.keyUp(name, { code: "Space", key: " " })).toBe(true);
  await waitFor(() => expect(current.settings.bindings[0].name).toBe("Head switch"));
  expect(screen.getByText(keptNote)).toBeTruthy();
  expect(entryCalls()).toEqual([true, false]);
});

it("never puts the name back again after a hold has resumed", async () => {
  await renderLoaded(<Shell />);
  const name = await editName();
  await paused();
  hold(name, { code: "Space", key: " " });
  await resumed();
  // The scanning keyboard then types, and focus moves on: nothing typed is
  // wiped.
  fireEvent.change(name, { target: { value: "Head switch two" } });
  fireEvent.blur(window);
  fireEvent.focus(window);
  await waitFor(() => expect(current.settings.bindings[0].name).toBe("Head switch two"));
  await settle();
  expect(name).toHaveValue("Head switch two");
});

it("does not resume from a hold once the pause has ended another way", async () => {
  await renderLoaded(<Shell />);
  const name = await editName();
  await paused();
  vi.useFakeTimers({ toFake: ["setTimeout", "clearTimeout"] });
  try {
    fireEvent.keyDown(name, { code: "Space", key: " " });
    fireEvent.change(name, { target: { value: "Head switch " } });
    // Done is chosen with the mouse while Space is still held.
    fireEvent.click(screen.getByRole("button", { name: "Done" }));
    vi.useRealTimers();
    await resumed();
    vi.useFakeTimers({ toFake: ["setTimeout", "clearTimeout"] });
    act(() => { vi.advanceTimersByTime(holdMs); });
  } finally {
    vi.useRealTimers();
  }
  await settle();
  // The press typed as normal, and nothing was asked of the backend.
  expect(current.settings.bindings[0].name).toBe("Head switch ");
  expect(entryCalls()).toEqual([true, false]);
});

it.each([
  ["A", { key: "a", code: "KeyA" }, undefined],
  ["7", { key: "7", code: "Digit7" }, undefined],
  ["F13", { key: "F13", code: "F13" }, undefined],
  // AZERTY on Windows: the key beside Tab is saved as A.
  ["A", { key: "a", code: "KeyQ" }, "windows"],
  // Keypad Enter is Enter on Windows.
  ["Enter", { key: "Enter", code: "NumpadEnter" }, "windows"],
  // macOS saves keys by position: on AZERTY that key is Q.
  ["Q", { key: "a", code: "KeyQ" }, "macos"],
] as const)("resumes when the switch on %s is held anywhere in the window (%o, %s)", async (key, init, platform) => {
  withSwitches(["Space", key]);
  await renderLoaded(<Shell platform={platform} />);
  await editName("Switch on Space");
  await paused();
  hold(document.body, init);
  await resumed();
  expect(nameField()).toHaveValue("Switch on Space");
});

it("ignores unassigned keys held while paused", async () => {
  withSwitches(["Space"]);
  await renderLoaded(<Shell platform="macos" />);
  await editName("Switch on Space");
  await paused();
  // Enter, which no switch uses; a key with no code; and on macOS the key
  // beside Tab on AZERTY, which is Q there, not A.
  hold(document.body, { code: "Enter", key: "Enter" }, holdMs * 2);
  hold(document.body, { code: "", key: "Unidentified" }, holdMs * 2);
  await settle();
  expect(current.keyboardEntry).toBe(true);
  expect(entryCalls()).toEqual([true]);
});

it("pauses only when asked while a gamepad switch is saved, and a keyboard switch can still resume", async () => {
  withSwitches(["Space", "Gamepad1"]);
  await renderLoaded(<Shell />);
  await editName("Switch on Space");
  await settle();
  // Gamepad switches would stop too and cannot be held to resume.
  expect(entryCalls()).toEqual([]);
  expect(screen.getByText(/because your gamepad switches would stop too/)).toBeTruthy();
  fireEvent.click(screen.getByRole("button", { name: "Pause switches to type" }));
  await paused();
  expect(nameField()).toHaveFocus();
  hold(nameField(), { key: " ", code: "Space" });
  await resumed();
  expect(screen.getByText(keptNote)).toBeTruthy();
  // A newly opened editor waits to be asked again.
  fireEvent.click(screen.getByRole("button", { name: "Done" }));
  await editName("Switch on Space");
  await settle();
  expect(entryCalls()).toEqual([true, false]);
});

it("resumes when the window loses focus and pauses again when it returns", async () => {
  await renderLoaded(<Shell />);
  await editName();
  await paused();
  fireEvent.blur(window);
  await resumed();
  fireEvent.focus(window);
  await paused();
  // The backend ends the pause itself when the window is hidden or loses
  // focus, which this window may not hear about. Switches stay on until the
  // window regains focus.
  backendEndsPauseOutOfFocus();
  await settle();
  expect(current.keyboardEntry).toBe(false);
  expect(screen.getByText(keptNote)).toBeTruthy();
  fireEvent.focus(window);
  await paused();
  fireEvent.blur(window);
  await resumed();
  // In the background, a backend resume is left alone.
  event({ ...current, keyboardEntry: false });
  await settle();
  expect(entryCalls()).toEqual([true, false, true, false, true, false]);
  expectListeningUntouched();
});

it("still resumes after a stale view says switches were not paused", async () => {
  const view = await renderLoaded(<Shell />);
  await editName();
  await paused();
  // A view sent before the pause lands after its reply, then the pause's own.
  event({ ...current, keyboardEntry: false });
  event({ ...current, keyboardEntry: true });
  await settle();
  fireEvent.click(screen.getByRole("button", { name: "Done" }));
  await resumed();
  expect(screen.queryByText(leftOverNote)).toBeNull();
  // And on leaving Switches. Opening an editor is done in this window, so
  // its name pauses straight away.
  await editName();
  await paused();
  event({ ...current, keyboardEntry: false });
  event({ ...current, keyboardEntry: true });
  await settle();
  view.rerender(<Shell visible={false} />);
  await resumed();
  expectListeningUntouched();
});

it("pauses again at once when a pause ends while the window still has focus", async () => {
  await renderLoaded(<Shell />);
  await editName();
  await paused();
  // Not a focus loss: a stale reply, or the runtime starting again.
  event({ ...current, keyboardEntry: false });
  await paused();
  expect(screen.queryByText(keptNote)).toBeNull();
  expect(entryCalls()).toEqual([true, true]);
});

it("pauses a new remote switch's name straight away", async () => {
  await renderLoaded(<Shell />);
  await revealMobile();
  fireEvent.click(screen.getByRole("button", { name: "Add remote switch" }));
  enterName("New switch name");
  await paused();
  fireEvent.click(screen.getByRole("button", { name: "Save switch" }));
  await resumed();
});

it("keeps a pause owned until its resume lands when Switches closes", async () => {
  let finish: (() => void) | undefined;
  // Switches and what Home reads, sharing one controller as the app does.
  function WithHome({ visible }: { visible: boolean }) {
    const switches = useSwitches();
    const leftOver = useTypingPauseLeftOver(!!switches.state?.keyboardEntry);
    return <>{visible && <SwitchesSection controller={switches} />}<p>{leftOver ? "left over" : "not left over"}</p></>;
  }
  const view = await renderLoaded(<WithHome visible />);
  await editName();
  await paused();
  await screen.findByText(pausedNote);
  expect(screen.getByText("not left over")).toBeTruthy();
  nextCall("set_switch_keyboard_entry", () => new Promise((resolve) => {
    finish = () => { current = { ...current, keyboardEntry: false }; resolve(current); };
  }));
  view.rerender(<WithHome visible={false} />);
  await waitFor(() => expect(finish).toBeDefined());
  await settle();
  // The resume is on its way: Home must not offer it as left behind.
  expect(screen.getByText("not left over")).toBeTruthy();
  await act(async () => finish!());
  await settle();
  expect(screen.getByText("not left over")).toBeTruthy();
  // A pause no one owns is left behind.
  event({ ...current, keyboardEntry: true });
  expect(await screen.findByText("left over")).toBeTruthy();
});

it("keeps its claim while a resume it sent is on its way when Switches closes", async () => {
  let finish: (() => void) | undefined;
  function WithHome({ visible }: { visible: boolean }) {
    const switches = useSwitches();
    const leftOver = useTypingPauseLeftOver(!!switches.state?.keyboardEntry);
    return <>{visible && <SwitchesSection controller={switches} />}<p>{leftOver ? "left over" : "not left over"}</p></>;
  }
  const view = await renderLoaded(<WithHome visible />);
  await editName();
  await paused();
  await screen.findByText(pausedNote);
  nextCall("set_switch_keyboard_entry", () => new Promise((resolve) => {
    finish = () => { current = { ...current, keyboardEntry: false }; resolve(current); };
  }));
  // Leaving the name sends the resume; Switches closes before it lands.
  leaveName();
  await waitFor(() => expect(finish).toBeDefined());
  view.rerender(<WithHome visible={false} />);
  await settle();
  expect(screen.getByText("not left over")).toBeTruthy();
  await act(async () => finish!());
  await settle();
  expect(screen.getByText("not left over")).toBeTruthy();
  expect(entryCalls()).toEqual([true, false]);
});

it("ends a pause left behind before learning a key", async () => {
  current.keyboardEntry = true;
  await renderLoaded(<Shell />);
  fireEvent.click(await screen.findByRole("button", { name: "Edit Head switch" }));
  fireEvent.click(screen.getByRole("button", { name: "Change key for Head switch" }));
  await learning();
  const commands = mocks.invoke.mock.calls.map(([command, args]) => command === "set_switch_keyboard_entry" ? `entry ${args.active}` : command);
  expect(commands.indexOf("entry false")).toBeGreaterThan(-1);
  expect(commands.indexOf("entry false")).toBeLessThan(commands.indexOf("begin_switch_capture"));
  expect(current.keyboardEntry).toBe(false);
});

it("leaves a pause it did not start alone when a switch is held there", async () => {
  // A gamepad switch is saved, so this editor does not pause by itself.
  withSwitches(["Space", "Gamepad1"]);
  current.keyboardEntry = true;
  await renderLoaded(<Shell />);
  const name = await editName("Switch on Space");
  await settle();
  hold(name, { key: " ", code: "Space" });
  await settle();
  expect(entryCalls()).toEqual([]);
  expect(name).toHaveValue("Switch on Space");
  expect(screen.queryByText(keptNote)).toBeNull();
});

it("never loses the pause it holds when focus goes out, in and out again", async () => {
  await renderLoaded(<Shell />);
  await editName();
  await paused();
  await screen.findByText(pausedNote);
  // Out and back in before the resume lands: the resume landing is this
  // field's own, not the pause ending elsewhere.
  let finish: (() => void) | undefined;
  nextCall("set_switch_keyboard_entry", () => new Promise((resolve) => {
    finish = () => { current = { ...current, keyboardEntry: false }; resolve(current); };
  }));
  leaveName();
  await waitFor(() => expect(finish).toBeDefined());
  enterName();
  await act(async () => finish!());
  await paused();
  leaveName();
  await resumed();
  await settle();
  expect(entryCalls()).toEqual([true, false, true, false]);
  // Nothing left behind, and nothing held.
  expect(screen.queryByText(leftOverNote)).toBeNull();
});

it("pauses and resumes the same in StrictMode", async () => {
  const view = await renderLoaded(<StrictMode><Shell /></StrictMode>);
  await editName();
  await paused();
  leaveName();
  await resumed();
  enterName();
  await paused();
  view.unmount();
  await resumed();
  expect(entryCalls()).toEqual([true, false, true, false]);
});

it("lets the person pause again by choice after the backend ended a pause", async () => {
  await renderLoaded(<Shell />);
  await editName();
  await paused();
  backendEndsPauseOutOfFocus();
  fireEvent.click(await screen.findByRole("button", { name: "Pause switches to type" }));
  await paused();
  expect(entryCalls()).toEqual([true, false, true]);
});

it("hands switches back for learning a new key, and pauses again once it is learned", async () => {
  await renderLoaded(<Shell />);
  await editName();
  await paused();
  fireEvent.click(screen.getByRole("button", { name: "Change key for Head switch" }));
  await learning();
  const commands = mocks.invoke.mock.calls.map(([command, args]) => command === "set_switch_keyboard_entry" ? `entry ${args.active}` : command);
  // Learning needs switch control, so the resume is sent first.
  expect(commands.indexOf("entry false")).toBeGreaterThan(-1);
  expect(commands.indexOf("entry false")).toBeLessThan(commands.indexOf("begin_switch_capture"));
  await settle();
  // Switches stay on while the key is learned.
  expect(current.keyboardEntry).toBe(false);
  event({ ...current, capture: { active: false, key: "A", error: null } });
  await waitFor(() => expect(current.settings.bindings[0].key).toBe("A"));
  enterName("Name for A");
  await paused();
  expect(entryCalls()).toEqual([true, false, true]);
});

it("tries a refused pause again once a key has been learned", async () => {
  nextCall("set_switch_keyboard_entry", () => Promise.reject("Finish learning the switch before typing with the keyboard."));
  await renderLoaded(<Shell />);
  await editName();
  await screen.findByText(/Your switches are still on/);
  fireEvent.click(screen.getByRole("button", { name: "Change key for Head switch" }));
  await learning();
  event({ ...current, capture: { active: false, key: "A", error: null } });
  await waitFor(() => expect(current.settings.bindings[0].key).toBe("A"));
  enterName("Name for A");
  await paused();
  expect(screen.queryByText(/Your switches are still on/)).toBeNull();
});

it("does not resume from a shortcut, and a modifier cancels a hold", async () => {
  withSwitches(["V", "Space"]);
  await renderLoaded(<Shell />);
  const name = await editName("Switch on V", "Name for V");
  await paused();
  // macOS sends no release for a key pressed with Command, so a paste on a V
  // switch must not become a hold.
  for (const modifier of [{ metaKey: true }, { ctrlKey: true }, { altKey: true }]) {
    hold(name, { key: "v", code: "KeyV", ...modifier });
  }
  // A modifier pressed during a hold cancels it.
  vi.useFakeTimers({ toFake: ["setTimeout", "clearTimeout"] });
  try {
    fireEvent.keyDown(name, { key: " ", code: "Space" });
    fireEvent.keyDown(name, { key: "Meta", code: "MetaLeft", metaKey: true });
    act(() => { vi.advanceTimersByTime(holdMs * 2); });
  } finally {
    vi.useRealTimers();
  }
  await settle();
  expect(current.keyboardEntry).toBe(true);
  expect(entryCalls()).toEqual([true]);
});

it("cancels a hold when the window is hidden", async () => {
  await renderLoaded(<Shell />);
  const name = await editName();
  await paused();
  vi.useFakeTimers({ toFake: ["setTimeout", "clearTimeout"] });
  try {
    fireEvent.keyDown(name, { key: " ", code: "Space" });
    act(() => { document.dispatchEvent(new Event("visibilitychange")); });
    act(() => { vi.advanceTimersByTime(holdMs * 2); });
  } finally {
    vi.useRealTimers();
  }
  await settle();
  expect(entryCalls().filter((active) => !active)).toEqual([]);
});

it("pauses again when focus moves into the name after the backend ended a pause", async () => {
  await renderLoaded(<Shell />);
  await editName();
  await paused();
  // The window lost focus without this page hearing of it.
  backendEndsPauseOutOfFocus();
  expect(await screen.findByText(keptNote)).toBeTruthy();
  // No window focus event arrives, but the person goes back into the name.
  leaveName();
  enterName();
  await paused();
  expect(entryCalls()).toEqual([true, false, true]);
});

it("pauses only for the setup guide when Switches is behind it, and offers no recovery there", async () => {
  render(<SwitchesWithGuide />);
  const guide = within(screen.getByRole("region", { name: "Setup guide" }));
  await waitFor(() => expect(guide.getByRole("button", { name: "Add switch" })).toBeEnabled());
  fireEvent.click(guide.getByRole("button", { name: "Edit Head switch" }));
  act(() => { guide.getByRole("textbox", { name: "Name for Space" }).focus(); });
  await paused();
  await settle();
  // The pause is the guide's, not one left behind.
  expect(screen.queryByText(leftOverNote)).toBeNull();
  // One hold resumes once.
  hold(guide.getByRole("textbox", { name: "Name for Space" }), { key: " ", code: "Space" });
  await resumed();
  await settle();
  expect(entryCalls()).toEqual([true, false]);
  expect(screen.queryByText(leftOverNote)).toBeNull();
});

it("says why switches stay on when none of them types", async () => {
  withSwitches(["F13", "Gamepad1"]);
  await renderLoaded(<Shell />);
  await editName("Switch on F13", "Name for F13");
  expect(screen.getByText("None of your switches types, so they stay on while you name it.")).toBeTruthy();
});

it("explains nothing about pausing for the first switch", async () => {
  withSwitches([]);
  await renderLoaded(<Shell />);
  fireEvent.click(screen.getByRole("button", { name: "Add switch" }));
  await screen.findByRole("button", { name: "Cancel capture" });
  event({ ...current, capture: { active: false, key: "Space", error: null } });
  await waitFor(() => expect(nameField("New switch name")).toHaveFocus());
  await settle();
  expect(screen.queryByText(/None of your switches types/)).toBeNull();
  expect(entryCalls()).toEqual([]);
});

it("says switches wait for the window when it is not active", async () => {
  await renderLoaded(<Shell />);
  await editName();
  await paused();
  fireEvent.blur(window);
  await resumed();
  expect(await screen.findByText("Switches pause once Switchify PC is the active window.")).toBeTruthy();
  fireEvent.focus(window);
  await paused();
  expect(await screen.findByText(pausedNote)).toBeTruthy();
});

it("counts fresh presses of a switch with no release between as one hold", async () => {
  await renderLoaded(<Shell />);
  const name = await editName();
  await paused();
  vi.useFakeTimers({ toFake: ["setTimeout", "clearTimeout"] });
  try {
    // Some interfaces send a new press, not a repeat, while a switch is held.
    for (let elapsed = 0; elapsed < holdMs; elapsed += 500) {
      fireEvent.keyDown(name, { key: " ", code: "Space" });
      act(() => { vi.advanceTimersByTime(500); });
    }
  } finally {
    vi.useRealTimers();
  }
  expect(await screen.findByText("Release the switch to use your switches.")).toBeTruthy();
  fireEvent.keyUp(name, { key: " ", code: "Space" });
  await resumed();
  expect(entryCalls()).toEqual([true, false]);
});

it("gives switches back after a while with no typing, for an interface that cannot hold", async () => {
  vi.useFakeTimers({ toFake: ["setTimeout", "clearTimeout"], shouldAdvanceTime: true });
  try {
    await renderLoaded(<Shell />);
    const name = await editName();
    await paused();
    await screen.findByText(pausedNote);
    // Switch taps only: they replace the selected name.
    fireEvent.keyDown(name, { key: " ", code: "Space" });
    fireEvent.change(name, { target: { value: " " } });
    fireEvent.keyUp(name, { key: " ", code: "Space" });
    act(() => { vi.advanceTimersByTime(idleResumeMs); });
    await resumed();
    expect(await screen.findByText(keptNote)).toBeTruthy();
    expect(name).toHaveValue("Head switch");
  } finally {
    vi.useRealTimers();
  }
});

it("never lets a key it cannot identify cancel the safety net", async () => {
  vi.useFakeTimers({ toFake: ["setTimeout", "clearTimeout"], shouldAdvanceTime: true });
  try {
    await renderLoaded(<Shell platform="windows" />);
    const name = await editName();
    await paused();
    await screen.findByText(pausedNote);
    // A key whose saved name cannot be worked out, and what it typed.
    fireEvent.keyDown(name, { key: "§", code: "Backquote" });
    fireEvent.input(name, { target: { value: "§" } });
    fireEvent.keyUp(name, { key: "§", code: "Backquote" });
    act(() => { vi.advanceTimersByTime(idleResumeMs); });
    await resumed();
  } finally {
    vi.useRealTimers();
  }
});

it.each([["ф", "Russian"], ["α", "Greek"], ["&", "AZERTY top row"]] as const)("resumes from a held switch that types %s (%s) on Windows", async (key, _layout) => {
  const saved = key === "&" ? "1" : "A";
  withSwitches(["Space", saved]);
  await renderLoaded(<Shell platform="windows" />);
  await editName("Switch on Space");
  await paused();
  hold(document.body, { key, code: key === "&" ? "Digit1" : "KeyA" });
  await resumed();
});

// A new switch on K, learned but not saved; Space is the saved switch.
async function learnNewSwitchOnK() {
  await renderLoaded(<Shell />);
  fireEvent.click(await screen.findByRole("button", { name: "Add switch" }));
  await screen.findByRole("button", { name: "Cancel capture" });
  event({ ...current, capture: { active: false, key: "K", error: null } });
  await paused();
  await screen.findByText(pausedNote);
  return nameField("New switch name");
}

it("resumes from a hold on the switch just learned, before it is saved", async () => {
  const name = await learnNewSwitchOnK();
  vi.useFakeTimers({ toFake: ["setTimeout", "clearTimeout"] });
  try {
    // K types over the selected suggestion, then repeats while held.
    fireEvent.keyDown(name, { key: "k", code: "KeyK" });
    fireEvent.change(name, { target: { value: "k" } });
    fireEvent.keyDown(name, { key: "k", code: "KeyK", repeat: true });
    fireEvent.change(name, { target: { value: "kk" } });
    act(() => { vi.advanceTimersByTime(holdMs); });
  } finally {
    vi.useRealTimers();
  }
  expect(await screen.findByText("Release the switch to use your switches.")).toBeTruthy();
  fireEvent.keyUp(name, { key: "k", code: "KeyK" });
  await resumed();
  expect(name).toHaveValue("Switch 3");
  expect(screen.getByText(keptNote)).toBeTruthy();
});

it("counts taps on the switch just learned as switch presses for the safety net", async () => {
  vi.useFakeTimers({ toFake: ["setTimeout", "clearTimeout"], shouldAdvanceTime: true });
  try {
    const name = await learnNewSwitchOnK();
    fireEvent.keyDown(name, { key: "k", code: "KeyK" });
    fireEvent.change(name, { target: { value: "k" } });
    fireEvent.keyUp(name, { key: "k", code: "KeyK" });
    act(() => { vi.advanceTimersByTime(idleResumeMs); });
    await resumed();
    expect(name).toHaveValue("Switch 3");
  } finally {
    vi.useRealTimers();
  }
});

it("keeps switches paused for someone typing with a keyboard", async () => {
  vi.useFakeTimers({ toFake: ["setTimeout", "clearTimeout"], shouldAdvanceTime: true });
  try {
    await renderLoaded(<Shell />);
    const name = await editName();
    await paused();
    await screen.findByText(pausedNote);
    fireEvent.keyDown(name, { key: "q", code: "KeyQ" });
    act(() => { vi.advanceTimersByTime(idleResumeMs * 2); });
    await settle();
    expect(current.keyboardEntry).toBe(true);
    expect(entryCalls()).toEqual([true]);
  } finally {
    vi.useRealTimers();
  }
});

it("does not end a pause that was asked for after a while", async () => {
  withSwitches(["Space", "Gamepad1"]);
  vi.useFakeTimers({ toFake: ["setTimeout", "clearTimeout"], shouldAdvanceTime: true });
  try {
    await renderLoaded(<Shell />);
    await editName("Switch on Space");
    fireEvent.click(screen.getByRole("button", { name: "Pause switches to type" }));
    await paused();
    act(() => { vi.advanceTimersByTime(idleResumeMs * 2); });
    await settle();
    expect(entryCalls()).toEqual([true]);
  } finally {
    vi.useRealTimers();
  }
});

it("drops a view that arrives after a newer one", async () => {
  await renderLoaded(<Shell />);
  await editName();
  await paused();
  await screen.findByText(pausedNote);
  event({ ...current, keyboardEntry: true, revision: 10 });
  // An older view, sent before the pause, arriving late.
  event({ ...current, keyboardEntry: false, revision: 4 });
  await settle();
  expect(screen.getByText(pausedNote)).toBeTruthy();
  expect(entryCalls()).toEqual([true]);
});

it("starts learning in the setup guide only once a resume it sent has landed", async () => {
  render(<SwitchesWithGuide />);
  const guide = within(screen.getByRole("region", { name: "Setup guide" }));
  await waitFor(() => expect(guide.getByRole("button", { name: "Add switch" })).toBeEnabled());
  fireEvent.click(guide.getByRole("button", { name: "Edit Head switch" }));
  act(() => { guide.getByRole("textbox", { name: "Name for Space" }).focus(); });
  await paused();
  let finish: (() => void) | undefined;
  nextCall("set_switch_keyboard_entry", () => new Promise((resolve) => {
    finish = () => { current = { ...current, keyboardEntry: false }; resolve(current); };
  }));
  // Moving to Add switch takes focus from the name, which sends the resume.
  const add = guide.getByRole("button", { name: "Add switch" });
  act(() => { add.focus(); });
  await waitFor(() => expect(finish).toBeDefined());
  fireEvent.click(add);
  await settle();
  expect(mocks.invoke).not.toHaveBeenCalledWith("begin_switch_capture");
  await act(async () => finish!());
  await waitFor(() => expect(mocks.invoke).toHaveBeenCalledWith("begin_switch_capture"));
  const commands = mocks.invoke.mock.calls.map(([command, args]) => command === "set_switch_keyboard_entry" ? `entry ${args.active}` : command);
  expect(commands.lastIndexOf("entry false")).toBeLessThan(commands.indexOf("begin_switch_capture"));
});

it("does not pause when no switch uses a key that types or edits text", async () => {
  withSwitches(["Escape", "F13"]);
  await renderLoaded(<Shell />);
  await editName("Switch on Escape", "Name for Escape");
  await settle();
  expect(entryCalls()).toEqual([]);
});

it("does not pause when no switch uses a key that types", async () => {
  withSwitches(["F13", "Gamepad1"]);
  await renderLoaded(<Shell />);
  await editName("Switch on F13", "Name for F13");
  await settle();
  expect(entryCalls()).toEqual([]);
  expect(screen.queryByRole("button", { name: "Use my switches to type" })).toBeNull();
  expect(screen.queryByRole("button", { name: "Pause switches to type" })).toBeNull();
});

it("resumes when the only typing switch moves to a key that does not type", async () => {
  await renderLoaded(<Shell />);
  await editName();
  await paused();
  fireEvent.click(screen.getByRole("button", { name: "Change key for Head switch" }));
  await learning();
  event({ ...current, capture: { active: false, key: "F13", error: null } });
  await waitFor(() => expect(current.settings.bindings[0].key).toBe("F13"));
  enterName("Name for F13");
  await settle();
  expect(current.keyboardEntry).toBe(false);
  expect(entryCalls()).toEqual([true, false]);
  expect(screen.queryByRole("button", { name: "Use my switches to type" })).toBeNull();
});

it("does not pause, and resumes, while the editor is disabled", async () => {
  await renderLoaded(<Shell />);
  await editName();
  await paused();
  // Switch settings that cannot be read disable local editing.
  event({ ...current, error: "Switch settings could not be read." });
  await resumed();
  enterName();
  await settle();
  expect(entryCalls()).toEqual([true, false]);
});

it("resumes while pairing covers Switches and pauses again after", async () => {
  const view = await renderLoaded(<Shell />);
  await editName();
  await paused();
  view.rerender(<Shell suspended />);
  await resumed();
  view.rerender(<Shell />);
  await paused();
  expect(entryCalls()).toEqual([true, false, true]);
});

it("pauses in the setup guide's switch step too", async () => {
  const view = await renderLoaded(<Shell compact />);
  await editName();
  await paused();
  fireEvent.click(screen.getByRole("button", { name: "Done" }));
  await resumed();
  view.unmount();
  await settle();
  expect(entryCalls()).toEqual([true, false]);
});

it("pauses while a remote switch is named", async () => {
  await renderLoaded(<Shell />);
  await revealMobile();
  await editName("Remote switch 1", "Name for Remote 1");
  await paused();
  fireEvent.click(screen.getByRole("button", { name: "Done" }));
  await resumed();
  expect(entryCalls()).toEqual([true, false]);
});

it("reports a failed resume and offers it again", async () => {
  await renderLoaded(<Shell />);
  await editName();
  await paused();
  nextCall("set_switch_keyboard_entry", () => Promise.reject("Could not resume switches."));
  fireEvent.click(screen.getByRole("button", { name: "Done" }));
  expect(await screen.findByRole("alert")).toHaveTextContent("Could not resume switches.");
  expect(current.keyboardEntry).toBe(true);
  fireEvent.click(await screen.findByRole("button", { name: "Resume switches" }));
  await resumed();
  await waitFor(() => expect(screen.queryByRole("alert")).toBeNull());
  expect(screen.queryByText(leftOverNote)).toBeNull();
});

it("offers recovery when Switches opens with switches still paused for typing", async () => {
  current.keyboardEntry = true;
  await renderLoaded(<Shell />);
  expect(await screen.findByText(leftOverNote)).toBeTruthy();
  fireEvent.click(screen.getByRole("button", { name: "Resume switches" }));
  await resumed();
  expect(screen.queryByText(leftOverNote)).toBeNull();
});

it.each([["Remote switch 1", 0], ["Remote switch 1", 1], ["Head switch", 0], ["Head switch", 1]] as const)("resumes when %s is removed using control %s", async (name, index) => {
  await renderLoaded(<Shell />);
  if (name.startsWith("Remote")) await revealMobile();
  await editName(name, name.startsWith("Remote") ? "Name for Remote 1" : "Name for Space");
  await paused();
  // The question takes focus from the name.
  fireEvent.click([`Remove ${name}`, `Remove switch: ${name}`].map((label) => screen.getByRole("button", { name: label }))[index]);
  await resumed();
  fireEvent.click(screen.getByRole("button", { name: "Remove switch" }));
  await waitFor(() => expect(screen.queryByRole("heading", { name })).not.toBeInTheDocument());
  await settle();
  expect(entryCalls()).toEqual([true, false]);
  expectListeningUntouched();
});

it("keeps an edited local draft and restores focus after cancelling discard", async () => {
  render(<Shell />);
  await screen.findByRole("heading", { name: "Head switch" });
  fireEvent.click(screen.getByRole("button", { name: "Add switch" }));
  await screen.findByRole("button", { name: "Cancel capture" });
  event({ ...current, capture: { active: false, key: "Enter", error: null } });
  fireEvent.change(await screen.findByLabelText("New switch name"), { target: { value: "Foot" } });
  const cancel = screen.getByRole("button", { name: "Cancel new switch" });
  cancel.focus();
  fireEvent.click(cancel);
  const dialog = screen.getByRole("alertdialog", { name: "Discard this new switch?" });
  const keep = within(dialog).getByRole("button", { name: "Keep switch" });
  expect(keep).toHaveFocus();
  fireEvent.keyDown(keep, { key: "Tab", shiftKey: true });
  expect(within(dialog).getByRole("button", { name: "Discard switch" })).toHaveFocus();
  fireEvent.keyDown(dialog, { key: "Escape" });
  await waitFor(() => expect(cancel).toHaveFocus());
  expect(screen.getByLabelText("New switch name")).toHaveValue("Foot");
});
it("requires discard after changing a remote draft action, while untouched cancellation is immediate", async () => {
  render(<Shell />);
  await revealMobile();
  await screen.findByRole("heading", { name: "Remote switch 1" });
  fireEvent.click(screen.getByRole("button", { name: "Add remote switch" }));
  fireEvent.change(screen.getByLabelText("New switch action"), { target: { value: "next" } });
  fireEvent.click(screen.getByRole("button", { name: "Cancel new switch" }));
  expect(screen.getByRole("alertdialog")).toBeInTheDocument();
  fireEvent.click(screen.getByRole("button", { name: "Discard switch" }));
  expect(remote.slots[1].pressAction).toBeNull();
  fireEvent.click(screen.getByRole("button", { name: "Add remote switch" }));
  fireEvent.click(screen.getByRole("button", { name: "Cancel new switch" }));
  expect(screen.queryByRole("alertdialog")).not.toBeInTheDocument();
  expect(screen.queryByLabelText("New switch name")).not.toBeInTheDocument();
});
it.each(["Head switch", "Remote switch 1"])("protects both removal controls for %s", async (name) => {
  render(<Shell />);
  if (name.startsWith("Remote")) await revealMobile();
  await screen.findByRole("heading", { name });
  const remove = screen.getByRole("button", { name: `Remove ${name}` });
  remove.focus();
  fireEvent.click(remove);
  expect(screen.getByRole("alertdialog", { name: `Remove ${name}?` })).toBeInTheDocument();
  expect(mocks.invoke.mock.calls.some(([command]) => command.startsWith("save_"))).toBe(false);
  fireEvent.click(screen.getByRole("button", { name: "Keep switch" }));
  await waitFor(() => expect(remove).toHaveFocus());
  open(name);
  fireEvent.click(screen.getByRole("button", { name: `Remove switch: ${name}` }));
  fireEvent.click(screen.getByRole("button", { name: "Remove switch" }));
  await waitFor(() => expect(screen.queryByRole("heading", { name })).not.toBeInTheDocument());
});
it("retains a local assignment when deletion fails and allows keeping it", async () => {
  render(<Shell />);
  await screen.findByRole("heading", { name: "Head switch" });
  mocks.invoke.mockImplementationOnce(async () => { throw "Disk full"; });
  fireEvent.click(screen.getByRole("button", { name: "Remove Head switch" }));
  fireEvent.click(screen.getByRole("button", { name: "Remove switch" }));
  await screen.findByText(/Could not remove the switch/);
  fireEvent.click(screen.getByRole("button", { name: "Keep switch" }));
  expect(screen.getByRole("heading", { name: "Head switch" })).toBeInTheDocument();
  expect(current.settings.bindings[0]).toEqual(initial.settings.bindings[0]);
});

it("hands remote draft focus to the committed input before passive work can run", async () => {
  const committedFocus: (Element | null)[] = [];
  function CommitProbe({ children, revision }: { children: ReactNode; revision: number }) {
    useLayoutEffect(() => { if (revision) committedFocus.push(document.activeElement); }, [revision]);
    return children;
  }
  const view = render(<CommitProbe revision={0}><Shell /></CommitProbe>);
  await revealMobile();
  await screen.findByRole("heading", { name: "Remote switch 1" });
  const add = screen.getByRole("button", { name: "Add remote switch" });
  add.focus();
  act(() => {
    fireEvent.click(add);
    // A parent update can commit alongside asynchronous backend state. Observe
    // focus at that commit, before any pending passive effects get a turn.
    view.rerender(<CommitProbe revision={1}><Shell /></CommitProbe>);
  });
  const name = screen.getByRole("textbox", { name: "New switch name" });
  expect(committedFocus).toEqual([name]);
  act(() => {
    fireEvent.click(screen.getByRole("button", { name: "Cancel new switch" }));
    view.rerender(<CommitProbe revision={2}><Shell /></CommitProbe>);
  });
  expect(committedFocus[1]).toBe(screen.getByRole("button", { name: "Add switch" }));
});

it.each(["remove", "discard"])("restores usable focus after confirmed %s with browser inert behavior", async (operation) => {
  const focus = HTMLElement.prototype.focus;
  const spy = vi.spyOn(HTMLElement.prototype, "focus").mockImplementation(function (this: HTMLElement, options?: FocusOptions) {
    // jsdom does not enforce inert; browsers refuse focus inside an inert root.
    if (!this.closest("[inert]")) focus.call(this, options);
  });
  try {
    render(<Shell />);
    await revealMobile();
    await screen.findByRole("heading", { name: "Remote switch 1" });
    if (operation === "remove") {
      fireEvent.click(screen.getByRole("button", { name: "Remove Head switch" }));
    } else {
      fireEvent.click(screen.getByRole("button", { name: "Add remote switch" }));
      fireEvent.change(screen.getByRole("textbox", { name: "New switch name" }), { target: { value: "Foot" } });
      fireEvent.click(screen.getByRole("button", { name: "Cancel new switch" }));
    }
    const dialog = screen.getByRole("alertdialog");
    expect(within(dialog).getByRole("button", { name: "Keep switch" })).toHaveFocus();
    fireEvent.click(within(dialog).getByRole("button", { name: operation === "remove" ? "Remove switch" : "Discard switch" }));
    await waitFor(() => expect(screen.queryByRole("alertdialog")).not.toBeInTheDocument());
    expect(screen.getByRole("button", { name: "Add switch" })).toHaveFocus();
  } finally { spy.mockRestore(); }
});

it("separates an empty local configuration from the six remote presets", async () => {
  current.settings.bindings = [];
  remote.slots = ["select", "next", "back", "pause", "reverse", "stop", null, null]
    .map((pressAction) => ({ pressAction, holdActions: [] }));
  render(<Shell />);
  await revealMobile();
  await screen.findByRole("heading", { name: "Remote switch 6" });
  expect(screen.getByText(/No local switches configured/)).toBeInTheDocument();
  fireEvent.click(screen.getAllByRole("button", { name: "More options" })[0]);
  fireEvent.click(screen.getByRole("button", { name: "Switch help" }));
  expect(screen.getByText(/No mobile device connected/)).toBeInTheDocument();
  expect(screen.getAllByText(/Remote forwarding slot/)).toHaveLength(6);
  expect(mocks.invoke.mock.calls.some(([command]) => command.startsWith("save_"))).toBe(false);
});
it("keeps source identity after renaming and separates connection from tested input", async () => {
  const view = render(<Shell />);
  await revealMobile();
  await screen.findByRole("heading", { name: "Remote switch 1" });
  open("Remote switch 1");
  fireEvent.change(screen.getByLabelText("Name for Remote 1"), { target: { value: "Chin" } });
  await waitFor(() => expect(remote.slots[0].name).toBe("Chin"));
  const row = screen.getByRole("heading", { name: "Chin" }).closest("article")!;
  expect(within(row).getByText("Remote forwarding slot 1")).toBeInTheDocument();
  expect(within(row).getByText("Remote 1")).toBeInTheDocument();
  const localRow = screen.getByRole("heading", { name: "Head switch" }).closest("article")!;
  expect(within(localRow).getByText("On this computer")).toBeInTheDocument();
  view.rerender(<Shell mobileConnected />);
  expect(screen.getByText("Mobile device connected.")).toBeInTheDocument();
  expect(screen.queryByText(/No mobile device connected/)).not.toBeInTheDocument();
  view.rerender(<Shell />);
  expect(screen.getByText(/No mobile device connected/)).toBeInTheDocument();
});

it("keeps saved local switches and testing visible before mobile assignments", async () => {
  render(<Shell />);
  await screen.findByRole("heading", { name: "Head switch" });
  expect(screen.getByRole("button", { name: "Add switch" })).toBeVisible();
  expect(screen.getByRole("button", { name: "Test switches" })).toBeVisible();
  expect(screen.queryByRole("heading", { name: "Remote switch 1" })).toBeNull();
  expect(screen.queryByRole("button", { name: "Add remote switch" })).toBeNull();
  await revealMobile();
  expect(screen.getByRole("heading", { name: "Remote switch 1" })).toBeVisible();
  expect(screen.getByRole("button", { name: "Add remote switch" })).toBeVisible();
  expect(mocks.invoke.mock.calls.some(([command]) => command.startsWith("save_"))).toBe(false);
});
it("saves press timing, which starts off", async () => {
  render(<Shell />);
  await screen.findByRole("heading", { name: "Head switch" });
  fireEvent.click(screen.getAllByRole("button", { name: "More options" })[0]);
  const accept = screen.getByRole("group", { name: "Hold before a press counts" });
  expect(within(accept).getByRole("status", { name: "Hold before a press counts" })).toHaveTextContent("Off");
  expect(within(accept).getByRole("button", { name: "Decrease hold before a press counts by 0.05 seconds" })).toBeDisabled();
  for (let i = 0; i < 6; i++) {
    fireEvent.click(within(accept).getByRole("button", { name: "Increase hold before a press counts by 0.05 seconds" }));
    await waitFor(() => expect(current.settings.acceptMs).toBe(50 + i * 50));
  }
  const ignore = screen.getByRole("group", { name: "Ignore presses after a press" });
  for (let i = 0; i < 10; i++) {
    fireEvent.click(within(ignore).getByRole("button", { name: "Increase ignore presses after a press by 0.05 seconds" }));
    await waitFor(() => expect(current.settings.ignoreRepeatMs).toBe(50 + i * 50));
  }
  expect(current.settings.acceptMs).toBe(300);
  expect(within(ignore).getByRole("status", { name: "Ignore presses after a press" })).toHaveTextContent("0.5 s");
  // Hold actions, and the hold that resets the scan, start once a press counts.
  open("Head switch");
  await screen.findByRole("button", { name: "Hold 1.3 s: Next" });
  expect(screen.getByRole("button", { name: "Hold 2.3 s: Stop scanning" })).toBeTruthy();
  await screen.findByText("Holding any switch for 4.3 s resets the scan.");
});

it("assigns built-in and custom panels to local presses and holds", async () => {
  render(<Shell />);
  fireEvent.click(await screen.findByRole("button", { name: "Edit Head switch" }));
  const press = screen.getByLabelText("Normal action for Head switch");
  await within(press).findByRole("option", { name: "Greetings" });
  fireEvent.change(press, { target: { value: JSON.stringify({ openCustomPanel: "greetings" }) } });
  await waitFor(() => expect(current.settings.bindings[0].pressAction).toEqual({ openCustomPanel: "greetings" }));
  fireEvent.click(screen.getByRole("button", { name: "Hold 1 s: Next" }));
  fireEvent.change(screen.getByLabelText("Hold action 1 for Head switch"), { target: { value: JSON.stringify({ openMenu: "editing" }) } });
  await waitFor(() => expect(current.settings.bindings[0].holdActions[0]).toEqual({ openMenu: "editing" }));
  expect(press).toHaveValue(JSON.stringify({ openCustomPanel: "greetings" }));
});

it("groups the switch actions under headings with every action listed once", async () => {
  render(<Shell />);
  fireEvent.click(await screen.findByRole("button", { name: "Edit Head switch" }));
  const press = screen.getByLabelText("Normal action for Head switch");
  await within(press).findByRole("option", { name: "Greetings" });
  const groups = Array.from(press.querySelectorAll("optgroup")).map((group) => [group.label, Array.from(group.querySelectorAll("option")).map((o) => o.textContent)]);
  expect(groups).toEqual([
    ["Scanning", ["Select", "Next", "Previous", "Reverse direction", "Pause / resume", "Stop scanning", "Auto select on / off"]],
    ["Mouse", ["Left click at the pointer", "Move in blocks on / off"]],
    ["Open a panel", ["Keyboard", "Point", "Mouse"]],
    ["Open a menu", ["Home", "Navigation", "More clicks", "Editing", "Apps and windows", "Move window", "Browser", "Tabs", "Zoom", "Media", "Displays", "Scanning settings"]],
    ["My panels", expect.arrayContaining(["Greetings"])],
  ]);
  const builtIn = Array.from(press.querySelectorAll("option")).map((o) => o.value).filter((v) => !v.startsWith("{"));
  expect(builtIn.sort()).toEqual(Object.keys(actions).sort());
  // Summaries outside the picker keep the full names.
  fireEvent.change(press, { target: { value: JSON.stringify({ openMenu: "scanning" }) } });
  await waitFor(() => expect(current.settings.bindings[0].pressAction).toEqual({ openMenu: "scanning" }));
  expect(actionLabel({ openMenu: "scanning" })).toBe("Open Scanning");
  fireEvent.change(press, { target: { value: "toggleMouseBlocks" } });
  await waitFor(() => expect(current.settings.bindings[0].pressAction).toBe("toggleMouseBlocks"));
});

it("leaves out the My panels heading when there are no custom panels", async () => {
  const base = mocks.invoke.getMockImplementation()!;
  mocks.invoke.mockImplementation(async (command, args) => (command === "list_custom_panels" ? [] : base(command, args)));
  render(<Shell />);
  fireEvent.click(await screen.findByRole("button", { name: "Edit Head switch" }));
  await waitFor(() => expect(mocks.invoke.mock.calls.some(([command]) => command === "list_custom_panels")).toBe(true));
  await act(async () => {});
  const press = screen.getByLabelText("Normal action for Head switch");
  expect(Array.from(press.querySelectorAll("optgroup")).map((g) => g.label)).toEqual(["Scanning", "Mouse", "Open a panel", "Open a menu"]);
});

it("keeps a deleted panel assignment visible for replacement", async () => {
  current.settings.bindings[0].pressAction = { openCustomPanel: "gone" };
  render(<Shell />);
  fireEvent.click(await screen.findByRole("button", { name: "Edit Head switch" }));
  const press = screen.getByLabelText("Normal action for Head switch");
  expect((within(press).getByRole("option", { name: "Custom panel unavailable" }) as HTMLOptionElement).selected).toBe(true);
  fireEvent.change(press, { target: { value: "select" } });
  await waitFor(() => expect(current.settings.bindings[0].pressAction).toBe("select"));
});

it("keeps a switch assigned to the retired More menu, which opens Home", async () => {
  current.settings.bindings[0].pressAction = { openMenu: "more" };
  render(<Shell />);
  fireEvent.click(await screen.findByRole("button", { name: "Edit Head switch" }));
  const press = screen.getByLabelText("Normal action for Head switch");
  const kept = within(press).getAllByRole("option", { name: "Home" });
  expect(kept).toHaveLength(2);
  expect((kept[1] as HTMLOptionElement).selected).toBe(true);
  expect(within(press).queryByRole("option", { name: "More" })).not.toBeInTheDocument();
  expect(within(press).getByRole("option", { name: "More clicks" })).toBeInTheDocument();
});

it("assigns panel actions to forwarded switch presses and holds", async () => {
  render(<Shell />);
  await revealMobile();
  fireEvent.click(screen.getByRole("button", { name: "Edit Remote switch 1" }));
  const press = screen.getByLabelText("Normal action for Remote switch 1");
  await within(press).findByRole("option", { name: "Greetings" });
  fireEvent.change(press, { target: { value: JSON.stringify({ openMenu: "home" }) } });
  await waitFor(() => expect(remote.slots[0].pressAction).toEqual({ openMenu: "home" }));
  fireEvent.click(screen.getByRole("button", { name: "Add a hold for 1 s to Remote switch 1" }));
  await waitFor(() => expect(remote.slots[0].holdActions).toHaveLength(1));
  fireEvent.change(screen.getByLabelText("Hold action 1 for Remote switch 1"), { target: { value: JSON.stringify({ openCustomPanel: "greetings" }) } });
  await waitFor(() => expect(remote.slots[0].holdActions[0]).toEqual({ openCustomPanel: "greetings" }));
});
