import { describe, expect, it } from "vitest";
import { homeStatus, type HomeStatusInput } from "./homeStatus";
import { defaultScanPreferences } from "./scanning/preferences";
import { defaultPointScanConfig } from "./scanning/useScanning";
import type { CustomPanel, PointScanState, StartPanel } from "./types";

const refused = "Manual scanning is on for menus. PC Switches on Android needs the switches chosen there to cover Select, Next and Previous.";

const scanning: PointScanState = { config: defaultPointScanConfig, enabled: true, paused: false, phase: "idle", message: "Scanning is off.", supported: true, resumesLastMode: false };
const ready: HomeStatusInput = { accessibility: "granted", bluetooth: "advertising", switchesLoaded: true, hasSelect: true, error: null, scanning };

describe("homeStatus", () => {
  it("explains how to restore a hidden panel even when paused", () => {
    expect(homeStatus({ ...ready, scanning: { ...scanning, paused: true, phase: "panelHidden" } }))
      .toMatchObject({ title: "Panel hidden", message: "Press Select to bring the panel back." });
  });

  it.each<[string, Partial<HomeStatusInput>, string, string]>([
    ["ready", {}, "Ready", "ready"],
    ["an error", { error: "Could not save switches." }, "Switch control needs attention", "attention"],
    ["input access required", { accessibility: "required" }, "Finish setting up", "attention"],
    ["input access unavailable", { accessibility: "unavailable", hasSelect: false }, "Input access unavailable", "neutral"],
    ["scanning still loading", { scanning: null }, "Switch control", "neutral"],
    ["switches still loading", { switchesLoaded: false, hasSelect: false }, "Switch control", "neutral"],
    ["scanning unsupported", { scanning: { ...scanning, supported: false, message: "Unsupported." }, hasSelect: false }, "Switch control unavailable", "neutral"],
    ["Remote in control when otherwise ready", { scanning: { ...scanning, remote: true } }, "Remote in control", "neutral"],
    ["Remote in control without a local Select", { scanning: { ...scanning, remote: true }, bluetooth: "connected", hasSelect: false }, "Remote in control", "neutral"],
    ["a mobile connection without a local Select", { bluetooth: "connected", hasSelect: false }, "Paused for mobile", "neutral"],
    ["a mobile connection whose switches were turned down", { bluetooth: "connected", scanning: { ...scanning, phoneRefused: refused } }, "Paused for mobile", "attention"],
    ["a mobile connection with no switches turned down", { bluetooth: "connected", scanning: { ...scanning, phoneRefused: null } }, "Paused for mobile", "neutral"],
    ["released switch keys", { switchKeysReleased: true, scanning: { ...scanning, enabled: false } }, "Listening paused", "neutral"],
    ["Remote in control while the keys are released", { switchKeysReleased: true, scanning: { ...scanning, remote: true } }, "Remote in control", "neutral"],
    ["switches paused for typing", { switchesPausedForTyping: true, scanning: { ...scanning, enabled: false } }, "Paused for typing", "attention"],
    // A pause left behind stops every switch, so its way out is never hidden.
    ["a manual pause while also paused for typing", { switchKeysReleased: true, switchesPausedForTyping: true }, "Paused for typing", "attention"],
    ["an error while paused for typing", { switchesPausedForTyping: true, error: "Could not resume switches." }, "Paused for typing", "attention"],
    ["a mobile connection while paused for typing", { switchesPausedForTyping: true, bluetooth: "connected" }, "Paused for typing", "attention"],
    ["Remote in control while paused for typing", { switchesPausedForTyping: true, scanning: { ...scanning, remote: true } }, "Paused for typing", "attention"],
    ["no Select switch", { hasSelect: false }, "Finish setting up", "attention"],
    ["paused", { scanning: { ...scanning, paused: true } }, "Paused", "neutral"],
    ["scanning off", { scanning: { ...scanning, enabled: false } }, "Switch control", "neutral"],
  ])("names %s", (_, change, title, tone) => {
    expect(homeStatus({ ...ready, ...change })).toMatchObject({ title, tone });
  });

  it("says why a connected phone's switches were turned down, and only while it is connected and not scanning", () => {
    const turnedDown = { ...scanning, phoneRefused: refused };
    expect(homeStatus({ ...ready, bluetooth: "connected", scanning: turnedDown }).message).toBe(`Local scanning is paused while a mobile device is connected. ${refused}`);
    expect(homeStatus({ ...ready, bluetooth: "connected", scanning: { ...turnedDown, remote: true } })).toMatchObject({ title: "Remote in control", tone: "neutral", message: "Remote controls scanning. Use the switches in Remote; PC Escape stops the session." });
    const local = homeStatus({ ...ready, scanning: turnedDown });
    expect(local).toMatchObject({ title: "Ready", tone: "ready" });
    expect(local.message).not.toContain("Manual scanning");
  });

  it("keeps the message on the same case as the title", () => {
    expect(homeStatus({ ...ready, bluetooth: "connected", hasSelect: false }).message).toBe("Local scanning is paused while a mobile device is connected.");
    expect(homeStatus({ ...ready, switchesLoaded: false, hasSelect: false }).message).toBe("Loading switch control...");
    expect(homeStatus({ ...ready, switchesPausedForTyping: true })).toMatchObject({ action: "resumeSwitches", message: "Your switches are paused for typing in Switchify PC. Choose Resume switches to use them again." });
    expect(homeStatus({ ...ready, switchesPausedForTyping: true, error: "Could not resume switches." }).message).toBe("Could not resume switches. Your switches are paused for typing in Switchify PC. Choose Resume switches to use them again.");
    expect(homeStatus({ ...ready, switchKeysReleased: true, scanning: { ...scanning, enabled: false } }).action).toBeUndefined();
    expect(homeStatus({ ...ready, scanning: { ...scanning, supported: false, message: "Unsupported." }, hasSelect: false }).message).toBe("Unsupported.");
  });

  it("says what Select opens instead of asking for an app to be focused", () => {
    expect(homeStatus(ready).message).toBe("Press and release your Select switch to open Home, then choose what to control.");
    // Select only on a hold: a short press of that switch does something else.
    expect(homeStatus({ ...ready, selectBy: "hold" }).message).toBe("Hold your Select switch until Select is offered, then release it. Select opens Home, where you choose what to control.");
    // Shrunk for going unused, any switch brings it back, however Select is reached.
    for (const selectBy of ["press", "hold"] as const) {
      expect(homeStatus({ ...ready, selectBy, scanning: { ...scanning, paused: true, phase: "panelShrunk" } })).toEqual({ title: "Panel shrunk", tone: "neutral", message: "The open panel shrank to an icon while you were not using your switches. Press any switch to bring it back, unless it opens a panel or stops scanning." });
    }
    expect(homeStatus({ ...ready, selectBy: "hold", scanning: { ...scanning, phase: "panelHidden" } }).message).toBe("Hold your Select switch until Select is offered, then release it to bring the panel back.");
    expect(homeStatus({ ...ready, scanning: { ...scanning, phase: "panelHidden" } }).message).toBe("Press Select to bring the panel back.");
    expect(homeStatus({ ...ready, selectBy: "hold", scanning: { ...scanning, config: { ...defaultPointScanConfig, startWith: "lastMode", controlMode: "point" } } }).message).toBe("Hold your Select switch until Select is offered, then release it. Select starts Point scanning.");
    const { startWith: _, ...saved } = defaultPointScanConfig;
    expect(homeStatus({ ...ready, scanning: { ...scanning, config: saved } }).message).toContain("open Home");
    expect(homeStatus({ ...ready, scanning: { ...scanning, config: { ...defaultPointScanConfig, startWith: "lastMode", controlMode: "mouse" } } }).message).toBe("Press and release your Select switch: it opens the Mouse panel.");
    const panels = (startPanel: StartPanel) => ({ ...ready, scanning: { ...scanning, config: { ...defaultPointScanConfig, startWith: "lastMode" as const, controlMode: "mouse" as const, startPanel } } });
    expect(homeStatus(panels("keyboard")).message).toBe("Press and release your Select switch: it opens the keyboard.");
    expect(homeStatus(panels({ menu: "media" })).message).toBe("Press and release your Select switch: it opens Media.");
    const morning = (rows: CustomPanel["rows"]) => ({ ...panels({ custom: "mine" }), startSources: { panels: [{ id: "mine", version: 1, name: "Morning", description: "", rows }] } });
    expect(homeStatus(morning([[{ label: "Back", action: { type: "back" }, span: 1 }]])).message).toBe("Press and release your Select switch: it opens Morning.");
    // With no way back to Home, Select opens Home instead.
    expect(homeStatus(morning([])).message).toBe("Press and release your Select switch: it opens Home.");
    // A built-in menu rearranged without Back gives way to Home too.
    const media = (rows: CustomPanel["rows"]) => ({ ...panels({ menu: "media" }), startSources: { builtins: [{ kind: "media", default: { id: "builtin-media", version: 1, name: "Media", description: "", rows: [[{ label: "Back", action: { type: "back" as const }, span: 1 }]] }, override: { id: "builtin-media", version: 2, name: "Media", description: "", rows } }] } });
    expect(homeStatus(media([[{ label: "Close", action: { type: "close" }, span: 1 }]])).message).toBe("Press and release your Select switch: it opens Home.");
    expect(homeStatus(media([[{ label: "Back", action: { type: "back" }, span: 1 }]])).message).toBe("Press and release your Select switch: it opens Media.");
    expect(homeStatus(panels({ custom: "mine" })).message).toBe("Press and release your Select switch: it opens your panel.");
    // A deleted panel starts on Home.
    expect(homeStatus({ ...panels({ custom: "mine" }), startSources: { panels: [] } }).message).toBe("Press and release your Select switch: it opens Home.");
    expect(homeStatus({ ...ready, scanning: { ...scanning, config: { ...defaultPointScanConfig, startWith: "lastMode", controlMode: "point" } } }).message).toBe("Press and release your Select switch: it starts Point scanning.");
  });

  it("says Select carries on in the mode used last after an action, whatever Select is set to start", () => {
    // Saved: Select opens Home. The scan before ended with an action.
    const after = (controlMode: "point" | "mouse", resumesLastMode: boolean) => ({ ...ready, scanning: { ...scanning, resumesLastMode, config: { ...defaultPointScanConfig, controlMode } } });
    expect(homeStatus(after("point", true)).message).toBe("Press and release your Select switch: it starts Point scanning.");
    expect(homeStatus(after("mouse", true)).message).toBe("Press and release your Select switch: it opens the Mouse panel.");
    expect(homeStatus({ ...after("point", true), selectBy: "hold" }).message).toBe("Hold your Select switch until Select is offered, then release it. Select starts Point scanning.");
    // Told that it does not, Home goes by the setting.
    expect(homeStatus(after("point", false)).message).toBe("Press and release your Select switch to open Home, then choose what to control.");
    expect(homeStatus({ ...after("point", false), selectBy: "hold" }).message).toBe("Hold your Select switch until Select is offered, then release it. Select opens Home, where you choose what to control.");
  });

  // Every phase but the three with a status of their own, and whether the panel in it scans or waits for Select.
  // A phase added to the type has to be added here.
  const open: Record<Exclude<PointScanState["phase"], "idle" | "panelHidden" | "panelShrunk">, "scans" | "waits"> = {
    autoSelecting: "scans", row: "scans", rowEscape: "scans", cell: "scans", x: "scans", y: "scans", menu: "scans", dragDestination: "scans", dragConfirmation: "scans", executing: "scans",
    keyboard: "scans", keyboardOpening: "scans", keyboardRepeating: "scans", mouse: "scans", mouseMoving: "scans", mouseScrolling: "scans", mouseRadar: "scans",
    menuSuspended: "waits", keyboardSuspended: "waits", mouseSuspended: "waits",
  };
  const phases = Object.entries(open) as [keyof typeof open, "scans" | "waits"][];

  it.each(phases)("says what the open panel is doing, not how to start a scan, in the %s phase", (phase, doing) => {
    const waits = (how: string) => ({ title: "Waiting for Select", tone: "neutral", message: `The panel on screen is waiting. ${how}` });
    const scans = { title: "Scan under way", tone: "ready", message: "Switchify PC is scanning. Use your switches to control it." };
    const onPress = doing === "scans" ? scans : waits("Press Select to scan it.");
    expect(homeStatus({ ...ready, scanning: { ...scanning, phase } })).toEqual(onPress);
    expect(homeStatus({ ...ready, selectBy: "hold", scanning: { ...scanning, phase } }))
      .toEqual(doing === "scans" ? scans : waits("Hold your Select switch until Select is offered, then release it to scan the panel."));
    // Whatever Select would start, it is not said while a panel is open.
    expect(homeStatus({ ...ready, scanning: { ...scanning, phase, config: { ...defaultPointScanConfig, startWith: "lastMode", controlMode: "point" } } })).toEqual(onPress);
    // A pause and a scanner that is off keep their own status.
    expect(homeStatus({ ...ready, scanning: { ...scanning, phase, paused: true } }).title).toBe("Paused");
    expect(homeStatus({ ...ready, scanning: { ...scanning, phase, enabled: false } })).toEqual({ title: "Switch control", tone: "neutral", message: "Scanning is off." });
    // A panel kept on screen is named in every phase.
    expect(homeStatus({ ...ready, scanning: { ...scanning, phase, config: { ...defaultPointScanConfig, startPanel: "keyboard", scanPreferences: { ...defaultScanPreferences, keepPanelOnScreen: true } } } }).message)
      .toBe("Switchify PC keeps the keyboard on screen between scans. Use your switches to scan it.");
  });

  it("names the panel kept on screen, whatever Select would otherwise start", () => {
    const stays = (name: string) => `Switchify PC keeps ${name} on screen between scans. Use your switches to scan it.`;
    const kept = (startPanel: StartPanel, keepPanelOnScreen = true) => ({ ...ready, scanning: { ...scanning, phase: "menuSuspended" as const, config: { ...defaultPointScanConfig, startPanel, scanPreferences: { ...defaultScanPreferences, keepPanelOnScreen } } } });
    // Home and Point scanning are saved, and neither is where a scan starts.
    expect(homeStatus(kept("mouse")).message).toBe(stays("the Mouse panel"));
    expect(homeStatus(kept("keyboard")).message).toBe(stays("the keyboard"));
    expect(homeStatus(kept({ menu: "media" })).message).toBe(stays("Media"));
    // A deleted panel gives way to Home there too.
    expect(homeStatus({ ...kept({ custom: "mine" }), startSources: { panels: [] } }).message).toBe(stays("Home"));
    const notKept = kept("keyboard", false);
    expect(homeStatus({ ...notKept, scanning: { ...notKept.scanning, phase: "idle" } }).message).toContain("open Home");
    // A kept panel that could not be shown is not claimed to be there: the scanner says why.
    const failed = kept("keyboard");
    expect(homeStatus({ ...failed, scanning: { ...failed.scanning, phase: "idle", message: "The panel kept on screen could not be shown. No display." } }))
      .toEqual({ title: "Switch control", tone: "neutral", message: "The panel kept on screen could not be shown. No display." });
    // A phone in control still hears of it, and of nothing else the scanner says.
    const remote = "Remote controls scanning. Use the switches in Remote; PC Escape stops the session.";
    expect(homeStatus({ ...failed, scanning: { ...failed.scanning, remote: true, phase: "idle", message: "The panel kept on screen could not be shown. No display." } }).message)
      .toBe(`The panel kept on screen could not be shown. No display. ${remote}`);
    expect(homeStatus({ ...failed, scanning: { ...failed.scanning, remote: true, message: "Remote scanning started." } }).message).toBe(remote);
    // A panel of the user's keeps the name they gave it.
    const named = { ...kept({ custom: "mine" }), startSources: { panels: [{ id: "mine", version: 1, name: "iPad shortcuts", description: "", rows: [[{ label: "Back", action: { type: "back" as const }, span: 1 }]] }] } };
    expect(homeStatus(named).message).toBe(stays("iPad shortcuts"));
    // The kept panel can be hidden, or shrink after inactivity, like any other.
    const hidden = kept("keyboard");
    expect(homeStatus({ ...hidden, scanning: { ...hidden.scanning, phase: "panelHidden" } }).title).toBe("Panel hidden");
    expect(homeStatus({ ...hidden, scanning: { ...hidden.scanning, phase: "panelShrunk" } }).title).toBe("Panel shrunk");
  });
});
