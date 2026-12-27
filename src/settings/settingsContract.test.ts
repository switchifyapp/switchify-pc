// The backend writes its settings defaults and ranges to
// settingsContract.json (see src-tauri/src/settings_contract.rs). These checks
// keep the UI's own copies the same as the backend's.
import { describe, expect, it } from "vitest";
import contract from "./settingsContract.json";
import { browserState } from "../api";
import { defaultPointScanConfig } from "../scanning/useScanning";
import { defaultSwitchSettings } from "../scanning/useSwitches";
import { defaultScanPreferences, scanPreferenceDefaults } from "../scanning/preferences";
import type { ScanArea } from "../types";
import { speedPercent } from "./pointerSpeedScale";
import * as timing from "./timing";

const without = (value: object, keys: string[]) => Object.fromEntries(Object.entries(value).filter(([key]) => !keys.includes(key)));
const areas: ScanArea[] = ["point", "menu", "keyboard", "mouse"];

describe("settings contract", () => {
  it("matches the backend's app settings defaults", () => {
    expect(browserState.settings).toEqual(contract.appSettings);
  });

  it("matches the backend's scanning defaults", () => {
    expect(without(defaultPointScanConfig, ["scanPreferences"])).toEqual(contract.pointScan);
    expect(without(scanPreferenceDefaults, areas)).toEqual(contract.scanPreferences);
    for (const area of areas) expect(scanPreferenceDefaults[area]).toEqual({});
    // What is saved before anything is chosen is a part of the defaults.
    expect(scanPreferenceDefaults).toMatchObject(defaultScanPreferences);
  });

  it("matches the backend's switch defaults", () => {
    expect(defaultSwitchSettings).toEqual(contract.switches);
  });

  it("uses every range the backend accepts", () => {
    const exported: Record<string, timing.TimeRange> = {
      dwellClickDelay: timing.dwellClickDelayRange,
      keyRepeatInitialDelay: timing.keyRepeatInitialDelayRange,
      keyRepeatInterval: timing.keyRepeatIntervalRange,
      mouseRepeatInterval: timing.mouseRepeatIntervalRange,
      mouseRepeatAcceleration: timing.mouseRepeatAccelerationRange,
      mouseBlockInterval: timing.mouseBlockIntervalRange,
      switchAccept: timing.switchAcceptRange,
      switchIgnoreRepeat: timing.switchIgnoreRepeatRange,
      holdInterval: timing.holdIntervalRange,
      firstItem: timing.firstItemRange,
      hidePanelAfter: timing.hidePanelAfterRange,
      scanRate: timing.scanRateRange,
      autoSelectDelay: timing.autoSelectDelayRange,
      pointerScalePercent: timing.pointerScalePercentRange,
    };
    expect(exported).toEqual(contract.ranges);
  });

  it("puts the pointer speed levels on the backend's range", () => {
    expect(speedPercent(1)).toBe(contract.ranges.pointerScalePercent.min);
    expect(speedPercent(10)).toBe(contract.ranges.pointerScalePercent.max);
  });

  it("starts every default time inside its range", () => {
    const inside = (ms: number, range: timing.TimeRange) => ms >= range.min && ms <= range.max && ms % range.step === 0;
    const { ranges, appSettings, pointScan, switches } = contract;
    expect(inside(appSettings.dwellClickDelayMs, ranges.dwellClickDelay)).toBe(true);
    expect(inside(appSettings.keyRepeatInitialDelayMs, ranges.keyRepeatInitialDelay)).toBe(true);
    expect(inside(appSettings.keyRepeatIntervalMs, ranges.keyRepeatInterval)).toBe(true);
    expect(inside(appSettings.moveRepeatIntervalMs, ranges.mouseRepeatInterval)).toBe(true);
    expect(inside(appSettings.scrollRepeatIntervalMs, ranges.mouseRepeatInterval)).toBe(true);
    expect(inside(appSettings.mouseRepeatAccelerationDurationMs, ranges.mouseRepeatAcceleration)).toBe(true);
    expect(inside(appSettings.pointerScalePercent, ranges.pointerScalePercent)).toBe(true);
    expect(inside(pointScan.blockIntervalMs, ranges.scanRate)).toBe(true);
    expect(inside(pointScan.autoSelectDelayMs, ranges.autoSelectDelay)).toBe(true);
    expect(inside(switches.holdIntervalMs, ranges.holdInterval)).toBe(true);
    expect(inside(contract.scanPreferences.firstItemMs, ranges.firstItem)).toBe(true);
    expect(inside(contract.scanPreferences.hidePanelAfterMs, ranges.hidePanelAfter)).toBe(true);
  });
});
