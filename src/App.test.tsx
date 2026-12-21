import { act, fireEvent, render, screen, waitFor, within } from "@testing-library/react";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import { App } from "./App";
import { api, browserState, resetBrowserPanels } from "./api";
import { externalUrls } from "./externalUrls";
import type { AccountView, BluetoothState, SwitchProfile, SwitchSettings } from "./types";

import * as switchHooks from "./scanning/useSwitches";
import * as scanHooks from "./scanning/useScanning";
import * as practiceModule from "./scanning/SwitchPractice";
import { defaultScanPreferences } from "./scanning/preferences";
import { captureHandler, openSettingsCategory, showNoteDetail, signedIn, signedOut } from "./test-utils";

const defaultBrowserState = structuredClone(browserState);
/** Checks the sidebar ends with these entries, in order, found by their accessible names. */
const expectNavigationEndsWith = (names: readonly string[]) => {
  const navigation = within(screen.getByRole("navigation", { name: "Pages" }));
  expect(navigation.getAllByRole("button").slice(-names.length)).toEqual(names.map((name) => navigation.getByRole("button", { name })));
};
/** A loaded scanning controller using this config, with its live state adjusted by `state`. */
const scanningController = (config: scanHooks.ScanningController["config"] = scanHooks.defaultPointScanConfig, state: Partial<NonNullable<scanHooks.ScanningController["state"]>> = {}, update = vi.fn()): scanHooks.ScanningController =>
  ({ config, state: { config, supported: true, enabled: false, paused: false, phase: "idle", message: "", ...state }, pending: 0, error: null, unsaved: false, update, chooseKeyboardLayout: vi.fn(), retry: vi.fn() });
/** Presses Next on each setup step in turn, checking the guide is on that step, and answers Last choices on the way. */
const continueThrough = async (steps: readonly string[]) => {
  for (const step of steps) {
    expect(await screen.findByRole("dialog", { name: step })).toBeInTheDocument();
    if (step === "Last choices") {
      fireEvent.click(screen.getByRole("button", { name: "Start manually" }));
      fireEvent.click(screen.getByRole("button", { name: "Don’t share" }));
    }
    fireEvent.click(screen.getByRole("button", { name: "Next" }));
  }
};
/** The computer path up to Add your switch, after Input access on a Mac. */
const toSwitchStep = ["How will you connect?", "Scanning pace", "Last choices"] as const;

describe("Switchify PC shell", () => {
  beforeEach(() => {
    // Restore every field, so one added to the state later cannot leak between tests.
    Object.assign(browserState, structuredClone(defaultBrowserState));
    browserState.capabilities.platform = "windows";
    browserState.setup = { shown: true, completed: false, autoOpenEligible: false };
    resetBrowserPanels();
  });

  afterEach(() => {
    vi.restoreAllMocks();
  });

  function localSwitches(): switchHooks.SwitchController {
    const settings: SwitchSettings = { schemaVersion: 1, holdIntervalMs: 1000, bindings: [{ id: "space", name: "Space switch", key: "Space", pressAction: "select", holdActions: [] }] };
    return { settings, state: { settings, capture: { active: false, key: null, error: null }, supported: true, error: null, escapeHoldMs: 4000, resumeHoldMs: 3000, unavailableKeys: [] }, pending: 0, error: null, capturing: false, unsaved: false, update: vi.fn(), remove: vi.fn(), capture: vi.fn(), cancelCapture: vi.fn().mockResolvedValue(undefined), setKeyboardEntry: vi.fn().mockResolvedValue({ ok: true }), retry: vi.fn() };
  }

  it("offers contextual demonstrations without changing app settings", async () => {
    const setSettings = vi.spyOn(api, "saveSettings");
    render(<App />);
    await screen.findByRole("heading", { name: "Switchify PC" });
    await openSettingsCategory("Mobile");
    fireEvent.click(screen.getByRole("button", { name: "Show me how: Pair a mobile device" }));
    expect(screen.getByRole("button", { name: "Pause Pair a mobile device" })).toBeInTheDocument();
    fireEvent.click(screen.getByRole("button", { name: "Scanning" }));
    expect(screen.queryByRole("button", { name: "Pause Pair a mobile device" })).not.toBeInTheDocument();
    expect(screen.getByRole("button", { name: "Show me how: Automatic grid then line scanning" })).toBeInTheDocument();
    expect(screen.getByRole("button", { name: "Show me how: Automatic line-only scanning" })).toBeInTheDocument();
    fireEvent.click(screen.getByRole("button", { name: "Switches" }));
    fireEvent.click(screen.getByRole("button", { name: "More options" }));
    fireEvent.click(screen.getByRole("button", { name: "Switch help" }));
    expect(screen.getByRole("button", { name: "Show me how: Connect a jack switch" })).toBeInTheDocument();
    fireEvent.click(screen.getByRole("button", { name: "Settings" }));
    fireEvent.click(screen.getByRole("button", { name: "General" }));
    expect(screen.getByRole("button", { name: "Show me how: Understand startup behavior" })).toBeInTheDocument();
    expect(setSettings).not.toHaveBeenCalled();
  });

  it("shows local readiness without Bluetooth and explains Mobile suspension", async () => {
    browserState.accessibility = "granted";
    browserState.bluetooth = "unsupported";
    vi.spyOn(switchHooks, "useSwitches").mockReturnValue(localSwitches());
    const scanning: scanHooks.ScanningController = { config: { ...scanHooks.defaultPointScanConfig, scanPreferences: { ...defaultScanPreferences, menu: { automatic: false } } }, state: { config: scanHooks.defaultPointScanConfig, supported: true, enabled: true, paused: false, phase: "idle", message: "Ready" }, pending: 0, error: null, unsaved: false, update: vi.fn(), chooseKeyboardLayout: vi.fn(), retry: vi.fn() };
    vi.spyOn(scanHooks, "useScanning").mockReturnValue(scanning);
    const receive = captureHandler("onState");
    render(<App />);
    await screen.findByRole("heading", { name: "Ready" });
    expect(screen.getByText("1 saved. Select assigned")).toBeInTheDocument();
    expect(screen.getByText("Select opens Home. Manual")).toBeInTheDocument();
    scanning.state = { ...scanning.state!, paused: true };
    act(() => receive({ ...structuredClone(browserState), bluetooth: "connected" }));
    expect(screen.getByText("Local scanning is paused while a mobile device is connected.")).toBeInTheDocument();
    expect(screen.getByRole("button", { name: "Disconnect" })).toBeInTheDocument();
  });

  it("releases the switch keys from Home and offers to resume them", async () => {
    browserState.accessibility = "granted";
    browserState.bluetooth = "unsupported";
    vi.spyOn(switchHooks, "useSwitches").mockReturnValue(localSwitches());
    const scanning = scanningController(scanHooks.defaultPointScanConfig, { enabled: true, message: "Ready" });
    vi.spyOn(scanHooks, "useScanning").mockReturnValue(scanning);
    const release = vi.spyOn(api, "setSwitchKeysReleased");
    render(<App />);
    await screen.findByRole("heading", { name: "Ready" });
    fireEvent.click(screen.getByRole("button", { name: "Pause listening" }));
    expect(release).toHaveBeenCalledWith(true);
    await screen.findByRole("heading", { name: "Listening paused" });
    expect(screen.getByText("1 saved. Listening paused")).toBeInTheDocument();
    expect(screen.queryByRole("button", { name: "Edit switches" })).not.toBeInTheDocument();
    expect(screen.getAllByRole("button", { name: "Resume listening" })).toHaveLength(2);
    fireEvent.click(screen.getAllByRole("button", { name: "Resume listening" })[0]);
    expect(release).toHaveBeenLastCalledWith(false);
    await screen.findByRole("heading", { name: "Ready" });
    expect(screen.getByRole("button", { name: "Edit switches" })).toBeInTheDocument();
  });

  it("offers a way out of a pause for typing left behind, from Home", async () => {
    browserState.accessibility = "granted";
    browserState.bluetooth = "unsupported";
    const switches = localSwitches();
    switches.state = { ...switches.state!, keyboardEntry: true };
    vi.spyOn(switchHooks, "useSwitches").mockReturnValue(switches);
    const scanning: scanHooks.ScanningController = { config: scanHooks.defaultPointScanConfig, state: { config: scanHooks.defaultPointScanConfig, supported: true, enabled: true, paused: false, phase: "idle", message: "Ready" }, pending: 0, error: null, unsaved: false, update: vi.fn(), chooseKeyboardLayout: vi.fn(), retry: vi.fn() };
    vi.spyOn(scanHooks, "useScanning").mockReturnValue(scanning);
    render(<App />);
    await screen.findByRole("heading", { name: "Paused for typing" });
    expect(screen.getByText("Your switches are paused for typing in Switchify PC. Choose Resume switches to use them again.")).toBeInTheDocument();
    expect(screen.queryByRole("button", { name: "Edit switches" })).not.toBeInTheDocument();
    fireEvent.click(screen.getByRole("button", { name: "Resume switches" }));
    expect(switches.setKeyboardEntry).toHaveBeenCalledWith(false);
  });

  it("puts a pause left behind first, with its own action", async () => {
    browserState.accessibility = "granted";
    browserState.bluetooth = "unsupported";
    browserState.switchKeysReleased = true;
    const switches = localSwitches();
    switches.state = { ...switches.state!, keyboardEntry: true };
    vi.spyOn(switchHooks, "useSwitches").mockReturnValue(switches);
    const scanning: scanHooks.ScanningController = { config: scanHooks.defaultPointScanConfig, state: { config: scanHooks.defaultPointScanConfig, supported: true, enabled: true, paused: false, phase: "idle", message: "Ready" }, pending: 0, error: null, unsaved: false, update: vi.fn(), chooseKeyboardLayout: vi.fn(), retry: vi.fn() };
    vi.spyOn(scanHooks, "useScanning").mockReturnValue(scanning);
    render(<App />);
    // A pause left behind stops every switch, so it comes first, with its own action.
    await screen.findByRole("heading", { name: "Paused for typing" });
    fireEvent.click(screen.getByRole("button", { name: "Resume switches" }));
    expect(switches.setKeyboardEntry).toHaveBeenCalledWith(false);
  });

  it.each([
    ["a mobile connection", { bluetooth: "connected" as const }, null, "Paused for mobile"],
    ["an error", {}, "Could not save switches.", "Switch control needs attention"],
  ])("keeps Resume listening on Home when listening is paused alongside %s", async (_, appState, switchError, title) => {
    browserState.accessibility = "granted";
    browserState.bluetooth = "unsupported";
    Object.assign(browserState, appState);
    browserState.switchKeysReleased = true;
    const switches = localSwitches();
    switches.error = switchError;
    vi.spyOn(switchHooks, "useSwitches").mockReturnValue(switches);
    const scanning: scanHooks.ScanningController = { config: scanHooks.defaultPointScanConfig, state: { config: scanHooks.defaultPointScanConfig, supported: true, enabled: true, paused: false, phase: "idle", message: "Ready" }, pending: 0, error: null, unsaved: false, update: vi.fn(), chooseKeyboardLayout: vi.fn(), retry: vi.fn() };
    vi.spyOn(scanHooks, "useScanning").mockReturnValue(scanning);
    const release = vi.spyOn(api, "setSwitchKeysReleased");
    render(<App />);
    const hero = await screen.findByRole("region", { name: title });
    fireEvent.click(within(hero).getByRole("button", { name: "Resume listening" }));
    expect(release).toHaveBeenLastCalledWith(false);
  });

  it("offers switch setup when no Select action is assigned", async () => {
    browserState.accessibility = "granted";
    const switches = localSwitches();
    switches.settings.bindings[0].pressAction = "next";
    vi.spyOn(switchHooks, "useSwitches").mockReturnValue(switches);
    vi.spyOn(scanHooks, "useScanning").mockReturnValue(scanningController());
    render(<App />);
    await screen.findByText("Add a switch with the Select action to begin scanning.");
    fireEvent.click(screen.getByRole("button", { name: "Set up switches" }));
    expect(screen.getByRole("heading", { name: "Switches", level: 1 })).toBeInTheDocument();
  });

  it("blocks setup navigation while a switch draft or save needs attention", async () => {
    browserState.capabilities.platform = "macos";
    browserState.setup.autoOpenEligible = true;
    const switches = localSwitches();
    vi.spyOn(switchHooks, "useSwitches").mockReturnValue(switches);
    const { rerender } = render(<App />);
    await continueThrough(["Input access", ...toSwitchStep]);
    fireEvent.click(screen.getByRole("button", { name: "Add switch" }));
    await waitFor(() => expect(screen.getByRole("button", { name: "Next" })).toBeDisabled());
    expect(screen.queryByRole("button", { name: "Set up switches later" })).not.toBeInTheDocument();
    expect(screen.getByRole("button", { name: "Skip setup for now" })).toBeDisabled();
    expect(screen.getByRole("button", { name: "Back" })).toBeDisabled();
    expect(screen.getByRole("button", { name: "Next" })).toHaveAccessibleDescription("Save or cancel the new switch before continuing.");
    fireEvent.click(screen.getByRole("button", { name: "Cancel new switch" }));
    await waitFor(() => expect(screen.getByRole("button", { name: "Next" })).toBeEnabled());
    switches.unsaved = true;
    switches.error = "Save failed";
    rerender(<App />);
    expect(screen.getByRole("button", { name: "Next" })).toBeDisabled();
    expect(screen.getByRole("button", { name: "Retry save" })).toBeInTheDocument();
    expect(screen.getByRole("button", { name: "Next" })).toHaveAccessibleDescription("Your switch changes have not saved. Retry saving before continuing.");
  });

  it.each([
    ["capture", "Finish capturing a switch or cancel capture before continuing."],
    ["save", "Wait for your switch changes to finish saving before continuing."],
  ])("explains and preserves navigation guards during %s", async (operation, message) => {
    browserState.capabilities.platform = "macos";
    browserState.setup.autoOpenEligible = true;
    const switches = localSwitches();
    vi.spyOn(switchHooks, "useSwitches").mockReturnValue(switches);
    const { rerender } = render(<App />);
    await continueThrough(["Input access", ...toSwitchStep]);
    if (operation === "capture") switches.capturing = true;
    else switches.pending = 1;
    rerender(<App />);
    expect(screen.getByRole("button", { name: "Next" })).toBeDisabled();
    expect(screen.getByRole("button", { name: "Next" })).toHaveAccessibleDescription(message);
    expect(screen.getByRole("button", { name: "Skip setup for now" })).toBeDisabled();
    expect(screen.getByRole("button", { name: "Back" })).toBeDisabled();
    expect(screen.queryByRole("button", { name: "Set up switches later" })).not.toBeInTheDocument();
    switches.capturing = false;
    switches.pending = 0;
    rerender(<App />);
    expect(screen.getByRole("button", { name: "Next" })).toBeEnabled();
    expect(screen.queryByText(message)).not.toBeInTheDocument();
  });

  it("suspends setup for pairing and returns to the same step", async () => {
    browserState.capabilities.platform = "macos";
    browserState.setup.autoOpenEligible = true;
    const switches = localSwitches();
    vi.spyOn(switchHooks, "useSwitches").mockReturnValue(switches);
    const receive = captureHandler("onState");
    render(<App />);
    await continueThrough(["Input access", ...toSwitchStep]);
    const pending = { ...structuredClone(browserState), pendingPairings: [{ requestId: "one", deviceId: "phone", deviceName: "Phone", verificationCode: "123456", expiresAt: 100 }] };
    switches.state!.capture.active = true;
    act(() => receive(pending));
    await screen.findByRole("dialog", { name: "Pairing requests" });
    expect(screen.queryByRole("dialog", { name: "Add your switch" })).not.toBeInTheDocument();
    expect(switches.cancelCapture).toHaveBeenCalled();
    switches.state!.capture.active = false;
    act(() => receive({ ...pending, pendingPairings: [] }));
    await waitFor(() => expect(screen.getByRole("dialog", { name: "Add your switch" })).toHaveFocus());
  });

  it("asks to approve a pairing request on every page, now that Mobile has no page of its own", async () => {
    const receive = captureHandler("onState");
    const pending = { ...structuredClone(browserState), pendingPairings: [{ requestId: "one", deviceId: "phone", deviceName: "Phone", verificationCode: "123456", expiresAt: 100 }] };
    render(<App />);
    await screen.findByRole("heading", { name: "Switchify PC" });
    const openers: Array<[string, () => Promise<void>]> = [
      ...["Home", "Switches", "Scanning", "Mouse", "Keyboard", "Panels", "Settings", "Help"].map((name): [string, () => Promise<void>] => [name, async () => { fireEvent.click(within(screen.getByRole("navigation", { name: "Pages" })).getByRole("button", { name })); }]),
      ["Settings, Mobile", () => openSettingsCategory("Mobile")],
    ];
    for (const [where, open] of openers) {
      await open();
      act(() => receive(pending));
      const dialog = await screen.findByRole("dialog", { name: "Pairing requests" });
      expect(within(dialog).getByRole("button", { name: /Accept pairing request from Phone/ }), where).toBeInTheDocument();
      act(() => receive({ ...pending, pendingPairings: [] }));
      await waitFor(() => expect(screen.queryByRole("dialog", { name: "Pairing requests" }), where).not.toBeInTheDocument());
    }
  });

  it("keeps the connected device and Disconnect on Home, and hides the mobile row otherwise", async () => {
    const receive = captureHandler("onState");
    const disconnect = vi.spyOn(api, "disconnectAll");
    browserState.bluetooth = "advertising";
    render(<App />);
    const setup = (await screen.findByRole("region", { name: "Switch control status" }));
    expect(within(setup).queryByRole("heading", { name: "Mobile device" })).not.toBeInTheDocument();
    expect(within(setup).queryByRole("button", { name: "Disconnect" })).not.toBeInTheDocument();
    act(() => receive({ ...structuredClone(browserState), bluetooth: "connected", connectedDeviceName: "Pixel Tablet" }));
    expect(await within(setup).findByRole("heading", { name: "Mobile device" })).toBeInTheDocument();
    expect(within(setup).getByText("Pixel Tablet")).toBeInTheDocument();
    fireEvent.click(within(setup).getByRole("button", { name: "Disconnect" }));
    await waitFor(() => expect(disconnect).toHaveBeenCalledOnce());
  });

  it("shows pairing failures inside the active pairing dialog", async () => {
    browserState.capabilities.platform = "macos";
    browserState.setup.autoOpenEligible = true;
    browserState.pendingPairings = [{ requestId: "one", deviceId: "phone", deviceName: "Phone", verificationCode: "123456", expiresAt: 100 }];
    vi.spyOn(api, "approvePairing").mockRejectedValue(new Error("Pairing failed. Try again."));
    render(<App />);
    const dialog = await screen.findByRole("dialog", { name: "Pairing requests" });
    fireEvent.click(within(dialog).getByRole("button", { name: /Accept pairing request/ }));
    await waitFor(() => expect(within(dialog).getByRole("alert")).toHaveTextContent("Pairing failed. Try again."));
    expect(within(dialog).getByRole("button", { name: /Accept pairing request/ })).toBeEnabled();
  });

  it("dismisses standalone capture before presenting pairing controls", async () => {
    const switches = localSwitches();
    vi.spyOn(switchHooks, "useSwitches").mockReturnValue(switches);
    const receive = captureHandler("onState");
    switches.capture = vi.fn(async () => { switches.state!.capture.active = true; });
    const { rerender } = render(<App />);
    fireEvent.click(await screen.findByRole("button", { name: "Switches" }));
    fireEvent.click(screen.getByRole("button", { name: "Add switch" }));
    switches.state!.capture.active = true;
    rerender(<App />);
    await screen.findByRole("dialog", { name: "Press and release your switch" });
    act(() => receive({ ...structuredClone(browserState), pendingPairings: [{ requestId: "one", deviceId: "phone", deviceName: "Phone", verificationCode: "123456", expiresAt: 100 }] }));
    const dialog = await screen.findByRole("dialog", { name: "Pairing requests" });
    expect(screen.queryByRole("dialog", { name: "Press and release your switch" })).not.toBeInTheDocument();
    expect(switches.cancelCapture).toHaveBeenCalled();
    const accept = within(dialog).getByRole("button", { name: /Accept pairing request/ });
    accept.focus();
    expect(accept).toHaveFocus();
    fireEvent.keyDown(accept, { key: "Tab" });
    expect(within(dialog).getByRole("button", { name: /Reject pairing request/ })).toHaveFocus();
  });

  it("uses the Switchify application icon in the sidebar", async () => {
    const { container } = render(<App />);
    await screen.findByRole("heading", { name: "Switchify PC" });
    const brand = container.querySelector(".brand");
    expect(brand).toHaveTextContent("SwitchifyPC");
    expect(screen.queryByText(new RegExp(["pre", "view"].join(""), "i"))).not.toBeInTheDocument();
    expect(brand?.querySelector("img.brand-mark")).toHaveAttribute("src", expect.stringContaining("icon.png"));
    expect(brand?.querySelector("img.brand-mark")).toHaveAttribute("alt", "");
  });

  it("distinguishes the Mobile install QR from pairing for existing users", async () => {
    render(<App />);
    await screen.findByRole("heading", { name: "Switchify PC" });
    await openSettingsCategory("Mobile");
    expect(screen.getByRole("heading", { name: "Install Switchify for mobile" })).toBeInTheDocument();
    const qr = screen.getByRole("img", { name: "QR code for Switchify on Google Play" });
    expect(qr.closest("figure")).toHaveTextContent("Get Switchify");
    expect(screen.getByRole("link", { name: "Open Google Play" })).toHaveAttribute("href", expect.stringContaining("play.google.com"));
    const pairing = screen.getByRole("heading", { name: "Connect your mobile" }).closest("section")!;
    expect(within(pairing).getAllByRole("listitem").map((item) => item.textContent)).toEqual([
      "Open Switchify on your mobile device and select this computer.",
      "Compare the pairing codes shown in both apps.",
      "Approve the pairing request on this computer only if the codes match.",
    ]);
  });

  it("shows when paired devices last connected", async () => {
    const connectedAt = Date.UTC(2026, 7, 22, 12, 30);
    browserState.pairedDevices = [
      { deviceId: "phone-1", deviceName: "Pixel", pairedAt: 1, lastSeenAt: connectedAt },
      { deviceId: "phone-2", deviceName: "Tablet", pairedAt: 2, lastSeenAt: null },
    ];

    render(<App />);
    await screen.findByRole("heading", { name: "Switchify PC" });
    await openSettingsCategory("Mobile");

    expect(screen.getByText(`Last connected ${new Date(connectedAt).toLocaleString()}`)).toBeInTheDocument();
    expect(screen.getByText("Not connected yet")).toBeInTheDocument();
  });

  it("keeps internal activity out of Home and Support while retaining troubleshooting history", async () => {
    browserState.bluetooth = "advertising";
    browserState.lastActivity = { kind: "error", message: "Internal runtime activity" };
    browserState.diagnostics = {
      recentBluetooth: [{ sequence: 1, timestamp: 1, category: "bluetooth", status: "advertising" }],
      lastDisconnect: null,
      recentErrors: [{ sequence: 2, timestamp: 2, category: "runtime", status: "failed", detail: "Bluetooth adapter failed" }],
    };

    render(<App />);

    await screen.findByRole("heading", { name: "Switchify PC" });
    expect(screen.getByText("Control your computer with switches.")).toBeInTheDocument();
    expect(screen.getByRole("link", { name: "Documentation" })).toHaveAttribute("href", externalUrls.onlineGuide);
    expect(screen.queryByText("Recent activity")).not.toBeInTheDocument();
    expect(screen.queryByText("Internal runtime activity")).not.toBeInTheDocument();

    fireEvent.click(screen.getByRole("button", { name: "Help" }));
    expect(screen.queryByText("Recent activity")).not.toBeInTheDocument();
    expect(screen.queryByText("Internal runtime activity")).not.toBeInTheDocument();
    expect(screen.getByRole("heading", { name: "Recent errors" })).toBeInTheDocument();
    expect(screen.getByText("Bluetooth adapter failed")).toBeInTheDocument();
  });

  it.each([
    ["initializing", "Stale tablet", "Preparing this computer for nearby devices."],
    ["advertising", "Stale tablet", "Waiting for a nearby mobile device."],
    ["connected", null, "Mobile device connected."],
    ["connected", "Pixel Tablet", "Pixel Tablet"],
    ["poweredOff", "Stale tablet", "Turn on Bluetooth to connect a mobile device."],
    ["unauthorized", "Stale tablet", "Allow Bluetooth access in System Settings to connect."],
    ["conflict", "Stale tablet", "Quit the other Switchify PC instance, then reopen this app."],
    ["unsupported", "Stale tablet", "This computer does not support the required Bluetooth features."],
    ["error", "Stale tablet", "Bluetooth could not start. Try restarting Switchify PC."],
  ] satisfies Array<[BluetoothState, string | null, string]>)('uses recovery-appropriate Mobile connection copy for Bluetooth state "%s"', async (bluetooth, deviceName, description) => {
    browserState.bluetooth = bluetooth;
    browserState.connectedDeviceName = deviceName;
    browserState.lastActivity = { kind: "error", message: "Internal runtime activity" };

    render(<App />);

    await screen.findByRole("heading", { name: "Switchify PC" });
    await openSettingsCategory("Mobile");
    expect(screen.getByText(description)).toBeInTheDocument();
    if (bluetooth !== "connected") expect(screen.queryByText("Stale tablet")).not.toBeInTheDocument();
    expect(screen.queryByText("Internal runtime activity")).not.toBeInTheDocument();
  });

  it("opens the tray's Switch Forwarding profiles in the Mobile category of Settings", async () => {
    const navigate = captureHandler("onNavigateRequested");
    render(<App />);
    await screen.findByRole("heading", { name: "Switchify PC" });

    act(() => navigate("profiles"));
    expect(await screen.findByRole("heading", { name: "Settings", level: 1 })).toBeInTheDocument();
    expect(within(screen.getByRole("navigation", { name: "On this page" })).getByRole("button", { name: /^Switch Forwarding/ })).toBeInTheDocument();
    expect(within(screen.getByRole("navigation", { name: "Pages" })).getByRole("button", { name: "Settings" })).toHaveAttribute("aria-current", "page");
    await waitFor(() => expect(document.querySelector('[data-setting="profiles"]')).toHaveAttribute("data-found", "true"));
    expect(await screen.findByRole("button", { name: "New profile" })).toBeInTheDocument();
  });

  it("routes tray navigation without discarding a dirty profile silently", async () => {
    const navigate = captureHandler("onNavigateRequested");

    render(<App />);
    await screen.findByRole("heading", { name: "Switchify PC" });

    act(() => navigate("profiles"));
    fireEvent.click(await screen.findByRole("button", { name: "New profile" }));
    fireEvent.change(screen.getByRole("textbox", { name: "Profile name" }), { target: { value: "Unsaved tray profile" } });
    act(() => navigate("settings"));
    expect(screen.getByRole("alertdialog", { name: "Discard unsaved profile changes?" })).toBeInTheDocument();
    fireEvent.click(screen.getByRole("button", { name: "Keep editing" }));
    expect(screen.getByRole("textbox", { name: "Profile name" })).toBeInTheDocument();
    act(() => navigate("settings"));
    fireEvent.click(screen.getByRole("button", { name: "Discard changes" }));
    expect(await screen.findByRole("heading", { name: "Settings" })).toBeInTheDocument();
  });

  it("releases tray navigation registered after the app unmounts", async () => {
    let finishRegistration: ((stop: () => void) => void) | undefined;
    let navigate: ((target: "home" | "settings" | "profiles") => void) | undefined;
    vi.spyOn(api, "onNavigateRequested").mockImplementation((handler) => new Promise((resolve) => {
      navigate = handler;
      finishRegistration = resolve;
    }));
    const stop = vi.fn();
    const rendered = render(<App />);
    await screen.findByRole("heading", { name: "Switchify PC" });

    act(() => navigate?.("profiles"));
    fireEvent.click(await screen.findByRole("button", { name: "New profile" }));
    fireEvent.change(screen.getByRole("textbox", { name: "Profile name" }), { target: { value: "Pending navigation" } });
    rendered.unmount();

    act(() => navigate?.("settings"));

    await act(async () => finishRegistration?.(stop));

    expect(stop).toHaveBeenCalledOnce();
  });

  it("keeps a dirty profile on a same-page tray jump without asking to discard", async () => {
    const navigate = captureHandler("onNavigateRequested");
    render(<App />);
    await screen.findByRole("heading", { name: "Switchify PC" });
    act(() => navigate("profiles"));
    fireEvent.click(await screen.findByRole("button", { name: "New profile" }));
    fireEvent.change(screen.getByLabelText("Profile name"), { target: { value: "Unsaved tray profile" } });
    act(() => navigate("profiles"));
    expect(screen.queryByRole("alertdialog")).not.toBeInTheDocument();
    expect(screen.getByLabelText("Profile name")).toHaveValue("Unsaved tray profile");
    act(() => navigate("settings"));
    expect(screen.getByRole("alertdialog", { name: "Discard unsaved profile changes?" })).toBeInTheDocument();
  });

  it.each(["navigation", "find"])("returns focus after keeping panel edits from %s", async (source) => {
    render(<App />);
    fireEvent.click(await screen.findByRole("button", { name: "Panels" }));
    fireEvent.click(await screen.findByRole("button", { name: "New panel" }));
    fireEvent.change(await screen.findByLabelText("Panel name"), { target: { value: "Unsaved panel" } });
    const opener = source === "navigation" ? screen.getByRole("button", { name: "Home" }) : screen.getByRole("searchbox", { name: "Find a setting" });
    opener.focus();
    if (source === "navigation") fireEvent.click(opener);
    else fireEvent.change(opener, { target: { value: "speed" } });
    fireEvent.click(screen.getByRole("button", { name: "Keep editing" }));
    await waitFor(() => expect(opener).toHaveFocus());
    expect(opener.closest("[inert]")).toBeNull();
    expect(screen.getByLabelText("Panel name")).toHaveValue("Unsaved panel");
  });

  it.each([
    ["available", "Switchify PC 1.0.0-beta.2 is available.", "View update"],
    ["downloading", "Downloading Switchify PC 1.0.0-beta.2 — 25%", "View progress"],
    ["readyToInstall", "Switchify PC 1.0.0-beta.2 is ready to install.", "View update"],
  ] as const)("surfaces the %s updater state and opens the Updates section", async (status, message, action) => {
    browserState.updater = {
      status,
      version: "1.0.0-beta.2",
      downloadedBytes: status === "downloading" ? 50 : 0,
      totalBytes: status === "downloading" ? 200 : null,
      error: null,
      retryAction: null,
    };
    render(<App />);
    await screen.findByRole("heading", { name: "Switchify PC" });

    const banner = screen.getByRole("status", { name: "Application update" });
    expect(banner).toHaveTextContent(message);
    fireEvent.click(within(banner).getByRole("button", { name: action }));

    const updates = await screen.findByRole("region", { name: "Updates" });
    await waitFor(() => expect(updates).toHaveFocus());
  });

  it.each(["unconfigured", "idle", "checking", "current", "cancelled", "failed", "applying"] as const)("keeps the %s updater state out of the global banner", async (status) => {
    browserState.updater = {
      status,
      version: status === "unconfigured" || status === "idle" || status === "checking" || status === "current" ? null : "1.0.0-beta.2",
      downloadedBytes: 0,
      totalBytes: null,
      error: status === "failed" ? "Update failed" : null,
      retryAction: status === "failed" ? "check" : null,
    };
    render(<App />);
    await screen.findByRole("heading", { name: "Switchify PC" });
    expect(screen.queryByRole("status", { name: "Application update" })).not.toBeInTheDocument();
  });

  it("shows the licence notice only while the computer is not licensed", async () => {
    const licence = { configured: true, status: "licensed", daysRemaining: 0, licenceId: "id", message: "Licensed for this computer.", storageWarning: false };
    browserState.licence = licence;
    const { unmount } = render(<App />);
    await screen.findByRole("heading", { name: "Switchify PC" });
    expect(screen.queryByText(/Open Settings for licence options/)).not.toBeInTheDocument();
    unmount();
    browserState.licence = { ...licence, status: "trial", licenceId: null, message: "12 days left in your full trial." };
    render(<App />);
    await screen.findByRole("heading", { name: "Switchify PC" });
    const notice = screen.getByRole("status", { name: "Licence" });
    expect(notice).toHaveTextContent("12 days left in your full trial.");
    expect(notice).toHaveTextContent("Open Settings for licence options.");
    fireEvent.click(screen.getByRole("button", { name: "Use a licence key" }));
    expect(await screen.findByRole("textbox", { name: "Licence key" })).toBeVisible();
    expect(screen.getByText(/Already bought from a reseller/)).toBeVisible();
    expect(screen.getByRole("button", { name: "Paste and activate" })).toBeEnabled();
    delete browserState.licence;
  });

  it("warns a paid user near offline expiry without offering another purchase", async () => {
    browserState.licence = { configured: true, status: "licensed", daysRemaining: 0, licenceId: "id", message: "Connect within 3 days.", storageWarning: false, offlineDaysRemaining: 3 };
    try {
      render(<App />);
      await screen.findByRole("heading", { name: "Switchify PC" });
      expect(screen.getByRole("status", { name: "Licence" })).toHaveTextContent("Connect within 3 days.");
      expect(screen.queryByRole("button", { name: "Buy licence" })).not.toBeInTheDocument();
      expect(screen.queryByRole("button", { name: "Use a licence key" })).not.toBeInTheDocument();
    } finally { delete browserState.licence; }
  });

  it.each([
    ["macos", "required", true],
    ["macos", "granted", false],
    ["macos", "unavailable", false],
    ["windows", "required", false],
    ["windows", "granted", false],
  ] as const)("shows input setup only where actionable: %s %s", async (platform, permission, visible) => {
    browserState.capabilities.platform = platform;
    browserState.accessibility = permission;
    render(<App />);
    await screen.findByRole("heading", { name: "Switchify PC" });
    expect(screen.queryByRole("heading", { name: "Input access" }) !== null).toBe(visible);
    fireEvent.click(screen.getByRole("button", { name: "Help" }));
    expect(screen.queryAllByRole("heading", { name: "Input access" }).length).toBe(visible ? 1 : 0);
    fireEvent.click(screen.getByRole("button", { name: "Open setup guide" }));
    await screen.findByRole("dialog", { name: visible ? "Input access" : "How will you connect?" });
    expect(screen.getByLabelText(`Step 1 of ${visible ? 6 : 5}`)).toBeInTheDocument();
    expect(screen.getByRole("button", { name: "Back" })).toBeDisabled();
  });

  it("continues to switch setup when a Mac grants permission while the guide is open", async () => {
    browserState.capabilities.platform = "macos";
    browserState.setup.autoOpenEligible = true;
    vi.spyOn(switchHooks, "useSwitches").mockReturnValue(localSwitches());
    const receive = captureHandler("onState");
    render(<App />);
    await screen.findByRole("dialog", { name: "Input access" });
    act(() => receive({ ...structuredClone(browserState), accessibility: "granted" }));
    await waitFor(() => expect(screen.getByRole("dialog", { name: "How will you connect?" })).toHaveFocus());
    expect(screen.getByLabelText("Step 1 of 5")).toBeInTheDocument();
    expect(screen.getByRole("button", { name: "Back" })).toBeDisabled();
    // Saved switches already answer how this person connects.
    expect(screen.getByRole("button", { name: "A switch on this computer" })).toHaveAttribute("aria-pressed", "true");
    await continueThrough(toSwitchStep);
    expect(screen.getByRole("dialog", { name: "Add your switch" })).toBeInTheDocument();
    expect(screen.getByLabelText("Step 4 of 5")).toBeInTheDocument();
    fireEvent.click(screen.getByRole("button", { name: "Add switch" }));
    await waitFor(() => expect(screen.getByRole("button", { name: "Cancel new switch" })).toBeInTheDocument());
    act(() => receive({ ...structuredClone(browserState), accessibility: "required" }));
    expect(screen.getByRole("dialog", { name: "Add your switch" })).toBeInTheDocument();
    expect(screen.getByRole("button", { name: "Cancel new switch" })).toBeInTheDocument();
    expect(screen.getByRole("button", { name: "Next" })).toBeDisabled();
    fireEvent.click(screen.getByRole("button", { name: "Cancel new switch" }));
    act(() => receive({ ...structuredClone(browserState), accessibility: "granted" }));
    await waitFor(() => expect(screen.getByRole("button", { name: "Next" })).toBeEnabled());
    fireEvent.click(screen.getByRole("button", { name: "Next" }));
    expect(screen.getByRole("dialog", { name: "Try it" })).toBeInTheDocument();
    expect(screen.getByLabelText("Step 5 of 5")).toBeInTheDocument();
    fireEvent.click(screen.getByRole("button", { name: "Back" }));
    expect(screen.getByRole("dialog", { name: "Add your switch" })).toBeInTheDocument();
  });

  it("opens setup once for a fresh unpaired user and persists dismissal", async () => {
    browserState.capabilities.platform = "macos";
    browserState.setup = { shown: false, completed: false, autoOpenEligible: true };
    const markShown = vi.spyOn(api, "markSetupShown");
    render(<App />);
    const guide = await screen.findByRole("dialog", { name: "Input access" });
    await waitFor(() => expect(guide).toHaveFocus());
    expect(screen.getByLabelText("Step 1 of 6")).toBeInTheDocument();
    await waitFor(() => expect(markShown).toHaveBeenCalledOnce());
    fireEvent.click(screen.getByRole("button", { name: "Skip setup for now" }));
    await waitFor(() => expect(screen.queryByRole("dialog", { name: "Input access" })).not.toBeInTheDocument());
    expect(markShown).toHaveBeenCalledTimes(2);
    fireEvent.click(screen.getByRole("button", { name: "Help" }));
    fireEvent.click(screen.getByRole("button", { name: "Open setup guide" }));
    expect(await screen.findByRole("dialog", { name: "Input access" })).toBeInTheDocument();
  });

  it("opens the feedback form from Help, lets diagnostics be turned on there, and returns focus", async () => {
    const consent = vi.spyOn(api, "setTelemetryConsent");
    render(<App />);
    fireEvent.click(await screen.findByRole("button", { name: "Help" }));
    const opener = screen.getByRole("button", { name: "Send feedback" });
    opener.focus();
    fireEvent.click(opener);
    const dialog = await screen.findByRole("dialog", { name: "Send feedback" });
    fireEvent.change(within(dialog).getByLabelText("Your feedback"), { target: { value: "Hello" } });
    expect(within(dialog).getByRole("button", { name: "Send feedback" })).toBeDisabled();
    fireEvent.click(within(dialog).getByRole("button", { name: "Share diagnostics" }));
    await waitFor(() => expect(within(dialog).getByRole("button", { name: "Send feedback" })).toBeEnabled());
    expect(consent).toHaveBeenCalledWith(true);
    expect(within(dialog).queryByRole("button", { name: "Share diagnostics" })).not.toBeInTheDocument();
    // The button that had focus is gone, so focus moves on to Send.
    expect(within(dialog).getByRole("button", { name: "Send feedback" })).toHaveFocus();
    fireEvent.keyDown(dialog, { key: "Escape" });
    await waitFor(() => expect(screen.queryByRole("dialog", { name: "Send feedback" })).not.toBeInTheDocument());
    await waitFor(() => expect(screen.getByRole("button", { name: "Send feedback" })).toHaveFocus());
  });

  it("does not infer first-run eligibility from a temporarily empty device list", async () => {
    browserState.setup = { shown: false, completed: false, autoOpenEligible: false };
    browserState.pairedDevices = [];
    render(<App />);
    await screen.findByRole("heading", { name: "Switchify PC" });
    expect(screen.queryByRole("dialog")).not.toBeInTheDocument();
  });

  it("completes switch setup without Mobile or Bluetooth and requires explicit choices", async () => {
    browserState.pairedDevices = [];
    browserState.bluetooth = "unsupported";
    browserState.accessibility = "granted";
    vi.spyOn(scanHooks, "useScanning").mockReturnValue(scanningController());
    const complete = vi.spyOn(api, "completeSetup").mockImplementation(async (startWithSystem, shareDiagnostics) => ({
      ...structuredClone(browserState),
      settings: { ...structuredClone(browserState.settings), startWithSystem, shareDiagnostics },
      telemetry: { ...browserState.telemetry, consent: shareDiagnostics ? "enabled" : "disabled" },
      setup: { shown: true, completed: true, autoOpenEligible: false },
    }));
    render(<App />);
    fireEvent.click(await screen.findByRole("button", { name: "Help" }));
    fireEvent.click(screen.getByRole("button", { name: "Open setup guide" }));
    expect(await screen.findByRole("dialog", { name: "How will you connect?" })).toBeInTheDocument();
    // Next stays available, and pressing it too soon says what is missing.
    expect(screen.getByRole("button", { name: "Next" })).not.toHaveAccessibleDescription();
    fireEvent.click(screen.getByRole("button", { name: "Next" }));
    expect(screen.getByRole("dialog", { name: "How will you connect?" })).toBeInTheDocument();
    await waitFor(() => expect(screen.getByRole("button", { name: "Next" })).toHaveAccessibleDescription("Choose how you will connect first."));
    // Pressing Next again clears the status and fills it again, so a screen reader repeats it.
    fireEvent.click(screen.getByRole("button", { name: "Next" }));
    expect(screen.getByRole("button", { name: "Next" })).not.toHaveAccessibleDescription();
    await waitFor(() => expect(screen.getByRole("button", { name: "Next" })).toHaveAccessibleDescription("Choose how you will connect first."));
    // Without Bluetooth, pairing a phone is not possible, and the choice says why.
    expect(screen.getByRole("button", { name: "Switchify on my Android phone or tablet" })).toBeDisabled();
    expect(screen.getByRole("button", { name: "Switchify on my Android phone or tablet" })).toHaveAccessibleDescription(/Not available/);
    fireEvent.click(screen.getByRole("button", { name: "A switch on this computer" }));
    expect(screen.getByRole("button", { name: "Next" })).not.toHaveAccessibleDescription();
    fireEvent.click(screen.getByRole("button", { name: "Next" }));
    expect(screen.getByRole("dialog", { name: "Scanning pace" })).toBeInTheDocument();
    fireEvent.click(screen.getByRole("button", { name: "Next" }));
    // Both last choices share one step, and each still needs an explicit answer.
    expect(screen.getByRole("dialog", { name: "Last choices" })).toBeInTheDocument();
    expect(screen.getByLabelText("Step 3 of 5")).toBeInTheDocument();
    fireEvent.click(screen.getByRole("button", { name: "Next" }));
    await waitFor(() => expect(screen.getByRole("button", { name: "Next" })).toHaveAccessibleDescription("Choose how Switchify starts and whether to share diagnostics."));
    // What diagnostics never include stays in view before anyone chooses.
    expect(screen.getByText(/Never your typing, commands, pairing secrets, device names or full paths/)).toBeVisible();
    fireEvent.click(screen.getByRole("button", { name: "Don’t share" }));
    expect(screen.getByRole("button", { name: "Next" })).toHaveAccessibleDescription("Choose Start with system or Start manually.");
    fireEvent.click(screen.getByRole("button", { name: "Start manually" }));
    expect(screen.getByRole("button", { name: "Next" })).not.toHaveAccessibleDescription();
    fireEvent.click(screen.getByRole("button", { name: "Next" }));
    // Adding a switch is the last setup step before Try it.
    expect(screen.getByRole("dialog", { name: "Add your switch" })).toBeInTheDocument();
    expect(screen.getByLabelText("Step 4 of 5")).toBeInTheDocument();
    expect(screen.getByRole("button", { name: "Skip setup for now" })).toBeEnabled();
    fireEvent.click(screen.getByRole("button", { name: "Next" }));
    expect(screen.getByRole("dialog", { name: "Add your switch" })).toBeInTheDocument();
    await waitFor(() => expect(screen.getByRole("button", { name: "Next" })).toHaveAccessibleDescription("Add and save a switch first, or choose Set up switches later."));
    // The guide shows only what a first switch needs.
    expect(screen.queryByRole("button", { name: "Add remote switch" })).not.toBeInTheDocument();
    expect(screen.queryByRole("button", { name: /More options/ })).not.toBeInTheDocument();
    expect(screen.queryByRole("button", { name: /Switch help/ })).not.toBeInTheDocument();
    // Answers already given survive going back, and nothing is saved until the end.
    fireEvent.click(screen.getByRole("button", { name: "Back" }));
    expect(screen.getByRole("dialog", { name: "Last choices" })).toBeInTheDocument();
    expect(screen.getByRole("button", { name: "Start manually" })).toHaveAttribute("aria-pressed", "true");
    expect(screen.getByRole("button", { name: "Don’t share" })).toHaveAttribute("aria-pressed", "true");
    expect(screen.getByRole("button", { name: "Next" })).not.toHaveAccessibleDescription();
    fireEvent.click(screen.getByRole("button", { name: "Next" }));
    expect(complete).not.toHaveBeenCalled();
    // Leaving switches for later finishes setup straight away, skipping Try it.
    fireEvent.click(screen.getByRole("button", { name: "Set up switches later" }));
    await waitFor(() => expect(complete).toHaveBeenCalledWith(false, false));
    // Setup is saved, and the guide says what to do next before it closes.
    const ready = await screen.findByRole("dialog", { name: "You’re ready" });
    await waitFor(() => expect(ready).toHaveFocus());
    expect(screen.getByText("Add a switch in Switches when you are ready, then press Select to open Home.")).toBeInTheDocument();
    // Without a switch there is no scan to stop yet.
    expect(screen.queryByText(/To stop scanning/)).not.toBeInTheDocument();
    fireEvent.click(screen.getByRole("button", { name: "Start using Switchify PC" }));
    await waitFor(() => expect(screen.queryByRole("dialog")).not.toBeInTheDocument());
    // Home still points at the switch that was left for later.
    fireEvent.click(within(screen.getByRole("navigation", { name: "Pages" })).getByRole("button", { name: "Home" }));
    expect(await screen.findByText("Finish setting up")).toBeInTheDocument();
    expect(screen.getByText("Add a switch with the Select action to begin scanning.")).toBeInTheDocument();
  });

  it("opens a page from the ready screen", async () => {
    vi.spyOn(switchHooks, "useSwitches").mockReturnValue(localSwitches());
    vi.spyOn(api, "completeSetup").mockImplementation(async () => ({ ...structuredClone(browserState), setup: { shown: true, completed: true, autoOpenEligible: false } }));
    render(<App />);
    fireEvent.click(await screen.findByRole("button", { name: "Help" }));
    fireEvent.click(screen.getByRole("button", { name: "Open setup guide" }));
    await continueThrough([...toSwitchStep, "Add your switch"]);
    expect(await screen.findByRole("dialog", { name: "Try it" })).toBeInTheDocument();
    expect(screen.getByLabelText("Step 5 of 5")).toBeInTheDocument();
    fireEvent.click(screen.getByRole("button", { name: "Finish" }));
    await screen.findByRole("dialog", { name: "You’re ready" });
    expect(screen.getByText("Press and release Select to open Home.")).toBeInTheDocument();
    // The next steps are labelled by their heading.
    // The instruction and how to stop scanning both describe the dialog.
    expect(screen.getByRole("dialog", { name: "You’re ready" })).toHaveAccessibleDescription("Press and release Select to open Home. To stop scanning, press Escape or hold any switch for 4 seconds.");
    expect(screen.getByRole("group", { name: "Next steps" })).toBeInTheDocument();
    expect(screen.getByRole("heading", { name: "Make a panel", level: 4 })).toBeInTheDocument();
    fireEvent.click(screen.getByRole("button", { name: "Open Panels" }));
    await waitFor(() => expect(screen.queryByRole("dialog")).not.toBeInTheDocument());
    expect(screen.getByRole("heading", { name: "Panels", level: 1 })).toBeInTheDocument();
    // Focus lands on the new page's place in the sidebar, not on the page body.
    await waitFor(() => expect(within(screen.getByRole("navigation", { name: "Pages" })).getByRole("button", { name: "Panels" })).toHaveFocus());
  });

  it("says how to stop scanning on the ready screen whenever local switches are saved, even for a phone", async () => {
    const switches = localSwitches();
    // A hold time that is not a whole number of seconds shows without floating-point noise.
    vi.spyOn(switchHooks, "useSwitches").mockReturnValue({ ...switches, state: switches.state && { ...switches.state, escapeHoldMs: 6400 } });
    vi.spyOn(api, "completeSetup").mockImplementation(async () => ({ ...structuredClone(browserState), setup: { shown: true, completed: true, autoOpenEligible: false } }));
    browserState.bluetooth = "advertising";
    browserState.pairedDevices = [{ deviceId: "phone", deviceName: "Pixel", pairedAt: 1, lastSeenAt: 1 }];
    render(<App />);
    fireEvent.click(await screen.findByRole("button", { name: "Help" }));
    fireEvent.click(screen.getByRole("button", { name: "Open setup guide" }));
    fireEvent.click(await screen.findByRole("button", { name: "Switchify on my Android phone or tablet" }));
    await continueThrough(["How will you connect?", "Connect your phone", "Try it"]);
    fireEvent.click(screen.getByRole("button", { name: "Start manually" }));
    fireEvent.click(screen.getByRole("button", { name: "Don’t share" }));
    fireEvent.click(screen.getByRole("button", { name: "Finish" }));
    expect(await screen.findByRole("dialog", { name: "You’re ready" })).toHaveAccessibleDescription("Open PC control in Switchify on your phone to start. To stop scanning, press Escape or hold any switch for 6.4 seconds.");
  });

  it("closes the ready screen with Escape, keeping setup saved", async () => {
    const complete = vi.spyOn(api, "completeSetup").mockImplementation(async () => ({ ...structuredClone(browserState), setup: { shown: true, completed: true, autoOpenEligible: false } }));
    browserState.bluetooth = "advertising";
    browserState.pairedDevices = [{ deviceId: "phone", deviceName: "Pixel", pairedAt: 1, lastSeenAt: 1 }];
    render(<App />);
    fireEvent.click(await screen.findByRole("button", { name: "Help" }));
    fireEvent.click(screen.getByRole("button", { name: "Open setup guide" }));
    // A paired phone already answers how this person connects.
    await continueThrough(["How will you connect?", "Connect your phone", "Try it"]);
    fireEvent.click(screen.getByRole("button", { name: "Start manually" }));
    fireEvent.click(screen.getByRole("button", { name: "Don’t share" }));
    fireEvent.click(screen.getByRole("button", { name: "Finish" }));
    const ready = await screen.findByRole("dialog", { name: "You’re ready" });
    expect(ready).toHaveAccessibleDescription("Open PC control in Switchify on your phone to start.");
    fireEvent.keyDown(ready, { key: "Escape" });
    await waitFor(() => expect(screen.queryByRole("dialog")).not.toBeInTheDocument());
    expect(complete).toHaveBeenCalledTimes(1);
  });

  it.each([
    ["unchanged", false],
    ["changed", true],
  ] as const)("saves a reopened guide's last choices from Set up switches later only when they are %s", async (_label, change) => {
    browserState.setup = { shown: true, completed: true, autoOpenEligible: false };
    browserState.settings.startWithSystem = true;
    browserState.telemetry = { ...browserState.telemetry, consent: "disabled" };
    const complete = vi.spyOn(api, "completeSetup").mockImplementation(async () => structuredClone(browserState));
    render(<App />);
    fireEvent.click(await screen.findByRole("button", { name: "Help" }));
    fireEvent.click(screen.getByRole("button", { name: "Open setup guide" }));
    fireEvent.click(await screen.findByRole("button", { name: "A switch on this computer" }));
    fireEvent.click(screen.getByRole("button", { name: "Next" }));
    fireEvent.click(screen.getByRole("button", { name: "Next" }));
    // The saved answers are already chosen.
    expect(screen.getByRole("dialog", { name: "Last choices" })).toBeInTheDocument();
    expect(screen.getByRole("button", { name: "Start with system" })).toHaveAttribute("aria-pressed", "true");
    expect(screen.getByRole("button", { name: "Don’t share" })).toHaveAttribute("aria-pressed", "true");
    if (change) fireEvent.click(screen.getByRole("button", { name: "Start manually" }));
    fireEvent.click(screen.getByRole("button", { name: "Next" }));
    fireEvent.click(screen.getByRole("button", { name: "Set up switches later" }));
    expect(await screen.findByRole("dialog", { name: "You’re ready" })).toBeInTheDocument();
    if (change) expect(complete).toHaveBeenCalledWith(false, false);
    else expect(complete).not.toHaveBeenCalled();
  });

  it("ends practice before Finish saves setup", async () => {
    vi.spyOn(switchHooks, "useSwitches").mockReturnValue(localSwitches());
    vi.spyOn(practiceModule, "practiceAvailable").mockReturnValue(true);
    const calls: string[] = [];
    const practising = { active: true, source: "This computer", message: "Use Select to start.", input: "", action: null, completed: 0, lastChoice: null, automatic: true, blocks: [{ id: "0", label: "Block 1", selected: false }] };
    vi.spyOn(api, "beginSwitchPractice").mockResolvedValue(practising);
    vi.spyOn(api, "switchPractice").mockResolvedValue(practising);
    vi.spyOn(api, "endSwitchPractice").mockImplementation(async () => { calls.push("end practice"); });
    vi.spyOn(api, "completeSetup").mockImplementation(async () => { calls.push("complete setup"); return { ...structuredClone(browserState), setup: { shown: true, completed: true, autoOpenEligible: false } }; });
    render(<App />);
    fireEvent.click(await screen.findByRole("button", { name: "Help" }));
    fireEvent.click(screen.getByRole("button", { name: "Open setup guide" }));
    await continueThrough([...toSwitchStep, "Add your switch"]);
    fireEvent.click(await screen.findByRole("button", { name: "Start practice" }));
    await screen.findByRole("list", { name: "Practice blocks" });
    fireEvent.click(screen.getByRole("button", { name: "Finish" }));
    await screen.findByRole("dialog", { name: "You’re ready" });
    expect(calls.slice(0, 2)).toEqual(["end practice", "complete setup"]);
  });

  it("stays on the switch step when saving setup fails", async () => {
    vi.spyOn(api, "completeSetup").mockRejectedValue(new Error("Could not save setup"));
    render(<App />);
    fireEvent.click(await screen.findByRole("button", { name: "Help" }));
    fireEvent.click(screen.getByRole("button", { name: "Open setup guide" }));
    fireEvent.click(await screen.findByRole("button", { name: "A switch on this computer" }));
    await continueThrough(toSwitchStep);
    fireEvent.click(screen.getByRole("button", { name: "Set up switches later" }));
    expect((await screen.findAllByText(/Could not save setup/)).length).toBeGreaterThan(0);
    expect(screen.getByRole("dialog", { name: "Add your switch" })).toBeInTheDocument();
    expect(screen.queryByRole("dialog", { name: "You’re ready" })).not.toBeInTheDocument();
  });

  it("sets the scan rate and line speed together from a pace", async () => {
    const update = vi.fn();
    const config = { ...scanHooks.defaultPointScanConfig };
    vi.spyOn(scanHooks, "useScanning").mockReturnValue(scanningController(config, {}, update));
    vi.spyOn(switchHooks, "useSwitches").mockReturnValue(localSwitches());
    render(<App />);
    fireEvent.click(await screen.findByRole("button", { name: "Help" }));
    fireEvent.click(screen.getByRole("button", { name: "Open setup guide" }));
    fireEvent.click(await screen.findByRole("button", { name: "Next" }));
    expect(screen.getByRole("dialog", { name: "Scanning pace" })).toBeInTheDocument();
    // The default pace is Medium, and a pace is always in effect, so Next is on.
    expect(screen.getByRole("button", { name: "Medium" })).toHaveAttribute("aria-pressed", "true");
    expect(screen.getByRole("button", { name: "Medium" })).toHaveAccessibleDescription("1 s on each item");
    expect(screen.getByRole("button", { name: "Next" })).toBeEnabled();
    fireEvent.click(screen.getByRole("button", { name: "Slow" }));
    expect(update).toHaveBeenCalledWith("blockIntervalMs", 1500);
    expect(update).toHaveBeenCalledWith("speed", 1);
    fireEvent.click(screen.getByRole("button", { name: "Pause demo" }));
    expect(screen.getByRole("button", { name: "Play demo" })).toBeInTheDocument();
  });

  it("says when scanning already uses a pace that is not listed", async () => {
    const config = { ...scanHooks.defaultPointScanConfig, blockIntervalMs: 1200 };
    vi.spyOn(scanHooks, "useScanning").mockReturnValue(scanningController(config));
    vi.spyOn(switchHooks, "useSwitches").mockReturnValue(localSwitches());
    render(<App />);
    fireEvent.click(await screen.findByRole("button", { name: "Help" }));
    fireEvent.click(screen.getByRole("button", { name: "Open setup guide" }));
    fireEvent.click(await screen.findByRole("button", { name: "Next" }));
    expect(screen.getByText(/Your own pace: 1.2 s on each item/)).toBeInTheDocument();
    expect(within(screen.getByRole("group", { name: "Scanning pace" })).queryAllByRole("button", { pressed: true })).toHaveLength(0);
  });

  it("leaves out the pace step on the phone path", async () => {
    browserState.bluetooth = "advertising";
    render(<App />);
    fireEvent.click(await screen.findByRole("button", { name: "Help" }));
    fireEvent.click(screen.getByRole("button", { name: "Open setup guide" }));
    fireEvent.click(await screen.findByRole("button", { name: "Switchify on my Android phone or tablet" }));
    expect(screen.getByLabelText("Step 1 of 4")).toBeInTheDocument();
  });

  it("pairs a phone in setup instead of adding a switch", async () => {
    browserState.bluetooth = "advertising";
    const receive = captureHandler("onState");
    render(<App />);
    fireEvent.click(await screen.findByRole("button", { name: "Help" }));
    fireEvent.click(screen.getByRole("button", { name: "Open setup guide" }));
    fireEvent.click(await screen.findByRole("button", { name: "Switchify on my Android phone or tablet" }));
    fireEvent.click(screen.getByRole("button", { name: "Next" }));
    // The phone path keeps its own order: pairing comes straight after choosing it.
    expect(screen.getByRole("dialog", { name: "Connect your phone" })).toBeInTheDocument();
    expect(screen.getByLabelText("Step 2 of 4")).toBeInTheDocument();
    expect(screen.getByRole("img", { name: "QR code for Switchify on Google Play" })).toBeInTheDocument();
    expect(within(screen.getByRole("dialog", { name: "Connect your phone" })).getByText("Ready to connect")).toBeInTheDocument();
    fireEvent.click(screen.getByRole("button", { name: "Next" }));
    expect(screen.getByRole("dialog", { name: "Connect your phone" })).toBeInTheDocument();
    await waitFor(() => expect(screen.getByRole("button", { name: "Next" })).toHaveAccessibleDescription(/Pair later/));
    act(() => receive({ ...structuredClone(browserState), pairedDevices: [{ deviceId: "phone", deviceName: "Pixel", pairedAt: 1, lastSeenAt: 1 }] }));
    await waitFor(() => expect(screen.getByText("Paired with Pixel")).toBeInTheDocument());
    expect(screen.getByRole("button", { name: "Next" })).not.toHaveAccessibleDescription();
    expect(screen.queryByRole("button", { name: "Pair later" })).not.toBeInTheDocument();
    fireEvent.click(screen.getByRole("button", { name: "Next" }));
    expect(screen.getByRole("dialog", { name: "Try it" })).toBeInTheDocument();
    fireEvent.click(screen.getByRole("button", { name: "Back" }));
    expect(screen.getByRole("dialog", { name: "Connect your phone" })).toBeInTheDocument();
  });

  it("does not hold the phone path on an earlier failed switch save", async () => {
    browserState.bluetooth = "advertising";
    const switches = localSwitches();
    switches.settings.bindings = [];
    switches.state!.settings.bindings = [];
    switches.unsaved = true;
    switches.error = "Save failed";
    vi.spyOn(switchHooks, "useSwitches").mockReturnValue(switches);
    render(<App />);
    fireEvent.click(await screen.findByRole("button", { name: "Help" }));
    fireEvent.click(screen.getByRole("button", { name: "Open setup guide" }));
    expect(await screen.findByRole("button", { name: "Skip setup for now" })).toBeEnabled();
    fireEvent.click(screen.getByRole("button", { name: "Switchify on my Android phone or tablet" }));
    fireEvent.click(screen.getByRole("button", { name: "Next" }));
    expect(screen.getByRole("dialog", { name: "Connect your phone" })).toBeInTheDocument();
    expect(screen.getByRole("button", { name: "Pair later" })).toBeEnabled();
    expect(screen.getByRole("button", { name: "Back" })).toBeEnabled();
    // On the switch step the same failure is shown and holds the guide until retried.
    fireEvent.click(screen.getByRole("button", { name: "Back" }));
    fireEvent.click(screen.getByRole("button", { name: "A switch on this computer" }));
    await continueThrough(toSwitchStep);
    expect(screen.getByRole("button", { name: "Next" })).toHaveAccessibleDescription("Your switch changes have not saved. Retry saving before continuing.");
  });

  it("preselects a switch on this computer when saved switches load after the guide opens", async () => {
    const switches = localSwitches();
    const loading = { ...switches, state: null };
    const hook = vi.spyOn(switchHooks, "useSwitches").mockReturnValue(loading);
    const { rerender } = render(<App />);
    fireEvent.click(await screen.findByRole("button", { name: "Help" }));
    fireEvent.click(screen.getByRole("button", { name: "Open setup guide" }));
    expect(await screen.findByRole("button", { name: "A switch on this computer" })).toHaveAttribute("aria-pressed", "false");
    hook.mockReturnValue(switches);
    rerender(<App />);
    await waitFor(() => expect(screen.getByRole("button", { name: "A switch on this computer" })).toHaveAttribute("aria-pressed", "true"));
  });

  it("keeps switch interface advice on the guide's switch step", async () => {
    render(<App />);
    fireEvent.click(await screen.findByRole("button", { name: "Help" }));
    fireEvent.click(screen.getByRole("button", { name: "Open setup guide" }));
    fireEvent.click(await screen.findByRole("button", { name: "A switch on this computer" }));
    await continueThrough(toSwitchStep);
    const dialog = within(screen.getByRole("dialog", { name: "Add your switch" }));
    expect(dialog.getByText("Use your interface's keyboard or gamepad mode.")).toBeInTheDocument();
    showNoteDetail("switch interfaces", dialog);
    expect(dialog.getByText("Mouse-click modes can't be learned. Assigned keys stay reserved while Switchify runs. If your interface can be programmed, choose F13 or higher or a gamepad button.")).toBeInTheDocument();
  });

  it("drops a phone choice when Bluetooth stops being usable", async () => {
    browserState.bluetooth = "advertising";
    const receive = captureHandler("onState");
    render(<App />);
    fireEvent.click(await screen.findByRole("button", { name: "Help" }));
    fireEvent.click(screen.getByRole("button", { name: "Open setup guide" }));
    fireEvent.click(await screen.findByRole("button", { name: "Switchify on my Android phone or tablet" }));
    act(() => receive({ ...structuredClone(browserState), bluetooth: "error" }));
    await waitFor(() => expect(screen.getByRole("button", { name: "Switchify on my Android phone or tablet" })).toHaveAttribute("aria-pressed", "false"));
    fireEvent.click(screen.getByRole("button", { name: "Next" }));
    expect(screen.getByRole("dialog", { name: "How will you connect?" })).toBeInTheDocument();
    await waitFor(() => expect(screen.getByRole("button", { name: "Next" })).toHaveAccessibleDescription("Choose how you will connect first."));
  });

  it("asks again how to connect when Bluetooth fails on the phone step", async () => {
    browserState.bluetooth = "advertising";
    const receive = captureHandler("onState");
    render(<App />);
    fireEvent.click(await screen.findByRole("button", { name: "Help" }));
    fireEvent.click(screen.getByRole("button", { name: "Open setup guide" }));
    fireEvent.click(await screen.findByRole("button", { name: "Switchify on my Android phone or tablet" }));
    fireEvent.click(screen.getByRole("button", { name: "Next" }));
    expect(screen.getByRole("dialog", { name: "Connect your phone" })).toBeInTheDocument();
    act(() => receive({ ...structuredClone(browserState), bluetooth: "error" }));
    expect(await screen.findByRole("dialog", { name: "How will you connect?" })).toBeInTheDocument();
    expect(screen.getByLabelText(/^Step 1 of/)).toBeInTheDocument();
    expect(screen.getByRole("button", { name: "Back" })).toBeDisabled();
    expect(screen.getByRole("button", { name: "Switchify on my Android phone or tablet" })).toBeDisabled();
  });

  it("continues without pairing when the phone is set up later", async () => {
    browserState.bluetooth = "advertising";
    render(<App />);
    fireEvent.click(await screen.findByRole("button", { name: "Help" }));
    fireEvent.click(screen.getByRole("button", { name: "Open setup guide" }));
    fireEvent.click(await screen.findByRole("button", { name: "Switchify on my Android phone or tablet" }));
    fireEvent.click(screen.getByRole("button", { name: "Next" }));
    fireEvent.click(screen.getByRole("button", { name: "Pair later" }));
    expect(screen.getByRole("dialog", { name: "Try it" })).toBeInTheDocument();
    // With no switch and no paired phone there is nothing to practise here.
    expect(screen.getByRole("heading", { name: "Try it from your phone" })).toBeInTheDocument();
    expect(screen.queryByRole("button", { name: "Start practice" })).not.toBeInTheDocument();
  });

  it("shows the compact diagnostic history in troubleshooting", async () => {
    browserState.diagnostics = {
      recentBluetooth: [{ sequence: 1, timestamp: 1, category: "bluetooth", status: "advertising" }],
      lastDisconnect: { sequence: 2, timestamp: 2, category: "disconnect", status: "disconnected", detail: "manual disconnect" },
      recentErrors: [{ sequence: 3, timestamp: 3, category: "runtime", status: "failed", detail: "Bluetooth unavailable" }],
    };
    render(<App />);
    fireEvent.click(await screen.findByRole("button", { name: "Help" }));
    expect(screen.getByText("Recent Bluetooth changes")).toBeInTheDocument();
    expect(screen.getByText("advertising")).toBeInTheDocument();
    expect(screen.getByText("manual disconnect")).toBeInTheDocument();
    expect(screen.getByText("Bluetooth unavailable")).toBeInTheDocument();
  });

  it("handles simultaneous pairing requests without discarding the queue", async () => {
    browserState.connectedDeviceName = "Connected tablet";
    browserState.pendingPairings = [
      { requestId: "pair-2", deviceId: "android-2", deviceName: "Galaxy", verificationCode: "222222", expiresAt: 2 },
      { requestId: "pair-1", deviceId: "android-1", deviceName: "Pixel", verificationCode: "111111", expiresAt: 1 },
    ];
    const approve = vi.spyOn(api, "approvePairing").mockImplementation(async (requestId) => ({
      ...structuredClone(browserState),
      pendingPairings: browserState.pendingPairings.filter((request) => request.requestId !== requestId),
    }));

    render(<App />);

    const dialog = await screen.findByRole("dialog", { name: "Pairing requests" });
    await waitFor(() => expect(dialog).toHaveFocus());
    expect(screen.getByText("Connected to Connected tablet")).toBeInTheDocument();
    const devices = within(dialog).getAllByRole("heading", { level: 3 });
    expect(devices.map((heading) => heading.textContent)).toEqual(["Galaxy", "Pixel"]);

    fireEvent.click(screen.getByRole("button", { name: "Accept pairing request from Galaxy, code 222222" }));

    await waitFor(() => expect(screen.queryByRole("heading", { name: "Galaxy" })).not.toBeInTheDocument());
    expect(approve).toHaveBeenCalledWith("pair-2");
    expect(screen.getByRole("heading", { name: "Pixel" })).toBeInTheDocument();
    await waitFor(() => expect(screen.getByRole("button", { name: "Reject pairing request from Pixel, code 111111" })).toHaveFocus());
  });

  it("clears a cancelled pairing request from the setup guide runtime event", async () => {
    const stateHandler = captureHandler("onState");
    browserState.capabilities.platform = "macos";
    browserState.setup = { shown: false, completed: false, autoOpenEligible: true };
    browserState.pendingPairings = [
      { requestId: "pair-cancelled", deviceId: "android-1", deviceName: "Galaxy", verificationCode: "063781", expiresAt: 1 },
    ];
    const markShown = vi.spyOn(api, "markSetupShown");

    render(<App />);
    await screen.findByRole("dialog", { name: "Pairing requests" });
    expect(screen.queryByRole("dialog", { name: "Input access" })).not.toBeInTheDocument();
    expect(screen.getByLabelText("Verification code for Galaxy")).toHaveTextContent("063781");
    // Let the auto-open state response settle first, so it cannot land after the cancellation and restore the pairing.
    await waitFor(() => expect(markShown).toHaveBeenCalled());
    await act(() => markShown.mock.results[0].value);

    browserState.pendingPairings = [];
    browserState.lastActivity = { kind: "info", message: "Pairing request cancelled." };
    act(() => stateHandler(structuredClone(browserState)));

    expect(await screen.findByRole("dialog", { name: "Input access" })).toBeInTheDocument();
    expect(screen.queryByLabelText("Verification code for Galaxy")).not.toBeInTheDocument();
  });

  it("lists panels with pictures and makes a starter panel", async () => {
    render(<App />);
    fireEvent.click(await screen.findByRole("button", { name: "Panels" }));
    expect(await screen.findByRole("heading", { name: "Panels", level: 1 })).toBeInTheDocument();
    expect(await screen.findByRole("region", { name: "No panels yet" })).toBeInTheDocument();

    fireEvent.click(screen.getByRole("button", { name: "New panel" }));
    // The starter panel opens straight away, drawn as the scan will show it.
    expect(await screen.findByRole("heading", { name: "New panel", level: 1 })).toBeInTheDocument();
    const picture = screen.getByRole("group", { name: "New panel as it will scan: Keyboard, Mouse; Back, Close" });
    expect(within(picture).getByRole("button", { name: /^Row 1, tile 1: Keyboard/ })).toBeInTheDocument();
    expect(within(picture).getByRole("button", { name: /^Row 2, tile 2: Close/ })).toHaveAttribute("data-toolbar", "true");

    fireEvent.click(screen.getByRole("button", { name: "All panels" }));
    const card = await screen.findByRole("button", { name: "New panel, 4 tiles" });
    expect(within(card).getByRole("img", { name: "Picture of New panel: Keyboard, Mouse; Back, Close" })).toBeInTheDocument();
    expect(screen.queryByRole("region", { name: "No panels yet" })).not.toBeInTheDocument();
  });

  it("renames, validates and deletes a panel", async () => {
    render(<App />);
    fireEvent.click(await screen.findByRole("button", { name: "Panels" }));
    fireEvent.click(await screen.findByRole("button", { name: "New panel" }));
    await screen.findByRole("heading", { name: "New panel", level: 1 });
    fireEvent.click(screen.getByRole("button", { name: "All panels" }));
    fireEvent.click(await screen.findByRole("button", { name: "New panel" }));
    await screen.findByRole("heading", { name: "New panel 2", level: 1 });

    const name = screen.getByRole("textbox", { name: "Panel name" });
    fireEvent.change(name, { target: { value: " new PANEL " } });
    expect(screen.getByText("Panel names must be unique.")).toBeInTheDocument();
    expect(screen.getByRole("button", { name: "Save panel" })).toBeDisabled();
    fireEvent.change(name, { target: { value: "Greetings" } });
    fireEvent.change(screen.getByRole("textbox", { name: "Description" }), { target: { value: "Things I say a lot" } });
    fireEvent.click(screen.getByRole("button", { name: "Save panel" }));
    const card = await screen.findByRole("button", { name: "Greetings, 4 tiles" });
    expect(within(card).getByText("Things I say a lot")).toBeInTheDocument();

    fireEvent.click(card);
    fireEvent.click(await screen.findByRole("button", { name: "Delete panel" }));
    const confirmation = screen.getByRole("alertdialog", { name: "Delete Greetings?" });
    expect(within(confirmation).getByRole("button", { name: "Keep editing" })).toHaveFocus();
    fireEvent.click(within(confirmation).getByRole("button", { name: "Delete panel" }));
    await waitFor(() => expect(screen.queryByRole("button", { name: "Greetings, 4 tiles" })).not.toBeInTheDocument());
    expect(screen.getByRole("button", { name: "New panel, 4 tiles" })).toBeInTheDocument();
  });

  it("says so when the built-in menus cannot be listed", async () => {
    vi.spyOn(api, "listBuiltinPanels").mockRejectedValue(new Error("Menu storage unavailable"));
    render(<App />);
    fireEvent.click(await screen.findByRole("button", { name: "Panels" }));
    expect(await screen.findByRole("alert")).toHaveTextContent("Menu storage unavailable");
  });

  it("rearranges a built-in menu and puts it back", async () => {
    const saveBuiltin = vi.spyOn(api, "saveBuiltinPanel");
    render(<App />);
    fireEvent.click(await screen.findByRole("button", { name: "Panels" }));
    fireEvent.click(await screen.findByRole("button", { name: "Home, not changed" }));
    expect(await screen.findByRole("heading", { name: "Home", level: 1 })).toBeInTheDocument();
    // The name is fixed, and Reset is off until the menu has been rearranged.
    expect(screen.queryByRole("textbox", { name: "Panel name" })).not.toBeInTheDocument();
    expect(screen.getByRole("button", { name: "Reset to default" })).toBeDisabled();
    fireEvent.click(screen.getByRole("button", { name: "Remove row 1" }));
    fireEvent.click(screen.getByRole("button", { name: "Save changes" }));
    await waitFor(() => expect(saveBuiltin).toHaveBeenCalled());
    expect(saveBuiltin.mock.calls[0][0]).toBe("home");
    expect((saveBuiltin.mock.calls[0][1] as { id: string }).id).toBe("builtin-home");
    expect((saveBuiltin.mock.calls[0][1] as { rows: unknown[] }).rows).toHaveLength(3);
    const rearranged = await screen.findByRole("button", { name: "Home, rearranged" });
    fireEvent.click(rearranged);
    fireEvent.click(await screen.findByRole("button", { name: "Reset to default" }));
    const confirm = screen.getByRole("alertdialog", { name: "Reset Home to default?" });
    fireEvent.click(within(confirm).getByRole("button", { name: "Reset to default" }));
    expect(await screen.findByRole("button", { name: "Home, not changed" })).toBeInTheDocument();
  });

  it("shows the built-in panels' colours unless they are turned off", async () => {
    const { unmount } = render(<App />);
    fireEvent.click(await screen.findByRole("button", { name: "Panels" }));
    fireEvent.click(await screen.findByRole("button", { name: "Home, not changed" }));
    // Home's tiles wear the colour of the panel they open; Home's own band is plain.
    expect(await screen.findByRole("button", { name: /^Row 1, tile 3: Keyboard, .*, blue$/ })).toHaveAttribute("data-color", "blue");
    expect(screen.getByRole("button", { name: /^Row 4, tile 3: Close menu/ })).not.toHaveAttribute("data-color");
    expect(screen.getByText("Home", { selector: ".panel-picture-band span" }).parentElement).not.toHaveAttribute("data-color");
    fireEvent.click(screen.getByRole("button", { name: "All panels" }));
    fireEvent.click(await screen.findByRole("button", { name: "Editing, not changed" }));
    expect(screen.getByText("Editing", { selector: ".panel-picture-band span" }).parentElement).toHaveAttribute("data-color", "orange");
    unmount();

    // Off, Home as shipped and every band are plain, as they scan.
    const scanning: scanHooks.ScanningController = { config: { ...scanHooks.defaultPointScanConfig, scanPreferences: { ...defaultScanPreferences, panelColors: false } }, state: { config: scanHooks.defaultPointScanConfig, supported: true, enabled: true, paused: false, phase: "idle", message: "Ready" }, pending: 0, error: null, unsaved: false, update: vi.fn(), chooseKeyboardLayout: vi.fn(), retry: vi.fn() };
    vi.spyOn(scanHooks, "useScanning").mockReturnValue(scanning);
    render(<App />);
    fireEvent.click(await screen.findByRole("button", { name: "Panels" }));
    fireEvent.click(await screen.findByRole("button", { name: "Home, not changed" }));
    expect(await screen.findByRole("button", { name: /^Row 1, tile 3: Keyboard/ })).not.toHaveAttribute("data-color");
    // Nothing to save: the plain Home is the menu as it scans.
    expect(screen.getByRole("button", { name: "Save changes" })).toBeDisabled();
    fireEvent.click(screen.getByRole("button", { name: "All panels" }));
    fireEvent.click(await screen.findByRole("button", { name: "Editing, not changed" }));
    expect(screen.getByText("Editing", { selector: ".panel-picture-band span" }).parentElement).not.toHaveAttribute("data-color");
  });

  it("lists the built-in menus and panels under the menu that opens them", async () => {
    render(<App />);
    fireEvent.click(await screen.findByRole("button", { name: "Panels" }));
    // The user's panels come first; the built-ins are one list per opener.
    const builtins = await screen.findByRole("region", { name: "Built-in menus and panels" });
    expect(screen.getByRole("heading", { name: "Panels", level: 1 }).compareDocumentPosition(builtins) & Node.DOCUMENT_POSITION_FOLLOWING).toBeTruthy();
    const home = within(builtins).getByRole("list", { name: "On Home" });
    const names = within(home).getAllByRole("button").map((button) => button.getAttribute("aria-label"));
    expect(names).toEqual(["Home, not changed", "Mouse panel, keys only", "Keyboard, keys only", "Editing, not changed", "Browser, not changed", "Tabs, not changed, in Browser", "Displays, not changed"]);
    expect(within(within(home).getByRole("list", { name: "Inside Browser" })).getByRole("button", { name: "Tabs, not changed, in Browser" })).toHaveTextContent("Not changed · In Browser");
    // More clicks opens from the page after a point, so it has a list of its own.
    const point = within(builtins).getByRole("list", { name: "After choosing a point" });
    expect(within(point).getAllByRole("button").map((button) => button.getAttribute("aria-label"))).toEqual(["More clicks, not changed, also on the mouse panel"]);
    expect(within(builtins).queryByRole("list", { name: "On More actions" })).not.toBeInTheDocument();
    // Leaving a nested row's editor puts focus back on that row.
    fireEvent.click(within(home).getByRole("button", { name: "Tabs, not changed, in Browser" }));
    await screen.findByRole("heading", { name: "Tabs", level: 1 });
    fireEvent.click(screen.getByRole("button", { name: "All panels" }));
    await waitFor(() => expect(screen.getByRole("button", { name: "Tabs, not changed, in Browser" })).toHaveFocus());
  });

  it("keeps a menu it does not know where to place", async () => {
    const stray = { kind: "later", name: "Later", override: null, default: { id: "builtin-later", version: 1, name: "Later", description: "", rows: [[{ label: "Back", action: { type: "back" as const }, span: 1 }]] } };
    vi.spyOn(api, "listBuiltinPanels").mockResolvedValue([stray]);
    render(<App />);
    fireEvent.click(await screen.findByRole("button", { name: "Panels" }));
    const other = await screen.findByRole("list", { name: "Other menus" });
    expect(within(other).getByRole("button", { name: "Later, not changed" })).toBeInTheDocument();
    expect(screen.queryByRole("list", { name: "After choosing a point" })).not.toBeInTheDocument();
  });

  it("keeps a way out of a built-in menu", async () => {
    render(<App />);
    fireEvent.click(await screen.findByRole("button", { name: "Panels" }));
    fireEvent.click(await screen.findByRole("button", { name: "Editing, not changed" }));
    await screen.findByRole("heading", { name: "Editing", level: 1 });
    fireEvent.click(screen.getByRole("button", { name: "Remove row 4" }));
    expect(screen.getByText("Keep a Back or Close tile so the menu can be left.")).toBeInTheDocument();
    expect(screen.getByRole("button", { name: "Save changes" })).toBeDisabled();
  });

  it.each(["save", "remove"])("refuses a stale keyboard extras editor %s after another app changes its tiles", async (operation) => {
    const original = [[{ label: "Copy", action: { type: "command" as const, command: "copy" as const }, span: 1 }]];
    await api.savePanelExtras("keyboard", original, []);
    render(<App />);
    fireEvent.click(await screen.findByRole("button", { name: "Panels" }));
    fireEvent.click(await screen.findByRole("button", { name: "Keyboard, 1 extra row" }));
    await screen.findByRole("heading", { name: "Keyboard", level: 1 });
    fireEvent.click(screen.getByRole("button", { name: "Add column" }));
    // Another app saves after this editor opened. No input actions are executed.
    const arrows = [[{ label: "Left", action: { type: "key" as const, keys: ["ArrowLeft"] }, span: 1 }]];
    await api.savePanelExtras("keyboard", arrows, []);
    if (operation === "save") fireEvent.click(screen.getByRole("button", { name: "Save changes" }));
    else {
      fireEvent.click(screen.getByRole("button", { name: "Remove tiles" }));
      fireEvent.click(within(screen.getByRole("alertdialog")).getByRole("button", { name: "Remove tiles" }));
    }
    await screen.findByText(/These extra tiles changed while you were editing/);
    expect(screen.getByRole("heading", { name: "Keyboard", level: 1 })).toBeInTheDocument();
    const saved = (await api.listPanelExtras()).find((view) => view.target === "keyboard");
    expect(saved?.rows).toEqual(arrows);
    expect(saved?.columns).toEqual([]);
  });

  it("adds rows of tiles below the keyboard's keys and removes them again", async () => {
    const saveExtras = vi.spyOn(api, "savePanelExtras");
    render(<App />);
    fireEvent.click(await screen.findByRole("button", { name: "Panels" }));
    fireEvent.click(await screen.findByRole("button", { name: "Keyboard, keys only" }));
    expect(await screen.findByRole("heading", { name: "Keyboard", level: 1 })).toBeInTheDocument();
    // No name to edit, nothing to remove yet, and no rows is fine as it is.
    expect(screen.queryByRole("textbox", { name: "Panel name" })).not.toBeInTheDocument();
    expect(screen.getByRole("button", { name: "Remove tiles" })).toBeDisabled();
    expect(screen.getByRole("button", { name: "Save changes" })).toBeDisabled();
    expect(screen.getByText("No tiles of your own yet. Choose Add row above the last row of keys, or the + beside the keys for a column, then give its tiles labels and actions.")).toBeInTheDocument();
    fireEvent.click(screen.getByRole("button", { name: "Add row" }));
    fireEvent.click(screen.getByRole("button", { name: "Save changes" }));
    await waitFor(() => expect(saveExtras).toHaveBeenCalled());
    expect(saveExtras.mock.calls[0][0]).toBe("keyboard");
    expect(saveExtras.mock.calls[0][1]).toHaveLength(1);
    const added = await screen.findByRole("button", { name: "Keyboard, 1 extra row" });
    expect(added).toHaveTextContent("1 extra row");
    fireEvent.click(added);
    fireEvent.click(await screen.findByRole("button", { name: "Remove tiles" }));
    const confirm = screen.getByRole("alertdialog", { name: "Remove the tiles added to Keyboard?" });
    fireEvent.click(within(confirm).getByRole("button", { name: "Remove tiles" }));
    expect(await screen.findByRole("button", { name: "Keyboard, keys only" })).toBeInTheDocument();
    expect(saveExtras.mock.calls[1][1]).toEqual([]);
    expect(saveExtras.mock.calls[1][2]).toEqual([]);
  });

  it("adds a column of tiles beside the mouse panel's keys", async () => {
    const saveExtras = vi.spyOn(api, "savePanelExtras");
    render(<App />);
    fireEvent.click(await screen.findByRole("button", { name: "Panels" }));
    fireEvent.click(await screen.findByRole("button", { name: "Mouse panel, keys only" }));
    await screen.findByRole("heading", { name: "Mouse panel", level: 1 });
    fireEvent.click(screen.getByRole("button", { name: "Add column" }));
    // The new tile is chosen, in the column, and moves up and down rather than left and right.
    expect(screen.getByRole("heading", { name: "Column 1, tile 1" })).toBeInTheDocument();
    fireEvent.click(screen.getByRole("button", { name: "Add tile to column 1" }));
    expect(screen.getByRole("button", { name: "Move tile up" })).toBeEnabled();
    fireEvent.change(screen.getByRole("textbox", { name: "Label" }), { target: { value: "Second" } });
    expect(screen.getByRole("button", { name: /^Column 1, tile 2: Second/ })).toBeInTheDocument();
    const picture = screen.getByRole("group", { name: "Mouse panel as it will scan: its keys only; columns: Back, Second" });
    // The bar is drawn as it scans: the bare name, as on the Home tile.
    expect(document.querySelector(".panel-picture-band")).toHaveTextContent(/^Mouse$/);
    expect(within(picture).getByRole("button", { name: /^Column 1, tile 2: Second/ })).toBeInTheDocument();
    fireEvent.click(screen.getByRole("button", { name: "Save changes" }));
    await waitFor(() => expect(saveExtras).toHaveBeenCalled());
    expect(saveExtras.mock.calls[0][0]).toBe("mouse");
    expect(saveExtras.mock.calls[0][1]).toEqual([]);
    expect(saveExtras.mock.calls[0][2]).toHaveLength(1);
    expect((saveExtras.mock.calls[0][2] as unknown[][])[0]).toHaveLength(2);
    expect(await screen.findByRole("button", { name: "Mouse panel, 1 column" })).toBeInTheDocument();
    // Two columns at most. Moving a row leaves a chosen column tile where it is,
    // and removing a column puts focus back on Add column.
    fireEvent.click(screen.getByRole("button", { name: "Mouse panel, 1 column" }));
    fireEvent.click(await screen.findByRole("button", { name: "Add column" }));
    // With no room for another column, its + is gone.
    expect(screen.queryByRole("button", { name: "Add column" })).not.toBeInTheDocument();
    fireEvent.click(screen.getByRole("button", { name: "Add row" }));
    fireEvent.click(screen.getByRole("button", { name: "Add row" }));
    fireEvent.click(screen.getByRole("button", { name: /^Column 2, tile 1/ }));
    fireEvent.click(screen.getByRole("button", { name: "Move row 1 down" }));
    expect(screen.getByRole("heading", { name: "Column 2, tile 1" })).toBeInTheDocument();
    // A tile can move to another column, or a new row of its own.
    fireEvent.change(screen.getByRole("combobox", { name: "Move tile to column" }), { target: { value: "0" } });
    expect(screen.getByRole("heading", { name: "Column 1, tile 3" })).toBeInTheDocument();
    expect(screen.queryByRole("button", { name: /^Column 2, tile 1/ })).not.toBeInTheDocument();
    fireEvent.click(screen.getByRole("button", { name: /^Row 1, tile 1/ }));
    fireEvent.change(screen.getByRole("combobox", { name: "Move tile to row" }), { target: { value: "new" } });
    expect(screen.getByRole("heading", { name: "Row 2, tile 1" })).toBeInTheDocument();
    fireEvent.click(screen.getByRole("button", { name: "Remove column 1" }));
    await waitFor(() => expect(screen.getByRole("button", { name: "Add column" })).toHaveFocus());
  });

  it("says what stops a panel saving and goes to the tile", async () => {
    render(<App />);
    fireEvent.click(await screen.findByRole("button", { name: "Panels" }));
    fireEvent.click(await screen.findByRole("button", { name: "New panel" }));
    await screen.findByRole("heading", { name: "New panel", level: 1 });
    expect(screen.getByRole("status")).toBeEmptyDOMElement();
    fireEvent.click(screen.getByRole("button", { name: /^Row 1, tile 2/ }));
    fireEvent.change(screen.getByRole("textbox", { name: "Label" }), { target: { value: "   " } });
    // The note names the tile. Choosing it after moving on selects that tile again.
    const hint = within(screen.getByRole("status")).getByRole("button", { name: "Row 1, tile 2: Give the tile a label." });
    fireEvent.click(screen.getByRole("button", { name: /^Row 2, tile 1/ }));
    expect(screen.getByRole("heading", { name: "Row 2, tile 1" })).toBeInTheDocument();
    fireEvent.click(hint);
    expect(screen.getByRole("heading", { name: "Row 1, tile 2" })).toBeInTheDocument();
    await waitFor(() => expect(screen.getByRole("button", { name: /^Row 1, tile 2: no label/ })).toHaveFocus());
    expect(screen.getByRole("button", { name: "Save panel" })).toBeDisabled();
    // Several problems: a count, going to the first.
    fireEvent.click(screen.getByRole("button", { name: /^Row 2, tile 2/ }));
    fireEvent.change(screen.getByRole("textbox", { name: "Label" }), { target: { value: "   " } });
    expect(within(screen.getByRole("status")).getByRole("button", { name: "2 things need attention. Go to the first" })).toBeInTheDocument();
  });

  it("tries a saved panel in the scanner, but not one with unsaved changes", async () => {
    const tryPanel = vi.spyOn(api, "tryPanel").mockResolvedValue(undefined);
    render(<App />);
    fireEvent.click(await screen.findByRole("button", { name: "Panels" }));
    fireEvent.click(await screen.findByRole("button", { name: "New panel" }));
    await screen.findByRole("heading", { name: "New panel", level: 1 });
    fireEvent.click(screen.getByRole("button", { name: "Try it" }));
    await waitFor(() => expect(tryPanel).toHaveBeenCalledTimes(1));
    expect((tryPanel.mock.calls[0][0] as { kind: string }).kind).toBe("panel");
    fireEvent.change(screen.getByRole("textbox", { name: "Panel name" }), { target: { value: "Changed" } });
    expect(screen.getByRole("button", { name: "Try it" })).toBeDisabled();
    // Built-in menus and the native panels try as themselves.
    fireEvent.click(screen.getByRole("button", { name: "All panels" }));
    fireEvent.click(await screen.findByRole("button", { name: "Discard changes" }));
    fireEvent.click(await screen.findByRole("button", { name: "Keyboard, keys only" }));
    fireEvent.click(await screen.findByRole("button", { name: "Try it" }));
    await waitFor(() => expect(tryPanel).toHaveBeenCalledTimes(2));
    expect(tryPanel.mock.calls[1][0]).toEqual({ kind: "native", panel: "keyboard" });
  });

  it("takes only a few rows below the mouse panel's keys", async () => {
    render(<App />);
    fireEvent.click(await screen.findByRole("button", { name: "Panels" }));
    fireEvent.click(await screen.findByRole("button", { name: "Mouse panel, keys only" }));
    await screen.findByRole("heading", { name: "Mouse panel", level: 1 });
    for (let added = 0; added < 4; added++) fireEvent.click(screen.getByRole("button", { name: "Add row" }));
    expect(screen.queryByRole("button", { name: "Add row" })).not.toBeInTheDocument();
    expect(screen.getByRole("button", { name: "Save changes" })).toBeEnabled();
  });

  it("asks before leaving a panel with unsaved changes", async () => {
    render(<App />);
    fireEvent.click(await screen.findByRole("button", { name: "Panels" }));
    fireEvent.click(await screen.findByRole("button", { name: "New panel" }));
    await screen.findByRole("heading", { name: "New panel", level: 1 });
    fireEvent.change(screen.getByRole("textbox", { name: "Panel name" }), { target: { value: "Changed" } });
    fireEvent.click(screen.getByRole("button", { name: "Home" }));
    expect(screen.getByRole("alertdialog", { name: "Discard unsaved panel changes?" })).toBeInTheDocument();
    fireEvent.click(screen.getByRole("button", { name: "Keep editing" }));
    expect(screen.getByRole("heading", { name: "New panel", level: 1 })).toBeInTheDocument();
    fireEvent.click(screen.getByRole("button", { name: "Home" }));

    fireEvent.click(screen.getByRole("button", { name: "Discard changes" }));
    expect(await screen.findByRole("heading", { name: "Switchify PC", level: 1 })).toBeInTheDocument();
  });

  it("can leave the profile key recorder with Escape", async () => {
    render(<App />);
    await openSettingsCategory("Mobile");
    fireEvent.click(await screen.findByRole("button", { name: "New profile" }));
    fireEvent.change(screen.getByLabelText("Switch 1 action"), { target: { value: "key" } });
    const recorder = screen.getByLabelText("Switch 1 key");
    recorder.focus(); fireEvent.keyDown(recorder, { key: "Escape" });
    expect(screen.getByRole("alertdialog", { name: "Discard unsaved changes?" })).toBeInTheDocument();
    fireEvent.click(screen.getByRole("button", { name: "Keep editing" }));
    expect(screen.getByRole("dialog", { name: "Edit switch profile" })).toBeInTheDocument();
  });

  it("creates a profile and records a desired key", async () => {
    let saved: SwitchProfile | undefined;
    vi.spyOn(api, "saveProfile").mockImplementation(async (profile) => {
      saved = structuredClone(profile);
      return [profile];
    });
    render(<App />);
    await openSettingsCategory("Mobile");
    const newProfile = await screen.findByRole("button", { name: "New profile" });
    expect(newProfile).toHaveClass("primary");
    fireEvent.click(newProfile);
    fireEvent.change(screen.getByRole("combobox", { name: "Switch 1 action" }), { target: { value: "shortcut" } });
    const recorder = screen.getByRole("textbox", { name: "Switch 1 key" });
    fireEvent.keyDown(recorder, { key: "ArrowUp", ctrlKey: true });
    expect(recorder).toHaveValue("Ctrl + Up Arrow");
    fireEvent.click(screen.getByRole("button", { name: "Save profile" }));
    expect(await screen.findByText("New profile")).toBeInTheDocument();
    expect(saved?.bindings[0].keys).toEqual(["Ctrl", "ArrowUp"]);
  });

  it("duplicates a built-in profile as a uniquely named editable custom profile", async () => {
    const source: SwitchProfile = {
      id: "builtin.keyboard", version: 4, name: "Generic keyboard", provider: "mapped", builtIn: true,
      bindings: Array.from({ length: 8 }, (_, index) => ({ switchId: index + 1, type: index === 0 ? "key" as const : "none" as const, ...(index === 0 ? { value: "Space" } : {}) })),
    };
    vi.spyOn(api, "listProfiles").mockResolvedValue([source, { ...source, id: crypto.randomUUID(), name: "Generic keyboard copy", builtIn: false }]);
    render(<App />);
    await openSettingsCategory("Mobile");
    fireEvent.click(await screen.findByRole("button", { name: /Generic keyboard.*Built in/ }));
    expect(screen.getByRole("textbox", { name: "Profile name" })).toBeDisabled();

    fireEvent.click(screen.getByRole("button", { name: "Duplicate" }));

    const name = screen.getByRole("textbox", { name: "Profile name" });
    expect(name).toBeEnabled();
    expect(name).toHaveValue("Generic keyboard copy 2");
    expect(screen.getByRole("textbox", { name: "Switch 1 key" })).toHaveValue("Space");
  });

  it("identifies duplicate names and bindings at their fields", async () => {
    render(<App />);
    await openSettingsCategory("Mobile");
    fireEvent.click(await screen.findByRole("button", { name: "New profile" }));
    fireEvent.change(screen.getByRole("textbox", { name: "Profile name" }), { target: { value: "Generic keyboard" } });
    expect(screen.getByText("Profile names must be unique.")).toBeInTheDocument();

    for (const switchId of [1, 2]) {
      fireEvent.change(screen.getByRole("combobox", { name: `Switch ${switchId} action` }), { target: { value: "key" } });
      fireEvent.keyDown(screen.getByRole("textbox", { name: `Switch ${switchId} key` }), { key: " " });
    }

    expect(screen.getByText("This duplicates Switch 2.")).toBeInTheDocument();
    expect(screen.getByText("This duplicates Switch 1.")).toBeInTheDocument();
    expect(screen.getByRole("combobox", { name: "Switch 1 action" })).toHaveAttribute("aria-invalid", "true");
    expect(screen.getByRole("button", { name: "Save profile" })).toBeDisabled();
  });

  it("confirms dirty editor dismissal and restores focus", async () => {
    render(<App />);
    await openSettingsCategory("Mobile");
    const opener = await screen.findByRole("button", { name: "New profile" });
    fireEvent.click(opener);
    fireEvent.change(screen.getByRole("textbox", { name: "Profile name" }), { target: { value: "Unsaved controls" } });
    fireEvent.click(screen.getByTitle("Close"));

    const confirmation = screen.getByRole("alertdialog", { name: "Discard unsaved changes?" });
    expect(within(confirmation).getByRole("button", { name: "Keep editing" })).toHaveFocus();
    fireEvent.click(within(confirmation).getByRole("button", { name: "Discard changes" }));
    await waitFor(() => expect(opener).toHaveFocus());
  });

  describe("finding things", () => {
    it("asks before Find discards unsaved panel changes", async () => {
      render(<App />);
      fireEvent.click(await screen.findByRole("button", { name: "Panels" }));
      fireEvent.click(await screen.findByRole("button", { name: "Home, not changed" }));
      fireEvent.click(await screen.findByRole("button", { name: "Remove row 1" }));
      const find = screen.getByRole("searchbox", { name: "Find a setting" });
      fireEvent.change(find, { target: { value: "s" } });
      expect(screen.getByRole("alertdialog", { name: "Discard unsaved panel changes?" })).toBeInTheDocument();
      fireEvent.click(screen.getByRole("button", { name: "Keep editing" }));
      expect(find).toHaveValue("");
      expect(screen.getByRole("button", { name: "Save changes" })).toBeInTheDocument();
      fireEvent.change(find, { target: { value: "s" } });

      fireEvent.click(screen.getByRole("button", { name: "Discard changes" }));
      expect(await screen.findByRole("list", { name: "Matching settings" })).toBeInTheDocument();
      fireEvent.click(screen.getByRole("button", { name: "Clear search" }));
      expect(await screen.findByRole("button", { name: "Home, not changed" })).toBeInTheDocument();
      expect(screen.queryByRole("button", { name: "Save changes" })).not.toBeInTheDocument();
    });

    it("asks before Find discards unsaved profile changes", async () => {
      render(<App />);
      await openSettingsCategory("Mobile");
      fireEvent.click(await screen.findByRole("button", { name: "New profile" }));
      fireEvent.change(screen.getByLabelText("Profile name"), { target: { value: "Break test" } });
      const find = screen.getByRole("searchbox", { name: "Find a setting" });
      fireEvent.change(find, { target: { value: " " } });
      expect(screen.queryByRole("alertdialog")).not.toBeInTheDocument();
      fireEvent.change(find, { target: { value: "s" } });
      expect(screen.getByRole("alertdialog", { name: "Discard unsaved profile changes?" })).toBeInTheDocument();
      fireEvent.click(screen.getByRole("button", { name: "Keep editing" }));
      expect(screen.getByRole("dialog", { name: "Edit switch profile" })).toBeInTheDocument();
      expect(screen.getByLabelText("Profile name")).toHaveValue("Break test");
    });

    const find = () => screen.getByRole("searchbox", { name: "Find a setting" });

    it("offers every page as a tile in the nav and marks the current one", async () => {
      render(<App />);
      await screen.findByRole("heading", { name: "Switchify PC" });
      const navigation = screen.getByRole("navigation", { name: "Pages" });
      expect(within(navigation).getAllByRole("button")).toHaveLength(8);
      // Accounts are unavailable here, so Help is the bottom control on its own, with its name showing.
      expectNavigationEndsWith(["Home", "Switches", "Scanning", "Mouse", "Keyboard", "Panels", "Settings", "Help"]);
      expect(within(navigation).queryByRole("button", { name: /^Account/ })).not.toBeInTheDocument();
      expect(within(navigation).getByRole("button", { name: "Help" })).toHaveTextContent(/^Help$/);
      expect(within(navigation).getByRole("button", { name: "Home" })).toHaveAttribute("aria-current", "page");
      expect(screen.queryByRole("button", { name: /^Menu,/ })).not.toBeInTheDocument();
      expect(document.querySelector("aside")).toBeNull();
      fireEvent.click(within(navigation).getByRole("button", { name: "Switches" }));
      expect(within(navigation).getByRole("button", { name: "Switches" })).toHaveAttribute("aria-current", "page");
      expect(within(navigation).getByRole("button", { name: "Home" })).not.toHaveAttribute("aria-current");
    });

    it("opens Mouse from Find and highlights pointer speed", async () => {
      render(<App />);
      const pages = within(await screen.findByRole("navigation", { name: "Pages" }));
      fireEvent.click(pages.getByRole("button", { name: "Scanning" }));
      expect(screen.queryByRole("slider", { name: "Pointer speed" })).toBeNull();
      fireEvent.change(find(), { target: { value: "pointer speed" } });
      fireEvent.click(screen.getByRole("button", { name: /^Pointer speed, Mouse, Mouse pointer/ }));
      expect(pages.getByRole("button", { name: "Mouse" })).toHaveAttribute("aria-current", "page");
      await waitFor(() => expect(document.querySelector('[data-setting="pointer-speed"]')).toHaveAttribute("data-found", "true"));
      expect(screen.queryByRole("button", { name: /Back to scanning settings/ })).toBeNull();
    });

    it("opens keyboard settings from the sidebar, Scanning and Find", async () => {
      render(<App />);
      const pages = within(await screen.findByRole("navigation", { name: "Pages" }));
      const keyboard = pages.getByRole("button", { name: "Keyboard" });
      fireEvent.click(keyboard);
      expect(screen.getByRole("group", { name: "Keyboard layout" })).toBeInTheDocument();
      expect(screen.queryByRole("button", { name: /Back to scanning settings/ })).toBeNull();
      fireEvent.click(pages.getByRole("button", { name: "Scanning" }));
      fireEvent.click(screen.getByRole("button", { name: "Customise keyboard" }));
      expect(keyboard).toHaveAttribute("aria-current", "page");
      fireEvent.click(pages.getByRole("button", { name: "Home" }));
      fireEvent.change(find(), { target: { value: "word completion" } });
      fireEvent.click(screen.getByRole("button", { name: /^Word prediction, Keyboard, Suggestions/ }));
      expect(keyboard).toHaveAttribute("aria-current", "page");
      await waitFor(() => expect(screen.getByRole("heading", { name: "Suggestions" }).closest("section")).toHaveAttribute("data-found", "true"));
    });

    it("finds settings by the words people use and takes them straight there", async () => {
      render(<App />);
      await screen.findByRole("heading", { name: "Switchify PC" });
      fireEvent.change(find(), { target: { value: "speed" } });

      expect(screen.getByRole("heading", { name: /settings match “speed”/, level: 1 })).toBeInTheDocument();
      const results = within(screen.getByRole("list", { name: "Matching settings" })).getAllByRole("button");
      expect(results[0]).toHaveAccessibleName(/^Auto scan rate, Scanning, Movement, Every/);
      expect(results.map((button) => button.getAttribute("aria-label")!.split(",")[0])).toContain("Pointer speed");
      expect(screen.queryByRole("heading", { name: "Switchify PC", level: 1 })).not.toBeInTheDocument();
      expect(screen.getByRole("navigation", { name: "Pages" })).toBeInTheDocument();

      fireEvent.click(results[0]);
      expect(find()).toHaveValue("");
      expect(await screen.findByRole("heading", { name: "Scanning", level: 1 })).toBeInTheDocument();
      const rate = await waitFor(() => { const el = document.querySelector('[data-setting="scan-rate"]'); expect(el).toHaveAttribute("data-found", "true"); return el!; }, { timeout: 3000 });
      expect(rate).toContainElement(document.activeElement as HTMLElement);
      expect(screen.getByRole("button", { name: "Scanning" })).toHaveAttribute("aria-current", "page");
    });

    it("clears the search, and falls back to common tasks when nothing matches", async () => {
      render(<App />);
      await screen.findByRole("heading", { name: "Switchify PC" });
      fireEvent.change(find(), { target: { value: "zzzq" } });
      expect(await screen.findByRole("heading", { name: "Nothing matches “zzzq”", level: 1 })).toBeInTheDocument();
      const list = screen.getByRole("list", { name: "Matching settings" });
      expect(within(list).getAllByRole("button")[0]).toHaveAccessibleName(/^Make scanning slower or faster, Scanning, Movement/);
      fireEvent.click(screen.getByRole("button", { name: "Clear search" }));
      expect(find()).toHaveValue("");
      expect(find()).toHaveFocus();
      expect(screen.getByRole("heading", { name: "Switchify PC", level: 1 })).toBeInTheDocument();
    });

    it("focuses Find on a slash unless a field has focus", async () => {
      render(<App />);
      await screen.findByRole("heading", { name: "Switchify PC" });
      fireEvent.keyDown(document.body, { key: "/" });
      expect(find()).toHaveFocus();
      fireEvent.click(screen.getByRole("button", { name: "Settings" }));
      fireEvent.click(screen.getByRole("button", { name: "General" }));
      const startup = screen.getByRole("checkbox", { name: "Start with system" });
      startup.focus();
      fireEvent.keyDown(startup, { key: "/" });
      expect(startup).toHaveFocus();
    });

    it.each(["ctrlKey", "metaKey"])("focuses Find with the desktop shortcut using %s, including from a field", async (modifier) => {
      render(<App />);
      await screen.findByRole("heading", { name: "Switchify PC" });
      fireEvent.click(screen.getByRole("button", { name: "Settings" }));
      fireEvent.click(screen.getByRole("button", { name: "General" }));
      const startup = screen.getByRole("checkbox", { name: "Start with system" });
      startup.focus();
      fireEvent.keyDown(startup, { key: "k", [modifier]: true });
      expect(find()).toHaveFocus();
      startup.focus();
      startup.addEventListener("keydown", (event) => event.preventDefault(), { once: true });
      fireEvent.keyDown(startup, { key: "k", [modifier]: true });
      expect(startup).toHaveFocus();
    });

    it("keeps the Find shortcut inside an open profile dialog", async () => {
      render(<App />);
      await screen.findByRole("heading", { name: "Switchify PC" });
      await openSettingsCategory("Mobile");
      fireEvent.click(await screen.findByRole("button", { name: "New profile" }));
      const name = screen.getByRole("textbox", { name: "Profile name" });
      name.focus();
      fireEvent.keyDown(name, { key: "k", ctrlKey: true });
      expect(name).toHaveFocus();
    });

    it("opens the exact setting from a common task on Home", async () => {
      render(<App />);
      await screen.findByRole("heading", { name: "Switchify PC" });
      const tasks = screen.getByRole("heading", { name: "Common tasks", level: 2 }).closest("section")!;
      fireEvent.click(within(tasks).getByRole("button", { name: /^Change the highlight colour, Scanning, Appearance/ }));
      expect(await screen.findByRole("heading", { name: "Scanning", level: 1 })).toBeInTheDocument();
      // Appearance sits behind More options, which the jump opens.
      await waitFor(() => expect(document.querySelector('[data-setting="colour"]')).toHaveAttribute("data-found", "true"), { timeout: 3000 });
      expect(screen.getByRole("radio", { name: "Red" })).toBeVisible();
    });

    it("jumps to a section from the page strip, opening More options when it hides the section", async () => {
      render(<App />);
      fireEvent.click(await screen.findByRole("button", { name: "Switches" }));
      const strip = screen.getByRole("navigation", { name: "On this page" });
      expect(within(strip).getAllByRole("button").map((button) => button.getAttribute("aria-label")!.split(",")[0])).toEqual(["Your switches", "Press timing", "Hold timing", "Practice"]);
      expect(within(strip).getByRole("button", { name: /^Hold timing/ })).toHaveAccessibleName("Hold timing, 1 s");
      expect(screen.getByRole("button", { name: "More options" })).toHaveAttribute("aria-expanded", "false");
      fireEvent.click(within(strip).getByRole("button", { name: /^Hold timing/ }));
      await waitFor(() => expect(document.querySelector('[data-section="hold"]')).toHaveAttribute("data-found", "true"));
      expect(screen.getByRole("button", { name: "More options" })).toHaveAttribute("aria-expanded", "true");
      await waitFor(() => expect(screen.getByRole("heading", { name: "Hold timing", level: 2 })).toHaveFocus());
    });

    it("lists what was changed recently on Home, newest first", async () => {
      vi.spyOn(api, "saveSettings").mockImplementation(async (settings) => ({ ...structuredClone(browserState), settings: structuredClone(settings) }));
      render(<App />);
      await screen.findByRole("heading", { name: "Switchify PC" });
      expect(screen.getByText("Nothing changed yet.")).toBeInTheDocument();
      fireEvent.click(screen.getByRole("button", { name: "Settings" }));
      fireEvent.click(screen.getByRole("button", { name: "General" }));
      fireEvent.click(screen.getByRole("checkbox", { name: "Start with system" }));
      await waitFor(() => expect(screen.getByRole("checkbox", { name: "Start with system" })).toBeChecked());
      fireEvent.click(screen.getByRole("button", { name: "Back to settings" }));
      fireEvent.click(screen.getByRole("button", { name: "Input" }));
      fireEvent.click(screen.getByRole("checkbox", { name: "Click when I stop" }));
      await waitFor(() => expect(screen.getByRole("checkbox", { name: "Click when I stop" })).toBeChecked());
      fireEvent.click(screen.getByRole("button", { name: "Home" }));
      const recent = screen.getByRole("heading", { name: "Recently changed", level: 2 }).closest("section")!;
      expect(within(recent).getAllByRole("button").map((button) => button.getAttribute("aria-label"))).toEqual([
        "Click when I stop, Settings, Input, On, after 1 s",
        "Start with system, Settings, General, On",
      ]);
      fireEvent.click(within(recent).getByRole("button", { name: /^Start with system/ }));
      expect(await screen.findByRole("heading", { name: "Settings", level: 1 })).toBeInTheDocument();
      await waitFor(() => expect(document.querySelector('[data-setting="startup"]')).toHaveAttribute("data-found", "true"));
    });

    it("links related settings on other pages under Also see", async () => {
      render(<App />);
      fireEvent.click(await screen.findByRole("button", { name: "Switches" }));
      const also = screen.getByRole("heading", { name: "Also see", level: 2 }).closest("section")!;
      const names = within(also).getAllByRole("button").map((button) => button.getAttribute("aria-label")!);
      expect(names.length).toBeGreaterThan(0);
      for (const name of names) expect(name).not.toMatch(/, Switches, /);
    });

    it("gives Mobile in Settings its own section strip and Also see links", async () => {
      browserState.bluetooth = "advertising";
      browserState.pairedDevices = [{ deviceId: "phone-1", deviceName: "Pixel", pairedAt: 1, lastSeenAt: null }];
      render(<App />);
      await openSettingsCategory("Mobile");
      // Opening the category announces its name, and every part sits below that heading.
      expect(await screen.findByRole("heading", { name: "Mobile", level: 2 })).toHaveFocus();
      const headings = (level: number) => screen.getAllByRole("heading", { level }).map((heading) => heading.textContent);
      expect(headings(3)).toEqual(["Connection", "Paired devices", "Switch Forwarding", "Cursor overlay"]);
      // The status and the install and pairing cards belong to Connection, and each device or the empty state to Paired devices.
      expect(headings(4)).toEqual(["Ready to connect", "Install Switchify for mobile", "Connect your mobile", "Pixel"]);
      const strip = screen.getByRole("navigation", { name: "On this page" });
      expect(within(strip).getAllByRole("button").map((button) => button.getAttribute("aria-label")!.split(",")[0]))
        .toEqual(["Connection", "Pairing", "Paired devices", "Switch Forwarding", "Cursor overlay"]);
      expect(within(strip).getByRole("button", { name: /^Paired devices/ })).toHaveAccessibleName("Paired devices, 1 paired");
      fireEvent.click(within(strip).getByRole("button", { name: /^Switch Forwarding/ }));
      await waitFor(() => expect(document.querySelector('[data-section="profiles"]')).toHaveAttribute("data-found", "true"));
      const also = screen.getByRole("heading", { name: "Also see", level: 2 }).closest("section")!;
      const names = within(also).getAllByRole("button").map((button) => button.getAttribute("aria-label")!);
      expect(names.length).toBeGreaterThan(0);
      for (const name of names) expect(name).not.toMatch(/, Settings, Mobile, /);
    });

    it("finds a mobile setting inside the Mobile category of Settings", async () => {
      render(<App />);
      await screen.findByRole("heading", { name: "Switchify PC" });
      fireEvent.change(find(), { target: { value: "forwarding" } });
      fireEvent.click(await screen.findByRole("button", { name: /^Switch Forwarding profiles, Settings, Mobile, Switch Forwarding/ }));
      expect(await screen.findByRole("heading", { name: "Settings", level: 1 })).toBeInTheDocument();
      expect(within(screen.getByRole("navigation", { name: "On this page" })).getByRole("button", { name: /^Switch Forwarding/ })).toBeInTheDocument();
      await waitFor(() => expect(document.querySelector('[data-setting="profiles"]')).toHaveAttribute("data-found", "true"));
    });

    it("opens the Mobile category of Settings from Help", async () => {
      render(<App />);
      fireEvent.click(await screen.findByRole("button", { name: "Help" }));
      fireEvent.click(screen.getByRole("button", { name: "Open Mobile settings" }));
      expect(within(await screen.findByRole("navigation", { name: "On this page" })).getByRole("button", { name: /^Pairing/ })).toBeInTheDocument();
      await waitFor(() => expect(document.querySelector('[data-setting="pairing"]')).toHaveAttribute("data-found", "true"));
    });
  });

  describe("account on Settings", () => {
    let lastStatus: ReturnType<typeof vi.spyOn> | undefined;
    const mockAccount = (view: AccountView) => {
      const status = vi.spyOn(api, "accountStatus").mockResolvedValue(view);
      vi.spyOn(api, "account").mockResolvedValue(view);
      const receive = captureHandler("onAccount");
      lastStatus = status;
      vi.spyOn(api, "settingsSync").mockResolvedValue({ status: "upToDate", lastSyncedAt: null, message: null });
      vi.spyOn(api, "onSettingsSync").mockResolvedValue(() => undefined);
      return receive;
    };

    it("shows the signed-in account as a section of Settings", async () => {
      mockAccount(signedIn);
      render(<App />);
      fireEvent.click(await screen.findByRole("button", { name: "Settings" }));
      fireEvent.click(screen.getByRole("button", { name: "Account and licence" }));
      expect(screen.getByRole("heading", { name: "Account", level: 2 })).toBeInTheDocument();
      expect(await screen.findByRole("heading", { name: "me@example.com" })).toBeInTheDocument();
      expect(screen.queryByRole("heading", { name: "Account", level: 1 })).not.toBeInTheDocument();
      expect(screen.getByRole("button", { name: "Back to settings" })).toBeInTheDocument();
    });

    it("puts labelled Account and Help in the bottom control, in that order, and opens the signed-in account", async () => {
      mockAccount(signedIn);
      render(<App />);
      const navigation = await screen.findByRole("navigation", { name: "Pages" });
      const account = await within(navigation).findByRole("button", { name: "Account, me@example.com" });
      expectNavigationEndsWith(["Settings", "Account, me@example.com", "Help"]);
      // Both show their names; the email has no visible line, so it follows the label in the name and tooltip.
      expect(account).toHaveTextContent(/^Account$/);
      expect(account).toHaveAttribute("title", "Account, me@example.com");
      const help = within(navigation).getByRole("button", { name: "Help" });
      expect(help).toHaveTextContent(/^Help$/);
      expect(help).toHaveAttribute("title", "Help");
      fireEvent.click(account);
      expect(await screen.findByRole("heading", { name: "me@example.com" })).toBeInTheDocument();
      expect(account).toHaveAttribute("aria-current", "page");
      expect(within(navigation).getByRole("button", { name: "Settings" })).not.toHaveAttribute("aria-current");
      fireEvent.click(within(navigation).getByRole("button", { name: "Settings" }));
      expect(screen.getByRole("button", { name: "Account and licence" })).toBeInTheDocument();
      expect(within(navigation).getByRole("button", { name: "Settings" })).toHaveAttribute("aria-current", "page");
      expect(within(navigation).getByRole("button", { name: "Account, me@example.com" })).not.toHaveAttribute("aria-current");
      fireEvent.click(help);
      expect(help).toHaveAttribute("aria-current", "page");
      expect(within(navigation).getByRole("button", { name: "Account, me@example.com" })).not.toHaveAttribute("aria-current");
    });

    it("names the signed-out account button Account", async () => {
      mockAccount(signedOut);
      render(<App />);
      const navigation = await screen.findByRole("navigation", { name: "Pages" });
      const account = await within(navigation).findByRole("button", { name: "Account" });
      expect(account).toHaveTextContent(/^Account$/);
      expect(account).toHaveAttribute("title", "Account");
      expectNavigationEndsWith(["Settings", "Account", "Help"]);
    });

    it("offers sign-in when signed out and follows account changes", async () => {
      const receive = mockAccount(signedOut);
      render(<App />);
      fireEvent.click(await screen.findByRole("button", { name: "Settings" }));
      fireEvent.click(screen.getByRole("button", { name: "Account and licence" }));
      expect(await screen.findByRole("heading", { name: "Sign in to sync your settings" })).toBeInTheDocument();
      act(() => receive(signedIn));
      expect(await screen.findByRole("heading", { name: "me@example.com" })).toBeInTheDocument();
    });

    it("reads the account without the keychain-retrying command until the section is shown", async () => {
      mockAccount(signedIn);
      const retrying = vi.mocked(api.account);
      render(<App />);
      await screen.findByRole("heading", { name: "Switchify PC" });
      await waitFor(() => expect(lastStatus).toHaveBeenCalled());
      expect(retrying).not.toHaveBeenCalled();
      fireEvent.click(screen.getByRole("button", { name: "Settings" }));
      expect(retrying).not.toHaveBeenCalled();
      fireEvent.click(screen.getByRole("button", { name: "Account and licence" }));
      await waitFor(() => expect(retrying).toHaveBeenCalledOnce());
    });

    it("stays neutral while the keychain is locked", async () => {
      mockAccount({ ...signedOut, keychainUnavailable: true });
      render(<App />);
      fireEvent.click(await screen.findByRole("button", { name: "Settings" }));
      fireEvent.click(screen.getByRole("button", { name: "Account and licence" }));
      expect(await screen.findByText(/Your saved sign-in can't be read/)).toBeInTheDocument();
      expect(screen.queryByRole("heading", { name: "Sign in to sync your settings" })).not.toBeInTheDocument();
    });

    it("leaves the account out of builds without accounts", async () => {
      mockAccount({ ...signedOut, available: false });
      render(<App />);
      fireEvent.click(await screen.findByRole("button", { name: "Settings" }));
      fireEvent.click(screen.getByRole("button", { name: "About" }));
      await screen.findByRole("region", { name: "About" });
      await waitFor(() => expect(screen.queryByRole("heading", { name: "Account", level: 2 })).not.toBeInTheDocument());
      fireEvent.click(screen.getByRole("button", { name: "Back to settings" }));
      expect(screen.getByRole("button", { name: "Licence" })).toBeInTheDocument();
      expect(screen.queryByRole("button", { name: "Account and licence" })).not.toBeInTheDocument();
      const navigation = screen.getByRole("navigation", { name: "Pages" });
      expect(within(navigation).queryByRole("button", { name: /^Account/ })).not.toBeInTheDocument();
      // Help follows Settings on its own.
      expectNavigationEndsWith(["Settings", "Help"]);
      fireEvent.click(screen.getByRole("button", { name: "About" }));
      expect(screen.getByRole("region", { name: "About" })).toHaveTextContent(`Switchify PC ${browserState.version}`);
    });
  });

  it("refreshes Switch Forwarding profiles when settings sync changes them", async () => {
    const changed = captureHandler("onProfilesChanged");
    const list = vi.spyOn(api, "listProfiles");
    render(<App />);
    await openSettingsCategory("Mobile");
    await screen.findByRole("button", { name: "New profile" });
    const before = list.mock.calls.length;
    list.mockResolvedValueOnce([{ id: "builtin.keyboard", version: 1, name: "Generic keyboard", provider: "mapped", builtIn: true, bindings: [] },
      { id: "6f1c1a52-6a0e-4c2b-9d0f-2f8a7b9e4c11", version: 2, name: "Synced desk", provider: "mapped", builtIn: false, bindings: [] }]);
    act(() => changed());
    await waitFor(() => expect(list.mock.calls.length).toBe(before + 1));
    expect(await screen.findByRole("button", { name: /Synced desk/ })).toBeInTheDocument();
  });

  it("closes pristine new and duplicated profiles without a discard prompt", async () => {
    render(<App />);
    await openSettingsCategory("Mobile");
    const newProfile = await screen.findByRole("button", { name: "New profile" });
    fireEvent.click(newProfile);
    fireEvent.click(screen.getByRole("button", { name: "Cancel" }));
    expect(screen.queryByRole("alertdialog")).not.toBeInTheDocument();
    await waitFor(() => expect(newProfile).toHaveFocus());

    const builtIn = screen.getByRole("button", { name: /Generic keyboard.*Built in/ });
    fireEvent.click(builtIn);
    fireEvent.click(screen.getByRole("button", { name: "Duplicate" }));
    fireEvent.click(screen.getByRole("button", { name: "Cancel" }));
    expect(screen.queryByRole("alertdialog")).not.toBeInTheDocument();
  });

  describe("leaving Mobile with an unsaved profile", () => {
    const openDirtyProfile = async () => {
      await openSettingsCategory("Mobile");
      fireEvent.click(await screen.findByRole("button", { name: "New profile" }));
      fireEvent.change(screen.getByRole("textbox", { name: "Profile name" }), { target: { value: "Unsaved desk" } });
    };
    const keepsDraft = () => {
      expect(screen.getByRole("dialog", { name: "Edit switch profile" })).toBeInTheDocument();
      expect(screen.getByRole("textbox", { name: "Profile name" })).toHaveValue("Unsaved desk");
    };

    it("asks when the page behind the editor is pressed, instead of ignoring the press", async () => {
      render(<App />);
      await openDirtyProfile();
      // The sidebar, Find and Back to settings all sit under the dimmed backdrop while the editor is open.
      fireEvent.click(document.querySelector<HTMLElement>("[data-dialog-backdrop]:not([hidden])")!);
      const confirmation = screen.getByRole("alertdialog", { name: "Discard unsaved changes?" });
      fireEvent.click(within(confirmation).getByRole("button", { name: "Keep editing" }));
      keepsDraft();
      fireEvent.click(document.querySelector<HTMLElement>("[data-dialog-backdrop]:not([hidden])")!);
      fireEvent.click(screen.getByRole("button", { name: "Discard changes" }));
      await waitFor(() => expect(screen.queryByRole("dialog", { name: "Edit switch profile" })).not.toBeInTheDocument());
      expect(screen.getByRole("button", { name: "New profile" })).toBeInTheDocument();
    });

    // Each way out of the category, reached as the app's own handlers see it.
    const exits: Array<[string, (navigate: (target: "home" | "settings" | "profiles") => void) => void]> = [
      ["Back to settings", () => fireEvent.click(screen.getByRole("button", { name: "Back to settings" }))],
      ["another category", () => fireEvent.click(screen.getByRole("button", { name: "View update" }))],
      ["a sidebar page", () => fireEvent.click(within(screen.getByRole("navigation", { name: "Pages" })).getByRole("button", { name: "Home" }))],
      ["Settings in the sidebar", () => fireEvent.click(within(screen.getByRole("navigation", { name: "Pages" })).getByRole("button", { name: "Settings" }))],
      ["Find", () => fireEvent.change(screen.getByRole("searchbox", { name: "Find a setting" }), { target: { value: "speed" } })],
      ["the tray's Open settings", (navigate) => act(() => navigate("settings"))],
      ["the tray's Show", (navigate) => act(() => navigate("home"))],
    ];
    it.each(exits)("asks before %s discards it", async (_, leave) => {
      browserState.updater = { status: "available", version: "9.0.0", downloadedBytes: 0, totalBytes: null, error: null, retryAction: null };
      const navigate = captureHandler("onNavigateRequested");
      render(<App />);
      await openDirtyProfile();
      leave(navigate);
      const confirmation = screen.getByRole("alertdialog", { name: "Discard unsaved profile changes?" });
      fireEvent.click(within(confirmation).getByRole("button", { name: "Keep editing" }));
      keepsDraft();
    });

    it("keeps the draft when the tray's Switch Forwarding profiles points where it already is", async () => {
      const navigate = captureHandler("onNavigateRequested");
      render(<App />);
      await openDirtyProfile();
      act(() => navigate("profiles"));
      expect(screen.queryByRole("alertdialog")).not.toBeInTheDocument();
      keepsDraft();
    });
  });

  it("prevents navigation from discarding a modified profile", async () => {
    render(<App />);
    await openSettingsCategory("Mobile");
    fireEvent.click(await screen.findByRole("button", { name: "New profile" }));
    fireEvent.change(screen.getByRole("textbox", { name: "Profile name" }), { target: { value: "Modified controls" } });

    fireEvent.click(screen.getByRole("button", { name: "Home" }));
    expect(screen.getByRole("alertdialog", { name: "Discard unsaved profile changes?" })).toBeInTheDocument();
    fireEvent.click(screen.getByRole("button", { name: "Keep editing" }));
    expect(screen.getByRole("dialog", { name: "Edit switch profile" })).toBeInTheDocument();
    fireEvent.click(screen.getByRole("button", { name: "Home" }));
    fireEvent.click(screen.getByRole("button", { name: "Discard changes" }));
    expect(await screen.findByRole("heading", { name: "Switchify PC" })).toBeInTheDocument();
  });

  it("coordinates native close and quit with the dirty editor", async () => {
    const cancelExit = vi.spyOn(api, "cancelProfileExit").mockResolvedValue();
    const completeExit = vi.spyOn(api, "completeProfileExit").mockResolvedValue();
    const exitHandler = captureHandler("onProfileExitRequested");
    render(<App />);
    await openSettingsCategory("Mobile");
    fireEvent.click(await screen.findByRole("button", { name: "New profile" }));
    fireEvent.change(screen.getByRole("textbox", { name: "Profile name" }), { target: { value: "Unsaved controls" } });

    act(() => exitHandler("hide"));
    expect(await screen.findByText("The window will close and your profile changes will be lost.")).toBeInTheDocument();
    fireEvent.click(screen.getByRole("button", { name: "Keep editing" }));
    expect(cancelExit).toHaveBeenCalledOnce();
    expect(screen.getByRole("dialog", { name: "Edit switch profile" })).toBeInTheDocument();

    act(() => exitHandler("quit"));
    expect(await screen.findByText("Switchify PC will quit and your profile changes will be lost.")).toBeInTheDocument();
    fireEvent.click(screen.getByRole("button", { name: "Discard and quit" }));
    expect(completeExit).toHaveBeenCalledOnce();
    expect(screen.queryByRole("dialog", { name: "Edit switch profile" })).not.toBeInTheDocument();
  });

  it("confirms deletion and moves focus when the profile row is removed", async () => {
    const custom: SwitchProfile = {
      id: crypto.randomUUID(), version: 1, name: "Scanning controls", provider: "mapped", builtIn: false,
      bindings: Array.from({ length: 8 }, (_, index) => ({ switchId: index + 1, type: "none" as const })),
    };
    vi.spyOn(api, "listProfiles").mockResolvedValue([custom]);
    vi.spyOn(api, "deleteProfile").mockResolvedValue([]);
    render(<App />);
    await openSettingsCategory("Mobile");
    fireEvent.click(await screen.findByRole("button", { name: /Scanning controls.*Custom/ }));
    fireEvent.change(screen.getByRole("textbox", { name: "Profile name" }), { target: { value: "Changed controls" } });
    fireEvent.click(screen.getByRole("button", { name: "Delete" }));

    const confirmation = screen.getByRole("alertdialog", { name: "Delete Scanning controls?" });
    expect(within(confirmation).getByRole("button", { name: "Keep editing" })).toHaveFocus();
    // Frames run only when the test says, so their order against React's
    // render is fixed: on a busy page a frame can come after the delete
    // resolves but before React commits the removal.
    const frames: FrameRequestCallback[] = [];
    vi.spyOn(window, "requestAnimationFrame").mockImplementation((callback) => frames.push(callback));
    const runFrames = () => { for (const frame of frames.splice(0)) frame(performance.now()); };
    fireEvent.click(within(confirmation).getByRole("button", { name: "Delete profile" }));
    // Microtasks only: the delete settles, and React's render task cannot run yet.
    for (let turn = 0; turn < 20; turn += 1) await Promise.resolve();
    expect(screen.getByRole("alertdialog", { name: "Delete Scanning controls?" })).toBeInTheDocument();
    runFrames();
    await waitFor(() => {
      runFrames();
      expect(screen.getByRole("button", { name: "New profile" })).toHaveFocus();
    });
    expect(screen.queryByRole("button", { name: /Scanning controls/ })).not.toBeInTheDocument();
  });

  it("keeps the next editor open when an earlier save finishes after Escape", async () => {
    let finishSave: (profiles: SwitchProfile[]) => void = () => {};
    vi.spyOn(api, "saveProfile").mockImplementation(() => new Promise((resolve) => { finishSave = resolve; }));
    render(<App />);
    await openSettingsCategory("Mobile");
    fireEvent.click(await screen.findByRole("button", { name: "New profile" }));
    fireEvent.click(screen.getByRole("button", { name: "Save profile" }));
    fireEvent.keyDown(screen.getByRole("dialog", { name: "Edit switch profile" }), { key: "Escape" });
    await waitFor(() => expect(screen.queryByRole("dialog", { name: "Edit switch profile" })).not.toBeInTheDocument());

    fireEvent.click(screen.getByRole("button", { name: "New profile" }));
    expect(screen.getByRole("dialog", { name: "Edit switch profile" })).toBeInTheDocument();
    await act(async () => finishSave([]));
    expect(screen.getByRole("dialog", { name: "Edit switch profile" })).toBeInTheDocument();
  });

  it("keeps the editor open and focused when saving fails", async () => {
    vi.spyOn(api, "saveProfile").mockRejectedValue(new Error("Profile storage unavailable"));
    render(<App />);
    await openSettingsCategory("Mobile");
    fireEvent.click(await screen.findByRole("button", { name: "New profile" }));
    fireEvent.click(screen.getByRole("button", { name: "Save profile" }));

    expect(await screen.findByRole("alert", { name: "" })).toHaveTextContent("Profile storage unavailable");
    expect(screen.getByRole("dialog", { name: "Edit switch profile" })).toHaveFocus();
  });

  it("guides macOS users through required and stale accessibility entries", async () => {
    const originalPlatform = browserState.capabilities.platform;
    browserState.capabilities.platform = "macos";
    render(<App />);
    fireEvent.click(await screen.findByRole("button", { name: "Help" }));
    // Help shows the guidance once, with the stale-entry recovery a press away.
    expect(screen.getAllByText("Turn on “Switchify PC” in Accessibility. Status updates automatically.")).toHaveLength(1);
    expect(screen.getAllByRole("button", { name: "Open Accessibility Settings" })).toHaveLength(1);
    expect(screen.queryByText(/click Remove/)).not.toBeInTheDocument();
    fireEvent.click(screen.getByRole("button", { name: "Still not working?" }));
    expect(screen.getByRole("button", { name: "Show less about fixing access" })).toHaveAttribute("aria-expanded", "true");
    expect(screen.getByText(/select the Switchify PC row, click Remove/)).toBeInTheDocument();
    browserState.capabilities.platform = originalPlatform;
  });

  it("hides input access after permission arrives from the runtime event", async () => {
    browserState.capabilities.platform = "macos";
    const stateHandler = captureHandler("onState");
    render(<App />);
    await screen.findByRole("heading", { name: "Switchify PC" });
    stateHandler({ ...structuredClone(browserState), accessibility: "granted" });
    await waitFor(() => expect(screen.queryByRole("heading", { name: "Input access" })).not.toBeInTheDocument());
    expect(screen.queryByRole("button", { name: "Open Accessibility Settings" })).not.toBeInTheDocument();
    stateHandler.spy.mockRestore();
  });

  it("lists the Help sections on the page strip and jumps to one", async () => {
    render(<App />);
    fireEvent.click(await screen.findByRole("button", { name: "Help" }));

    const strip = screen.getByRole("navigation", { name: "On this page" });
    expect(within(strip).getAllByRole("button").map((button) => button.getAttribute("aria-label")!.split(",")[0])).toEqual(["Setup", "Fix a problem", "Feedback"]);
    // The sections are all on the page at once.
    expect(screen.getByRole("heading", { name: "Local switches" })).toBeInTheDocument();
    expect(screen.getByRole("button", { name: "Export" })).toBeInTheDocument();

    fireEvent.click(within(strip).getByRole("button", { name: /^Fix a problem/ }));
    const section = document.querySelector('[data-section="fix"]')!;
    await waitFor(() => expect(section).toHaveAttribute("data-found", "true"));
    expect(screen.getByRole("heading", { name: "Fix a problem", level: 2 })).toHaveFocus();
  });
});
