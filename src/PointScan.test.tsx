import {
  act,
  fireEvent,
  render,
  screen,
  waitFor,
  within,
} from "@testing-library/react";
import { afterEach, beforeEach, expect, it, vi } from "vitest";
import {
  useScanning,
  defaultPointScanConfig,
} from "./scanning/useScanning";
import type { AppSettings, Binding, CustomPanel, PointScanState, SwitchAction } from "./types";
import { defaultScanPreferences } from "./scanning/preferences";
import { api, browserState } from "./api";
import { ScanningSection } from "./settings/ScanningSection";
import { externalUrls } from "./externalUrls";
import { showNoteDetail } from "./test-utils";
function more() {
  const button = screen.getByRole("button", { name: "More options" });
  if (button.getAttribute("aria-expanded") !== "true") fireEvent.click(button);
}
function PointScan({ panels, switches }: { panels?: CustomPanel[] | null; switches?: Binding[] | null }) {
  const controller = useScanning();
  return <ScanningSection controller={controller} panels={panels} switches={switches} />;
}

const mocks = vi.hoisted(() => ({ invoke: vi.fn(), listen: vi.fn() }));
vi.mock("@tauri-apps/api/core", () => ({ invoke: mocks.invoke }));
vi.mock("@tauri-apps/api/event", () => ({ listen: mocks.listen }));
// The backend decides whether scanning runs; the panel only reports its message.
const initial: PointScanState = {
  config: defaultPointScanConfig,
  enabled: false,
  phase: "idle",
  paused: false,
  supported: true,
  resumesLastMode: false,
  message: "Scanning starts once a switch has the Select action.",
};
beforeEach(() => {
  Object.defineProperty(window, "__TAURI_INTERNALS__", {
    configurable: true,
    value: {},
  });
  mocks.listen.mockReset().mockResolvedValue(vi.fn());
  mocks.invoke
    .mockReset()
    .mockImplementation(async (command, args) =>
      command === "get_point_scan" ? initial : { ...initial, ...args },
    );
});
afterEach(() => {
  vi.unstubAllGlobals();
  Reflect.deleteProperty(window, "__TAURI_INTERNALS__");
});

// Sends a runtime state event to the handler the panel subscribed with.
const emitState = (payload: PointScanState) => mocks.listen.mock.calls[0][1]({ payload });

// Holds the next save open until the test resolves it.
function holdNextSave() {
  let resolve: ((value: PointScanState) => void) | undefined;
  mocks.invoke.mockImplementationOnce(() => new Promise<PointScanState>((done) => { resolve = done; }));
  return {
    started: () => waitFor(() => expect(resolve).toBeTypeOf("function")),
    resolve: (value: PointScanState) => resolve!(value),
  };
}

it("saves settings without an enabled flag and keeps them editable while scanning runs", async () => {
  mocks.invoke.mockImplementation(async (command, args) =>
    command === "get_point_scan"
      ? { ...initial, enabled: true, message: "Ready. Press the select switch to begin." }
      : { ...initial, enabled: true, ...args },
  );
  render(<PointScan />);
  await screen.findByText("Saved automatically.");
  await waitFor(() => expect(screen.queryByText("Loading point scan...")).not.toBeInTheDocument());
  more();
  fireEvent.click(screen.getByRole("button", { name: "Customise point scanning" }));
  fireEvent.click(screen.getByRole("button", { name: "Grid then line" }));
  await waitFor(() =>
    expect(mocks.invoke).toHaveBeenLastCalledWith("configure_point_scan", {
      config: { ...defaultPointScanConfig, mode: "grid" },
    }),
  );
  expect(screen.getByLabelText("Grid size")).toHaveValue("4");
  expect(screen.getByRole("link", { name: "How scanning works" })).toHaveAttribute("href", externalUrls.scanningGuide);
});

it.each(["idle", "x", "row", "menu", "keyboard", "mouseMoving"] as const)("does not narrate the %s scan phase at the top of the page", async (phase) => {
  mocks.invoke.mockImplementation(async () => ({ ...initial, enabled: true, phase, paused: true }));
  render(<PointScan />);
  await waitFor(() => expect(screen.queryByText("Loading point scan...")).not.toBeInTheDocument());
  expect(screen.queryByText(initial.message)).not.toBeInTheDocument();
  expect(screen.queryByText(/Ready to begin|Paused\.|Choose the horizontal position|Choose a row|Choose an action|Choose a keyboard row|Moving pointer/)).not.toBeInTheDocument();
  expect(screen.getByText("Saved automatically.")).toBeInTheDocument();
});

it("keeps the stopped-scanning message at the top of the page", async () => {
  render(<PointScan />);
  expect(await screen.findByText(initial.message)).toHaveAttribute("role", "status");
});

it("keeps newer edits across old events", async () => {
  render(<PointScan />);
  await screen.findByText(initial.message);
  const save = holdNextSave();
  more();
  fireEvent.click(screen.getByRole("button", { name: "Customise point scanning" }));
  fireEvent.click(screen.getByRole("button", { name: "Grid then line" }));
  await save.started();
  fireEvent.change(screen.getByLabelText("Grid size"), {
    target: { value: "7" },
  });
  act(() => emitState(initial));
  expect(screen.getByLabelText("Grid size")).toHaveValue("7");
  await act(async () =>
    save.resolve({ ...initial, config: { ...initial.config, mode: "grid" } }),
  );
  await waitFor(() =>
    expect(mocks.invoke).toHaveBeenLastCalledWith("configure_point_scan", {
      config: { ...initial.config, mode: "grid", gridSize: 7 },
    }),
  );
  await screen.findByText("Saved automatically.");
});

it("retains failed edits and offers a retry", async () => {
  render(<PointScan />);
  await screen.findByText(initial.message);
  mocks.invoke.mockRejectedValueOnce("Disk is full.");
  more();
  fireEvent.click(screen.getByRole("button", { name: "Customise point scanning" }));
  fireEvent.click(screen.getByRole("button", { name: "Grid then line" }));
  await screen.findByText("Disk is full.");
  expect(
    screen.getByRole("button", { name: "Grid then line" }),
  ).toHaveAttribute("aria-pressed", "true");
  expect(screen.getByText("Scanning settings have unsaved changes.")).toBeInTheDocument();
  fireEvent.click(screen.getByRole("button", { name: "Retry save" }));
  await screen.findByText("Saved automatically.");
});

it("keeps pending saves when its settings panel unmounts", async () => {
  function Shell({ visible }: { visible: boolean }) {
    const controller = useScanning();
    return visible ? (
      <ScanningSection controller={controller} />
    ) : (
      <p>Another view</p>
    );
  }
  const view = render(<Shell visible />);
  await screen.findByText(initial.message);
  const save = holdNextSave();
  more();
  fireEvent.click(screen.getByRole("button", { name: "Customise point scanning" }));
  fireEvent.click(screen.getByRole("button", { name: "Grid then line" }));
  await save.started();
  view.rerender(<Shell visible={false} />);
  await act(async () =>
    save.resolve({ ...initial, config: { ...initial.config, mode: "grid" } }),
  );
  view.rerender(<Shell visible />);
  more();
  fireEvent.click(screen.getByRole("button", { name: "Customise point scanning" }));
  expect(
    screen.getByRole("button", { name: "Grid then line" }),
  ).toHaveAttribute("aria-pressed", "true");
});

it("keeps a newer runtime event when an older save response arrives", async () => {
  render(<PointScan />);
  await screen.findByText(initial.message);
  const save = holdNextSave();
  more();
  fireEvent.click(screen.getByRole("button", { name: "Customise point scanning" }));
  fireEvent.click(screen.getByRole("button", { name: "Grid then line" }));
  await save.started();
  act(() =>
    emitState({
      ...initial,
      message: "Mobile device connected. Local scanning stopped.",
    }),
  );
  await act(async () =>
    save.resolve({ ...initial, enabled: true, message: "Ready." }),
  );
  expect(
    screen.getByText("Mobile device connected. Local scanning stopped."),
  ).toBeInTheDocument();
});

it("saves scanner colour and updates the sample", async () => {
  render(<PointScan />);
  await screen.findByText(initial.message);
  more();
  expect(screen.getByRole("radio", { name: "Blue" })).toBeChecked();
  more();
  fireEvent.click(screen.getByRole("radio", { name: "Green" }));
  expect(screen.getByRole("img", { name: "green scanner highlight sample" })).toBeInTheDocument();
  await waitFor(() => expect(mocks.invoke).toHaveBeenLastCalledWith("configure_point_scan", {
    config: { ...defaultPointScanConfig, scannerColor: "green" },
  }));
});

it("saves what Select starts and explains Home without asking to focus an app", async () => {
  render(<PointScan />);
  await screen.findByText(initial.message);
  const group = screen.getByRole("group", { name: "Select starts" });
  expect(group).toBeVisible();
  expect(screen.getByRole("button", { name: "Home menu" })).toHaveAttribute("aria-pressed", "true");
  expect(group).toHaveAccessibleDescription("Home offers Point, Mouse, Keyboard and command menus. Last mode used: Point scanning");
  fireEvent.click(screen.getByRole("button", { name: "Last mode used" }));
  await waitFor(() => expect(mocks.invoke).toHaveBeenLastCalledWith("configure_point_scan", {
    config: { ...defaultPointScanConfig, startWith: "lastMode" },
  }));
  expect(screen.getByRole("button", { name: "Last mode used" })).toHaveAttribute("aria-pressed", "true");
  expect(group).toHaveAccessibleDescription("Select goes straight back to the last mode. Last mode used: Point scanning");
  expect(screen.getByText(/Point scanning$/, { selector: ".scanner-chip" })).toBeVisible();
});

it("saves the panel Panel scanning starts on, from the built-in panels, menus and the user's panels", async () => {
  const mine: CustomPanel = { id: "mine", version: 1, name: "Morning", description: "", rows: [] };
  render(<PointScan panels={[mine]} />);
  await screen.findByText(initial.message);
  const picker = screen.getByRole("combobox", { name: "Panel scanning starts on" });
  expect(picker).toHaveValue("mouse");
  expect(picker).toHaveAccessibleDescription("With Last mode used, Select opens this after Panel scanning.");
  showNoteDetail("the start panel");
  expect(screen.getByText(/Back leads to Home, which has Pause and Open Switchify/)).toBeInTheDocument();
  const options = (group: string) => within(picker).getAllByRole("option").filter(option => option.closest("optgroup")?.getAttribute("label") === group).map(option => option.textContent);
  expect(options("Panels")).toEqual(["Mouse panel", "Keyboard"]);
  expect(options("Menus")).toContain("Home");
  expect(options("Menus")).toContain("Media");
  // More clicks acts at a pointer that a start panel does not track.
  expect(options("Menus")).not.toContain("More clicks");
  expect(options("Menus")).not.toContain("Displays");
  expect(options("My panels")).toEqual(["Morning"]);
  for (const [label, startPanel] of [["Keyboard", "keyboard"], ["Media", { menu: "media" }], ["Morning", { custom: "mine" }]] as const) {
    fireEvent.change(picker, { target: { value: within(picker).getByRole("option", { name: label }).getAttribute("value") } });
    await waitFor(() => expect(mocks.invoke).toHaveBeenLastCalledWith("configure_point_scan", {
      config: { ...defaultPointScanConfig, startPanel },
    }));
  }
  // Morning has no way back to Home, so the setting says Home opens instead.
  expect(screen.getByText("Morning has no Back or Home tile, so Home opens instead. Add a Back tile on the Panels page to start on it.")).toBeInTheDocument();
});

it("keeps a panel on screen when asked, and says Select starts is then not used", async () => {
  render(<PointScan />);
  await screen.findByText(initial.message);
  const keep = screen.getByRole("checkbox", { name: "Keep a panel on screen" });
  const starts = screen.getByRole("group", { name: "Select starts" });
  const picker = screen.getByRole("combobox", { name: "Panel scanning starts on" });
  expect(keep).not.toBeChecked();
  expect(keep).toHaveAccessibleDescription("The panel chosen above stays on screen between scans.");
  expect(mocks.invoke.mock.lastCall?.[1]?.config?.scanPreferences?.keepPanelOnScreen).not.toBe(true);
  fireEvent.click(keep);
  await waitFor(() => expect(mocks.invoke.mock.lastCall?.[1].config.scanPreferences.keepPanelOnScreen).toBe(true));
  await waitFor(() => expect(keep).toBeChecked());
  // The saved choice is shown but cannot be changed to no effect.
  expect(starts).toHaveAccessibleDescription("Not used while Keep a panel on screen is on. Last mode used: Point scanning");
  expect(within(starts).getByRole("button", { name: "Home menu" })).toBeDisabled();
  expect(within(starts).getByRole("button", { name: "Home menu" })).toHaveAttribute("aria-pressed", "true");
  expect(picker).toBeEnabled();
  expect(picker).toHaveAccessibleDescription("With Keep a panel on screen, this panel stays on screen.");
  showNoteDetail("the start panel");
  expect(screen.queryByText(/is a choice under Select starts/)).toBeNull();
  showNoteDetail("keeping a panel on screen");
  expect(screen.getByText(/Select starts is not used while this is on\. The panel covers part of the screen, and the windows behind it keep their size\. Shrink panels after inactivity still shrinks it to an icon\./)).toBeInTheDocument();
  fireEvent.click(keep);
  await waitFor(() => expect(mocks.invoke.mock.lastCall?.[1].config.scanPreferences.keepPanelOnScreen).toBe(false));
  await waitFor(() => expect(within(starts).getByRole("button", { name: "Home menu" })).toBeEnabled());
  expect(starts).toHaveAccessibleDescription("Home offers Point, Mouse, Keyboard and command menus. Last mode used: Point scanning");
  expect(picker).toHaveAccessibleDescription("With Last mode used, Select opens this after Panel scanning.");
});

it("names a start panel of the user's as loading until the panels load, then as unavailable once deleted", async () => {
  mocks.invoke.mockResolvedValue({ ...initial, config: { ...defaultPointScanConfig, startPanel: { custom: "gone" } } });
  const { rerender } = render(<PointScan panels={null} />);
  await screen.findByText(initial.message);
  const picker = await screen.findByRole("combobox", { name: "Panel scanning starts on" });
  await waitFor(() => expect(picker).toHaveDisplayValue("Your panel"));
  rerender(<PointScan panels={[]} />);
  expect(picker).toHaveDisplayValue("Custom panel unavailable");
});

it.each([null, "Customise point scanning", "Customise menus", "Customise keyboard"])("offers four scan colours in %s", async (customise) => {
  render(<PointScan />);
  await screen.findByText(initial.message);
  more();
  if (customise) fireEvent.click(screen.getByRole("button", { name: customise }));
  const colours = within(screen.getByRole("group", { name: "Scanner colour" }));
  expect(colours.getAllByRole("radio").map(radio => radio.getAttribute("value"))).toEqual(["red", "green", "blue", "yellow"]);
});

it("retains a failed colour selection for retry", async () => {
  render(<PointScan />);
  await screen.findByText(initial.message);
  mocks.invoke.mockRejectedValueOnce(new Error("Cannot save colour"));
  more();
  fireEvent.click(screen.getByRole("radio", { name: "Yellow" }));
  expect(await screen.findByRole("button", { name: "Retry save" })).toBeEnabled();
  expect(screen.getByRole("radio", { name: "Yellow" })).toBeChecked();
  fireEvent.click(screen.getByRole("button", { name: "Retry save" }));
  await waitFor(() => expect(mocks.invoke).toHaveBeenLastCalledWith("configure_point_scan", {
    config: { ...defaultPointScanConfig, scannerColor: "yellow" },
  }));
});

it("keeps a switch's Auto select change when an unsaved form retries", async () => {
  render(<PointScan />);
  await screen.findByText(initial.message);
  mocks.invoke.mockRejectedValueOnce("Disk is full.");
  more();
  fireEvent.click(screen.getByRole("button", { name: "Customise point scanning" }));
  fireEvent.click(screen.getByRole("button", { name: "Grid then line" }));
  await screen.findByText("Disk is full.");
  act(() => emitState({ ...initial, config: { ...initial.config, autoSelectEnabled: true } }));
  // Anything else the event carries leaves the unsaved form alone.
  act(() => emitState({ ...initial, config: { ...initial.config, autoSelectEnabled: true, gridSize: 4 } }));
  fireEvent.click(screen.getByRole("button", { name: "Retry save" }));
  await waitFor(() => expect(mocks.invoke).toHaveBeenLastCalledWith("configure_point_scan", {
    config: { ...initial.config, mode: "grid", autoSelectEnabled: true },
  }));
  await screen.findByText("Saved automatically.");
});

it("keeps the Scanning menu's speed, mode and scan rate when an unsaved form retries", async () => {
  render(<PointScan />);
  await screen.findByText(initial.message);
  mocks.invoke.mockRejectedValueOnce("Disk is full.");
  more();
  more();
  fireEvent.click(screen.getByRole("radio", { name: "Green" }));
  await screen.findByText("Disk is full.");
  const menuChanged = {
    ...initial.config,
    speed: 3,
    mode: "grid" as const,
    blockIntervalMs: 900,
    gridSize: 4,
    scanPreferences: { ...defaultScanPreferences, menu: { intervalMs: 700 } },
  };
  act(() => emitState({ ...initial, config: menuChanged }));
  fireEvent.click(screen.getByRole("button", { name: "Retry save" }));
  // The menu's changes join the form's own edit; grid size is not one of them.
  await waitFor(() => expect(mocks.invoke).toHaveBeenLastCalledWith("configure_point_scan", {
    config: { ...menuChanged, gridSize: initial.config.gridSize, scannerColor: "green" },
  }));
  await screen.findByText("Saved automatically.");
});

it("sends a switch's Auto select change with a save queued behind another", async () => {
  render(<PointScan />);
  await screen.findByText(initial.message);
  const first = holdNextSave();
  more();
  fireEvent.click(screen.getByRole("button", { name: "Customise point scanning" }));
  fireEvent.click(screen.getByRole("button", { name: "Grid then line" }));
  await first.started();
  fireEvent.change(screen.getByLabelText("Grid size"), { target: { value: "7" } });
  act(() => emitState({ ...initial, config: { ...initial.config, autoSelectEnabled: true } }));
  await act(async () => first.resolve({ ...initial, config: { ...initial.config, mode: "grid" } }));
  await waitFor(() => expect(mocks.invoke).toHaveBeenLastCalledWith("configure_point_scan", {
    config: { ...initial.config, mode: "grid", gridSize: 7, autoSelectEnabled: true },
  }));
});

it("does not take its own save's echo for a switch's Auto select change", async () => {
  render(<PointScan />);
  await screen.findByText(initial.message);
  const first = holdNextSave();
  more();
  fireEvent.click(screen.getByRole("button", { name: "Customise point scanning" }));
  fireEvent.click(screen.getByRole("button", { name: "Click options" }));
  const toggle = screen.getByRole("checkbox", { name: "Auto select" });
  fireEvent.click(toggle);
  await first.started();
  mocks.invoke.mockRejectedValueOnce("Disk is full.");
  fireEvent.click(toggle);
  const echo = { ...initial, config: { ...initial.config, autoSelectEnabled: true } };
  act(() => emitState(echo));
  await act(async () => first.resolve(echo));
  await screen.findByText("Disk is full.");
  expect(screen.getByRole("checkbox", { name: "Auto select" })).not.toBeChecked();
  fireEvent.click(screen.getByRole("button", { name: "Retry save" }));
  await waitFor(() => expect(mocks.invoke).toHaveBeenLastCalledWith("configure_point_scan", {
    config: { ...initial.config, autoSelectEnabled: false },
  }));
});

it("saves auto selection separately from scan movement and validates its delay", async () => {
  render(<PointScan />);
  await screen.findByText(initial.message);
  more();
  fireEvent.click(screen.getByRole("button", { name: "Customise point scanning" }));
  expect(screen.queryByRole("spinbutton", { name: "Auto select delay (seconds)" })).not.toBeInTheDocument();
  fireEvent.click(screen.getByRole("button", { name: "Click options" }));
  fireEvent.click(screen.getByRole("checkbox", { name: "Auto select" }));
  const delay = screen.getByRole("spinbutton", { name: "Auto select delay (seconds)" });
  expect(delay).toHaveValue(1);
  fireEvent.change(delay, { target: { value: "0.5" } });
  await waitFor(() => expect(mocks.invoke).toHaveBeenLastCalledWith("configure_point_scan", {
    config: { ...defaultPointScanConfig, autoSelectEnabled: true, autoSelectDelayMs: 500 },
  }));
  const calls = mocks.invoke.mock.calls.length;
  fireEvent.change(delay, { target: { value: "0.05" } });
  expect(mocks.invoke).toHaveBeenCalledTimes(calls);
});


it("customises individual settings, restores defaults and returns focus without saving on navigation", async () => {
  render(<PointScan />);
  await screen.findByText(initial.message);
  more();
  fireEvent.click(screen.getByRole("button", { name: "Customise keyboard" }));
  expect(mocks.invoke).toHaveBeenCalledTimes(1);
  expect(screen.getByRole("heading", { name: "Keyboard" })).toHaveFocus();
  expect(screen.queryByRole("checkbox", { name: "Auto select" })).not.toBeInTheDocument();
  expect(screen.getByRole("checkbox", { name: "Word prediction" })).toBeEnabled();
  expect(screen.getByRole("checkbox", { name: "Word prediction" })).toHaveAccessibleDescription("Runs on this computer.");
  fireEvent.click(screen.getByRole("checkbox", { name: "Word prediction" }));
  fireEvent.click(screen.getByRole("checkbox", { name: "Word prediction" }));
  mocks.invoke.mockClear();
  expect(screen.getByText("Adds a space after full stops, commas, question and exclamation marks.")).toBeInTheDocument();
  showNoteDetail("automatic spaces");
  expect(screen.getByText(/Only on the Letters and Symbols pages/)).toBeInTheDocument();
  fireEvent.click(screen.getByRole("button", { name: "Reverse" }));
  await waitFor(() => expect(mocks.invoke).toHaveBeenLastCalledWith("configure_point_scan", {
    config: expect.objectContaining({ scanPreferences: expect.objectContaining({ keyboard: { direction: "reverse" }, menu: {} }) })
  }));
  fireEvent.click(screen.getByRole("button", { name: "Use default for initial direction" }));
  expect(screen.getByRole("button", { name: "Forward" })).toHaveAttribute("aria-pressed", "true");
  fireEvent.click(screen.getByRole("button", { name: "Back to scanning settings" }));
  expect(screen.getByRole("button", { name: "Customise keyboard" })).toHaveFocus();
  fireEvent.click(screen.getByRole("button", { name: "Reverse" }));
  more();
  fireEvent.click(screen.getByRole("button", { name: "Customise keyboard" }));
  expect(screen.getByRole("button", { name: "Reverse" })).toHaveAttribute("aria-pressed", "true");
  expect(screen.queryByRole("button", { name: "Use default for initial direction" })).not.toBeInTheDocument();
});

it("offers accessible saved keyboard layouts and keeps the prior choice when saving fails", async () => {
  mocks.invoke.mockImplementation(async (command, args) => {
    if (command === "get_point_scan") return initial;
    if (command === "set_keyboard_layout") return { ...initial, config: { ...initial.config, keyboardLayout: args.layout } };
    return { ...initial, ...args };
  });
  render(<PointScan />);
  await screen.findByText(initial.message);
  more();
  fireEvent.click(screen.getByRole("button", { name: "Customise keyboard" }));
  expect(screen.getByRole("group", { name: "Keyboard layout" })).toBeInTheDocument();
  expect(screen.getByRole("button", { name: "QWERTY" })).toHaveAttribute("aria-pressed", "true");
  expect(screen.getByRole("button", { name: "Simple QWERTY" })).toBeInTheDocument();
  expect(screen.getByText("Familiar QWERTY key rows.")).toBeInTheDocument();
  expect(screen.queryByText("Frequent English letters and Space come first.")).not.toBeInTheDocument();
  fireEvent.click(screen.getByRole("button", { name: "Simple QWERTY" }));
  await waitFor(() => expect(mocks.invoke).toHaveBeenCalledWith("set_keyboard_layout", { layout: "simpleQwerty" }));
  await waitFor(() => expect(screen.getByRole("button", { name: "Simple QWERTY" })).toHaveAttribute("aria-pressed", "true"));
  expect(screen.getByText(/Three familiar letter rows/)).toBeInTheDocument();
  fireEvent.click(screen.getByRole("button", { name: "Common letters first" }));
  await waitFor(() => expect(mocks.invoke).toHaveBeenCalledWith("set_keyboard_layout", { layout: "commonLetters" }));
  await waitFor(() => expect(screen.getByRole("button", { name: "Common letters first" })).toHaveAttribute("aria-pressed", "true"));
  showNoteDetail("the Common letters first layout");
  expect(screen.getByText(/Static English key order/)).toBeInTheDocument();
  mocks.invoke.mockImplementation(async (command) => {
    if (command === "set_keyboard_layout") throw new Error("Cannot save scanning settings.");
    return initial;
  });
  fireEvent.click(screen.getByRole("button", { name: "QWERTY" }));
  expect(await screen.findByRole("alert")).toHaveTextContent("Cannot save scanning settings.");
  expect(screen.getByRole("button", { name: "Common letters first" })).toHaveAttribute("aria-pressed", "true");
});

it("names the auto scan rate stepper and describes toggles by their notes", async () => {
  render(<PointScan />);
  await screen.findByText(initial.message);
  expect(screen.getByRole("group", { name: "Auto scan rate" })).toHaveAccessibleDescription("Seconds per highlight. Less time means faster scanning.");
  expect(screen.getByRole("button", { name: "Decrease auto scan rate by 0.1 seconds" })).toBeEnabled();
  expect(screen.getByRole("button", { name: "Increase auto scan rate by 0.1 seconds" })).toBeEnabled();
  expect(screen.getByLabelText("Auto scan rate", { selector: "output" })).toHaveTextContent("1 s");
  more();
  const progress = screen.getByRole("checkbox", { name: "Show time remaining" });
  expect(progress).not.toBeChecked();
  fireEvent.click(progress);
  await waitFor(() => expect(mocks.invoke.mock.lastCall?.[1].config.scanPreferences.scanProgress).toBe(true));
  expect(screen.getByRole("checkbox", { name: "Sound while scanning" })).toHaveAccessibleDescription("Ticks as the highlight moves.");
  expect(within(screen.getByRole("group", { name: "Scanner colour" })).getByRole("radio", { name: "Blue" })).toBeChecked();
  fireEvent.click(screen.getByRole("button", { name: "Customise keyboard" }));
  expect(screen.getByRole("checkbox", { name: "Word prediction" })).toHaveAccessibleDescription("Runs on this computer.");
  expect(screen.getByRole("checkbox", { name: "Move away from the pointer" })).toHaveAccessibleDescription("Moves a panel or menu away while the pointer is over it.");
});

// A switch on this computer unless its key is empty, as an assignment brought from a phone can be.
const binding = (key: string, pressAction: SwitchAction, holdActions: SwitchAction[] = []): Binding => ({ id: `${pressAction}-${key}`, name: "Switch", key, pressAction, holdActions });
const selectSwitch = binding("Space", "select");
const needsBoth = "Manual scanning needs switches set to Next and Previous.";
const cannotScan = "This computer's switches cannot scan until they cover Next and Previous.";
const keyboardManual = { scanPreferences: { ...defaultScanPreferences, keyboard: { automatic: false } } };
it.each([
  { name: "the switches are unknown", switches: null, config: keyboardManual, note: "" },
  { name: "there is only Select", switches: [selectSwitch], config: {}, note: needsBoth },
  { name: "Previous is missing", switches: [selectSwitch, binding("KeyN", "next")], config: {}, note: needsBoth },
  { name: "Next is missing", switches: [selectSwitch, binding("KeyP", "back")], config: {}, note: needsBoth },
  { name: "Next and Previous belong to a switch with no key here", switches: [selectSwitch, binding("", "next", ["back"])], config: {}, note: needsBoth },
  { name: "a press and a hold cover both", switches: [binding("Space", "select", ["back"]), binding("KeyN", "next")], config: {}, note: "" },
  { name: "there is only Select and the keyboard is manual", switches: [selectSwitch], config: keyboardManual, note: cannotScan },
  { name: "there is only Select and every part is manual", switches: [selectSwitch], config: { automatic: false }, note: cannotScan },
  // The shared setting is off, but each part has its own automatic choice, so nothing scans manually.
  { name: "only the shared setting is manual", switches: [selectSwitch], config: { automatic: false, scanPreferences: { ...defaultScanPreferences, point: { automatic: true }, mouse: { automatic: true }, menu: { automatic: true }, keyboard: { automatic: true } } }, note: needsBoth },
  { name: "both are covered and the keyboard is manual", switches: [selectSwitch, binding("KeyN", "next"), binding("KeyP", "back")], config: keyboardManual, note: "" },
])("says beside Automatic scanning what manual scanning needs when $name", async ({ switches, config, note }) => {
  mocks.invoke.mockImplementation(async (command) => command === "get_point_scan" ? { ...initial, config: { ...defaultPointScanConfig, ...config } } : initial);
  render(<PointScan switches={switches} />);
  await screen.findByText(initial.message);
  const described = () => expect(screen.getByRole("checkbox", { name: "Automatic scanning" })).toHaveAccessibleDescription(note);
  described();
  // One manual part stops every part, so each card says the same.
  for (const card of ["point scanning", "mouse panel", "menus", "keyboard"]) {
    fireEvent.click(screen.getByRole("button", { name: `Customise ${card}` }));
    described();
    fireEvent.click(screen.getByRole("button", { name: /Back to scanning settings/ }));
  }
});

it("explains the missing switches by whether a part already scans manually", async () => {
  mocks.invoke.mockImplementation(async (command, args) => command === "get_point_scan" ? initial : { ...initial, config: args.config });
  render(<PointScan switches={[selectSwitch]} />);
  await screen.findByText(initial.message);
  showNoteDetail("manual scanning");
  expect(screen.getByText(/Add them on the Switches page first\. If any part scans manually without them, this computer's switches stop scanning every part\.$/)).toBeInTheDocument();
  fireEvent.click(screen.getByRole("checkbox", { name: "Automatic scanning" }));
  await waitFor(() => expect(screen.getByRole("checkbox", { name: "Automatic scanning" })).toHaveAccessibleDescription(cannotScan));
  // The same note, still open, now says how to get scanning back.
  expect(screen.getByText(/or turn Automatic scanning on for every part, which needs only Select\.$/)).toBeInTheDocument();
});

const radarFollows = "The Mouse panel's radar follows this speed until it has its own.";
const lineSteps = "In manual scanning, sets how far each press moves a line.";
it.each([
  { name: "point scanning is automatic and the radar follows", config: { radarStart: "pointer" as const }, summary: radarFollows, detail: null },
  { name: "point scanning is automatic and the radar is off", config: { radarStart: "off" as const }, summary: "", detail: null },
  { name: "point scanning is manual and the radar follows", config: { radarStart: "pointer" as const, scanPreferences: { ...defaultScanPreferences, point: { automatic: false } } }, summary: lineSteps, detail: /fewer presses\. The Mouse panel's radar follows this speed until it has its own\.$/ },
  { name: "every part is manual and the radar is off", config: { radarStart: "off" as const, automatic: false }, summary: lineSteps, detail: /^A slower speed takes shorter steps, so a line can stop on a small target\. A faster one crosses the screen in fewer presses\.$/ },
  { name: "the rest is manual and point scanning automatic", config: { radarStart: "off" as const, automatic: false, scanPreferences: { ...defaultScanPreferences, point: { automatic: true } } }, summary: "", detail: null },
  // Radar scanned by hand takes fixed steps, so it follows no speed.
  { name: "the mouse panel is manual, so its radar follows no speed", config: { radarStart: "pointer" as const, scanPreferences: { ...defaultScanPreferences, mouse: { automatic: false } } }, summary: "", detail: null },
  { name: "every part is manual and the radar is on", config: { radarStart: "pointer" as const, automatic: false }, summary: lineSteps, detail: /fewer presses\.$/ },
])("says what Line speed does when $name", async ({ config, summary, detail }) => {
  mocks.invoke.mockImplementation(async (command) => command === "get_point_scan" ? { ...initial, config: { ...defaultPointScanConfig, ...config } } : initial);
  render(<PointScan />);
  await screen.findByText(initial.message);
  fireEvent.click(screen.getByRole("button", { name: "Customise point scanning" }));
  expect(screen.getByRole("group", { name: "Line speed" })).toHaveAccessibleDescription(summary);
  if (detail) {
    showNoteDetail("line speed");
    expect(screen.getByText(detail)).toBeInTheDocument();
  } else expect(screen.queryByRole("button", { name: "More about line speed" })).not.toBeInTheDocument();
});

it("keeps rate values in manual mode and preserves keyboard settings when resetting overrides", async () => {
  render(<PointScan />);
  await screen.findByText(initial.message);
  more();
  fireEvent.click(screen.getByRole("button", { name: "Customise keyboard" }));
  fireEvent.click(screen.getByRole("checkbox", { name: "Word prediction" }));
  fireEvent.click(screen.getByRole("button", { name: "Decrease auto scan rate by 0.1 seconds" }));
  fireEvent.click(screen.getByRole("checkbox", { name: "Automatic scanning" }));
  expect(screen.getByRole("button", { name: "Decrease auto scan rate by 0.1 seconds" })).toBeDisabled();
  expect(screen.getByLabelText("Auto scan rate")).toHaveTextContent("0.9 s");
  fireEvent.click(screen.getByRole("button", { name: "Use default for auto scan rate" }));
  await waitFor(() => expect(screen.getByRole("group", { name: "Auto scan rate setting" })).toHaveFocus());
  expect(screen.getByRole("button", { name: "Decrease auto scan rate by 0.1 seconds" })).toBeDisabled();
  expect(screen.getByLabelText("Auto scan rate")).toHaveTextContent("1 s");
  fireEvent.click(screen.getByRole("button", { name: "Reset scanning overrides" }));
  expect(screen.getByRole("button", { name: "Decrease auto scan rate by 0.1 seconds" })).toBeEnabled();
  expect(screen.getByLabelText("Auto scan rate")).toHaveTextContent("1 s");
  expect(screen.getByRole("checkbox", { name: "Word prediction" })).not.toBeChecked();
  await waitFor(() => expect(mocks.invoke).toHaveBeenLastCalledWith("configure_point_scan", {
    config: expect.objectContaining({ wordPrediction: false, scanPreferences: expect.objectContaining({ keyboard: {} }) })
  }));
});

it("restores overview scroll and leaves point-specific values intact on override reset", async () => {
  render(<PointScan />);
  await screen.findByText(initial.message);
  document.documentElement.scrollTop = 380;
  more();
  fireEvent.click(screen.getByRole("button", { name: "Customise point scanning" }));
  expect(screen.queryByRole("button", { name: "Linear scanning" })).not.toBeInTheDocument();
  expect(screen.queryByRole("checkbox", { name: "Word prediction" })).not.toBeInTheDocument();
  fireEvent.click(screen.getByRole("button", { name: "Grid then line" }));
  fireEvent.click(screen.getByRole("button", { name: "Click options" }));
  fireEvent.click(screen.getByRole("checkbox", { name: "Auto select" }));
  fireEvent.click(screen.getByRole("button", { name: "Reverse" }));
  fireEvent.click(screen.getByRole("button", { name: "Reset scanning overrides" }));
  expect(screen.getByRole("button", { name: "Grid then line" })).toHaveAttribute("aria-pressed", "true");
  expect(screen.getByRole("checkbox", { name: "Auto select" })).toBeChecked();
  await waitFor(() => expect(mocks.invoke).toHaveBeenLastCalledWith("configure_point_scan", {
    config: expect.objectContaining({ mode: "grid", autoSelectEnabled: true, scanPreferences: expect.objectContaining({ point: {} }) })
  }));
  const calls = mocks.invoke.mock.calls.length;
  fireEvent.click(screen.getByRole("button", { name: "Back to scanning settings" }));
  expect(document.documentElement.scrollTop).toBe(380);
  expect(screen.getByRole("button", { name: "Customise point scanning" })).toHaveFocus();
  expect(mocks.invoke).toHaveBeenCalledTimes(calls);
  document.documentElement.scrollTop = 0;
});

it("brings the area header into view and restores the overview on Back", async () => {
  const previous = Object.getOwnPropertyDescriptor(HTMLElement.prototype, "scrollIntoView");
  const scrollIntoView = vi.fn();
  Object.defineProperty(HTMLElement.prototype, "scrollIntoView", { configurable: true, value: scrollIntoView });
  try {
    render(<PointScan />);
    await screen.findByText(initial.message);
    document.documentElement.scrollTop = 640;
    more();
  fireEvent.click(screen.getByRole("button", { name: "Customise keyboard" }));
    const heading = screen.getByRole("heading", { name: "Keyboard" });
    expect(heading).toHaveFocus();
    expect(scrollIntoView).toHaveBeenCalledExactlyOnceWith({ block: "start", behavior: "instant" });
    expect(scrollIntoView.mock.contexts[0]).toBe(heading.closest("header"));
    expect(document.documentElement.scrollTop).not.toBe(0);
    expect(mocks.invoke).toHaveBeenCalledTimes(1);
    fireEvent.click(screen.getByRole("button", { name: "Back to scanning settings" }));
    expect(screen.getByRole("button", { name: "Customise keyboard" })).toHaveFocus();
    expect(document.documentElement.scrollTop).toBe(640);
    expect(scrollIntoView).toHaveBeenCalledTimes(1);
  } finally {
    document.documentElement.scrollTop = 0;
    if (previous) Object.defineProperty(HTMLElement.prototype, "scrollIntoView", previous);
    else Reflect.deleteProperty(HTMLElement.prototype, "scrollIntoView");
  }
});

const radarFollowsLine = "Follows Line speed in Point scanning until you choose a speed here.";
const radarOwnSpeed = "How fast the beam turns and grows.";
const radarByHand = "Only used in automatic scanning.";
it.each([
  { name: "the mouse panel scans automatically and the radar follows", config: {}, summary: radarFollowsLine, detail: /^Sets how fast the beam turns and grows\. Areas move at the auto scan rate\.$/ },
  { name: "the mouse panel scans automatically and the radar has its own speed", config: { radarSpeed: 3 }, summary: radarOwnSpeed, detail: /^Areas move at the auto scan rate\.$/ },
  // Radar scanned by hand takes fixed steps, so no speed is in use, the radar's own or the line's.
  { name: "the mouse panel scans manually and the radar follows", config: { scanPreferences: { ...defaultScanPreferences, mouse: { automatic: false } } }, summary: radarByHand, detail: /^In manual scanning, Next and Previous turn the beam and move the pointer one fixed step at a time\. In automatic scanning the beam follows Line speed until you choose a speed here\.$/ },
  { name: "the mouse panel scans manually and the radar has its own speed", config: { radarSpeed: 3, scanPreferences: { ...defaultScanPreferences, mouse: { automatic: false } } }, summary: radarByHand, detail: /one fixed step at a time\. In automatic scanning the beam moves at the speed chosen here\.$/ },
  { name: "the mouse panel scans manually as the keyboard does", config: { scanPreferences: { ...defaultScanPreferences, keyboard: { automatic: false } } }, summary: radarByHand, detail: /one fixed step at a time\. In automatic scanning the beam follows Line speed until you choose a speed here\.$/ },
  { name: "the rest is manual and the mouse panel automatic", config: { automatic: false, scanPreferences: { ...defaultScanPreferences, mouse: { automatic: true } } }, summary: radarFollowsLine, detail: /^Sets how fast the beam turns and grows\./ },
])("says what Radar speed does when $name", async ({ config, summary, detail }) => {
  mocks.invoke.mockImplementation(async (command) => command === "get_point_scan" ? { ...initial, config: { ...defaultPointScanConfig, ...config } } : initial);
  render(<PointScan />);
  await screen.findByText(initial.message);
  fireEvent.click(screen.getByRole("button", { name: "Customise mouse panel" }));
  expect(screen.getByRole("group", { name: "Radar speed" })).toHaveAccessibleDescription(summary);
  for (const other of [radarFollowsLine, radarOwnSpeed, radarByHand].filter(other => other !== summary)) expect(screen.queryByText(other)).not.toBeInTheDocument();
  showNoteDetail("radar speed");
  expect(screen.getByText(detail)).toBeInTheDocument();
});

it("sets the radar speed on the mouse page, following line speed until chosen", async () => {
  mocks.invoke.mockImplementation(async (command, args) => command === "get_point_scan" ? { ...initial, config: { ...defaultPointScanConfig, speed: 1, radarSpeed: undefined } } : { ...initial, config: args.config });
  render(<PointScan />);
  await screen.findByText(initial.message);
  fireEvent.click(screen.getByRole("button", { name: "Customise mouse panel" }));
  const start = within(screen.getByRole("group", { name: "Start Radar" }));
  expect(start.getByRole("button", { name: "Choose an area" })).toHaveAttribute("aria-pressed", "true");
  fireEvent.click(start.getByRole("button", { name: "Off" }));
  await waitFor(() => expect(screen.queryByRole("group", { name: "Radar speed" })).not.toBeInTheDocument());
  fireEvent.click(start.getByRole("button", { name: "At the pointer" }));
  await waitFor(() => expect(mocks.invoke).toHaveBeenLastCalledWith("configure_point_scan", { config: expect.objectContaining({ radarStart: "pointer" }) }));
  fireEvent.click(start.getByRole("button", { name: "Choose an area" }));
  const radar = screen.getByRole("group", { name: "Radar speed" });
  expect(within(radar).getByRole("button", { name: "Slow" })).toHaveAttribute("aria-pressed", "true");
  expect(screen.getByText(/Follows Line speed in Point scanning until you choose a speed here/)).toBeInTheDocument();
  expect(screen.queryByRole("button", { name: "Follow line speed" })).not.toBeInTheDocument();
  fireEvent.click(within(radar).getByRole("button", { name: "Very fast" }));
  await waitFor(() => expect(mocks.invoke).toHaveBeenLastCalledWith("configure_point_scan", { config: { ...defaultPointScanConfig, speed: 1, radarSpeed: 4 } }));
  expect(within(screen.getByRole("group", { name: "Radar speed" })).getByRole("button", { name: "Very fast" })).toHaveAttribute("aria-pressed", "true");
  fireEvent.click(screen.getByRole("button", { name: "Follow line speed" }));
  await waitFor(() => expect(mocks.invoke).toHaveBeenLastCalledWith("configure_point_scan", { config: { ...defaultPointScanConfig, speed: 1, radarSpeed: null } }));
  const slow = within(screen.getByRole("group", { name: "Radar speed" })).getByRole("button", { name: "Slow" });
  expect(slow).toHaveAttribute("aria-pressed", "true");
  // Focus stays on the speeds when the button goes.
  await waitFor(() => expect(slow).toHaveFocus());
});

it("saves the shared panel pointer-avoidance choice from the mouse, keyboard and menu pages", async () => {
  mocks.invoke.mockImplementation(async (command, args) => command === "get_point_scan" ? initial : { ...initial, config: args.config });
  render(<PointScan />);
  await screen.findByText(initial.message);
  expect(screen.queryByRole("checkbox", { name: "Move away from the pointer" })).not.toBeInTheDocument();
  fireEvent.click(screen.getByRole("button", { name: "Customise mouse panel" }));
  expect(screen.getByRole("checkbox", { name: "Move away from the pointer" })).not.toBeChecked();
  fireEvent.click(screen.getByRole("checkbox", { name: "Move away from the pointer" }));
  await waitFor(() => expect(mocks.invoke).toHaveBeenLastCalledWith("configure_point_scan", { config: { ...defaultPointScanConfig, panelAvoidsPointer: true } }));
  fireEvent.click(screen.getByRole("button", { name: /Back to scanning settings/ }));
  more();
  fireEvent.click(screen.getByRole("button", { name: "Customise keyboard" }));
  expect(screen.getByRole("checkbox", { name: "Move away from the pointer" })).toBeChecked();
  fireEvent.click(screen.getByRole("button", { name: /Back to scanning settings/ }));
  more();
  fireEvent.click(screen.getByRole("button", { name: "Customise menus" }));
  expect(screen.getByRole("checkbox", { name: "Move away from the pointer" })).toBeChecked();
  expect(screen.getByText(/Set with the Position tile on the keyboard or mouse panel/)).toBeInTheDocument();
});

const scanSpeedSummary = "How long the pointer waits between blocks when it keeps moving.";
const automaticScanSpeed = /^Scan speed waits the mouse panel's Auto scan rate between blocks\. Choose Set a time/;
const manualScanSpeed = /^Scan speed waits the mouse panel's Auto scan rate between blocks, the rate saved for automatic scanning\. Choose Set a time/;
it.each([
  { name: "the mouse panel scans automatically", preferences: { mouse: { intervalMs: 1500 } }, app: {}, blockSpeed: scanSpeedSummary, rate: "Seconds per highlight. Less time means faster scanning.", detail: automaticScanSpeed },
  { name: "the mouse panel scans manually", preferences: { mouse: { automatic: false, intervalMs: 1500 } }, app: {}, blockSpeed: "Follows the auto scan rate while the mouse panel scans manually. Auto scan rate: 1.5 s", rate: "Used in automatic scanning, and by Block speed set to Scan speed.", detail: manualScanSpeed },
  { name: "it scans manually as the keyboard does", preferences: { keyboard: { automatic: false, intervalMs: 700 } }, app: {}, blockSpeed: "Follows the auto scan rate while the mouse panel scans manually. Auto scan rate: 1 s", rate: "Used in automatic scanning, and by Block speed set to Scan speed.", detail: manualScanSpeed },
  { name: "it scans manually with a time set", preferences: { mouse: { automatic: false, intervalMs: 1500 } }, app: { mouseBlockIntervalMs: 700 }, blockSpeed: scanSpeedSummary, rate: "Used in automatic scanning, and by Block speed set to Scan speed.", detail: manualScanSpeed },
  { name: "it scans manually with repeat off", preferences: { mouse: { automatic: false, intervalMs: 1500 } }, app: { mouseRepeatEnabled: false }, blockSpeed: "Turn on Repeat mouse movement and scrolling to use this.", rate: "Used in automatic scanning, and by Block speed set to Scan speed.", detail: manualScanSpeed },
])("says what Block speed's Scan speed follows when $name", async ({ preferences, app, blockSpeed, rate, detail }) => {
  const config = { ...defaultPointScanConfig, scanPreferences: { ...defaultScanPreferences, ...preferences } };
  mocks.invoke.mockImplementation(async (command) => command === "get_point_scan" ? { ...initial, config } : initial);
  render(<MouseSettings settings={{ ...structuredClone(browserState.settings), ...app }} />);
  await screen.findByText(initial.message);
  expect(screen.getByRole("group", { name: "Block speed" })).toHaveAccessibleDescription(blockSpeed);
  // The detail says what Scan speed does whichever Block speed is chosen, so it follows how the panel scans.
  showNoteDetail("block speed");
  expect(screen.getByText(detail)).toBeInTheDocument();
  expect(screen.queryByText(detail === manualScanSpeed ? automaticScanSpeed : manualScanSpeed)).not.toBeInTheDocument();
  expect(screen.getByRole("group", { name: "Auto scan rate" })).toHaveAccessibleDescription(rate);
});

it("keeps the keyboard's manual scan rate note free of Block speed", async () => {
  const config = { ...defaultPointScanConfig, scanPreferences: { ...defaultScanPreferences, keyboard: { automatic: false } } };
  mocks.invoke.mockImplementation(async (command) => command === "get_point_scan" ? { ...initial, config } : initial);
  render(<PointScan />);
  await screen.findByText(initial.message);
  fireEvent.click(screen.getByRole("button", { name: "Customise keyboard" }));
  expect(screen.getByRole("group", { name: "Auto scan rate" })).toHaveAccessibleDescription("Used in automatic scanning. Your rate is kept while scanning manually.");
});

it.each([
  { name: "the keyboard follows the shared setting", automatic: true, keyboard: {}, mouse: {}, badge: "Default", checked: true },
  { name: "the keyboard scans manually", automatic: true, keyboard: { automatic: false }, mouse: {}, badge: "Follows the keyboard", checked: false },
  { name: "the keyboard scans automatically and the rest manually", automatic: false, keyboard: { automatic: true }, mouse: {}, badge: "Follows the keyboard", checked: true },
  // Changing the shared setting would leave the mouse panel as the keyboard has it, so it is not the default.
  { name: "the keyboard's own choice matches the shared one", automatic: false, keyboard: { automatic: false }, mouse: {}, badge: "Follows the keyboard", checked: false },
  { name: "the keyboard's own automatic choice matches the shared one", automatic: true, keyboard: { automatic: true }, mouse: {}, badge: "Follows the keyboard", checked: true },
  { name: "the mouse panel has its own choice", automatic: true, keyboard: { automatic: false }, mouse: { automatic: true }, badge: "Custom", checked: true },
])("marks the mouse panel's automatic scanning $badge when $name", async ({ automatic, keyboard, mouse, badge, checked }) => {
  const config = { ...defaultPointScanConfig, automatic, scanPreferences: { ...defaultScanPreferences, keyboard, mouse } };
  mocks.invoke.mockImplementation(async (command) => command === "get_point_scan" ? { ...initial, config } : initial);
  render(<PointScan />);
  await screen.findByText(initial.message);
  fireEvent.click(screen.getByRole("button", { name: "Customise mouse panel" }));
  const setting = screen.getByRole("group", { name: "Automatic scanning setting" });
  expect(within(setting).getByText(badge)).toBeInTheDocument();
  for (const other of ["Default", "Follows the keyboard", "Custom"].filter(other => other !== badge)) expect(within(setting).queryByText(other)).not.toBeInTheDocument();
  expect(within(setting).getByRole("checkbox", { name: "Automatic scanning" })).toHaveProperty("checked", checked);
  // Only automatic scanning comes from the keyboard.
  expect(within(screen.getByRole("group", { name: "Auto scan rate setting" })).getByText("Default")).toBeInTheDocument();
});

it.each([
  { name: "the keyboard's choice", keyboard: { automatic: false }, reset: "Follow the keyboard for automatic scanning", badge: "Follows the keyboard", checked: false },
  { name: "the shared setting", keyboard: {}, reset: "Use default for automatic scanning", badge: "Default", checked: true },
])("names $name on the button that drops the mouse panel's own automatic scanning", async ({ keyboard, reset, badge, checked }) => {
  const config = { ...defaultPointScanConfig, scanPreferences: { ...defaultScanPreferences, keyboard, mouse: { automatic: !checked, intervalMs: 1500 } } };
  mocks.invoke.mockImplementation(async (command, args) => command === "get_point_scan" ? { ...initial, config } : { ...initial, config: args.config });
  render(<PointScan />);
  await screen.findByText(initial.message);
  fireEvent.click(screen.getByRole("button", { name: "Customise mouse panel" }));
  const setting = screen.getByRole("group", { name: "Automatic scanning setting" });
  expect(within(setting).getByText("Custom")).toBeInTheDocument();
  // The scan rate's own button still says Use default: only automatic scanning comes from the keyboard.
  expect(screen.getByRole("button", { name: "Use default for auto scan rate" })).toBeInTheDocument();
  fireEvent.click(within(setting).getByRole("button", { name: reset }));
  await waitFor(() => expect(within(setting).getByText(badge)).toBeInTheDocument());
  expect(within(setting).getByRole("checkbox", { name: "Automatic scanning" })).toHaveProperty("checked", checked);
});

// The card and the page it opens go by the same rule: the keyboard's own choice, whether or not it matches the shared one.
it.each([
  { name: "the keyboard's manual choice differs from the shared setting", automatic: true, keyboard: { automatic: false }, card: /Scans automatically or manually as the keyboard does$/ },
  { name: "the keyboard's manual choice matches the shared setting", automatic: false, keyboard: { automatic: false }, card: /Scans automatically or manually as the keyboard does$/ },
  { name: "the keyboard has no choice of its own", automatic: false, keyboard: {}, card: /Follows shared scan settings$/ },
  // The mouse panel's own choice wins over the keyboard's, so the card counts it and does not name the keyboard.
  { name: "the mouse panel has its own choice", automatic: true, keyboard: { automatic: false }, mouse: { automatic: true }, card: /1 scan setting changed$/ },
])("names the keyboard on the mouse panel's card only when it leads: $name", async ({ automatic, keyboard, mouse = {}, card }) => {
  const config = { ...defaultPointScanConfig, automatic, scanPreferences: { ...defaultScanPreferences, keyboard, mouse } };
  mocks.invoke.mockImplementation(async (command) => command === "get_point_scan" ? { ...initial, config } : initial);
  render(<PointScan />);
  await screen.findByText(initial.message);
  expect(screen.getByRole("button", { name: "Customise mouse panel" })).toHaveAccessibleDescription(card);
});

const movesAnyPanel = "Moves a panel or menu away while the pointer is over it.";
const movesMousePanelOnly = "With Choose tiles by touch on, this moves only the mouse panel.";
const staysPutWithTouch = /returns when the pointer moves away\. Menus, the keyboard and the icon of a shrunk panel stay put while Choose tiles by touch is on\.$/;
const staysPutToTouch = /returns when the pointer moves away\. Menus, the keyboard and the icon of a shrunk panel stay put, so you can touch them\.$/;
it.each([
  { touchPanels: false, panelAvoidsPointer: true, summary: movesAnyPanel, detail: staysPutWithTouch },
  { touchPanels: false, panelAvoidsPointer: false, summary: movesAnyPanel, detail: staysPutWithTouch },
  { touchPanels: true, panelAvoidsPointer: true, summary: movesMousePanelOnly, detail: staysPutToTouch },
  { touchPanels: true, panelAvoidsPointer: false, summary: movesMousePanelOnly, detail: staysPutToTouch },
])("says what moving away from the pointer moves with choosing tiles by touch $touchPanels and the setting $panelAvoidsPointer", async ({ touchPanels, panelAvoidsPointer, summary, detail }) => {
  const config = { ...defaultPointScanConfig, panelAvoidsPointer, scanPreferences: { ...defaultScanPreferences, touchPanels } };
  mocks.invoke.mockImplementation(async (command) => command === "get_point_scan" ? { ...initial, config } : initial);
  render(<PointScan />);
  await screen.findByText(initial.message);
  for (const card of ["mouse panel", "keyboard", "menus"]) {
    fireEvent.click(screen.getByRole("button", { name: `Customise ${card}` }));
    const toggle = screen.getByRole<HTMLInputElement>("checkbox", { name: "Move away from the pointer" });
    // One setting shared with the mouse panel, so it stays usable on every card.
    expect(toggle).toBeEnabled();
    expect(toggle.checked).toBe(panelAvoidsPointer);
    // The note says what the setting does, so it reads true whether it is on or off.
    expect(toggle).toHaveAccessibleDescription(summary);
    showNoteDetail("moving away from the pointer");
    expect(screen.getByText(detail)).toBeInTheDocument();
    fireEvent.click(screen.getByRole("button", { name: /Back to scanning settings/ }));
  }
});

it("shows what each scanner does after a selection and saves a choice for one", async () => {
  mocks.invoke.mockImplementation(async (command, args) => command === "get_point_scan" ? initial : { ...initial, config: args.config });
  render(<PointScan />);
  await screen.findByText(initial.message);
  const pressed = (name: string) => screen.getByRole("button", { name }).getAttribute("aria-pressed") === "true";
  more();
  expect(screen.getAllByRole("button", { name: "Usual for each scanner" }).map(button => button.getAttribute("aria-pressed"))).toEqual(["true", "true"]);
  fireEvent.click(screen.getByRole("button", { name: "Customise menus" }));
  more();
  expect(screen.queryByRole("button", { name: "Usual for each scanner" })).not.toBeInTheDocument();
  expect([pressed("Keep scanning"), pressed("Where I selected")]).toEqual([true, true]);
  fireEvent.click(screen.getByRole("button", { name: /Back to scanning settings/ }));
  fireEvent.click(screen.getByRole("button", { name: "Customise point scanning" }));
  more();
  expect(pressed("Wait for Select")).toBe(true);
  expect(screen.queryByText("Start again from")).not.toBeInTheDocument();
  fireEvent.click(screen.getByRole("button", { name: "Keep scanning" }));
  await waitFor(() => expect(mocks.invoke).toHaveBeenLastCalledWith("configure_point_scan", { config: { ...defaultPointScanConfig, scanPreferences: { ...defaultScanPreferences, point: { nextScan: "automatic" } } } }));
  fireEvent.click(screen.getByRole("button", { name: "Use default for after a selection" }));
  await waitFor(() => expect(pressed("Wait for Select")).toBe(true));
  fireEvent.click(screen.getByRole("button", { name: /Back to scanning settings/ }));
  fireEvent.click(screen.getByRole("button", { name: "Customise mouse panel" }));
  more();
  expect([pressed("Keep scanning"), pressed("The beginning")]).toEqual([true, true]);
  fireEvent.click(screen.getByRole("button", { name: "Where I selected" }));
  await waitFor(() => expect(mocks.invoke.mock.lastCall?.[1].config.scanPreferences.mouse).toEqual({ startFrom: "selection" }));
});

it("saves a choice for every scanner and shows it in each", async () => {
  mocks.invoke.mockImplementation(async (command, args) => command === "get_point_scan"
    ? { ...initial, config: { ...initial.config, automatic: false, keyboardWaitAfterTyping: true } } : { ...initial, config: args.config });
  render(<PointScan />);
  await screen.findByText(initial.message);
  more();
  // Point scanning and scanners with their own setting still use it.
  expect(screen.getByRole("button", { name: "Keep scanning" })).toBeEnabled();
  // The saved wait is the person's own setting, so it shows without opening the detail.
  expect(screen.getByText("The keyboard waits for Select, as saved earlier.")).toBeInTheDocument();
  fireEvent.click(screen.getByRole("button", { name: "Keep scanning" }));
  await waitFor(() => expect(mocks.invoke.mock.lastCall?.[1].config.scanPreferences.nextScan).toBe("automatic"));
  expect(screen.queryByText("The keyboard waits for Select, as saved earlier.")).not.toBeInTheDocument();
  fireEvent.click(screen.getByRole("button", { name: "Where I selected" }));
  await waitFor(() => expect(mocks.invoke.mock.lastCall?.[1].config.scanPreferences.startFrom).toBe("selection"));
  fireEvent.click(screen.getByRole("button", { name: "Customise keyboard" }));
  more();
  expect(screen.getByRole("button", { name: "Keep scanning" })).toHaveAttribute("aria-pressed", "true");
  expect(screen.getByRole("button", { name: "Keep scanning" })).toBeDisabled();
  expect(screen.getByRole("button", { name: "Where I selected" })).toHaveAttribute("aria-pressed", "true");
  expect(screen.getByRole("button", { name: "Where I selected" })).toBeEnabled();
  fireEvent.click(screen.getByRole("button", { name: "The beginning" }));
  await waitFor(() => expect(mocks.invoke.mock.lastCall?.[1].config.scanPreferences.keyboard).toEqual({ startFrom: "beginning" }));
  fireEvent.click(screen.getByRole("button", { name: "Reset scanning overrides" }));
  await waitFor(() => expect(mocks.invoke.mock.lastCall?.[1].config.scanPreferences.keyboard).toEqual({}));
  expect(screen.getByRole("button", { name: "Where I selected" })).toHaveAttribute("aria-pressed", "true");
});

it("shows a keyboard set back to standard as it will behave", async () => {
  const saved = { ...initial, config: { ...initial.config, keyboardWaitAfterTyping: true, scanPreferences: { ...defaultScanPreferences, keyboard: { nextScan: "standard" as const } } } };
  mocks.invoke.mockImplementation(async (command, args) => command === "get_point_scan" ? saved : { ...saved, config: args.config });
  render(<PointScan />);
  await screen.findByText(initial.message);
  more();
  fireEvent.click(screen.getByRole("button", { name: "Customise keyboard" }));
  more();
  expect(screen.getByRole("button", { name: "Keep scanning" })).toHaveAttribute("aria-pressed", "true");
});

it("keeps a saved wait after typing as the keyboard's usual behaviour", async () => {
  const saved = { ...initial, config: { ...initial.config, keyboardWaitAfterTyping: true } };
  mocks.invoke.mockImplementation(async (command, args) => command === "get_point_scan" ? saved : { ...saved, config: args.config });
  render(<PointScan />);
  await screen.findByText(initial.message);
  more();
  fireEvent.click(screen.getByRole("button", { name: "Customise keyboard" }));
  more();
  expect(screen.getByText("Waits by default, saved earlier as After typing.")).toBeInTheDocument();
  expect(screen.getByRole("button", { name: "Wait for Select" })).toHaveAttribute("aria-pressed", "true");
  fireEvent.click(screen.getByRole("button", { name: "Keep scanning" }));
  await waitFor(() => expect(mocks.invoke.mock.lastCall?.[1].config.scanPreferences.keyboard).toEqual({ nextScan: "automatic" }));
  expect(screen.getByRole("button", { name: "Keep scanning" })).toHaveAttribute("aria-pressed", "true");
  fireEvent.click(screen.getByRole("button", { name: "Wait for Select" }));
  await waitFor(() => expect(mocks.invoke.mock.lastCall?.[1].config.scanPreferences.keyboard).toEqual({ nextScan: "wait" }));
  fireEvent.click(screen.getByRole("checkbox", { name: "Automatic scanning" }));
  await waitFor(() => expect(screen.getByRole("button", { name: "Wait for Select" })).toBeDisabled());
  expect(screen.getByRole("button", { name: "Wait for Select" })).toHaveAttribute("aria-pressed", "true");
  fireEvent.click(screen.getByRole("checkbox", { name: "Automatic scanning" }));
  await waitFor(() => expect(screen.getByRole("button", { name: "Wait for Select" })).toBeEnabled());
  expect(screen.getByRole("button", { name: "Wait for Select" })).toHaveAttribute("aria-pressed", "true");
});

it.each([100, 250, 750, 10000])("adjusts and persists the shared interval from %i ms without rounding legacy values", async (rate) => {
  mocks.invoke.mockImplementation(async (command, args) => command === "get_point_scan"
    ? { ...initial, config: { ...initial.config, blockIntervalMs: rate } } : { ...initial, ...args });
  render(<PointScan />);
  await screen.findByText(initial.message);
  const decrease = screen.getByRole("button", { name: "Decrease auto scan rate by 0.1 seconds" });
  const increase = screen.getByRole("button", { name: "Increase auto scan rate by 0.1 seconds" });
  expect(decrease).toHaveProperty("disabled", rate === 100);
  expect(increase).toHaveProperty("disabled", rate === 10000);
  const next = rate === 100 ? 200 : Math.max(100, rate - 100);
  fireEvent.click(rate === 100 ? increase : decrease);
  expect(screen.getByLabelText("Auto scan rate")).toHaveTextContent(`${next / 1000} s`);
  await waitFor(() => expect(mocks.invoke).toHaveBeenLastCalledWith("configure_point_scan", {
    config: expect.objectContaining({ blockIntervalMs: next })
  }));
});

it("shows every scanner's settings card and keeps advanced settings collapsed", async () => {
  render(<PointScan />);
  await screen.findByText(initial.message);
  expect(screen.getByRole("button", { name: "Customise point scanning" })).toBeVisible();
  expect(screen.getByRole("button", { name: "Customise mouse panel" })).toBeVisible();
  expect(screen.queryByRole("group", { name: "Method" })).toBeNull();
  expect(screen.getByRole("checkbox", { name: "Automatic scanning" })).toBeVisible();
  expect(screen.queryByRole("radio", { name: "Blue" })).toBeNull();
  expect(screen.getByRole("heading", { name: "Settings for each part", level: 2 })).toBeVisible();
  for (const name of ["point scanning", "mouse panel", "menus"]) expect(screen.getByRole("button", { name: `Customise ${name}` })).toHaveAccessibleDescription(/Follows shared scan settings$/);
  expect(screen.getByRole("button", { name: "Customise keyboard" })).toHaveTextContent("Follows shared scan settings");
  more();
  expect(screen.getByRole("radio", { name: "Blue" })).toBeChecked();
  fireEvent.click(screen.getByRole("button", { name: "More options" }));
  fireEvent.click(screen.getByRole("button", { name: "Customise point scanning" }));
  expect(screen.getByRole("group", { name: "Method" })).toBeVisible();
  expect(screen.getByRole("group", { name: "Line speed" })).toBeVisible();
  expect(mocks.invoke.mock.calls.some(([command]) => command === "configure_point_scan")).toBe(false);
});

it("names the saved Panel scanning mode and returns focus to the Mouse panel card", async () => {
  mocks.invoke.mockImplementation((command) => command === "get_point_scan" ? Promise.resolve({ ...initial, config: { ...defaultPointScanConfig, controlMode: "mouse" } }) : Promise.resolve(initial));
  render(<PointScan />);
  await screen.findByText(initial.message);
  expect(screen.getByRole("group", { name: "Select starts" })).toHaveAccessibleDescription("Home offers Point, Mouse, Keyboard and command menus. Last mode used: Panel scanning");
  expect(screen.getByText("Mouse panel", { selector: "strong" })).toBeInTheDocument();
  const mouse = screen.getByRole("button", { name: "Customise mouse panel" });
  mouse.focus();
  fireEvent.click(mouse);
  expect(screen.getByRole("heading", { name: "Mouse panel", level: 2 })).toHaveFocus();
  fireEvent.click(screen.getByRole("button", { name: "Back to scanning settings" }));
  expect(screen.getByRole("button", { name: "Customise mouse panel" })).toHaveFocus();
});

// The Mouse page as the app shows it: the mouse panel's scanning settings with the pointer settings among them.
function MouseSettings({ settings = browserState.settings }: { settings?: AppSettings }) {
  const scanning = useScanning();
  return <ScanningSection controller={scanning} panelPage="mouse" settings={settings} onSettingsChange={() => {}} />;
}

it("saves the accessible Mouse stop choice and retains failed edits for retry", async () => {
  render(<MouseSettings />);
  const release = screen.getByRole("button", { name: "On switch release" });
  await waitFor(() => expect(release).toBeEnabled());
  expect(release).toHaveAttribute("aria-pressed", "true");
  expect(screen.getByRole("group", { name: "Stop repeating" })).toBeInTheDocument();
  const press = screen.getByRole("button", { name: "On switch press" });
  press.focus();
  fireEvent.click(press);
  await waitFor(() => expect(mocks.invoke).toHaveBeenCalledWith("configure_point_scan", {
    config: { ...defaultPointScanConfig, mouseRepeatStopEdge: "press" },
  }));
  await waitFor(() => expect(press).toBeEnabled());
  expect(press).toHaveAttribute("aria-pressed", "true");
  mocks.invoke.mockRejectedValueOnce("Disk is full.");
  fireEvent.click(release);
  const alert = await screen.findByRole("alert");
  expect(alert).toHaveTextContent("Disk is full.");
  // The failure shows once, beside the control that changed.
  expect(alert.closest('[data-section="pointer"]')).not.toBeNull();
  expect(release).toHaveAttribute("aria-pressed", "true");
  expect(screen.getByText("Scanning settings have unsaved changes.")).toBeInTheDocument();
  fireEvent.click(screen.getByRole("button", { name: "Retry save" }));
  await screen.findByText("Saved automatically.");
  expect(mocks.invoke).toHaveBeenLastCalledWith("configure_point_scan", {
    config: { ...defaultPointScanConfig, mouseRepeatStopEdge: "release" },
  });
});

it("hides the empty status box while scanning runs and the save status sits beside Mouse pointer", async () => {
  mocks.invoke.mockImplementation(async (command, args) =>
    command === "get_point_scan" ? { ...initial, enabled: true } : { ...initial, enabled: true, ...args },
  );
  const { container } = render(<MouseSettings />);
  const press = screen.getByRole("button", { name: "On switch press" });
  await waitFor(() => expect(press).toBeEnabled());
  expect(container.querySelector(".scanner-status")).toHaveTextContent("Saved automatically.");
  fireEvent.click(press);
  await waitFor(() => expect(press).toHaveAttribute("aria-pressed", "true"));
  await waitFor(() => expect(container.querySelector(".scanner-status")).toBeNull());
  expect(container.querySelector('[data-section="pointer"]')).toHaveTextContent("Saved automatically.");
});

it("defaults old settings to Medium and saves one shared panel size", async () => {
  const oldPreferences = { ...defaultScanPreferences, panelSize: undefined };
  mocks.invoke.mockImplementation(async (command, args) => command === "get_point_scan"
    ? { ...initial, config: { ...initial.config, scanPreferences: oldPreferences } }
    : { ...initial, ...args });
  render(<PointScan />);
  await screen.findByText(initial.message);
  more();
  expect(screen.getByRole("button", { name: "Medium" })).toHaveAttribute("aria-pressed", "true");
  fireEvent.click(screen.getByRole("button", { name: "Small" }));
  await waitFor(() => expect(mocks.invoke).toHaveBeenLastCalledWith("configure_point_scan", {
    config: expect.objectContaining({ scanPreferences: expect.objectContaining({ panelSize: "small" }) })
  }));
  fireEvent.click(screen.getByRole("button", { name: "Customise mouse panel" }));
  expect(screen.queryByText("Panel size")).not.toBeInTheDocument();
});

it("defaults old settings to Match system and saves one shared panel theme", async () => {
  vi.stubGlobal("matchMedia", (query: string) => ({ matches: query === "(prefers-color-scheme: dark)", addEventListener: vi.fn(), removeEventListener: vi.fn() }));
  const oldPreferences = { ...defaultScanPreferences, panelTheme: undefined };
  mocks.invoke.mockImplementation(async (command, args) => command === "get_point_scan"
    ? { ...initial, config: { ...initial.config, scanPreferences: oldPreferences } }
    : { ...initial, ...args });
  render(<PointScan />);
  await screen.findByText(initial.message);
  more();
  const group = screen.getByRole("group", { name: "Panel theme" });
  expect(within(group).getByRole("button", { name: "Match system" })).toHaveAttribute("aria-pressed", "true");
  expect(screen.getByRole("img", { name: /scanner highlight sample/ })).not.toHaveClass("light");
  fireEvent.click(within(group).getByRole("button", { name: "Light" }));
  await waitFor(() => expect(mocks.invoke).toHaveBeenLastCalledWith("configure_point_scan", {
    config: expect.objectContaining({ scanPreferences: expect.objectContaining({ panelTheme: "light", panelSize: "medium" }) })
  }));
  expect(screen.getByRole("img", { name: /scanner highlight sample/ })).toHaveClass("light");
  fireEvent.click(screen.getByRole("button", { name: "Customise mouse panel" }));
  expect(screen.queryByText("Panel theme")).not.toBeInTheDocument();
});

it("defaults older panels to solid and coloured and saves appearance changes", async () => {
  const oldPreferences = { ...defaultScanPreferences, panelColors: undefined, panelOpacity: undefined };
  mocks.invoke.mockImplementation(async (command, args) => command === "get_point_scan"
    ? { ...initial, config: { ...initial.config, scanPreferences: oldPreferences } }
    : { ...initial, ...args });
  render(<PointScan />);
  await screen.findByText(initial.message);
  more();
  const opacity = within(screen.getByRole("group", { name: "Panel opacity" }));
  expect(opacity.getByRole("button", { name: "100%" })).toHaveAttribute("aria-pressed", "true");
  fireEvent.click(opacity.getByRole("button", { name: "70%" }));
  await waitFor(() => expect(mocks.invoke).toHaveBeenLastCalledWith("configure_point_scan", {
    config: expect.objectContaining({ scanPreferences: expect.objectContaining({ panelOpacity: 70 }) })
  }));
  const toggle = screen.getByRole("checkbox", { name: "Colour the built-in panels" });
  expect(toggle).toBeChecked();
  fireEvent.click(toggle);
  await waitFor(() => expect(mocks.invoke).toHaveBeenLastCalledWith("configure_point_scan", {
    config: expect.objectContaining({ scanPreferences: expect.objectContaining({ panelColors: false, panelSize: "medium" }) })
  }));
  fireEvent.click(screen.getByRole("button", { name: "Customise mouse panel" }));
  expect(screen.queryByRole("checkbox", { name: "Colour the built-in panels" })).not.toBeInTheDocument();
});

it("saves row groups beside the pattern older versions read and lets an area choose its own", async () => {
  // The keyboard's own pattern was saved before row groups existed.
  const saved = { ...initial, config: { ...initial.config, scanPreferences: { ...defaultScanPreferences, keyboard: { pattern: "grouped" as const } } } };
  mocks.invoke.mockImplementation(async (command, args) => command === "get_point_scan" ? saved : { ...initial, config: args.config });
  render(<PointScan />);
  await screen.findByText(initial.message);
  const calls = mocks.invoke.mock.calls.length;
  fireEvent.click(screen.getByRole("button", { name: "Show examples" }));
  fireEvent.click(screen.getByRole("button", { name: "Stop examples" }));
  expect(mocks.invoke).toHaveBeenCalledTimes(calls);
  expect(screen.getByRole("button", { name: "Row scanning" })).toHaveAttribute("aria-pressed", "true");
  fireEvent.click(screen.getByRole("button", { name: "Row and group scanning" }));
  await waitFor(() => expect(mocks.invoke.mock.lastCall?.[1].config.scanPreferences).toMatchObject({ pattern: "grouped", rowGroups: true }));
  expect(screen.getByRole("button", { name: "Row and group scanning" })).toHaveAttribute("aria-pressed", "true");
  const card = (name: string) => screen.getByRole("button", { name: `Customise ${name}` });
  // Menus follow the shared choice; the keyboard keeps the pattern it saved.
  expect(card("menus")).toHaveTextContent("Follows shared scan settings");
  expect(card("keyboard")).toHaveTextContent("1 scan setting changed");
  fireEvent.click(card("menus"));
  expect(screen.getByRole("button", { name: "Row and group scanning" })).toHaveAttribute("aria-pressed", "true");
  fireEvent.click(screen.getByRole("button", { name: "Linear scanning" }));
  await waitFor(() => expect(mocks.invoke.mock.lastCall?.[1].config.scanPreferences.menu).toEqual({ pattern: "linear", rowGroups: false }));
  fireEvent.click(screen.getByRole("button", { name: "Row and group scanning" }));
  await waitFor(() => expect(mocks.invoke.mock.lastCall?.[1].config.scanPreferences.menu).toEqual({ pattern: "grouped", rowGroups: true }));
  fireEvent.click(screen.getByRole("button", { name: "Use default for scanning pattern" }));
  await waitFor(() => expect(mocks.invoke.mock.lastCall?.[1].config.scanPreferences.menu).toStrictEqual({ pattern: undefined, rowGroups: undefined }));
  expect(screen.getByRole("button", { name: "Row and group scanning" })).toHaveAttribute("aria-pressed", "true");
});

it("saves first-item and in-group timing, which start off", async () => {
  render(<PointScan />);
  await screen.findByText(initial.message);
  const first = screen.getByRole("group", { name: "Extra time on the first item" });
  expect(within(first).getByRole("status", { name: "Extra time on the first item" })).toHaveTextContent("Off");
  expect(within(first).getByRole("button", { name: "Decrease extra time on the first item by 0.1 seconds" })).toBeDisabled();
  const group = screen.getByRole("group", { name: "Time inside a row or group" });
  expect(within(group).getByRole("button", { name: "Same rate" })).toHaveAttribute("aria-pressed", "true");
  // A tenth of a second at a time.
  for (let i = 0; i < 3; i++) {
    fireEvent.click(within(first).getByRole("button", { name: "Increase extra time on the first item by 0.1 seconds" }));
    await waitFor(() => expect(mocks.invoke.mock.lastCall?.[1].config.scanPreferences.firstItemMs).toBe(100 + i * 100));
  }
  expect(within(first).getByRole("status", { name: "Extra time on the first item" })).toHaveTextContent("0.3 s");
  fireEvent.click(within(group).getByRole("button", { name: "Twice as long" }));
  await waitFor(() => expect(mocks.invoke.mock.lastCall?.[1].config.scanPreferences.groupRatePercent).toBe(200));
});

it("turns shrinking panels after inactivity on and off, and keeps the time chosen for it", async () => {
  render(<PointScan />);
  await screen.findByText(initial.message);
  more();
  const saved = () => mocks.invoke.mock.lastCall?.[1].config.scanPreferences;
  const hide = screen.getByRole("checkbox", { name: "Shrink panels after inactivity" });
  const time = () => screen.queryByRole("group", { name: "Time before panels shrink" });
  expect(hide).not.toBeChecked();
  expect(hide).toHaveAccessibleDescription("Shrinks an open panel to an icon when you stop using switches.");
  expect(time()).toBeNull();
  fireEvent.click(screen.getByRole("button", { name: "More about shrinking panels after inactivity" }));
  expect(screen.getByText("Press any switch to bring the panel back as it was. That press does nothing else, unless the switch opens a panel or stops scanning. With Choose tiles by touch on, a touch or click on the icon brings it back too.")).toBeVisible();
  // On, it starts at 30 seconds and moves five seconds at a time.
  fireEvent.click(hide);
  await waitFor(() => expect(saved().hidePanels).toBe(true));
  await waitFor(() => expect(hide).toBeChecked());
  expect(screen.getByRole("status", { name: "Time before panels shrink" })).toHaveTextContent("30 s");
  expect(time()).toHaveAccessibleDescription("Using a switch starts the time again.");
  fireEvent.click(screen.getByRole("button", { name: "More about the time before panels shrink" }));
  expect(screen.getByText("Set from 5 to 300 seconds.")).toBeVisible();
  for (let i = 1; i <= 5; i++) {
    fireEvent.click(screen.getByRole("button", { name: "Decrease time before panels shrink by 5 seconds" }));
    await waitFor(() => expect(saved().hidePanelAfterMs).toBe(30000 - i * 5000));
  }
  // The shortest time is not off.
  await waitFor(() => expect(screen.getByRole("button", { name: "Decrease time before panels shrink by 5 seconds" })).toBeDisabled());
  fireEvent.click(screen.getByRole("button", { name: "Increase time before panels shrink by 5 seconds" }));
  await waitFor(() => expect(saved().hidePanelAfterMs).toBe(10000));
  // Off and on again, the time is as it was.
  fireEvent.click(hide);
  await waitFor(() => expect(saved()).toMatchObject({ hidePanels: false, hidePanelAfterMs: 10000 }));
  await waitFor(() => expect(time()).toBeNull());
  fireEvent.click(hide);
  await waitFor(() => expect(saved()).toMatchObject({ hidePanels: true, hidePanelAfterMs: 10000 }));
  expect(await screen.findByRole("status", { name: "Time before panels shrink" })).toHaveTextContent("10 s");
  // Choosing tiles by touch is off until it is asked for, and saved with the shared choices.
  const touch = screen.getByRole("checkbox", { name: "Choose tiles by touch" });
  expect(touch).not.toBeChecked();
  expect(touch).toHaveAccessibleDescription("A touch or mouse click on a tile chooses it.");
  expect(mocks.invoke.mock.lastCall?.[1].config.scanPreferences.touchPanels).not.toBe(true);
  fireEvent.click(touch);
  await waitFor(() => expect(mocks.invoke.mock.lastCall?.[1].config.scanPreferences.touchPanels).toBe(true));
  await waitFor(() => expect(touch).toBeChecked());
  fireEvent.click(touch);
  await waitFor(() => expect(mocks.invoke.mock.lastCall?.[1].config.scanPreferences.touchPanels).toBe(false));
  // A single scanner has no time of its own.
  fireEvent.click(screen.getByRole("button", { name: "Customise menus" }));
  await screen.findByRole("button", { name: "Back to scanning settings" });
  expect(screen.queryByRole("checkbox", { name: "Shrink panels after inactivity" })).toBeNull();
  expect(time()).toBeNull();
});


it("keeps the prediction position when word prediction is turned off", async () => {
  render(<PointScan />);
  await screen.findByText(initial.message);
  more();
  fireEvent.click(screen.getByRole("button", { name: "Customise keyboard" }));
  const prediction = screen.getByRole("checkbox", { name: "Word prediction" });
  expect(prediction).toBeChecked();
  expect(prediction).toHaveAccessibleDescription("Runs on this computer.");
  for (const retired of ["Nearby-key suggestions", "Abbreviation suggestions", "Learn from my typing"]) {
    expect(screen.queryByRole("checkbox", { name: retired })).toBeNull();
  }
  expect(screen.queryByRole("button", { name: /Forget learned words/ })).toBeNull();
  expect(screen.getByRole("button", { name: "Above the keys" })).toHaveAttribute("aria-pressed", "true");
  fireEvent.click(screen.getByRole("button", { name: "Predictions tile only" }));
  await waitFor(() => expect(mocks.invoke.mock.lastCall?.[1].config.predictionPosition).toBe("tile"));
  const left = screen.getByRole("button", { name: "Left of the keys" });
  fireEvent.click(left);
  await waitFor(() => expect(left).toHaveAttribute("aria-pressed", "true"));
  fireEvent.click(prediction);
  await waitFor(() => expect(mocks.invoke).toHaveBeenLastCalledWith("configure_point_scan", {
    config: expect.objectContaining({ wordPrediction: false, predictionPosition: "left" })
  }));
});

it("says scanning waits for Select after the pass limit", async () => {
  render(<PointScan />);
  await screen.findByText(initial.message);
  more();
  expect(screen.getByRole("group", { name: "Pass limit" })).toHaveAccessibleDescription("After this many automatic passes, scanning waits for Select.");
  expect(screen.queryByText(/After clicking or reaching the pass limit/)).not.toBeInTheDocument();
});

it("opens the scanning guide in the browser instead of explaining scanning on the page", async () => {
  const open = vi.spyOn(api, "openUrl").mockResolvedValue();
  render(<PointScan />);
  await screen.findByText(initial.message);
  fireEvent.click(screen.getByRole("link", { name: "How scanning works" }));
  expect(open).toHaveBeenCalledWith(externalUrls.scanningGuide);
  open.mockRestore();
});

it("shows a failed shared save once, in the status at the top", async () => {
  render(<PointScan />);
  await screen.findByText(initial.message);
  mocks.invoke.mockRejectedValueOnce("Disk is full.");
  fireEvent.click(screen.getByRole("button", { name: "Last mode used" }));
  const alert = await screen.findByRole("alert");
  expect(alert).toHaveTextContent("Disk is full.");
  expect(alert.closest(".scanner-status")).not.toBeNull();
  expect(screen.getAllByRole("button", { name: "Retry save" })).toHaveLength(1);
});

it("says in the Stop repeating note that press timing does not hold a stop back", async () => {
  render(<MouseSettings />);
  await waitFor(() => expect(screen.getByRole("button", { name: "On switch release" })).toBeEnabled());
  const stop = screen.getByRole("group", { name: "Stop repeating" });
  expect(stop).toHaveAccessibleDescription("Applies to mouse movement, scrolling, repeating keys and held keys.");
  showNoteDetail("stopping repeats");
  expect(screen.getByText(/If you press a second switch while one is held, the first one decides\. Press timing never holds back a stop, so a press too short or too soon to count still stops it\.$/)).toBeInTheDocument();
});
