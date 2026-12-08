import { act, fireEvent, render, screen, waitFor, within } from "@testing-library/react";
import { StrictMode } from "react";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import { App } from "../App";
import { api, browserState } from "../api";
import { captureHandler, showNoteDetail } from "../test-utils";
import type { AppSettings } from "../types";
import { speedLevel, speedPercent } from "./pointerSpeedScale";

const defaultBrowserSettings = structuredClone(browserState.settings);
const defaultCapabilities = structuredClone(browserState.capabilities);
const defaultVersion = browserState.version;

function stateWithSettings(settings: AppSettings) {
  return { ...structuredClone(browserState), settings: structuredClone(settings) };
}

// Open a category, returning to the menu when another category is open.
const openSection = (name: string) => {
  const back = screen.queryByRole("button", { name: "Back to settings" });
  if (back) fireEvent.click(back);
  const navigation = screen.queryByRole("navigation", { name: "Settings categories" }) ?? screen.getByRole("navigation", { name: "On this page" });
  fireEvent.click(within(navigation).getByRole("button", { name: new RegExp('^' + name + '(,|$)') }));
};
// The pointer settings live at the end of the shared Scanning settings.
const openMouse = async () => {
  fireEvent.click(screen.getByRole("button", { name: "Scanning" }));
  await screen.findByRole("slider", { name: "Pointer speed" });
};
const setPointerSpeed = (percent: number) => fireEvent.change(screen.getByRole("slider", { name: "Pointer speed" }), { target: { value: speedLevel(percent).toFixed(1) } });

describe("Switchify PC settings", () => {
  beforeEach(() => {
    browserState.settings = structuredClone(defaultBrowserSettings);
    browserState.capabilities = structuredClone(defaultCapabilities);
    browserState.version = defaultVersion;
    browserState.bluetooth = "initializing";
    browserState.pendingPairings = [];
    browserState.pairedDevices = [];
    browserState.connectedDeviceName = null;
    browserState.lastActivity = null;
    browserState.diagnostics = { recentBluetooth: [], lastDisconnect: null, recentErrors: [] };
    browserState.telemetry = { consent: "undecided", available: true };
    browserState.updater = { status: "unconfigured", version: null, downloadedBytes: 0, totalBytes: null, error: null, retryAction: null };
    browserState.setup = { shown: true, completed: false, autoOpenEligible: false };
  });

  afterEach(() => {
    vi.restoreAllMocks();
  });

  it("explains Mouse panel actions and keeps Pointer speed on Scanning, not Input", async () => {
    render(<App />);
    await screen.findByRole("heading", { name: "Switchify PC" });
    const navigation = screen.getByRole("navigation", { name: "Pages" });
    fireEvent.click(within(navigation).getByRole("button", { name: "Scanning" }));
    fireEvent.click(await screen.findByRole("button", { name: "Customise mouse panel" }));
    showNoteDetail("the Mouse panel");
    expect(screen.getByText(/Home opens editing, window, browser, media, display and scanning commands/)).toBeInTheDocument();
    expect(screen.getByText(/More clicks, on the Speed and more page, use the current pointer/)).toBeInTheDocument();
    expect(screen.getByText(/press and release a switch to stop either action/)).toBeInTheDocument();
    expect(screen.getByText(/the stop switch keeps the action going until release/)).toBeInTheDocument();
    fireEvent.click(screen.getByRole("button", { name: "Back to scanning settings" }));
    expect(screen.getByRole("group", { name: /Pointer speed/ })).toBeInTheDocument();
    fireEvent.click(within(navigation).getByRole("button", { name: "Settings" }));
    openSection("Input");
    expect(screen.queryByRole("group", { name: /Pointer speed/ })).not.toBeInTheDocument();
  });

  it("shows update progress and exposes cancellation in Settings", async () => {
    browserState.updater = { status: "downloading", version: "1.0.0-beta.2", downloadedBytes: 50, totalBytes: 200, error: null, retryAction: null };
    const cancel = vi.spyOn(api, "cancelUpdateDownload").mockResolvedValue(structuredClone(browserState));
    render(<App />);
    await screen.findByRole("heading", { name: "Switchify PC" });
    fireEvent.click(screen.getByRole("button", { name: "Settings" }));
    openSection("Updates");

    expect(screen.getByText("Downloading Switchify PC 1.0.0-beta.2…")).toBeInTheDocument();
    expect(screen.getByRole("progressbar", { name: "Update download progress" })).toHaveAttribute("value", "50");
    expect(document.querySelector(".update-controls > span")).toHaveTextContent("25%");
    fireEvent.click(screen.getByRole("button", { name: "Cancel" }));
    expect(cancel).toHaveBeenCalledOnce();
  });

  // Fake state and progress events; the download itself never runs.
  const fakeUpdateEvents = () => {
    const stateHandler = captureHandler("onState");
    const progressHandlers = new Set<(progress: { downloadedBytes: number; totalBytes: number | null }) => void>();
    const onProgress = vi.spyOn(api, "onUpdateProgress").mockImplementation(async (handler) => {
      progressHandlers.add(handler);
      return () => { progressHandlers.delete(handler); };
    });
    return {
      progressHandlers,
      onProgress,
      sendProgress: (downloadedBytes: number, totalBytes: number | null) =>
        act(() => progressHandlers.forEach((handler) => handler({ downloadedBytes, totalBytes }))),
      sendUpdater: (updater: typeof browserState.updater) =>
        act(() => stateHandler({ ...structuredClone(browserState), updater })),
    };
  };
  const downloadingUpdater = { status: "downloading" as const, version: "1.0.0-beta.2", downloadedBytes: 0, totalBytes: null, error: null, retryAction: null };

  it("shows the latest progress when Updates opens mid-download", async () => {
    const { progressHandlers, sendProgress } = fakeUpdateEvents();
    browserState.updater = downloadingUpdater;
    render(<App />);
    await screen.findByRole("heading", { name: "Switchify PC" });
    await waitFor(() => expect(progressHandlers.size).toBe(1));

    sendProgress(150, 200);
    expect(screen.getByRole("status", { name: "Application update" })).toHaveTextContent("Downloading Switchify PC 1.0.0-beta.2 — 75%");
    fireEvent.click(screen.getByRole("button", { name: "Settings" }));
    openSection("General");
    openSection("Updates");
    expect(screen.getByRole("progressbar", { name: "Update download progress" })).toHaveAttribute("value", "150");
    expect(document.querySelector(".update-controls > span")).toHaveTextContent("75%");
    expect(progressHandlers.size).toBe(1);
  });

  it("follows the progress event during a download and keeps the final size from state", async () => {
    const { progressHandlers, onProgress, sendProgress, sendUpdater } = fakeUpdateEvents();
    browserState.updater = downloadingUpdater;
    render(<App />);
    await screen.findByRole("heading", { name: "Switchify PC" });
    fireEvent.click(screen.getByRole("button", { name: "Settings" }));
    openSection("Updates");
    await waitFor(() => expect(progressHandlers.size).toBe(1));

    sendProgress(1_000, null);
    expect(document.querySelector(".update-controls > span")).toHaveTextContent(`${(1_000).toLocaleString()} bytes`);
    sendProgress(150, 200);
    expect(screen.getByRole("progressbar", { name: "Update download progress" })).toHaveAttribute("value", "150");
    expect(screen.getByRole("progressbar", { name: "Update download progress" })).toHaveAttribute("max", "200");
    expect(document.querySelector(".update-controls > span")).toHaveTextContent("75%");
    expect(screen.getByRole("status", { name: "Application update" })).toHaveTextContent("Downloading Switchify PC 1.0.0-beta.2 — 75%");

    sendUpdater({ status: "readyToInstall", version: "1.0.0-beta.2", downloadedBytes: 200, totalBytes: 200, error: null, retryAction: null });
    expect(screen.queryByRole("progressbar", { name: "Update download progress" })).toBeNull();
    expect(screen.getByText("Switchify PC 1.0.0-beta.2 is ready to install.", { selector: ".update-controls p" })).toBeInTheDocument();
    expect(onProgress).toHaveBeenCalledOnce();

    // A new download starts from its own state, not the previous attempt's samples.
    sendUpdater(downloadingUpdater);
    expect(screen.getByRole("progressbar", { name: "Update download progress" })).toHaveAttribute("value", "0");
    sendProgress(20, 200);
    expect(document.querySelector(".update-controls > span")).toHaveTextContent("10%");
  });

  it("offers the correct retry action after a failure", async () => {
    browserState.updater = { status: "failed", version: "1.0.0-beta.2", downloadedBytes: 0, totalBytes: null, error: "Download failed", retryAction: "download" };
    const download = vi.spyOn(api, "downloadUpdate").mockResolvedValue(structuredClone(browserState));
    render(<App />);
    await screen.findByRole("heading", { name: "Switchify PC" });
    fireEvent.click(screen.getByRole("button", { name: "Settings" }));
    openSection("Updates");
    expect(screen.getByRole("alert")).toHaveTextContent("Download failed");
    fireEvent.click(screen.getByRole("button", { name: "Retry" }));
    expect(download).toHaveBeenCalledOnce();
  });

  it("offers installation and restart when a download is ready", async () => {
    browserState.updater = { status: "readyToInstall", version: "1.0.0-beta.2", downloadedBytes: 200, totalBytes: 200, error: null, retryAction: null };
    const install = vi.spyOn(api, "installUpdate").mockResolvedValue(structuredClone(browserState));
    render(<App />);
    await screen.findByRole("heading", { name: "Switchify PC" });
    fireEvent.click(screen.getByRole("button", { name: "Settings" }));
    openSection("Updates");
    fireEvent.click(screen.getByRole("button", { name: "Install and restart" }));
    expect(install).toHaveBeenCalledOnce();
  });

  it("keeps a waiting update installable when a re-check fails", async () => {
    browserState.updater = { status: "readyToInstall", version: "1.0.0-beta.2", downloadedBytes: 200, totalBytes: 200, error: "Update check failed: offline", retryAction: null };
    render(<App />);
    await screen.findByRole("heading", { name: "Switchify PC" });
    fireEvent.click(screen.getByRole("button", { name: "Settings" }));
    openSection("Updates");
    const region = within(screen.getByRole("region", { name: "Updates" }));
    expect(region.getByRole("status")).toHaveTextContent("Couldn't check for a newer version. Switchify PC 1.0.0-beta.2 is still ready to install.");
    expect(region.getByRole("button", { name: "Install and restart" })).toBeInTheDocument();
  });

  it("keeps an available update downloadable when a re-check fails", async () => {
    browserState.updater = { status: "available", version: "1.0.0-beta.2", downloadedBytes: 0, totalBytes: null, error: "Update check failed: offline", retryAction: null };
    render(<App />);
    await screen.findByRole("heading", { name: "Switchify PC" });
    fireEvent.click(screen.getByRole("button", { name: "Settings" }));
    openSection("Updates");
    const region = within(screen.getByRole("region", { name: "Updates" }));
    expect(region.getByRole("status")).toHaveTextContent("Couldn't check for a newer version. Switchify PC 1.0.0-beta.2 is still available.");
    expect(region.getByRole("button", { name: "Download" })).toBeInTheDocument();
  });

  it.each([
    ["available", null],
    ["readyToInstall", null],
    ["cancelled", "download"],
  ] as const)("still checks for a newer update while one is %s", async (status, retryAction) => {
    browserState.updater = { status, version: "1.0.0-beta.2", downloadedBytes: 0, totalBytes: null, error: null, retryAction };
    const check = vi.spyOn(api, "checkForUpdates").mockResolvedValue(structuredClone(browserState));
    render(<App />);
    await screen.findByRole("heading", { name: "Switchify PC" });
    fireEvent.click(screen.getByRole("button", { name: "Settings" }));
    openSection("Updates");
    fireEvent.click(within(screen.getByRole("region", { name: "Updates" })).getByRole("button", { name: "Check for updates" }));
    expect(check).toHaveBeenCalledOnce();
    check.mockRestore();
  });

  it("retries a cancelled download from the beginning", async () => {
    browserState.updater = { status: "cancelled", version: "1.0.0-beta.2", downloadedBytes: 0, totalBytes: null, error: null, retryAction: "download" };
    const download = vi.spyOn(api, "downloadUpdate").mockResolvedValue(structuredClone(browserState));
    render(<App />);
    await screen.findByRole("heading", { name: "Switchify PC" });
    fireEvent.click(screen.getByRole("button", { name: "Settings" }));
    openSection("Updates");
    expect(within(screen.getByRole("region", { name: "Updates" })).getByRole("status")).toHaveTextContent("Download cancelled. You can retry when ready.");
    fireEvent.click(screen.getByRole("button", { name: "Retry download" }));
    expect(download).toHaveBeenCalledOnce();
  });

  it("reports manual update-check failures in Settings", async () => {
    const checkForUpdates = vi.spyOn(api, "checkForUpdates").mockRejectedValue(new Error("Update service unavailable"));
    render(<App />);
    await screen.findByRole("heading", { name: "Switchify PC" });
    fireEvent.click(screen.getByRole("button", { name: "Settings" }));
    openSection("Updates");
    fireEvent.click(screen.getByRole("button", { name: "Check for updates" }));
    expect(await screen.findByRole("alert")).toHaveTextContent("Update service unavailable");
    checkForUpdates.mockRestore();
  });

  it.each([
    ["checking", "Checking for updates…", "Checking"],
    ["current", "Switchify PC is up to date.", "Check for updates"],
  ] as const)("keeps the %s update state visible in Settings", async (status, description, action) => {
    browserState.updater = { status, version: null, downloadedBytes: 0, totalBytes: null, error: null, retryAction: null };
    render(<App />);
    fireEvent.click(await screen.findByRole("button", { name: "Settings" }));
    openSection("Updates");

    expect(screen.getByText(description)).toBeInTheDocument();
    expect(screen.getByRole("button", { name: action })).toBeInTheDocument();
  });

  it("exposes key repeat settings and disables them with the toggle", async () => {
    render(<App />);
    fireEvent.click(await screen.findByRole("button", { name: "Settings" }));
    openSection("Input");
    fireEvent.click(screen.getByRole("button", { name: "More options" }));

    const toggle = screen.getByRole("checkbox", { name: "Repeat held keys" });
    expect(toggle).toBeChecked();

    const delay = screen.getByRole("group", { name: "Delay before repeating" });
    expect(delay).not.toBeDisabled();
    expect(within(delay).getByRole("status", { name: "Delay before repeating" })).toHaveTextContent("0.5 s");

    // Each step is 0.05 seconds, and a delay of nothing reads None.
    const interval = screen.getByRole("group", { name: "Key interval" });
    expect(within(interval).getByRole("status", { name: "Key interval" })).toHaveTextContent("0.25 s");
    fireEvent.click(within(interval).getByRole("button", { name: "Increase key interval by 0.05 seconds" }));
    expect(within(interval).getByRole("status", { name: "Key interval" })).toHaveTextContent("0.3 s");

    for (let i = 0; i < 10; i++) fireEvent.click(within(delay).getByRole("button", { name: "Decrease delay before repeating by 0.05 seconds" }));
    expect(within(delay).getByRole("status", { name: "Delay before repeating" })).toHaveTextContent("None");
    expect(within(delay).getByRole("button", { name: "Decrease delay before repeating by 0.05 seconds" })).toBeDisabled();

    // The timing stays available with both toggles off: Navigation and key
    // tiles set to repeat use it whatever they say.
    fireEvent.click(toggle);
    expect(screen.getByRole("group", { name: "Delay before repeating" })).not.toBeDisabled();
    expect(screen.getByRole("group", { name: "Key interval" })).not.toBeDisabled();

    // Scanned keyboard repeat is off by default and shares the same timing.
    const scanned = screen.getByRole("checkbox", { name: "Repeat keys on the scanned keyboard" });
    expect(scanned).not.toBeChecked();
    fireEvent.click(scanned);
    expect(scanned).toBeChecked();
    expect(screen.getByRole("group", { name: "Delay before repeating" })).not.toBeDisabled();
    expect(screen.getByRole("group", { name: "Key interval" })).not.toBeDisabled();
  });

  it("opens the Mouse pointer settings on Scanning and keeps Input settings separate", async () => {
    render(<App />);
    fireEvent.click(await screen.findByRole("button", { name: "Settings" }));
    expect(screen.getByRole("heading", { name: "Settings" })).toBeInTheDocument();
    openSection("General");
    expect(screen.getByRole("checkbox", { name: "Start with system" })).toBeInTheDocument();

    await openMouse();
    expect(screen.getByRole("heading", { name: "Mouse pointer", level: 2 })).toBeInTheDocument();
    expect(screen.getByText(/Pointer speed and repeat for the Mouse panel and Remote/)).toBeInTheDocument();
    expect(screen.queryByRole("checkbox", { name: "Click when I stop" })).not.toBeInTheDocument();
    expect(screen.getByRole("checkbox", { name: "Repeat mouse movement and scrolling" })).toBeChecked();
    fireEvent.click(screen.getByRole("button", { name: "Repeat timing" }));
    expect(screen.getByRole("slider", { name: "Pointer speed" })).toHaveValue("5.0");
    expect(screen.getByRole("checkbox", { name: "Repeat mouse movement and scrolling" })).toBeChecked();
    const acceleration = screen.getByRole("group", { name: "Movement acceleration" });
    expect(acceleration).not.toBeDisabled();
    expect(within(acceleration).getByRole("status", { name: "Movement acceleration" })).toHaveTextContent("1 s");
    // Acceleration moves a tenth of a second at a time, and none reads Off.
    for (let i = 0; i < 10; i++) fireEvent.click(within(acceleration).getByRole("button", { name: "Decrease movement acceleration by 0.1 seconds" }));
    expect(within(acceleration).getByRole("status", { name: "Movement acceleration" })).toHaveTextContent("Off");
    expect(within(acceleration).getByRole("button", { name: "Decrease movement acceleration by 0.1 seconds" })).toBeDisabled();
    // The intervals move a twentieth of a second at a time.
    const movement = screen.getByRole("group", { name: "Movement interval" });
    expect(within(movement).getByRole("status", { name: "Movement interval" })).toHaveTextContent("0.25 s");
    fireEvent.click(within(movement).getByRole("button", { name: "Increase movement interval by 0.05 seconds" }));
    expect(within(movement).getByRole("status", { name: "Movement interval" })).toHaveTextContent("0.3 s");
    const scroll = screen.getByRole("group", { name: "Scroll interval" });
    fireEvent.click(within(scroll).getByRole("button", { name: "Decrease scroll interval by 0.05 seconds" }));
    expect(within(scroll).getByRole("status", { name: "Scroll interval" })).toHaveTextContent("0.2 s");
    setPointerSpeed(50);
    expect(screen.getByRole("slider", { name: "Pointer speed" })).toHaveValue("4.1");
    fireEvent.click(screen.getByRole("button", { name: "Fine tune speed" }));
    fireEvent.click(screen.getByRole("button", { name: "Faster" }));
    expect(screen.getByRole("slider", { name: "Pointer speed" })).toHaveAttribute("aria-valuetext", `Level ${speedLevel(55).toFixed(3)} of 10`);
    fireEvent.click(screen.getByRole("checkbox", { name: "Repeat mouse movement and scrolling" }));
    expect(screen.getByRole("group", { name: "Movement acceleration" })).toBeDisabled();
  });

  it("exposes the dwell controls and their explanatory note", async () => {
    render(<App />);
    fireEvent.click(await screen.findByRole("button", { name: "Settings" }));
    openSection("Input");

    const dwell = screen.getByRole("checkbox", { name: "Click when I stop" });
    expect(dwell).not.toBeChecked();
    expect(screen.getByRole("group", { name: "Wait before clicking" })).toBeDisabled();
    fireEvent.click(dwell);
    const dwellDelay = screen.getByRole("group", { name: "Wait before clicking" });
    expect(dwellDelay).not.toBeDisabled();
    expect(within(dwellDelay).getByRole("status", { name: "Wait before clicking" })).toHaveTextContent("1 s");
    fireEvent.click(within(dwellDelay).getByRole("button", { name: "Increase wait before clicking by 0.1 seconds" }));
    expect(within(dwellDelay).getByRole("status", { name: "Wait before clicking" })).toHaveTextContent("1.1 s");
    // The group is described by the note's summary; the detail waits behind its disclosure.
    const dwellNote = screen.getByText("Left-clicks once after mobile pointer movement stops.");
    expect(dwellDelay).toHaveAttribute("aria-describedby", dwellNote.id);
    expect(screen.queryByText(/A countdown appears/)).not.toBeInTheDocument();
    showNoteDetail("clicking when you stop");
    expect(screen.getByText(/A countdown appears before the click/)).toBeInTheDocument();
  });

  it("exposes the cursor overlay controls on the Mobile page", async () => {
    render(<App />);
    fireEvent.click(await screen.findByRole("button", { name: "Mobile" }));
    openSection("Cursor overlay");
    expect(screen.getByRole("heading", { name: "Cursor overlay", level: 2 })).toBeInTheDocument();

    expect(screen.getByRole("checkbox", { name: "Show cursor overlay" })).toBeChecked();
    expect(screen.getByRole("button", { name: "While controlling" })).toHaveAttribute("aria-pressed", "true");
    expect(screen.getByText("Choose when the overlay stays on screen.")).toBeInTheDocument();
    expect(screen.queryByText(/On input hides shortly/)).not.toBeInTheDocument();
    fireEvent.click(screen.getByRole("button", { name: "More about overlay visibility" }));
    expect(screen.getByText(/On input hides shortly/)).toBeInTheDocument();
    fireEvent.click(screen.getByRole("button", { name: "On input" }));
    expect(screen.getByRole("button", { name: "On input" })).toHaveAttribute("aria-pressed", "true");
    expect(screen.getAllByRole("button", { name: "Medium" }).at(-1)).toHaveAttribute("aria-pressed", "true");
    expect(within(screen.getByRole("group", { name: "Overlay color" })).getByRole("radio", { name: "Red" })).toBeChecked();
    // Each colour shows its name, not just its swatch.
    expect(within(screen.getByRole("group", { name: "Overlay color" })).getByText("White")).toBeVisible();
    fireEvent.click(screen.getByRole("checkbox", { name: "Show crosshairs" }));
    expect(screen.getByRole("checkbox", { name: "Show crosshairs" })).toBeChecked();
    fireEvent.click(screen.getByRole("checkbox", { name: "Show cursor overlay" }));
    expect(screen.getByRole("checkbox", { name: "Show crosshairs" })).toBeDisabled();
  });
  it("automatically saves a settings change", async () => {
    const saveSettings = vi.spyOn(api, "saveSettings").mockImplementation(async (settings) => stateWithSettings(settings));
    browserState.telemetry = { consent: "disabled", available: true };
    render(<App />);
    fireEvent.click(await screen.findByRole("button", { name: "Settings" }));
    openSection("Privacy");

    fireEvent.click(screen.getByRole("checkbox", { name: "Share anonymous diagnostic data" }));

    await waitFor(() => expect(saveSettings).toHaveBeenCalledWith(expect.objectContaining({ shareDiagnostics: true })));
    expect(screen.getByRole("checkbox", { name: "Share anonymous diagnostic data" })).toBeChecked();
  });

  it("persists dwell enablement and delay through automatic settings saves", async () => {
    const saveSettings = vi.spyOn(api, "saveSettings").mockImplementation(async (settings) => stateWithSettings(settings));
    render(<App />);
    fireEvent.click(await screen.findByRole("button", { name: "Settings" }));
    openSection("Input");

    fireEvent.click(screen.getByRole("checkbox", { name: "Click when I stop" }));
    await waitFor(() => expect(saveSettings).toHaveBeenCalledWith(expect.objectContaining({ dwellClickEnabled: true, dwellClickDelayMs: 1000 })));
    const dwellDelay = screen.getByRole("group", { name: "Wait before clicking" });
    fireEvent.click(within(dwellDelay).getByRole("button", { name: "Decrease wait before clicking by 0.1 seconds" }));
    await waitFor(() => expect(saveSettings).toHaveBeenCalledWith(expect.objectContaining({ dwellClickEnabled: true, dwellClickDelayMs: 900 })));
    expect(within(dwellDelay).getByRole("status", { name: "Wait before clicking" })).toHaveTextContent("0.9 s");
  });

  it("shows the version, licence and project links on the About tab", async () => {
    render(<App />);
    fireEvent.click(await screen.findByRole("button", { name: "Settings" }));
    openSection("About");

    const about = screen.getByRole("region", { name: "About" });
    expect(within(about).getByText(`Switchify PC ${browserState.version}`)).toBeInTheDocument();
    expect(within(about).getByRole("link", { name: "GNU Affero General Public License v3" })).toHaveAttribute("href", "https://github.com/switchifyapp/switchify-pc/blob/main/LICENSE");
    expect(within(about).getByRole("link", { name: "Source code" })).toHaveAttribute("href", "https://github.com/switchifyapp/switchify-pc");
    expect(within(about).getByRole("link", { name: "Licence and credits" })).toHaveAttribute("href", "https://pc.theswitchify.app/licence/");
    expect(within(about).getByRole("link", { name: "Online guide" })).toHaveAttribute("href", "https://pc.theswitchify.app");
  });

  it("explains telemetry consent and links to the privacy policy", async () => {
    const first = render(<App />);
    fireEvent.click(await screen.findByRole("button", { name: "Settings" }));
    openSection("Privacy");
    expect(screen.getByText(/Nothing is sent unless you choose Share diagnostics/)).toBeInTheDocument();
    // One affordance per state: only the choice buttons until consent is recorded.
    expect(screen.queryByRole("checkbox", { name: "Share anonymous diagnostic data" })).not.toBeInTheDocument();
    fireEvent.click(screen.getByRole("button", { name: "Don't share" }));
    expect(await screen.findByText("Opted out. No diagnostic reports are stored or sent.")).toBeInTheDocument();
    expect(screen.getByRole("link", { name: "Privacy policy" })).toHaveAttribute("href", "https://www.theswitchify.app/privacy");
    // Once recorded, the toggle replaces the buttons.
    expect(screen.getByRole("checkbox", { name: "Share anonymous diagnostic data" })).not.toBeChecked();
    expect(screen.getByRole("checkbox", { name: "Share anonymous diagnostic data" })).toHaveAccessibleDescription("Opted out. No diagnostic reports are stored or sent.");
    expect(screen.queryByRole("button", { name: "Share diagnostics" })).not.toBeInTheDocument();
    expect(screen.queryByRole("button", { name: "Don't share" })).not.toBeInTheDocument();

    first.unmount();
    browserState.telemetry = { consent: "undecided", available: false };
    render(<App />);
    fireEvent.click(await screen.findByRole("button", { name: "Settings" }));
    openSection("Privacy");
    expect(await screen.findByText("Diagnostic reporting is unavailable in this build.")).toBeInTheDocument();
    expect(screen.queryByRole("checkbox", { name: "Share anonymous diagnostic data" })).not.toBeInTheDocument();
    expect(screen.getByRole("button", { name: "Share diagnostics" })).toBeDisabled();
    expect(screen.getByRole("button", { name: "Don't share" })).toBeEnabled();
  });

  it("serializes rapid settings changes without applying a stale response", async () => {
    const saves: Array<{ settings: AppSettings; resolve: (state: typeof browserState) => void }> = [];
    vi.spyOn(api, "saveSettings").mockImplementation((settings) => new Promise((resolve) => {
      saves.push({ settings: structuredClone(settings), resolve });
    }));
    render(<App />);
    await screen.findByRole("heading", { name: "Switchify PC" });
    await openMouse();

    setPointerSpeed(50);
    setPointerSpeed(75);

    expect(saves).toHaveLength(1);
    expect(screen.getByRole("slider", { name: "Pointer speed" })).toHaveValue("4.6");

    await act(async () => {
      saves[0].resolve(stateWithSettings(saves[0].settings));
    });
    await waitFor(() => expect(saves).toHaveLength(2));
    expect(saves[1].settings.pointerScalePercent).toBe(75);
    expect(screen.getByRole("slider", { name: "Pointer speed" })).toHaveValue("4.6");

    await act(async () => {
      saves[1].resolve(stateWithSettings(saves[1].settings));
    });
  });

  it("preserves newer runtime state when a settings save completes", async () => {
    const stateHandler = captureHandler("onState");
    let finishSave: ((state: typeof browserState) => void) | undefined;
    vi.spyOn(api, "saveSettings").mockImplementation(() => new Promise((resolve) => {
      finishSave = resolve;
    }));
    render(<App />);
    await screen.findByRole("heading", { name: "Switchify PC" });
    await openMouse();

    setPointerSpeed(50);
    const runtimeState = {
      ...structuredClone(browserState),
      bluetooth: "connected" as const,
      connectedDeviceName: "Newer connected device",
    };
    act(() => stateHandler(runtimeState));
    await act(async () => {
      finishSave?.(stateWithSettings({ ...defaultBrowserSettings, pointerScalePercent: 50 }));
    });

    fireEvent.click(screen.getByRole("button", { name: "Home" }));
    expect(screen.getByText("Newer connected device")).toBeInTheDocument();
    expect(screen.getByRole("button", { name: "Disconnect" })).toBeInTheDocument();
  });

  it("rebases local edits on newer backend settings", async () => {
    const stateHandler = captureHandler("onState");
    const saves: Array<{ settings: AppSettings; resolve: (state: typeof browserState) => void }> = [];
    vi.spyOn(api, "saveSettings").mockImplementation((settings) => new Promise((resolve) => {
      saves.push({ settings: structuredClone(settings), resolve });
    }));
    browserState.telemetry = { consent: "disabled", available: true };
    render(<App />);
    fireEvent.click(await screen.findByRole("button", { name: "Settings" }));

    openSection("Privacy");
    fireEvent.click(screen.getByRole("checkbox", { name: "Share anonymous diagnostic data" }));
    await openMouse();
    setPointerSpeed(50);
    act(() => stateHandler(stateWithSettings({ ...defaultBrowserSettings, pointerScalePercent: 150 })));

    expect(screen.getByRole("slider", { name: "Pointer speed" })).toHaveValue("5.8");
    fireEvent.click(screen.getByRole("button", { name: "Settings" }));
    openSection("Privacy");
    expect(screen.getByRole("checkbox", { name: "Share anonymous diagnostic data" })).toBeChecked();

    await act(async () => {
      saves[0].resolve(stateWithSettings(saves[0].settings));
    });
    await waitFor(() => expect(saves).toHaveLength(2));
    expect(saves[1].settings).toEqual(expect.objectContaining({
      pointerScalePercent: 150,
      shareDiagnostics: true,
    }));

    await act(async () => {
      saves[1].resolve(stateWithSettings(saves[1].settings));
    });
  });
  it("restores confirmed settings when automatic saving fails", async () => {
    vi.spyOn(api, "saveSettings").mockRejectedValueOnce(new Error("Settings storage unavailable"));
    render(<App />);
    fireEvent.click(await screen.findByRole("button", { name: "Settings" }));

    openSection("General");
    const startup = screen.getByRole("checkbox", { name: "Start with system" });
    fireEvent.click(startup);
    expect(startup).toBeChecked();

    expect(await screen.findByRole("alert")).toHaveTextContent("Settings storage unavailable");
    expect(startup).not.toBeChecked();
  });

  it.each([
    ["1.25.1", "Stable"],
    ["1.26.0-rc.1", "Pre-release"],
  ])("follows a %s build's channel until one is chosen, then saves the choice", async (version, initial) => {
    browserState.version = version;
    browserState.updater = { status: "idle", version: null, downloadedBytes: 0, totalBytes: null, error: null, retryAction: null };
    const save = vi.spyOn(api, "saveSettings").mockImplementation(async (settings) => ({ ...stateWithSettings(settings), version }));
    render(<App />);
    fireEvent.click(await screen.findByRole("button", { name: "Settings" }));
    openSection("Updates");

    const channel = screen.getByRole("group", { name: "Channel" });
    expect(within(channel).getAllByRole("button").map((button) => button.textContent)).toEqual(["Stable", "Pre-release"]);
    expect(within(channel).getByRole("button", { name: initial })).toHaveAttribute("aria-pressed", "true");

    const other = initial === "Stable" ? "Pre-release" : "Stable";
    fireEvent.click(within(channel).getByRole("button", { name: other }));
    await waitFor(() => expect(save).toHaveBeenLastCalledWith(expect.objectContaining({ updateChannel: other === "Stable" ? "stable" : "prerelease" })));
    expect(within(channel).getByRole("button", { name: other })).toHaveAttribute("aria-pressed", "true");
  });

  it("offers no update channel in a build without updates", async () => {
    render(<App />);
    fireEvent.click(await screen.findByRole("button", { name: "Settings" }));
    openSection("Updates");
    expect(screen.queryByRole("group", { name: "Channel" })).not.toBeInTheDocument();
  });

  it("matches the system text size until a fixed size is chosen", async () => {
    const save = vi.spyOn(api, "saveSettings");
    render(<App />);
    fireEvent.click(await screen.findByRole("button", { name: "Settings" }));

    openSection("General");
    const sizes = screen.getByRole("group", { name: "Size" });
    expect(within(sizes).getAllByRole("button").map((button) => button.textContent))
      .toEqual(["Match system", "100%", "125%", "150%", "175%", "200%"]);
    expect(within(sizes).getByRole("button", { name: "Match system" })).toHaveAttribute("aria-pressed", "true");

    fireEvent.click(within(sizes).getByRole("button", { name: "150%" }));
    await waitFor(() => expect(save).toHaveBeenLastCalledWith(expect.objectContaining({ textSizePercent: 150 })));
    expect(within(sizes).getByRole("button", { name: "150%" })).toHaveAttribute("aria-pressed", "true");
  });

  it("does not replay a consumed Updates focus request on normal Settings navigation", async () => {
    browserState.updater = { status: "available", version: "1.0.0-beta.2", downloadedBytes: 0, totalBytes: null, error: null, retryAction: null };
    render(<App />);
    const banner = await screen.findByRole("status", { name: "Application update" });
    fireEvent.click(within(banner).getByRole("button", { name: "View update" }));
    const updates = await screen.findByRole("region", { name: "Updates" });
    await waitFor(() => expect(updates).toHaveFocus());

    fireEvent.click(screen.getByRole("button", { name: "Home" }));
    fireEvent.click(screen.getByRole("button", { name: "Settings" }));
    expect(screen.queryByRole("region", { name: "Updates" })).not.toBeInTheDocument();
  });


  it("opens one category at a time and returns focus to its menu button", async () => {
    render(<App />);
    fireEvent.click(await screen.findByRole("button", { name: "Settings" }));

    const menu = screen.getByRole("navigation", { name: "Settings categories" });
    expect(within(menu).getAllByRole("button").map((button) => button.getAttribute("aria-label")))
      .toEqual(["General", "Input", "Privacy", "Other apps", "Updates", "Licence", "About"]);
    expect(screen.queryByRole("checkbox")).not.toBeInTheDocument();
    expect(screen.queryByRole("region", { name: "Updates" })).not.toBeInTheDocument();
    openSection("General");
    expect(screen.getByRole("heading", { name: "General" })).toHaveFocus();
    expect(screen.getByRole("checkbox", { name: "Start with system" })).toBeInTheDocument();
    expect(screen.queryByRole("checkbox", { name: "Click when I stop" })).not.toBeInTheDocument();
    fireEvent.click(screen.getByRole("button", { name: "Back to settings" }));
    expect(screen.getByRole("button", { name: "General" })).toHaveFocus();
    openSection("Input");
    expect(screen.getByRole("checkbox", { name: "Click when I stop" })).toBeInTheDocument();
    expect(screen.queryByRole("checkbox", { name: "Start with system" })).not.toBeInTheDocument();
    fireEvent.click(screen.getByRole("button", { name: "Settings" }));
    expect(screen.getByRole("navigation", { name: "Settings categories" })).toBeInTheDocument();
    expect(screen.getByRole("button", { name: "Input" })).toHaveFocus();
  });

  it.each([
    ["startup", "Start with system", "startup", "General"],
    ["font size", "Text size", "text-size", "General"],
    ["dwell", "Click when I stop", "dwell", "Input"],
    ["privacy", "Anonymous diagnostics", "privacy", "Privacy"],
    ["ai agent", "Let other apps edit my panels", "other-apps", "Other apps"],
    ["licence", "Licence", "licence", "Licence"],
  ])("opens the exact %s setting from Find and returns to its category", async (query, label, setting, category) => {
    render(<App />);
    await screen.findByRole("heading", { name: "Switchify PC" });
    fireEvent.change(screen.getByRole("searchbox", { name: "Find a setting" }), { target: { value: query } });
    const results = await screen.findByRole("list", { name: "Matching settings" });
    fireEvent.click(within(results).getByRole("button", { name: new RegExp(`^${label}, Settings,`) }));
    await waitFor(() => expect(document.querySelector(`[data-setting="${setting}"]`)).toHaveAttribute("data-found", "true"));
    const target = document.querySelector(`[data-setting="${setting}"]`);
    expect(target?.contains(document.activeElement)).toBe(true);
    expect(screen.queryByRole("navigation", { name: "Settings categories" })).not.toBeInTheDocument();
    fireEvent.click(screen.getByRole("button", { name: "Back to settings" }));
    expect(screen.getByRole("button", { name: category })).toHaveFocus();
  });

  it.each([
    ["General", "typing"], ["General", "button"],
    ["Input", "typing"], ["Input", "button"],
  ])("keeps Find focused when clearing search with %s open using %s", async (category, method) => {
    render(<StrictMode><App /></StrictMode>);
    fireEvent.click(await screen.findByRole("button", { name: "Settings" }));
    openSection(category);
    const find = screen.getByRole("searchbox", { name: "Find a setting" });
    find.focus();
    fireEvent.change(find, { target: { value: "dw" } });
    await screen.findByRole("list", { name: "Matching settings" });
    expect(screen.queryByRole("button", { name: "Back to settings" })).not.toBeInTheDocument();
    if (method === "typing") fireEvent.change(find, { target: { value: "" } });
    else fireEvent.click(screen.getByRole("button", { name: "Clear search" }));
    await screen.findByRole("heading", { name: category, level: 2 });
    expect(find).toHaveFocus();
    expect(screen.getByRole("button", { name: "Back to settings" })).toBeInTheDocument();
  });

  it("omits the cursor overlay section when the platform cannot show a cursor overlay", async () => {
    browserState.capabilities = { ...structuredClone(defaultCapabilities), cursorOverlay: false };
    render(<App />);
    fireEvent.click(await screen.findByRole("button", { name: "Mobile" }));

    const strip = screen.getByRole("navigation", { name: "On this page" });
    expect(within(strip).queryByRole("button", { name: /^Cursor overlay/ })).not.toBeInTheDocument();
    expect(screen.queryByRole("checkbox", { name: "Show cursor overlay" })).not.toBeInTheDocument();
    fireEvent.click(screen.getByRole("button", { name: "Settings" }));
    expect(screen.queryByRole("checkbox", { name: "Show cursor overlay" })).not.toBeInTheDocument();
  });

  it("focuses Updates when the banner is used from another section", async () => {
    browserState.updater = { status: "available", version: "1.0.0-beta.2", downloadedBytes: 0, totalBytes: null, error: null, retryAction: null };
    render(<App />);
    fireEvent.click(await screen.findByRole("button", { name: "Settings" }));
    openSection("Input");

    fireEvent.click(within(screen.getByRole("status", { name: "Application update" })).getByRole("button", { name: "View update" }));

    await waitFor(() => expect(screen.getByRole("region", { name: "Updates" })).toHaveFocus());
  });

  it("turns on Move in blocks and lets the block size be set either way", async () => {
    const saveSettings = vi.spyOn(api, "saveSettings");
    render(<App />);
    await screen.findByRole("heading", { name: "Switchify PC" });
    await openMouse();

    const size = screen.getByRole("group", { name: "Block size" });
    fireEvent.click(within(size).getByRole("button", { name: "Small" }));
    await waitFor(() => expect(saveSettings).toHaveBeenLastCalledWith(expect.objectContaining({ mouseMovement: "smooth", mouseBlockSize: "small" })));

    fireEvent.click(screen.getByRole("checkbox", { name: "Move in blocks" }));
    await waitFor(() => expect(saveSettings).toHaveBeenLastCalledWith(expect.objectContaining({ mouseMovement: "blocks", mouseBlockSize: "small" })));

    expect(within(size).getByRole("button", { name: "Small" })).toHaveAttribute("aria-pressed", "true");
    fireEvent.click(within(size).getByRole("button", { name: "Large" }));
    await waitFor(() => expect(saveSettings).toHaveBeenLastCalledWith(expect.objectContaining({ mouseMovement: "blocks", mouseBlockSize: "large" })));

    fireEvent.click(screen.getByRole("checkbox", { name: "Move in blocks" }));
    await waitFor(() => expect(saveSettings).toHaveBeenLastCalledWith(expect.objectContaining({ mouseMovement: "smooth" })));
    expect(screen.getByRole("group", { name: "Block size" })).toBeInTheDocument();
  });

  it("sets the block speed, which needs repeat on", async () => {
    const saveSettings = vi.spyOn(api, "saveSettings");
    render(<App />);
    await screen.findByRole("heading", { name: "Switchify PC" });
    await openMouse();

    const speed = screen.getByRole("group", { name: "Block speed" });
    expect(within(speed).getByRole("button", { name: "Scan speed" })).toHaveAttribute("aria-pressed", "true");
    expect(screen.queryByRole("status", { name: "Time between blocks" })).not.toBeInTheDocument();

    // Setting a time starts at one second, then moves a tenth at a time.
    fireEvent.click(within(speed).getByRole("button", { name: "Set a time" }));
    await waitFor(() => expect(saveSettings).toHaveBeenLastCalledWith(expect.objectContaining({ mouseBlockIntervalMs: 1000 })));
    const time = await screen.findByRole("status", { name: "Time between blocks" });
    expect(time).toHaveTextContent("1 s");
    fireEvent.click(screen.getByRole("button", { name: "Increase time between blocks by 0.1 seconds" }));
    await waitFor(() => expect(saveSettings).toHaveBeenLastCalledWith(expect.objectContaining({ mouseBlockIntervalMs: 1100 })));
    await waitFor(() => expect(screen.getByRole("status", { name: "Time between blocks" })).toHaveTextContent("1.1 s"));
    for (let i = 0; i < 2; i++) {
      fireEvent.click(screen.getByRole("button", { name: "Decrease time between blocks by 0.1 seconds" }));
      await waitFor(() => expect(saveSettings).toHaveBeenLastCalledWith(expect.objectContaining({ mouseBlockIntervalMs: 1000 - i * 100 })));
    }
    await waitFor(() => expect(screen.getByRole("status", { name: "Time between blocks" })).toHaveTextContent("0.9 s"));

    fireEvent.click(within(speed).getByRole("button", { name: "Scan speed" }));
    await waitFor(() => expect(saveSettings).toHaveBeenLastCalledWith(expect.objectContaining({ mouseBlockIntervalMs: 0 })));
    await waitFor(() => expect(screen.queryByRole("status", { name: "Time between blocks" })).not.toBeInTheDocument());

    fireEvent.click(screen.getByRole("checkbox", { name: "Repeat mouse movement and scrolling" }));
    await waitFor(() => expect(screen.getByRole("group", { name: "Block speed" })).toBeDisabled());
  });

  it("stops the block speed stepper at 0.1 seconds", async () => {
    render(<App />);
    await screen.findByRole("heading", { name: "Switchify PC" });
    await openMouse();
    fireEvent.click(within(screen.getByRole("group", { name: "Block speed" })).getByRole("button", { name: "Set a time" }));
    await screen.findByRole("status", { name: "Time between blocks" });
    for (let i = 0; i < 9; i++) {
      fireEvent.click(screen.getByRole("button", { name: "Decrease time between blocks by 0.1 seconds" }));
      await waitFor(() => expect(screen.getByRole("status", { name: "Time between blocks" })).toHaveTextContent(`${(900 - i * 100) / 1000} s`));
    }
    expect(screen.getByRole("button", { name: "Decrease time between blocks by 0.1 seconds" })).toBeDisabled();
    expect(screen.getByRole("button", { name: "Increase time between blocks by 0.1 seconds" })).toBeEnabled();
  });

  it("keeps a pending Mouse edit across pages and saves it", async () => {
    const saveSettings = vi.spyOn(api, "saveSettings").mockImplementation(async (settings) => stateWithSettings(settings));
    render(<App />);
    fireEvent.click(await screen.findByRole("button", { name: "Settings" }));

    await openMouse();
    setPointerSpeed(50);
    fireEvent.click(screen.getByRole("button", { name: "Settings" }));
    openSection("Privacy");
    await openMouse();

    expect(screen.getByRole("slider", { name: "Pointer speed" })).toHaveValue("4.1");
    await waitFor(() => expect(saveSettings).toHaveBeenCalledWith(expect.objectContaining({ pointerScalePercent: 50 })));
  });


  it("shows an accessible Slow–Fast scale and keeps fine tuning collapsed", async () => {
    render(<App />);
    await screen.findByRole("heading", { name: "Switchify PC" });
    await openMouse();
    const slider = screen.getByRole("slider", { name: "Pointer speed" });
    expect(slider).toHaveValue("5.0");
    expect(slider).toHaveAttribute("aria-valuetext", "Level 5.000 of 10");
    expect(screen.getByRole("group", { name: /Pointer speed/ })).toHaveTextContent("Level 5.0 of 10");
    expect(screen.getByText("Slow")).toBeInTheDocument();
    expect(screen.getByText("Fast")).toBeInTheDocument();
    expect(screen.queryByText(/100%/)).not.toBeInTheDocument();
    const disclosure = screen.getByRole("button", { name: "Fine tune speed" });
    expect(disclosure).toHaveAttribute("aria-expanded", "false");
    fireEvent.click(disclosure);
    expect(disclosure).toHaveAttribute("aria-expanded", "true");
    expect(screen.getByRole("button", { name: "Slower" })).toBeEnabled();
    expect(screen.getByRole("button", { name: "Faster" })).toBeEnabled();
  });

  it("preserves older saved speeds until the user changes them", async () => {
    const save = vi.spyOn(api, "saveSettings");
    browserState.settings = { ...structuredClone(defaultBrowserSettings), pointerScalePercent: 150 };
    render(<App />);
    await screen.findByRole("heading", { name: "Switchify PC" });
    await openMouse();
    expect(screen.getByRole("slider", { name: "Pointer speed" })).toHaveValue("5.8");
    expect(save).not.toHaveBeenCalled();
    fireEvent.click(screen.getByRole("button", { name: "Fine tune speed" }));
    fireEvent.click(screen.getByRole("button", { name: "Faster" }));
    await waitFor(() => expect(save).toHaveBeenCalledWith(expect.objectContaining({ pointerScalePercent: 155 })));
  });

  it("advances from the slow endpoint with the keyboard and retains a drag position on a rounding plateau", async () => {
    const save = vi.spyOn(api, "saveSettings");
    browserState.settings = { ...structuredClone(defaultBrowserSettings), pointerScalePercent: 5 };
    render(<App />);
    await screen.findByRole("heading", { name: "Switchify PC" });
    await openMouse();
    const slider = screen.getByRole("slider", { name: "Pointer speed" });
    fireEvent.change(slider, { target: { value: "1.1" } });
    expect(slider).toHaveValue("1.1");
    expect(save).not.toHaveBeenCalled();
    fireEvent.keyDown(slider, { key: "ArrowRight" });
    await waitFor(() => expect(save).toHaveBeenCalledWith(expect.objectContaining({ pointerScalePercent: 10 })));
    expect(slider).toHaveAttribute("aria-valuetext", `Level ${speedLevel(10).toFixed(3)} of 10`);
  });

  it("announces every fine tuning step even when the rounded main level stays the same", async () => {
    browserState.settings = { ...structuredClone(defaultBrowserSettings), pointerScalePercent: 1300 };
    render(<App />);
    await screen.findByRole("heading", { name: "Switchify PC" });
    await openMouse();
    fireEvent.click(screen.getByRole("button", { name: "Fine tune speed" }));
    const before = screen.getByText(`Fine-tuned level ${speedLevel(1300).toFixed(3)} of 10`).textContent;
    fireEvent.click(screen.getByRole("button", { name: "Faster" }));
    expect(screen.getByText(`Fine-tuned level ${speedLevel(1305).toFixed(3)} of 10`)).toBeInTheDocument();
    expect(screen.getByText(`Fine-tuned level ${speedLevel(1305).toFixed(3)} of 10`).textContent).not.toBe(before);
    expect(screen.getByRole("slider", { name: "Pointer speed" })).toHaveAttribute("aria-valuetext", `Level ${speedLevel(1305).toFixed(3)} of 10`);
  });

  it("maps both slider endpoints and stops fine tuning at the limits", async () => {
    render(<App />);
    await screen.findByRole("heading", { name: "Switchify PC" });
    await openMouse();
    const slider = screen.getByRole("slider", { name: "Pointer speed" });
    fireEvent.change(slider, { target: { value: "1" } });
    expect(slider).toHaveValue("1.0");
    fireEvent.click(screen.getByRole("button", { name: "Fine tune speed" }));
    expect(screen.getByRole("button", { name: "Slower" })).toBeDisabled();
    fireEvent.change(slider, { target: { value: "10" } });
    expect(slider).toHaveValue("10.0");
    expect(screen.getByRole("button", { name: "Faster" })).toBeDisabled();
  });

  it("reflects a backend speed change without overwriting it", async () => {
    const stateHandler = captureHandler("onState");
    render(<App />);
    await screen.findByRole("heading", { name: "Switchify PC" });
    await openMouse();
    act(() => stateHandler(stateWithSettings({ ...defaultBrowserSettings, pointerScalePercent: 175 })));
    expect(screen.getByRole("slider", { name: "Pointer speed" })).toHaveValue("6.1");
  });

  it("maps speed levels monotonically to valid saved values", () => {
    expect(speedPercent(1)).toBe(5);
    expect(speedPercent(5)).toBe(100);
    expect(speedPercent(10)).toBe(1350);
    expect(speedLevel(100)).toBe(5);
    let previous = 0;
    for (let tenth = 10; tenth <= 100; tenth++) {
      const percent = speedPercent(tenth / 10);
      expect(percent).toBeGreaterThanOrEqual(previous);
      expect(percent % 5).toBe(0);
      previous = percent;
    }
  });

  it("keeps the key repeat explanation behind a disclosure", async () => {
    render(<App />);
    fireEvent.click(await screen.findByRole("button", { name: "Settings" }));
    openSection("Input");
    fireEvent.click(screen.getByRole("button", { name: "More options" }));

    expect(screen.getByText("Held navigation keys repeat, like on a keyboard.")).toBeInTheDocument();
    expect(screen.queryByText(/Applies to the arrow keys/)).not.toBeInTheDocument();

    const more = screen.getByRole("button", { name: "More about key repeat" });
    expect(more).toHaveAttribute("aria-expanded", "false");
    fireEvent.click(more);

    expect(screen.getByText(/Applies to the arrow keys, Tab, Backspace, Delete, Page Up, and Page Down/)).toBeInTheDocument();
    const less = screen.getByRole("button", { name: "Show less about key repeat" });
    expect(less).toHaveAttribute("aria-expanded", "true");
    fireEvent.click(less);
    expect(screen.queryByText(/Applies to the arrow keys/)).not.toBeInTheDocument();
  });

  it("keeps the privacy consent text visible rather than behind a disclosure", async () => {
    render(<App />);
    fireEvent.click(await screen.findByRole("button", { name: "Settings" }));
    openSection("Privacy");

    // Consent legibility, not clutter: this must never move behind a disclosure.
    expect(screen.getByText(/Nothing is sent unless you choose Share diagnostics/)).toBeInTheDocument();
    expect(screen.getByRole("link", { name: "Privacy policy" })).toBeInTheDocument();
    expect(screen.queryByRole("button", { name: /More about/ })).not.toBeInTheDocument();
  });


  it("keeps the overlay explanation reachable while the overlay is off", async () => {
    browserState.settings = { ...structuredClone(defaultBrowserSettings), cursorOverlayEnabled: false };
    render(<App />);
    fireEvent.click(await screen.findByRole("button", { name: "Mobile" }));

    // The disclosure must sit outside the disabled fieldset. Asserted on the
    // disabled property rather than by clicking, because jsdom dispatches clicks
    // on disabled buttons and a browser does not.
    const more = screen.getByRole("button", { name: "More about overlay visibility" });
    expect(more).not.toBeDisabled();
    expect(screen.getByRole("group", { name: "Overlay visibility" })).toBeDisabled();

    fireEvent.click(more);
    expect(screen.getByText(/On input hides shortly/)).toBeInTheDocument();
  });

  it("gives each help disclosure a distinct accessible name", async () => {
    render(<App />);
    fireEvent.click(await screen.findByRole("button", { name: "Settings" }));
    openSection("Input");
    fireEvent.click(screen.getByRole("button", { name: "More options" }));
    const pointerNames = screen.getAllByRole("button", { name: /More about/ }).map((button) => button.textContent);
    expect(pointerNames).toEqual(["More about clicking when you stop", "More about repeating scanned keys", "More about the repeat delay", "More about key repeat"]);
    fireEvent.click(screen.getByRole("button", { name: "Mobile" }));
    const cursorNames = screen.getAllByRole("button", { name: /More about/ }).map((button) => button.textContent);
    expect(cursorNames).toEqual(["More about overlay visibility"]);
  });


  it("links each help disclosure to the detail it reveals and the group to its summary", async () => {
    render(<App />);
    fireEvent.click(await screen.findByRole("button", { name: "Settings" }));
    openSection("Input");
    fireEvent.click(screen.getByRole("button", { name: "More options" }));

    // The group is described by the always-visible summary.
    const summary = screen.getByText("Held navigation keys repeat, like on a keyboard.");
    expect(screen.getByRole("group", { name: "Key interval" })).toHaveAttribute("aria-describedby", summary.id);

    // Collapsed, the detail is unmounted, so the button must not point at it.
    const more = screen.getByRole("button", { name: "More about key repeat" });
    expect(more).toHaveAttribute("aria-expanded", "false");
    expect(more).not.toHaveAttribute("aria-controls");
    fireEvent.click(more);

    // Open, it points at the detail, which adds to the summary rather than
    // repeating it, so the summary stays put and nothing is read twice.
    const less = screen.getByRole("button", { name: "Show less about key repeat" });
    const detail = document.getElementById(less.getAttribute("aria-controls")!)!;
    expect(detail).toHaveTextContent("Applies to the arrow keys, Tab, Backspace, Delete, Page Up, and Page Down.");
    expect(detail).not.toHaveTextContent("like on a keyboard");
    expect(summary).toBeInTheDocument();
  });


  const failedUpdater = (error: string) => ({ status: "failed" as const, version: "1.0.0-beta.2", downloadedBytes: 0, totalBytes: null, error, retryAction: "download" as const });
  const updatesNotice = () => document.getElementById("settings-updates-notice")!;
  it("opens straight to Updates without a notice when the failure is what brought the user there", async () => {
    browserState.updater = failedUpdater("Download failed");
    render(<App />);
    fireEvent.click(await screen.findByRole("button", { name: "Help" }));
    fireEvent.click(screen.getByRole("button", { name: "View updates" }));

    await waitFor(() => expect(screen.getByRole("region", { name: "Updates" })).toHaveFocus());
    expect(screen.getAllByRole("alert")).toHaveLength(1);
    expect(screen.getByRole("alert")).toHaveTextContent("Download failed.");
    expect(updatesNotice()).toBeEmptyDOMElement();
  });

  it("announces a standing failure in the menu and shows its details only in Updates", async () => {
    browserState.updater = failedUpdater("Download failed");
    render(<App />);
    fireEvent.click(await screen.findByRole("button", { name: "Settings" }));
    expect(screen.queryByRole("alert")).not.toBeInTheDocument();
    expect(updatesNotice()).toHaveTextContent("Download failed. Open Updates in Settings to retry.");
    openSection("General");
    expect(screen.queryByRole("alert")).not.toBeInTheDocument();
    openSection("Updates");
    expect(screen.getAllByRole("alert")).toHaveLength(1);
    expect(screen.getByRole("alert")).toHaveTextContent("Download failed.");
    expect(updatesNotice()).toBeEmptyDOMElement();
    fireEvent.click(screen.getByRole("button", { name: "Home" }));
    expect(updatesNotice()).toBeEmptyDOMElement();
  });

  it("ends the backend failure text as a sentence everywhere it is shown", async () => {
    browserState.updater = failedUpdater("Update download could not start: check for an update first");
    render(<App />);
    fireEvent.click(await screen.findByRole("button", { name: "Settings" }));
    openSection("Updates");
    expect(screen.getByRole("alert")).toHaveTextContent("Update download could not start: check for an update first.");
    expect(updatesNotice()).toBeEmptyDOMElement();
  });

  it("reports a cancelled download politely without repeating the retry hint", async () => {
    browserState.updater = { status: "cancelled", version: "1.0.0-beta.2", downloadedBytes: 0, totalBytes: null, error: null, retryAction: "download" };
    render(<App />);
    fireEvent.click(await screen.findByRole("button", { name: "Settings" }));
    openSection("Updates");

    expect(screen.queryByRole("alert")).not.toBeInTheDocument();
    expect(within(screen.getByRole("region", { name: "Updates" })).getByRole("status")).toHaveTextContent("Download cancelled. You can retry when ready.");
    expect(updatesNotice()).toBeEmptyDOMElement();
  });

});
