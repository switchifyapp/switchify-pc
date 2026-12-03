import { Button, Input, Select, MoreOptions } from "../ui/controls";
import { useEffect, useId, useLayoutEffect, useRef, useState, type ReactNode } from 'react';
import { ChevronRight } from 'lucide-react';
import { afterActionDescription, afterSelectionLabels, lastModeName, modeAreasLabel, modeCardNames, mouseRepeatStopInstruction, panelsDescription, pointDescription, scannerColors, modeNames, selectOpensHome, startPanelLabel, type ScanningController } from '../scanning/useScanning';
import { isPickerMenu, MenuOptions, MyPanelOptions } from './panelOptions';
import { areaOptions, sharedOptions, defaultScanPreferences, resolveScanPreferences, usualAfterSelection, savedKeyboardWait, itemScanning, itemScanningLabels, lightPanels, type ItemScanning } from '../scanning/preferences';
import type { CustomPanel, PanelSize, PanelTheme, PointScanConfig, ScanArea, ScannerColor, ScanOptions, StartMenu, StartPanel } from '../types';
import { SettingGroup, Toggle, OptionGroup, TimeStepper, ColourSwatches, lineSpeedOptions, sizeOptions } from './controls';
import { autoSelectDelayRange, firstItemRange, formatSeconds, scanRateRange } from './timing';
import type { SettingId } from '../find/index';

// `requestedArea` opens a scanning area (or returns to the shared settings) on
// behalf of a jump from Find; `pointer` is the Mouse pointer section shown
// after the shared settings.
export function ScannerPreferences({ controller, panels = null, requestedArea, onAreaOpened, pointer }: { controller: ScanningController; panels?: CustomPanel[] | null; requestedArea?: ScanArea | 'shared' | null; onAreaOpened?: () => void; pointer?: ReactNode }) {
  const { config, state, update, chooseKeyboardLayout, pending } = controller;
  const [area, setArea] = useState<'shared' | ScanArea>('shared');
  const heading = useRef<HTMLHeadingElement>(null);
  const container = useRef<HTMLDivElement>(null);
  const returnArea = useRef<ScanArea | null>(null);
  const overviewScroll = useRef(0);
  const changedView = useRef(false);
  const scrollContainer = () => {
    const main = container.current?.closest('main');
    return main && main.scrollHeight > main.clientHeight ? main : document.scrollingElement ?? document.documentElement;
  };
  useLayoutEffect(() => {
    if (!changedView.current) return;
    const scroller = scrollContainer();
    if (area === 'shared') {
      container.current?.querySelector<HTMLButtonElement>(`[data-area="${returnArea.current}"]`)?.focus({ preventScroll: true });
      if (scroller) scroller.scrollTop = overviewScroll.current;
    } else {
      heading.current?.focus({ preventScroll: true });
      heading.current?.closest('header')?.scrollIntoView?.({ block: 'start', behavior: 'instant' });
    }
  }, [area]);
  const openArea = (next: ScanArea) => {
    overviewScroll.current = scrollContainer().scrollTop;
    returnArea.current = next;
    changedView.current = true;
    setArea(next);
  };
  useEffect(() => {
    if (!requestedArea) return;
    if (requestedArea !== area) {
      if (requestedArea === 'shared') { changedView.current = true; setArea('shared'); }
      else openArea(requestedArea);
    }
    onAreaOpened?.();
  }, [requestedArea]);
  // Where each shared setting lives, so a jump from Find can land on it.
  const settingIds: Partial<Record<keyof ScanOptions, SettingId>> = area === 'shared' ? { automatic: 'movement', intervalMs: 'scan-rate', nextScan: 'after-selection', direction: 'direction', passLimit: 'pass-limit', pattern: 'item-scanning', color: 'colour', thickness: 'thickness' } : {};
  const names = { ...modeCardNames, menu: 'Menus', keyboard: 'Keyboard' };
  const descriptions = {
    point: 'Choose a place on the screen with a moving line or grid, then choose what to do there.',
    mouse: 'Move the pointer with direction controls and a visible ring. Click, drag, scroll, open Actions for other commands, or open the keyboard from the mouse panel.',
    menu: 'Choose what to control in Home, and actions after selecting a point. Menus sit where the keyboard and mouse panels do.',
    keyboard: 'Choose keys and word suggestions when the scanning keyboard is open.',
  };
  const disabled = !state?.supported;
  const opensHome = selectOpensHome(config);
  const settings = config.scanPreferences ?? defaultScanPreferences;
  const resolved = resolveScanPreferences(config);
  const shared = sharedOptions(config);
  const effective = area === 'shared' ? shared : areaOptions(config, area);
  // A scanner shows what it will do, so its usual behaviour stands in for "standard".
  const usual = area === 'shared' ? null : usualAfterSelection(config, area);
  const nextScan = effective.nextScan === 'standard' && usual ? usual.nextScan : effective.nextScan;
  const startFrom = effective.startFrom === 'standard' && usual ? usual.startFrom : effective.startFrom;
  const usualOption = area === 'shared' ? [{ value: 'standard' as const, label: 'Usual for each scanner' }] : [];
  const change = <K extends keyof ScanOptions>(key: K, value: ScanOptions[K] | undefined) => {
    if (area !== 'shared') {
      // Row groups belong to the area's item scanning choice.
      const overrides = { ...(settings[area] ?? {}), [key]: value, ...(key === 'pattern' && value == null ? { rowGroups: undefined } : {}) };
      update('scanPreferences', { ...settings, [area]: overrides });
    } else if (key === 'automatic') update('automatic', value as boolean);
    else if (key === 'intervalMs') update('blockIntervalMs', value as number);
    else if (key === 'color') update('scannerColor', value as ScannerColor);
    else update('scanPreferences', { ...settings, [key]: value });
  };
  const chooseItemScanning = (choice: ItemScanning) => {
    const chosen = { pattern: choice === 'linear' ? 'linear' as const : 'grouped' as const, rowGroups: choice === 'rowGroups' };
    update('scanPreferences', area === 'shared' ? { ...settings, ...chosen } : { ...settings, [area]: { ...(settings[area] ?? {}), ...chosen } });
  };
  const field = (key: keyof ScanOptions, label: string, children: (locked: boolean) => ReactNode) => {
    const custom = area !== 'shared' && settings[area]?.[key] != null;
    return <div className="scanner-preference" key={key} tabIndex={-1} role="group" aria-label={`${label} setting`} data-setting={settingIds[key]}>
      {area !== 'shared' && <div className="scanner-inheritance"><span className={custom ? 'custom' : ''}>{custom ? 'Custom' : 'Default'}</span>
        {custom && <Button type="button" className="text-button" disabled={disabled} aria-label={`Use default for ${label.toLowerCase()}`} onClick={event => { const field = event.currentTarget.closest<HTMLElement>('.scanner-preference'); change(key, undefined); requestAnimationFrame(() => (field?.querySelector<HTMLElement>('input:not(:disabled), select:not(:disabled), button:not(:disabled)') ?? field)?.focus()); }}>Use default</Button>}
      </div>}
      {children(disabled)}
    </div>;
  };
  return <div ref={container} className="scanner-preferences">
    {area === 'shared' ? <header className="scanner-panel-heading"><h2>Two ways to control your PC</h2><p>{opensHome
      ? <>Select opens <strong>Home</strong>. After an action, it carries on in the last mode you used: <strong>{lastModeName(config)}</strong>.</>
      : <>Select starts the last mode you used: <strong>{lastModeName(config)}</strong>.</>} {pointDescription} {panelsDescription} Give a switch Point or Mouse, under Open a panel, to change modes. You can also switch from a scanned panel.</p></header> : <header className="scanner-panel-heading">
      <Button type="button" className="text-button" onClick={() => setArea('shared')}><span aria-hidden="true">←</span> Back to scanning settings</Button>
      <h2 ref={heading} tabIndex={-1}>{names[area]}</h2><p>{descriptions[area]} Change any value to customise it; other settings follow the shared defaults.</p>
    </header>}
    {area === 'shared' && <section className="scanner-areas" aria-label={modeAreasLabel} data-section="areas"><div className="scanner-area-cards">{(['point', 'mouse'] as const).map(key => <Button type="button" className="scanner-area-card" data-area={key} key={key} aria-label={`Customise ${names[key].toLowerCase()}`} onClick={() => openArea(key)}><strong>{names[key]}<ChevronRight size={22} aria-hidden="true" /></strong><span>{descriptions[key]}</span><span className="scanner-area-status" data-current={key === config.controlMode}>{key !== config.controlMode ? 'Open with a switch or scanned control' : opensHome ? 'Used last' : 'Select starts here'}</span></Button>)}</div></section>}
    {area === 'shared' && <SettingGroup section="starting" setting="select-starts" title="Starting" description="">
      <OptionGroup<NonNullable<PointScanConfig['startWith']>>
        legend="Select starts"
        disabled={disabled}
        value={config.startWith ?? 'home'}
        onChange={value => update('startWith', value)}
        options={[{ value: 'home', label: 'Home menu' }, { value: 'lastMode', label: 'Last mode used' }]}
        note={{ summary: opensHome
          ? `Home offers Point, Mouse and Keyboard, plus Apps and windows to bring another app forward, without focusing it first. ${afterActionDescription} After Close menu or Stop scanning, the next Select opens Home.`
          : 'Select starts the last mode you used straight away. Open Home from the Point action menu or the Mouse panel.' }}
      />
      <StartPanelPicker value={config.startPanel ?? 'mouse'} panels={panels} disabled={disabled} onChange={value => update('startPanel', value)} />
    </SettingGroup>}
    {area === 'mouse' && <p className="setting-note">The ring stays visible while Mouse is open. Select a direction to move or a scroll tile to scroll; with Repeat mouse movement and scrolling on, {mouseRepeatStopInstruction(config).toLowerCase()} either action. Home opens editing, window, browser, media, display and scanning commands; choose Mouse there to come back. More clicks, on the Speed and more page, use the current pointer and then return to Mouse. End a drag before opening Home or More clicks. Pointer speed and repeat controls are under Mouse pointer, after the shared scanning settings. Close stops scanning.</p>}
    {area === 'mouse' && <SettingGroup setting="radar" title="Radar" description="Radar picks an area, then a direction, then a distance to move the pointer.">
      <OptionGroup<number>
        legend="Radar speed"
        columns="five"
        disabled={disabled}
        value={config.radarSpeed ?? config.speed}
        onChange={value => update('radarSpeed', value)}
        options={lineSpeedOptions}
        note={{ summary: 'How fast the beam turns and grows. Areas move at the auto scan rate.' + (config.radarSpeed == null ? ' Follows Line speed in Point scanning until you choose a speed here.' : '') }}
      />
      {config.radarSpeed != null && <Button type="button" className="text-button" disabled={disabled} onClick={event => {
        const group = event.currentTarget.closest<HTMLElement>('.setting-group');
        update('radarSpeed', null);
        // The button goes once the radar follows line speed, so keep focus on the speeds.
        requestAnimationFrame(() => group?.querySelector<HTMLElement>('[aria-pressed="true"]')?.focus());
      }}>Follow line speed</Button>}
    </SettingGroup>}
    {area === 'point' && <>
      <SettingGroup
        setting="point-method"
        title="Point scan"
        description=""
      >
        <OptionGroup<PointScanConfig["mode"]>
          legend="Method"
          disabled={disabled}
          value={config.mode}
          onChange={(value) => update("mode", value)}
          options={[
            { value: "line", label: "Line only" },
            { value: "grid", label: "Grid then line" },
          ]}
        />

        <OptionGroup<number>
          legend="Line speed"
          columns="five"
          disabled={disabled}
          value={config.speed}
          onChange={(value) => update("speed", value)}
          options={lineSpeedOptions}
          note={config.radarSpeed == null ? { summary: "Radar on the Mouse panel follows this speed until it has its own." } : undefined}
        />

        {config.mode === "grid" && (
          <>
            <label className="exact-speed">
              <span>Grid size</span>
              <Select
                disabled={disabled}
                value={config.gridSize}
                onChange={(event) =>
                  update("gridSize", Number(event.target.value))
                }
              >
                {Array.from({ length: 9 }, (_, i) => i + 2).map((n) => (
                  <option key={n} value={n}>
                    {n} × {n}
                  </option>
                ))}
              </Select>
            </label>
          </>
        )}

        
      </SettingGroup>
      <MoreOptions label="Click options"><SettingGroup setting="auto-select" title="Auto selection" description="Automatically left-click the chosen point after a delay. Press a switch again during the delay to open the action menu. A switch set to Auto select on / off turns this on or off.">
        <Toggle label="Auto select" checked={config.autoSelectEnabled} disabled={disabled} onChange={(value) => update("autoSelectEnabled", value)} />
        {config.autoSelectEnabled && <label className="exact-speed">
          <span>Auto select delay (seconds)</span>
          <Input type="number" min={autoSelectDelayRange.min / 1000} max={autoSelectDelayRange.max / 1000} step={autoSelectDelayRange.step / 1000} disabled={disabled} value={config.autoSelectDelayMs / 1000}
            onChange={(event) => { if (event.currentTarget.validity.valid && event.currentTarget.value !== "") update("autoSelectDelayMs", Math.round(event.currentTarget.valueAsNumber * 1000)); }} />
        </label>}
      </SettingGroup></MoreOptions>

    </>}
    {area === 'keyboard' && <>
      <SettingGroup setting="keyboard-layout" title="Keyboard layout" description="Choose the Letters page layout. Navigation, Numbers and Symbols stay the same in every layout.">
        <OptionGroup<PointScanConfig['keyboardLayout']>
          legend="Keyboard layout"
          disabled={disabled || !!pending}
          value={config.keyboardLayout}
          onChange={chooseKeyboardLayout}
          options={[
            { value: 'qwerty', label: 'QWERTY' },
            { value: 'simpleQwerty', label: 'Simple QWERTY' },
            { value: 'commonLetters', label: 'Common letters first' },
          ]}
          note={{ summary: config.keyboardLayout === 'commonLetters'
            ? 'Static English key order: Space E T A O I Backspace; N S H R D L U Enter; C M F W Y P V B; G K J Q X Z Tab Caps lock; comma, full stop, apostrophe and question mark. Modifiers follow, and every other UK keyboard symbol is on Symbols.'
            : config.keyboardLayout === 'simpleQwerty'
              ? 'Three familiar letter rows: Q W E R T Y U I O P Backspace; A S D F G H J K L Enter; Shift Z X C V B N M full stop; then Ctrl, Alt, Space and Windows (Option and Command on a Mac). Every other UK keyboard symbol is on Symbols.'
              : 'Familiar QWERTY key rows: Q W E R T Y U I O P; A S D F G H J K L apostrophe; Z X C V B N M comma full stop question mark. Every other UK keyboard symbol is on Symbols.' }}
        />
        <p className="setting-note">Simple QWERTY keeps the letter order with fewer keys on its Letters page. Common letters first puts frequent English letters and Space early in row scanning. The keyboard footer cycles through all three layouts; the choice is saved.</p>
      </SettingGroup>
      <p className="setting-note">The Symbols page shows every symbol on the main keys of a UK keyboard as its own key, and each key types what it shows. The scanning keyboard spaces prose punctuation for you: after a full stop, comma, question mark or exclamation mark on Letters or Symbols it adds a space. Other symbols type exactly as shown, and the full stop on Numbers stays a decimal point. Period, question mark, and exclamation mark capitalize the next letter.</p>
    </>}
    {(area === 'keyboard' || area === 'mouse' || area === 'menu') && <SettingGroup setting="panel-position" title="Panel position" description="The keyboard, the mouse panel, Home and the action menus share one position. Choose it from Position on the keyboard or mouse panel.">
      <Toggle label="Move away from the pointer" checked={config.panelAvoidsPointer} disabled={disabled} onChange={value => update('panelAvoidsPointer', value)}
        note="While the pointer is over a panel or menu, it moves to the other side of the screen. It returns when the pointer moves away." />
    </SettingGroup>}
    {area === 'keyboard' && <SettingGroup setting="word-prediction" title="Suggestions" description="Show word suggestions while typing with the scanning keyboard.">
      <Toggle label="Word prediction" checked={config.wordPrediction} disabled={disabled} onChange={value => update('wordPrediction', value)}
        note="Suggests up to five words as you type and after a space, using the TextSlinger word model on this computer. It loads when scanning starts. If suggestions stop working, a Retry predictions key appears on the keyboard; typing still works. Your typing never leaves this computer." />
    </SettingGroup>}
    <SettingGroup section="movement" title="Movement" description="">
    {field('automatic', 'Automatic scanning', locked => <Toggle label="Automatic scanning" checked={effective.automatic} disabled={locked} onChange={value => change('automatic', value)} />)}
    {field('intervalMs', 'Auto scan rate', locked => <TimeStepper
      label="Auto scan rate" range={scanRateRange} keepOffStep disabled={locked || !effective.automatic} value={effective.intervalMs}
      onChange={intervalMs => change('intervalMs', intervalMs)}
      note={{ summary: effective.automatic ? 'Seconds per highlight. Less time means faster scanning.' : 'Used in automatic scanning. Your rate is kept while scanning manually.' }}
    />)}
    {area === 'shared' && <TimeStepper
      setting="first-item" label="Extra time on the first item" range={firstItemRange} zeroLabel="Off" disabled={disabled} value={resolved.firstItemMs}
      onChange={firstItemMs => update('scanPreferences', { ...settings, firstItemMs })}
      note={{ summary: 'The first item stays highlighted for longer when scanning starts, starts again after a selection, or moves into or back out of a row or group, giving you time to react. Set from Off to 3 seconds. Menus, the keyboard and the mouse panel use it in automatic scanning.' }}
    />}
    {area === 'shared' && <OptionGroup<number>
      setting="group-rate" legend="Inside a row or group" columns="three" disabled={disabled} value={resolved.groupRatePercent}
      options={[{ value: 100, label: 'Same rate' }, { value: 150, label: '1.5 times as long' }, { value: 200, label: 'Twice as long' }]}
      onChange={groupRatePercent => update('scanPreferences', { ...settings, groupRatePercent })}
      note={{ summary: 'How long each item inside a row or group stays highlighted, compared with the scan rate. Rows and groups themselves move at the scan rate. Menus, the keyboard and the mouse panel use it in automatic scanning.' }}
    />}
    {area === 'shared' && <div className="scanner-preference" data-setting="scan-sound">
      <Toggle label="Sound while scanning" checked={resolved.scanSound} disabled={disabled} onChange={scanSound => update('scanPreferences', { ...settings, scanSound })}
        note="Plays a short tick each time the highlight moves to another item, row, group or grid block, whether it moves by itself or when you press Next or Previous. The radar ticks as it chooses an area. Point scanning's sweeping lines and the radar's turning beam make no sound. The tick plays at your computer's volume." />
    </div>}
    </SettingGroup>
    <MoreOptions>
    <div className="scanner-after" data-section="after" role="group" aria-label={afterSelectionLabels.legend}>
    {field('nextScan', afterSelectionLabels.legend, locked => <OptionGroup<ScanOptions['nextScan']> legend={afterSelectionLabels.legend} columns={area === 'shared' ? 'three' : undefined} disabled={locked || (area !== 'shared' && area !== 'point' && !effective.automatic)} value={nextScan}
      options={[...usualOption, { value: 'automatic', label: afterSelectionLabels.automatic }, { value: 'wait', label: afterSelectionLabels.wait }]} onChange={value => change('nextScan', value)}
      note={{ summary: area === 'point' ? 'After a click, the next point scan starts by itself or waits for Select. Scanning still stops at the pass limit.'
        : area !== 'shared' && !effective.automatic ? 'Used in automatic scanning. Your choice is kept while scanning manually.'
        : area === 'shared' ? 'After a selection that does something, such as typing a key or clicking, scanning starts again by itself or waits for Select. Usually, scanning waits after a click and starts again after anything else.' + (savedKeyboardWait(config) ? ' The keyboard waits, as saved earlier.' : '') + ' Waiting applies to scanners that scan automatically.'
        : 'After a selection that does something, such as typing a key or scrolling, scanning starts again by itself or waits for Select.' + (area === 'keyboard' && savedKeyboardWait(config) ? ' Waiting is the default here because it was saved earlier as After typing.' : '') }} />)}
    {area !== 'point' && field('startFrom', 'Start again from', locked => <OptionGroup<ScanOptions['startFrom']> legend="Start again from" columns={area === 'shared' ? 'three' : undefined} disabled={locked} value={startFrom}
      options={[...usualOption, { value: 'beginning', label: 'The beginning' }, { value: 'selection', label: 'Where I selected' }]} onChange={value => change('startFrom', value)}
      note={{ summary: area === 'shared' ? 'Where scanning starts after a selection that does something. Usually, menus stay where you selected, and the keyboard and mouse panel return to the beginning. Point scanning always starts from the beginning.'
        : area === 'keyboard' ? 'Where scanning starts after typing a key. After a suggestion, or when changing page, it starts from the beginning.'
        : 'Where scanning starts after a selection that does something. Opening another page or menu starts from its beginning.' }} />)}
    {field('direction', 'Initial direction', locked => <OptionGroup<ScanOptions['direction']> legend="Initial direction" disabled={locked} value={effective.direction} options={[{ value: 'forward', label: 'Forward' }, { value: 'reverse', label: 'Reverse' }]} onChange={value => change('direction', value)} />)}
    {field('passLimit', 'Pass limit', locked => <OptionGroup<number> legend="Pass limit" disabled={locked} value={effective.passLimit} options={[1, 2, 3, 5, 0].map(value => ({ value, label: value ? `${value} ${value === 1 ? 'pass' : 'passes'}` : 'Unlimited' }))} onChange={value => change('passLimit', value)}
      note={{ summary: 'After this many automatic passes, scanning waits for Select. Unlimited keeps scanning until you pause or stop.' }} />)}
    {area !== 'point' && field('pattern', 'Item scanning', locked => <OptionGroup<ItemScanning> legend="Item scanning" columns="three" disabled={locked} value={itemScanning(effective)} options={(['grouped', 'rowGroups', 'linear'] as const).map(value => ({ value, label: itemScanningLabels[value] }))} onChange={chooseItemScanning}
      note={{ summary: 'Groups, then items chooses a row before an item. Rows, groups, then items also splits a row of seven or more items, such as a keyboard row, into two to four smaller groups. One item at a time visits each item directly. Point scanning uses its own line and grid modes.' }} />)}

    </div>
    <SettingGroup section="appearance" title="Appearance" description="Choose a highlight that is easy to see.">
    {area === 'shared' && <OptionGroup<PanelSize>
      setting="panel-size" legend="Panel size" disabled={disabled} value={resolved.panelSize}
      options={sizeOptions}
      onChange={panelSize => update('scanPreferences', { ...settings, panelSize })}
      note={{ summary: 'Sizes the keyboard, the mouse panel, Home and the action menus. Each panel fits its controls and shrinks to fit the screen.' }}
    />}
    {area === 'shared' && <OptionGroup<PanelTheme>
      setting="panel-theme" legend="Panel theme" columns="three" disabled={disabled} value={resolved.panelTheme}
      options={[{ value: 'system', label: 'Match system' }, { value: 'light', label: 'Light' }, { value: 'dark', label: 'Dark' }]}
      onChange={panelTheme => update('scanPreferences', { ...settings, panelTheme })}
      note={{ summary: 'Colours the keyboard, the mouse panel, Home and the action menus. Match system follows your computer\'s light or dark setting. On light panels the scanner colour is a deeper shade so it stays easy to see.' }}
    />}
    {area === 'shared' && <div className="scanner-preference" data-setting="panel-colours">
      <Toggle label="Colour the built-in panels" checked={resolved.panelColors} disabled={disabled} onChange={panelColors => update('scanPreferences', { ...settings, panelColors })}
        note="Each built-in panel shows its own colour on the band along its top, beside its name: the keyboard blue, the mouse panel and the pages after you choose a point green, and each menu its own. Home's tiles share the colour of the panel they open. Off, the bars are plain, and so are Home's tiles unless you rearranged Home; colours saved with a rearranged menu or your own tiles stay." />
    </div>}
    {field('color', 'Scanner colour', locked => <ColourSwatches<ScannerColor> legend="Scanner colour" colours={scannerColors} disabled={locked} value={effective.color} onChange={colour => change('color', colour)} />)}
    {field('thickness', 'Highlight thickness', locked => <OptionGroup<ScanOptions['thickness']> legend="Highlight thickness" disabled={locked} value={effective.thickness} options={(['thin', 'standard', 'thick'] as const).map(value => ({ value, label: value[0].toUpperCase() + value.slice(1) }))} onChange={value => change('thickness', value)} />)}
    <div className={`scanner-sample ${effective.color}${lightPanels(settings.panelTheme) ? ' light' : ''}`} role="img" aria-label={`${effective.color} scanner highlight sample`}>
      <span className={`scanner-sample-selection ${effective.thickness}`}>Selected area</span>
    </div>
    </SettingGroup>
    {area === 'shared' && <section className="scanner-areas" aria-labelledby="scanner-areas-title" data-section="advanced" data-setting="advanced">
      <header><h2 id="scanner-areas-title">Menus and keyboard</h2><p>Menus and Keyboard can use different scan settings from the shared defaults.</p></header>
      <div className="scanner-area-cards">{(['menu', 'keyboard'] as const).map(key => {
        const options = areaOptions(config, key);
        // Row groups are part of the item scanning setting, not one of their own.
        const count = Object.entries(resolved[key]).filter(([name, value]) => value != null && name !== 'rowGroups').length;
        return <Button type="button" className="scanner-area-card" data-area={key} key={key} aria-label={`Customise ${names[key].toLowerCase()}`} onClick={() => openArea(key)}>
          <strong>{names[key]}<ChevronRight size={22} aria-hidden="true" /></strong>
          <span>{options.automatic ? `Automatic · ${formatSeconds(options.intervalMs)}` : 'Manual'} · {options.direction === 'forward' ? 'Forward' : 'Reverse'}</span>
          <span>{itemScanningLabels[itemScanning(options)]}</span>
          <span className="scanner-area-appearance"><i className={`color-swatch ${options.color}`} aria-hidden="true" />{options.color} · {options.thickness}</span>
          <span className="scanner-area-badge">{count ? `${count} custom ${count === 1 ? 'setting' : 'settings'}` : 'Using defaults'}</span>
        </Button>;
      })}</div>
    </section>}
    </MoreOptions>
    {area === 'shared' && pointer}
    {area !== 'shared' && <Button type="button" className="secondary" disabled={disabled || Object.values(resolved[area]).every(value => value == null)} onClick={() => update('scanPreferences', { ...settings, [area]: {} })}>Reset scanning overrides</Button>}
    <p className="setting-note scanner-save-note">Press Select to scan again.</p>
  </div>;
}

/** A start panel as an option value: its name, or `menu:` or `custom:` and the menu or panel id. */
function encodeStartPanel(panel: StartPanel) {
  if (typeof panel === 'string') return panel;
  return 'menu' in panel ? `menu:${panel.menu}` : `custom:${panel.custom}`;
}
function decodeStartPanel(value: string): StartPanel | null {
  if (value === 'mouse' || value === 'keyboard') return value;
  const [kind, ...rest] = value.split(':');
  const id = rest.join(':');
  if (kind === 'menu') return isStartMenu(id) ? { menu: id } : null;
  return kind === 'custom' ? { custom: id } : null;
}
/** More clicks acts at a pointer that a start panel does not track, and choosing a display starts point scanning on it. */
const notStartMenus = ['mouse', 'displays'] as const;
function isStartMenu(menu: string): menu is StartMenu {
  return isPickerMenu(menu) && !notStartMenus.some(not => not === menu);
}
/** A tile on the panel leads back to Home, as a start panel needs: Back, Home or Open Switchify. Matches `Menu::leads_home`. */
function leadsHome(panel: CustomPanel) {
  return panel.rows.flat().some(({ action }) => action.type === 'back'
    || (action.type === 'openPanel' && (action.panel === 'switchify' || (typeof action.panel === 'object' && (action.panel.menu === 'home' || action.panel.menu === 'more')))));
}

function StartPanelPicker({ value, panels, disabled, onChange }: { value: StartPanel; panels: CustomPanel[] | null; disabled: boolean; onChange: (value: StartPanel) => void }) {
  const noteId = useId();
  const chosen = typeof value === 'object' && 'custom' in value ? value.custom : null;
  // Until the panels load, a chosen panel is named but not yet called unavailable.
  const missing = chosen !== null && !panels?.some(panel => panel.id === chosen);
  const stuck = panels?.find(panel => panel.id === chosen && !leadsHome(panel));
  return <div className="scanner-preference" data-setting="start-panel">
    <label className="exact-speed">
      <span>{startPanelLabel}</span>
      <Select disabled={disabled} aria-describedby={noteId} value={encodeStartPanel(value)} onChange={event => { const next = decodeStartPanel(event.target.value); if (next) onChange(next); }}>
        <optgroup label="Panels"><option value="mouse">{modeCardNames.mouse}</option><option value="keyboard">Keyboard</option></optgroup>
        <optgroup label="Menus"><MenuOptions encode={menu => `menu:${menu}`} except={notStartMenus} /></optgroup>
        <MyPanelOptions panels={panels ?? []} encode={custom => `custom:${custom}`} missing={missing ? { value: encodeStartPanel(value), label: panels ? undefined : 'Your panel' } : undefined} />
      </Select>
    </label>
    <p id={noteId} className="setting-note">With Select starts set to Last mode used, Select opens this when you last used {modeNames.mouse}. Back leads to Home, which has Pause and Open Switchify. If your panel is deleted, Home opens instead.</p>
    {stuck && <p role="status" className="setting-note">{stuck.name} has no Back, Home or Open Switchify tile, so Home opens instead. Add a Back tile to start on it.</p>}
  </div>;
}
