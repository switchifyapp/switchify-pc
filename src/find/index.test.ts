import { describe, expect, it } from "vitest";
import { signedOut } from "../test-utils";
import { browserState } from "../api";
import { defaultPointScanConfig } from "../scanning/useScanning";
import { defaultScanPreferences } from "../scanning/preferences";
import { available, close, commonTasks, entry, entryLocation, index, normalise, search, sections, type FindContext } from "./index";
import type { StartPanel } from "../types";

function context(overrides: Partial<FindContext> = {}): FindContext {
  const state = structuredClone(browserState);
  return {
    state, settings: state.settings, config: structuredClone(defaultPointScanConfig), scan: null,
    bindings: [{ id: "space", name: "Space switch", key: "Space", pressAction: "select", holdActions: [] }], holdIntervalMs: 1000,
    panels: [], builtins: [], account: signedOut,
    ...overrides,
  };
}

describe("the settings index", () => {
  it.each(["row-column scanning", "linear scanning", "row and group scanning", "item scanning"])("finds %s above Movement", query => {
    expect(search(query, context())[0]).toMatchObject({ id: "item-scanning", section: "pattern" });
  });

  it("finds a card's settings by the card they are on", () => {
    const ids = (query: string) => search(query, context()).map(entry => entry.id);
    expect(ids("mobile switches")).toContain("switch-list");
    expect(ids("keyboard")).toContain("panel-position");
    expect(ids("point scanning")).toContain("auto-select");
    expect(entryLocation(entry("word-prediction"))).toBe("Suggestions");
  });
  it("names the Settings category a setting is inside as the menu names it", () => {
    expect(entryLocation(entry("devices"))).toBe("Mobile, Paired devices");
    expect(entryLocation(entry("startup"))).toBe("General");
    expect(entryLocation(entry("account"))).toBe("Account and licence, Account");
    expect(entryLocation(entry("licence"), context())).toBe("Account and licence, Licence");
    const noAccounts = context({ account: { ...signedOut, available: false } });
    expect(entryLocation(entry("licence"), noAccounts)).toBe("Licence");
  });
  it("finds the highlight settings without the per-panel settings", () => {
    const found = search("highlight", context());
    expect(found.slice(0, 2).map(entry => entry.id).sort()).toEqual(["colour", "thickness"]);
    expect(found.filter(entry => entry.section === "areas")).toEqual([]);
  });
  it("finds word prediction by what it does", () => {
    expect(search("word completion", context())[0].id).toBe("word-prediction");
    expect(search("next word", context())[0].id).toBe("word-prediction");
  });
  it("offers input access only for a Mac needing permission", () => {
    for (const platform of ["macos", "windows", "linux"] as const) {
      for (const accessibility of ["required", "granted", "unavailable"] as const) {
        const ctx = context();
        ctx.state.capabilities.platform = platform;
        ctx.state.accessibility = accessibility;
        expect(available(entry("input-access"), ctx)).toBe(platform === "macos" && accessibility === "required");
      }
    }
  });
  it("finds the update channel only in a build with updates, and names the channel in use", () => {
    const ctx = context();
    ctx.state.updater.status = "unconfigured";
    expect(available(entry("update-channel"), ctx)).toBe(false);
    ctx.state.updater.status = "idle";
    ctx.state.version = "1.25.1";
    expect(available(entry("update-channel"), ctx)).toBe(true);
    expect(search("release candidate", ctx)[0].id).toBe("update-channel");
    expect(entry("update-channel").value(ctx)).toBe("Stable");
    expect(entry("update-channel").value({ ...ctx, settings: { ...browserState.settings, updateChannel: "prerelease" } })).toBe("Pre-release");
  });
  it("gives every entry a page, a section on that page and a value", () => {
    const ctx = context();
    for (const e of index) {
      expect(sections[e.page].map((s) => s.id), `${e.id} section`).toContain(e.section);
      expect(typeof e.value(ctx), `${e.id} value`).toMatch(/string|object/);
      for (const id of e.related ?? []) expect(index.some((other) => other.id === id), `${e.id} relates to ${id}`).toBe(true);
    }
    expect(new Set(index.map((e) => e.id)).size).toBe(index.length);
    for (const task of commonTasks) expect(entry(task.setting)).toBeDefined();
  });

  it("ranks a label match above a word match above a value match", () => {
    const ctx = context();
    const ids = search("speed", ctx).map((e) => e.id);
    expect(ids[0]).toBe("scan-rate");
    expect(ids).toContain("pointer-speed");
    expect(ids.indexOf("pointer-speed")).toBeLessThan(ids.indexOf("point-method"));
    expect(search("phone", ctx).map((e) => e.id)).toContain("connection");
    expect(search("red", ctx).map((e) => e.id)).toContain("colour");
    expect(search("", ctx)).toEqual([]);
    expect(search("   ", ctx)).toEqual([]);
  });

  it("needs every word to match something", () => {
    const ctx = context();
    expect(search("panel size", ctx)[0].id).toBe("panel-size");
    expect(search("panel zzzq", ctx)).toEqual([]);
    expect(search("ZZZQ", ctx)).toEqual([]);
  });

  it("leaves out settings this computer does not have", () => {
    const without = context({ state: { ...structuredClone(browserState), capabilities: { ...browserState.capabilities, cursorOverlay: false } } });
    expect(available(entry("overlay"), without)).toBe(false);
    expect(search("cursor overlay", without).map((e) => e.id)).not.toContain("overlay");
    expect(search("cursor overlay", context()).map((e) => e.id)).toContain("overlay");
    const noAccounts = context({ account: { ...signedOut, available: false } });
    expect(search("sign in", noAccounts).map((e) => e.id)).not.toContain("account");
    expect(search("sign in", context({ account: null })).map((e) => e.id)).toContain("account");
  });

  it("describes the current value in words", () => {
    const ctx = context();
    expect(entry("scan-rate").value(ctx)).toBe("Every 1 s");
    // Radar follows a speed only while the mouse panel scans by itself.
    const radar = (config: Partial<FindContext["config"]>) => entry("radar").value(context({ config: { ...defaultPointScanConfig, ...config } }));
    const manualMouse = { ...defaultScanPreferences, mouse: { automatic: false } };
    expect(radar({})).toBe("Follows line speed");
    expect(radar({ radarSpeed: 3 })).toBe("4 of 5");
    expect(radar({ scanPreferences: manualMouse })).toBe("Manual, Next and Previous move the beam");
    expect(radar({ radarSpeed: 3, scanPreferences: manualMouse })).toBe("Manual, Next and Previous move the beam");
    expect(radar({ automatic: false, scanPreferences: { ...defaultScanPreferences, mouse: { automatic: true } } })).toBe("Follows line speed");
    expect(radar({ radarStart: "off", scanPreferences: manualMouse })).toBe("Off");
    expect(entry("switch-list").value(ctx)).toBe("Space switch: Select");
    expect(entry("switch-list").value(context({ bindings: [] }))).toBe("None yet");
    expect(entry("switch-list").value(context({ bindings: null }))).toBeNull();
    expect(entry("movement").value(ctx)).toBe("Automatic");
    expect(entry("select-starts").value(ctx)).toBe("Home menu");
    expect(entry("advanced").value(ctx)).toBe("All follow shared scan settings");
    expect(entry("advanced").value(context({ config: { ...defaultPointScanConfig, scanPreferences: { ...defaultScanPreferences, keyboard: { intervalMs: 2000 } } } }))).toBe("Keyboard: 1 scan setting changed");
    // The mouse panel scans manually with a manual keyboard until it has its own choice.
    expect(entry("advanced").value(context({ config: { ...defaultPointScanConfig, scanPreferences: { ...defaultScanPreferences, keyboard: { automatic: false }, mouse: { intervalMs: 2000 } } } }))).toBe("Mouse panel: 1 scan setting changed. Scans automatically or manually as the keyboard does. Keyboard: 1 scan setting changed");
    expect(entry("advanced").value(context({ config: { ...defaultPointScanConfig, scanPreferences: { ...defaultScanPreferences, keyboard: { automatic: false } } } }))).toBe("Mouse panel: Scans automatically or manually as the keyboard does. Keyboard: 1 scan setting changed");
    const lastMode = (controlMode: "point" | "mouse") => context({ config: { ...defaultPointScanConfig, startWith: "lastMode", controlMode } });
    expect(entry("select-starts").value(lastMode("mouse"))).toBe("Last mode used, Panel scanning");
    expect(entry("select-starts").value(lastMode("point"))).toBe("Last mode used, Point scanning");
    expect(search("panels mode", ctx)[0].id).toBe("select-starts");
    // The mode's name finds both settings that start it.
    expect(search("panel scanning", ctx).slice(0, 2).map((e) => e.id).sort()).toEqual(["select-starts", "start-panel"]);
    expect(entry("start-panel").value(ctx)).toBe("Mouse panel");
    const startingOn = (startPanel: StartPanel) => context({ config: { ...defaultPointScanConfig, startPanel }, panels: [{ id: "mine", version: 1, name: "Morning", description: "", rows: [[{ label: "Back", action: { type: "back" }, span: 1 }]] }] });
    expect(entry("start-panel").value(startingOn("keyboard"))).toBe("Keyboard");
    expect(entry("start-panel").value(startingOn({ menu: "windows" }))).toBe("Apps and windows");
    expect(entry("start-panel").value(startingOn({ custom: "mine" }))).toBe("Morning");
    // Find shows the saved choice, and a deleted panel as the picker does.
    expect(entry("start-panel").value(startingOn({ custom: "gone" }))).toBe("Custom panel unavailable");
    expect(search("start panel", ctx)[0].id).toBe("start-panel");
    // Keeping a panel on screen is off until asked for, and then Select starts is not what starts a scan.
    const kept = context({ config: { ...defaultPointScanConfig, startWith: "lastMode", scanPreferences: { ...defaultScanPreferences, keepPanelOnScreen: true } } });
    expect(entry("keep-panel").value(ctx)).toBe("Off");
    expect(entry("keep-panel").value(kept)).toBe("On");
    expect(entry("select-starts").value(kept)).toBe("Not used while Keep a panel on screen is on");
    const hiding = (hidePanels: boolean) => context({ config: { ...defaultPointScanConfig, scanPreferences: { ...defaultScanPreferences, hidePanels, hidePanelAfterMs: 45000 } } });
    expect(entry("hide-panels").value(ctx)).toBe("Off");
    expect(entry("hide-panels").value(hiding(true))).toBe("On, after 45 s");
    // A time kept while the setting is off is not in use.
    expect(entry("hide-panels").value(hiding(false))).toBe("Off");
    for (const words of ["always show", "computer control", "stay on screen"]) expect(search(words, ctx)[0].id).toBe("keep-panel");
    expect(entry("account").value(ctx)).toBe("Not signed in");
    expect(entry("devices").value(ctx)).toBe("0 paired");
  });
});

describe("forgiving matching", () => {
  it("accepts synonyms, plurals and a one-letter typo", () => {
    const ctx = context();
    expect(search("color", ctx)[0].id).toBe("colour");
    expect(search("colr", ctx).map((e) => e.id)).toContain("colour");
    expect(search("phones", ctx).map((e) => e.id)).toContain("connection");
    expect(search("tablet", ctx).map((e) => e.id)).toContain("connection");
    expect(search("quicker", ctx)[0].id).toBe("scan-rate");
    expect(search("license", ctx)[0].id).toBe("licence");
    expect(search("swtich", ctx).map((e) => e.id)).toContain("switch-list");
    expect(search("bluetooth", ctx).map((e) => e.id)).toContain("bluetooth");
  });

  it("keeps short words exact so one letter cannot match everything", () => {
    const ctx = context();
    expect(search("qzx", ctx)).toEqual([]);
    expect(search("/", ctx)).toEqual([]);
    expect(search("- ✨ ?", ctx)).toEqual([]);
    expect(search("/ speed", ctx)[0].id).toBe("scan-rate");
    expect(normalise("Colours")).toBe("colour");
    expect(normalise("switches")).toBe("switch");
    expect(normalise("sizes")).toBe("size");
    expect(normalise("phrases")).toBe("phrase");
    expect(normalise("boxes")).toBe("box");
    expect(normalise("naïve")).toBe("naive");
    expect(close("keyy", "key")).toBe(false);
    expect(search("keys", ctx)[0].id).toBe("key-repeat");
    expect(close("speed", "speeed")).toBe(true);
    expect(close("speed", "sepe")).toBe(false);
    expect(close("red", "rad")).toBe(false);
  });
});
