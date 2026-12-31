import type { PanelTheme, PointScanConfig, ScanArea, ScanOptions, ScanPreferences } from '../types';
/** Whether panels will be light, as the panels themselves decide. */
export function lightPanels(theme: PanelTheme | undefined) {
  if (theme === 'light' || theme === 'dark') return theme === 'light';
  return typeof window.matchMedia === 'function' && window.matchMedia('(prefers-color-scheme: light)').matches;
}
/** The scanning pattern, made of `pattern` and `rowGroups`. */
export type ItemScanning = 'grouped' | 'rowGroups' | 'linear';
export const scanProgressLabel = 'Show time remaining';
export const patternLabel = 'Scanning pattern';
export const groupTimeLabel = 'Time inside a row or group';
export const hidePanelsLabel = 'Shrink panels after inactivity';
export const hidePanelAfterLabel = 'Time before panels shrink';
export const touchPanelsLabel = 'Choose tiles by touch';
export const autoScanRateLabel = 'Auto scan rate';
export const keepPanelLabel = 'Keep a panel on screen';
export const itemScanningLabels: Record<ItemScanning, string> = {
  grouped: 'Row scanning', rowGroups: 'Row and group scanning', linear: 'Linear scanning',
};
export function itemScanning(options: Pick<ScanOptions, 'pattern' | 'rowGroups'>): ItemScanning {
  return options.pattern === 'grouped' && options.rowGroups ? 'rowGroups' : options.pattern;
}
/** Scan preferences with every shared choice present. */
export type ResolvedScanPreferences = Required<Omit<ScanPreferences, ScanArea>> & Record<ScanArea, Partial<ScanOptions>>;
/** What each missing shared choice means. The backend's defaults; a test checks them against `settingsContract.json`. */
export const scanPreferenceDefaults: ResolvedScanPreferences = {
  panelSize: 'medium', panelTheme: 'system', panelColors: true, panelOpacity: 100, direction: 'forward', passLimit: 3, pattern: 'grouped', rowGroups: false, thickness: 'standard',
  nextScan: 'standard', startFrom: 'standard', firstItemMs: 0, groupRatePercent: 100, scanProgress: false, scanSound: false, hidePanels: false, hidePanelAfterMs: 30_000, touchPanels: false, keepPanelOnScreen: false,
  point: {}, menu: {}, keyboard: {}, mouse: {},
};
/** Saved when nothing has been saved yet. */
export const defaultScanPreferences: ScanPreferences = {
  panelSize: scanPreferenceDefaults.panelSize, panelTheme: scanPreferenceDefaults.panelTheme, panelColors: scanPreferenceDefaults.panelColors, panelOpacity: scanPreferenceDefaults.panelOpacity,
  direction: scanPreferenceDefaults.direction, passLimit: scanPreferenceDefaults.passLimit, pattern: scanPreferenceDefaults.pattern, thickness: scanPreferenceDefaults.thickness,
  point: {}, menu: {}, keyboard: {}, mouse: {},
};
/** The saved scan preferences, with what a missing choice means filled in. Read choices from here; save changes to `config.scanPreferences`. */
export function resolveScanPreferences(config: Pick<PointScanConfig, 'scanPreferences'>): ResolvedScanPreferences {
  const saved = Object.entries(config.scanPreferences ?? {}).filter(([, value]) => value != null);
  return { ...scanPreferenceDefaults, ...Object.fromEntries(saved) };
}
/** Wait after typing, saved before the choice existed for every scanner, is still in effect. */
export function savedKeyboardWait(config: PointScanConfig) {
  const settings = resolveScanPreferences(config);
  return config.keyboardWaitAfterTyping && settings.keyboard.nextScan == null && settings.nextScan === 'standard';
}
/** What a scanner does after a selection when nothing has been chosen for it. */
export function usualAfterSelection(config: PointScanConfig, area: ScanArea): Pick<ScanOptions, 'nextScan' | 'startFrom'> {
  return {
    nextScan: area === 'point' || (area === 'keyboard' && savedKeyboardWait(config)) ? 'wait' : 'automatic',
    startFrom: area === 'menu' ? 'selection' : 'beginning',
  };
}
export function sharedOptions(config: PointScanConfig): ScanOptions {
  const settings = resolveScanPreferences(config);
  return { automatic: config.automatic, intervalMs: config.blockIntervalMs, color: config.scannerColor,
    direction: settings.direction, passLimit: settings.passLimit, pattern: settings.pattern, rowGroups: settings.rowGroups, thickness: settings.thickness,
    nextScan: settings.nextScan, startFrom: settings.startFrom };
}
export function areaOptions(config: PointScanConfig, area: ScanArea): ScanOptions {
  const shared = sharedOptions(config);
  const overrides = resolveScanPreferences(config)[area];
  return { ...shared, ...(area === 'mouse' && overrides.automatic == null ? { automatic: areaOptions(config, 'keyboard').automatic } : {}),
    ...Object.fromEntries(Object.entries(overrides).filter(([, value]) => value != null)),
    // An area's own pattern without row groups, as saved before they existed, has none.
    rowGroups: area !== 'point' && (overrides.rowGroups ?? (overrides.pattern == null && shared.rowGroups)),
    ...(area === 'point' ? { pattern: 'grouped' as const } : {}) };
}

/**
 * Whether the mouse panel's Automatic scanning, with no choice of its own,
 * comes from the keyboard's own choice, not the shared setting. It does
 * whenever the keyboard has one, even one that matches the shared setting:
 * changing the shared one then leaves the mouse panel as the keyboard has it.
 */
export function keyboardLeadsMouseScanning(config: PointScanConfig) {
  return resolveScanPreferences(config).keyboard.automatic != null;
}
/** The mark on the mouse panel's Automatic scanning, and the button that goes back to it, while `keyboardLeadsMouseScanning`. */
export const followsKeyboardLabel = 'Follows the keyboard';
export const followKeyboardLabel = 'Follow the keyboard';
/** The card label of a scanner that changes nothing for itself. */
export const followsSharedScanSettings = 'Follows shared scan settings';
/**
 * How a scanner's scan settings differ from the shared ones, in words, or
 * null when it follows them all. Row groups belong to its item scanning
 * choice, not a setting of their own. The mouse panel takes automatic or
 * manual scanning from the keyboard until it has its own.
 */
export function scanSettingsChange(config: PointScanConfig, area: ScanArea): string | null {
  const overrides = resolveScanPreferences(config)[area];
  const count = Object.entries(overrides).filter(([name, value]) => value != null && name !== 'rowGroups').length;
  const changed = count ? `${count} scan ${count === 1 ? 'setting' : 'settings'} changed` : null;
  const likeKeyboard = area === 'mouse' && overrides.automatic == null && keyboardLeadsMouseScanning(config);
  if (!likeKeyboard) return changed;
  const keyboard = 'Scans automatically or manually as the keyboard does';
  return changed ? `${changed}. ${keyboard}` : keyboard;
}
