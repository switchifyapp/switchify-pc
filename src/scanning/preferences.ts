import type { PointScanConfig, ScannerColor } from './useScanning';
export type PanelSize = 'small' | 'medium' | 'large';
/** Light or dark panels. `system` follows the computer's setting. */
export type PanelTheme = 'system' | 'light' | 'dark';
/** Whether panels will be light, as the panels themselves decide. */
export function lightPanels(theme: PanelTheme | undefined) {
  if (theme === 'light' || theme === 'dark') return theme === 'light';
  return typeof window.matchMedia === 'function' && window.matchMedia('(prefers-color-scheme: light)').matches;
}
export type ScanArea = 'point' | 'menu' | 'keyboard' | 'mouse';
export type ScanOptions = {
  automatic: boolean;
  intervalMs: number;
  direction: 'forward' | 'reverse';
  passLimit: number;
  pattern: 'grouped' | 'linear';
  /** Splits long rows into groups. Saved beside `pattern` so older versions still read it; only used with `grouped`. */
  rowGroups: boolean;
  color: ScannerColor;
  thickness: 'thin' | 'standard' | 'thick';
  /** `standard` is what each scanner has always done. */
  nextScan: 'standard' | 'automatic' | 'wait';
  startFrom: 'standard' | 'beginning' | 'selection';
};
export type ScanPreferences = Pick<ScanOptions, 'direction' | 'passLimit' | 'pattern' | 'thickness'>
  & { panelSize?: PanelSize; panelTheme?: PanelTheme;
    /** Built-in panels wear their own colour on their band and on Home's tiles as shipped. Missing means on. */
    panelColors?: boolean;
    /** Extra time on the first item after scanning starts or enters a group. Shared by every scanner; missing means off. */
    firstItemMs?: number;
    /** Each step inside a group, as a percentage of the scan rate. Missing means 100, the same rate. */
    groupRatePercent?: number;
    /** A short tick each time the highlight moves. Shared by every scanner; missing means off. */
    scanSound?: boolean } &Partial<Pick<ScanOptions, 'nextScan' | 'startFrom' | 'rowGroups'>> & Record<ScanArea, Partial<ScanOptions>>;
/** The Item scanning choice, made of `pattern` and `rowGroups`. */
export type ItemScanning = 'grouped' | 'rowGroups' | 'linear';
export const itemScanningLabels: Record<ItemScanning, string> = {
  grouped: 'Groups, then items', rowGroups: 'Rows, groups, then items', linear: 'One item at a time',
};
export function itemScanning(options: Pick<ScanOptions, 'pattern' | 'rowGroups'>): ItemScanning {
  return options.pattern === 'grouped' && options.rowGroups ? 'rowGroups' : options.pattern;
}
/** Scan preferences with every shared choice present. */
export type ResolvedScanPreferences = Required<Omit<ScanPreferences, ScanArea>> & Record<ScanArea, Partial<ScanOptions>>;
/** What each missing shared choice means. The backend's defaults; a test checks them against `settingsContract.json`. */
export const scanPreferenceDefaults: ResolvedScanPreferences = {
  panelSize: 'medium', panelTheme: 'system', panelColors: true, direction: 'forward', passLimit: 3, pattern: 'grouped', rowGroups: false, thickness: 'standard',
  nextScan: 'standard', startFrom: 'standard', firstItemMs: 0, groupRatePercent: 100, scanSound: false,
  point: {}, menu: {}, keyboard: {}, mouse: {},
};
/** Saved when nothing has been saved yet. */
export const defaultScanPreferences: ScanPreferences = {
  panelSize: scanPreferenceDefaults.panelSize, panelTheme: scanPreferenceDefaults.panelTheme, panelColors: scanPreferenceDefaults.panelColors,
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
