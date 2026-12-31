import { Abbreviations } from "./Abbreviations";
import { Button, Input, Select, MoreOptions } from "../ui/controls";
import { useEffect, useId, useLayoutEffect, useRef, useState, type ReactNode } from 'react';
import { ChevronRight } from 'lucide-react';
import { afterSelectionLabels, lastModeName, modeCardNames, scannerAreas, scannerCardNames, scannerCardsLabel, scannerColors, modeNames, selectOpensHome, selectStartsLabels, startPanelLabel, startPanelOpens, startPanelTitle, type ScanningController } from '../scanning/useScanning';
import { PatternOptions } from './PatternOptions';
import { isPickerMenu, MenuOptions, MyPanelOptions } from './panelOptions';
import { blockSpeedLabel, scanSpeedLabel } from './PointerSection';
import { areaOptions, autoScanRateLabel, followsSharedScanSettings, scanSettingsChange, sharedOptions, defaultScanPreferences, resolveScanPreferences, usualAfterSelection, savedKeyboardWait, itemScanning, patternLabel, groupTimeLabel, hidePanelsLabel, hidePanelAfterLabel, touchPanelsLabel, keepPanelLabel, keyboardLeadsMouseScanning, followsKeyboardLabel, followKeyboardLabel, scanProgressLabel, lightPanels, type ItemScanning } from '../scanning/preferences';
import type { Binding, BuiltinPanelView, CustomPanel, PanelSize, PanelTheme, PointScanConfig, ScanArea, ScannerColor, ScanOptions, StartMenu, StartPanel } from '../types';
import { SettingGroup, SettingNote, Toggle, type NoteProps, OptionGroup, TimeStepper, ColourSwatches, lineSpeedOptions, sizeOptions } from './controls';
import { autoSelectDelayRange, firstItemRange, hidePanelAfterRange, scanRateRange } from './timing';
import { sectionLabel, type SettingId } from '../find/index';
import { useTypingPauseField } from "../scanning/usePauseSwitchesForTyping";
import { coversManualScanning } from "../scanning/useSwitches";
import { TypingPauseControl } from "../scanning/TypingPauseControl";

export type PanelPage = "mouse" | "keyboard";
/** Said of a setting that scanning by hand does not use. */
const automaticOnlyNote = 'Only used in automatic scanning.';
const radarAreasNote = 'Areas move at the auto scan rate.';

/** `switches` are the saved switches, or null while they are unknown. */
export function ScannerPreferences({ controller, panelPage, onOpenPanel, panels = null, builtins = [], requestedArea, onAreaOpened, pointer, switches = null }: { controller: ScanningController; panelPage?: PanelPage; onOpenPanel?: (page: PanelPage) => void; panels?: CustomPanel[] | null; builtins?: BuiltinPanelView[]; requestedArea?: ScanArea | 'shared' | null; onAreaOpened?: () => void; pointer?: ReactNode; switches?: Binding[] | null }) {
  const { config, state, update, chooseKeyboardLayout, pending } = controller;
  const [area, setArea] = useState<'shared' | ScanArea>(panelPage ?? 'shared');
  const heading = useRef<HTMLHeadingElement>(null);
  const container = useRef<HTMLDivElement>(null);
  const radarSpeeds = useRef<HTMLDivElement>(null);
  const returnArea = useRef<ScanArea | null>(null);
  const cardId = useId();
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
  const descriptions = {
    point: 'Pick a place on screen, then an action.',
    mouse: 'Move, click, drag and scroll with the pointer.',
    menu: 'Home, its menus and the action menu.',
    keyboard: 'Keys and word suggestions.',
  };
  const disabled = !state?.supported;
  const opensHome = selectOpensHome(config);
  const settings = config.scanPreferences ?? defaultScanPreferences;
  const resolved = resolveScanPreferences(config);
  const kept = resolved.keepPanelOnScreen;
  const shared = sharedOptions(config);
  const effective = area === 'shared' ? shared : areaOptions(config, area);
  // A scanner shows what it will do, so its usual behaviour stands in for "standard".
  const usual = area === 'shared' ? null : usualAfterSelection(config, area);
  const nextScan = effective.nextScan === 'standard' && usual ? usual.nextScan : effective.nextScan;
  const startFrom = effective.startFrom === 'standard' && usual ? usual.startFrom : effective.startFrom;
  // A wait saved earlier as the keyboard's After typing choice is the person's own setting, so it stays in view.
  const savedWait = area === 'shared' && savedKeyboardWait(config) ? 'The keyboard waits for Select, as saved earlier.'
    : area === 'keyboard' && savedKeyboardWait(config) ? 'Waits by default, saved earlier as After typing.' : null;
  const afterSelectionNote: NoteProps = area !== 'point' && area !== 'shared' && !effective.automatic
    ? { summary: automaticOnlyNote }
    : { about: 'scanning after a selection', summary: savedWait ?? 'What scanning does after you choose something.',
      detail: area === 'point' ? 'Applies after a click. Scanning still stops at the pass limit.'
        : area === 'shared' ? 'Usually, scanning waits after a click and keeps going after anything else.'
        : area === 'menu' ? 'Applies after you choose an item, and when a menu opens.' : area === 'mouse' ? 'Applies after every selection, such as a click or a page, and when the panel opens.'
        : 'Applies after every selection, such as a key, a modifier or a page, and when the keyboard opens.' };
  const startAgainNote: NoteProps = area === 'keyboard'
    ? { about: 'where scanning starts again', summary: 'Where scanning starts after choosing a key.', detail: 'After a suggestion or a page change, it starts from the beginning.' }
    : { about: 'where scanning starts again', summary: 'Where scanning starts after a selection.', detail: area === 'shared'
      ? 'Usually, menus stay where you selected, and the keyboard and mouse panel start from the beginning.'
      : 'Opening another page or menu starts from its beginning.' };
  // One part scanning manually is enough to need Next and Previous, and
  // without them this computer's switches scan no part. Switches that are
  // unknown are not missing, so nothing is said about them.
  const manualScanningNote: NoteProps | undefined = !switches || coversManualScanning(switches) ? undefined
    : scannerAreas.some(scanner => !areaOptions(config, scanner).automatic)
      ? { about: 'manual scanning', summary: "This computer's switches cannot scan until they cover Next and Previous.", detail: "A part is set to manual scanning, which needs Select, Next and Previous. Until this computer's switches cover all three, they scan no part, automatic ones included. Add them on the Switches page, or turn Automatic scanning on for every part, which needs only Select." }
      : { about: 'manual scanning', summary: 'Manual scanning needs switches set to Next and Previous.', detail: "This computer's switches do not cover both. Add them on the Switches page first. If any part scans manually without them, this computer's switches stop scanning every part." };
  // Radar scanned by hand takes fixed steps, so only a beam that moves by itself follows a speed.
  const radarSweeps = areaOptions(config, 'mouse').automatic;
  const radarFollowsLineSpeed = config.radarStart !== 'off' && config.radarSpeed == null && radarSweeps;
  const radarFollowsNote = "The Mouse panel's radar follows this speed until it has its own.";
  // A line scanned by hand does not sweep, so its speed sets the length of a step.
  const lineSpeedNote: NoteProps | undefined = !areaOptions(config, 'point').automatic
    ? { about: 'line speed', summary: 'In manual scanning, sets how far each press moves a line.', detail: `A slower speed takes shorter steps, so a line can stop on a small target. A faster one crosses the screen in fewer presses.${radarFollowsLineSpeed ? ` ${radarFollowsNote}` : ''}` }
    : radarFollowsLineSpeed ? { summary: radarFollowsNote } : undefined;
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
    // Without a choice of its own this setting takes the keyboard's, so Default, which elsewhere means the shared setting, would be untrue.
    const viaKeyboard = area === 'mouse' && key === 'automatic' && keyboardLeadsMouseScanning(config);
    const reset = viaKeyboard ? followKeyboardLabel : 'Use default';
    return <div className="scanner-preference" key={key} tabIndex={-1} role="group" aria-label={`${label} setting`} data-setting={settingIds[key]}>
      {area !== 'shared' && <div className="scanner-inheritance"><span className={custom ? 'custom' : ''}>{custom ? 'Custom' : viaKeyboard ? followsKeyboardLabel : 'Default'}</span>
        {custom && <Button type="button" className="text-button" disabled={disabled} aria-label={`${reset} for ${label.toLowerCase()}`} onClick={event => { const field = event.currentTarget.closest<HTMLElement>('.scanner-preference'); change(key, undefined); requestAnimationFrame(() => (field?.querySelector<HTMLElement>('input:not(:disabled), select:not(:disabled), button:not(:disabled):not(.disclosure)') ?? field)?.focus()); }}>{reset}</Button>}
      </div>}
      {children(disabled)}
    </div>;
  };
  return <div ref={container} className="scanner-preferences">
    {area !== 'shared' && !panelPage && <header className="scanner-panel-heading">
      <Button type="button" className="text-button" onClick={() => setArea('shared')}><span aria-hidden="true">←</span> Back to scanning settings</Button>
      <h2 ref={heading} tabIndex={-1}>{scannerCardNames[area]}</h2><p>Settings marked Custom apply only to this part.</p>
    </header>}
    {area === 'shared' && <SettingGroup section="starting" setting="select-starts" title="Starting">
      <OptionGroup<NonNullable<PointScanConfig['startWith']>>
        legend={selectStartsLabels.legend}
        disabled={disabled || kept}
        value={config.startWith ?? 'home'}
        onChange={value => update('startWith', value)}
        options={[{ value: 'home', label: selectStartsLabels.home }, { value: 'lastMode', label: selectStartsLabels.lastMode }]}
        note={kept
          ? { summary: `Not used while ${keepPanelLabel} is on.` }
          : opensHome
            ? { summary: 'Home offers Point, Mouse, Keyboard and command menus.' }
            : { summary: 'Select goes straight back to the last mode.' }}
        status={<span className="scanner-chip"><span aria-hidden="true">Last:</span><span className="sr-only">{selectStartsLabels.lastMode}:</span>{" "}{lastModeName(config)}</span>}
      />
      <StartPanelPicker value={config.startPanel ?? 'mouse'} panels={panels} builtins={builtins} kept={kept} disabled={disabled} onChange={value => update('startPanel', value)} />
      <div className="scanner-preference" data-setting="keep-panel">
        <Toggle label={keepPanelLabel} checked={kept} disabled={disabled} onChange={keepPanelOnScreen => update('scanPreferences', { ...settings, keepPanelOnScreen })}
          note={{ about: 'keeping a panel on screen', summary: 'The panel chosen above stays on screen between scans.', detail: `It shows whenever scanning is ready, and comes back when a scan ends. With automatic scanning it waits without a highlight until you press Select. ${selectStartsLabels.legend} is not used while this is on. The panel covers part of the screen, and the windows behind it keep their size. ${hidePanelsLabel} still shrinks it to an icon.` }} />
      </div>
    </SettingGroup>}
    {area === 'shared' && <section className="scanner-areas" aria-labelledby="scanner-areas-title" data-section="areas" data-setting="advanced">
      <header><h2 id="scanner-areas-title">{scannerCardsLabel}</h2><p>Each follows the shared settings unless you change it.</p></header>
      <div className="scanner-area-cards">{scannerAreas.map(key => {
        return <Button type="button" className="scanner-area-card" data-area={key} key={key} aria-label={`Customise ${scannerCardNames[key].toLowerCase()}`} aria-describedby={`${cardId}-${key}-about ${cardId}-${key}-changed`} onClick={() => (key === 'keyboard' || key === 'mouse') && onOpenPanel ? onOpenPanel(key) : openArea(key)}>
          <strong>{scannerCardNames[key]}<ChevronRight size={22} aria-hidden="true" /></strong>
          <span id={`${cardId}-${key}-about`}>{descriptions[key]}</span>
          <span id={`${cardId}-${key}-changed`} className="scanner-area-badge">{scanSettingsChange(config, key) ?? followsSharedScanSettings}</span>
        </Button>;
      })}</div>
    </section>}
    {area === 'mouse' && pointer}
    {area === 'mouse' && <SettingGroup section="radar" setting="radar" title={sectionLabel("mouse", "radar")} description="Choose where the beam starts, or remove Radar from the mouse panel.">
      <OptionGroup<PointScanConfig['radarStart']>
        legend="Start Radar"
        columns="three"
        disabled={disabled}
        value={config.radarStart}
        onChange={value => update('radarStart', value)}
        options={[
          { value: 'area', label: 'Choose an area' },
          { value: 'pointer', label: 'At the pointer' },
          { value: 'off', label: 'Off' },
        ]}
      />
      {config.radarStart !== 'off' && <div ref={radarSpeeds}>
        <OptionGroup<number>
          legend="Radar speed"
          columns="five"
          disabled={disabled}
          value={config.radarSpeed ?? config.speed}
          onChange={value => update('radarSpeed', value)}
          options={lineSpeedOptions}
          note={!radarSweeps
            ? { about: 'radar speed', summary: automaticOnlyNote, detail: `In manual scanning, Next and Previous turn the beam and move the pointer one fixed step at a time. In automatic scanning the beam ${config.radarSpeed == null ? 'follows Line speed until you choose a speed here' : 'moves at the speed chosen here'}.` }
            : config.radarSpeed == null ? { about: 'radar speed', summary: 'Follows Line speed in Point scanning until you choose a speed here.', detail: `Sets how fast the beam turns and grows. ${radarAreasNote}` }
            : { about: 'radar speed', summary: 'How fast the beam turns and grows.', detail: radarAreasNote }}
        />
        {config.radarSpeed != null && <Button type="button" className="text-button" disabled={disabled} onClick={() => {
          update('radarSpeed', null);
          // The button goes once the radar follows line speed, so keep focus on the speeds.
          requestAnimationFrame(() => radarSpeeds.current?.querySelector<HTMLElement>('[aria-pressed="true"]')?.focus());
        }}>Follow line speed</Button>}
      </div>}
    </SettingGroup>}
    {area === 'point' && <>
      <SettingGroup
        setting="point-method"
        title="Point scan"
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
          note={lineSpeedNote}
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
      <MoreOptions label="Click options"><SettingGroup setting="auto-select" title="Auto selection" description="Clicks the point after a delay. Press a switch for other actions.">
        <Toggle label="Auto select" checked={config.autoSelectEnabled} disabled={disabled} onChange={(value) => update("autoSelectEnabled", value)} />
        {config.autoSelectEnabled && <AutoSelectDelayField disabled={disabled} delayMs={config.autoSelectDelayMs} onChange={(next) => update("autoSelectDelayMs", next)} />}
      </SettingGroup></MoreOptions>

    </>}
    {area === 'keyboard' && <>
      <SettingGroup section="layout" setting="keyboard-layout" title="Keyboard layout" description="Changes the Letters page only.">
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
          note={config.keyboardLayout === 'commonLetters'
            ? { about: 'the Common letters first layout', summary: 'Frequent English letters and Space come first.', detail: 'Static English key order: Space E T A O I Backspace; N S H R D L U Enter; C M F W Y P V B; G K J Q X Z Tab Caps lock; comma, full stop, apostrophe and question mark. Modifiers follow, and every other UK keyboard symbol is on Symbols.' }
            : config.keyboardLayout === 'simpleQwerty'
              ? { about: 'the Simple QWERTY layout', summary: 'Three familiar letter rows, with fewer keys.', detail: 'Q W E R T Y U I O P Backspace; A S D F G H J K L Enter; Shift Z X C V B N M full stop; then Ctrl, Alt, Space and Windows (Option and Command on a Mac). Every other UK keyboard symbol is on Symbols.' }
              : { about: 'the QWERTY layout', summary: 'Familiar QWERTY key rows.', detail: 'Q W E R T Y U I O P; A S D F G H J K L apostrophe; Z X C V B N M comma full stop question mark. Every other UK keyboard symbol is on Symbols.' }}
        />
        <SettingNote about="keyboard layouts" summary="The keyboard footer cycles through all three layouts."
          detail="The choice is saved. Simple QWERTY keeps the letter order with fewer keys on its Letters page. Common letters first puts frequent English letters and Space early in row scanning." />
      </SettingGroup>
      <SettingNote about="automatic spaces" summary="Adds a space after full stops, commas, question and exclamation marks."
        detail="Only on the Letters and Symbols pages. Other symbols type exactly as shown." />
    </>}
    {(area === 'keyboard' || area === 'mouse' || area === 'menu') && <SettingGroup section="position" setting="panel-position" title={sectionLabel("keyboard", "position")} description="Set with the Position tile on the keyboard or mouse panel.">
      <Toggle label="Move away from the pointer" checked={config.panelAvoidsPointer} disabled={disabled} onChange={value => update('panelAvoidsPointer', value)}
        note={{
          about: 'moving away from the pointer',
          // A menu or keyboard that moved away could never be touched, so only the mouse panel still moves.
          summary: resolved.touchPanels ? `With ${touchPanelsLabel} on, this moves only the mouse panel.` : 'Moves a panel or menu away while the pointer is over it.',
          detail: `A panel that moves away goes to the other side of the screen, and returns when the pointer moves away. ${resolved.touchPanels ? 'Menus, the keyboard and the icon of a shrunk panel stay put, so you can touch them.' : `Menus, the keyboard and the icon of a shrunk panel stay put while ${touchPanelsLabel} is on.`}`,
        }} />
    </SettingGroup>}
    {area === 'keyboard' && <SettingGroup section="suggestions" setting="word-prediction" title={sectionLabel("keyboard", "suggestions")} description="Word suggestions on the scanning keyboard.">
      <Toggle label="Word prediction" checked={config.wordPrediction} disabled={disabled} onChange={value => update('wordPrediction', value)}
        note={{ summary: 'Runs on this computer.' }} />
      <Abbreviations disabled={disabled} />
      <OptionGroup<PointScanConfig['predictionPosition']>
        legend="Prediction position"
        disabled={disabled || !config.wordPrediction}
        value={config.predictionPosition}
        onChange={value => update('predictionPosition', value)}
        options={[
          { value: 'above', label: 'Above the keys' },
          { value: 'left', label: 'Left of the keys' },
          { value: 'tile', label: 'Predictions tile only' },
        ]}
      />
    </SettingGroup>}
    {area !== 'point' && <SettingGroup section="pattern" title={patternLabel}>
      {field('pattern', patternLabel, locked => <PatternOptions key={area} disabled={locked} value={itemScanning(effective)} onChange={chooseItemScanning} />)}
    </SettingGroup>}
    <SettingGroup section="movement" title="Movement">
    {field('automatic', 'Automatic scanning', locked => <Toggle label="Automatic scanning" checked={effective.automatic} disabled={locked} onChange={value => change('automatic', value)} note={manualScanningNote} />)}
    {field('intervalMs', autoScanRateLabel, locked => <TimeStepper
      label={autoScanRateLabel} range={scanRateRange} keepOffStep disabled={locked || !effective.automatic} value={effective.intervalMs}
      onChange={intervalMs => change('intervalMs', intervalMs)}
      note={{ about: 'the auto scan rate', summary: effective.automatic ? 'Seconds per highlight. Less time means faster scanning.' : area === 'mouse' ? `Used in automatic scanning, and by ${blockSpeedLabel} set to ${scanSpeedLabel}.` : 'Used in automatic scanning. Your rate is kept while scanning manually.' }}
    />)}
    {area === 'shared' && <TimeStepper
      setting="first-item" label="Extra time on the first item" range={firstItemRange} zeroLabel="Off" disabled={disabled} value={resolved.firstItemMs}
      onChange={firstItemMs => update('scanPreferences', { ...settings, firstItemMs })}
      note={{ about: 'extra time on the first item', summary: 'Extra time to react.' }}
    />}
    {area === 'shared' && <OptionGroup<number>
      setting="group-rate" legend={groupTimeLabel} columns="three" disabled={disabled} value={resolved.groupRatePercent}
      options={[{ value: 100, label: 'Same rate' }, { value: 150, label: '1.5 times as long' }, { value: 200, label: 'Twice as long' }]}
      onChange={groupRatePercent => update('scanPreferences', { ...settings, groupRatePercent })}
      note={{ about: 'timing inside a row or group', summary: 'How long items inside a row or group stay highlighted.', detail: 'This is compared with the scan rate. Rows and groups themselves move at the scan rate. Menus, the keyboard and the mouse panel use it in automatic scanning.' }}
    />}
    {area === 'shared' && <div className="scanner-preference" data-setting="scan-progress">
      <Toggle label={scanProgressLabel} checked={resolved.scanProgress} disabled={disabled} onChange={scanProgress => update('scanPreferences', { ...settings, scanProgress })}
        note={{ summary: 'A centre line shrinks in the scan direction until the highlight moves.' }} />
    </div>}
    {area === 'shared' && <div className="scanner-preference" data-setting="scan-sound">
      <Toggle label="Sound while scanning" checked={resolved.scanSound} disabled={disabled} onChange={scanSound => update('scanPreferences', { ...settings, scanSound })}
        note={{ summary: 'Ticks as the highlight moves.' }} />
    </div>}
    </SettingGroup>
    <MoreOptions>
    <div className="scanner-after" data-section="after" role="group" aria-label={afterSelectionLabels.legend}>
    {field('nextScan', afterSelectionLabels.legend, locked => <OptionGroup<ScanOptions['nextScan']> legend={afterSelectionLabels.legend} columns={area === 'shared' ? 'three' : undefined} disabled={locked || (area !== 'shared' && area !== 'point' && !effective.automatic)} value={nextScan}
      options={[...usualOption, { value: 'automatic', label: afterSelectionLabels.automatic }, { value: 'wait', label: afterSelectionLabels.wait }]} onChange={value => change('nextScan', value)}
      note={afterSelectionNote} />)}
    {area !== 'point' && field('startFrom', 'Start again from', locked => <OptionGroup<ScanOptions['startFrom']> legend="Start again from" columns={area === 'shared' ? 'three' : undefined} disabled={locked} value={startFrom}
      options={[...usualOption, { value: 'beginning', label: 'The beginning' }, { value: 'selection', label: 'Where I selected' }]} onChange={value => change('startFrom', value)}
      note={startAgainNote} />)}
    {field('direction', 'Initial direction', locked => <OptionGroup<ScanOptions['direction']> legend="Initial direction" disabled={locked} value={effective.direction} options={[{ value: 'forward', label: 'Forward' }, { value: 'reverse', label: 'Reverse' }]} onChange={value => change('direction', value)} />)}
    {field('passLimit', 'Pass limit', locked => <OptionGroup<number> legend="Pass limit" disabled={locked} value={effective.passLimit} options={[1, 2, 3, 5, 0].map(value => ({ value, label: value ? `${value} ${value === 1 ? 'pass' : 'passes'}` : 'Unlimited' }))} onChange={value => change('passLimit', value)}
      note={{ about: 'the pass limit', summary: 'After this many automatic passes, scanning waits for Select.', detail: 'Unlimited keeps scanning until you pause or stop.' }} />)}
    {area === 'shared' && <div className="scanner-preference" data-setting="hide-panels">
      <Toggle label={hidePanelsLabel} checked={resolved.hidePanels} disabled={disabled} onChange={hidePanels => update('scanPreferences', { ...settings, hidePanels })}
        note={{ about: 'shrinking panels after inactivity', summary: 'Shrinks an open panel to an icon when you stop using switches.', detail: `Press any switch to bring the panel back as it was. That press does nothing else, unless the switch opens a panel or stops scanning. With ${touchPanelsLabel} on, a touch or click on the icon brings it back too.` }} />
    </div>}
    {area === 'shared' && resolved.hidePanels && <TimeStepper
      label={hidePanelAfterLabel} range={hidePanelAfterRange} disabled={disabled} value={resolved.hidePanelAfterMs}
      onChange={hidePanelAfterMs => update('scanPreferences', { ...settings, hidePanelAfterMs })}
      note={{ about: 'the time before panels shrink', summary: 'Using a switch starts the time again.' }}
    />}
    {area === 'shared' && <div className="scanner-preference" data-setting="touch-panels">
      <Toggle label={touchPanelsLabel} checked={resolved.touchPanels} disabled={disabled} onChange={touchPanels => update('scanPreferences', { ...settings, touchPanels })}
        note={{ about: 'choosing tiles by touch', summary: 'A touch or mouse click on a tile chooses it.', detail: 'For eye gaze, a touchscreen or a mouse, alongside your switches. It works on menus, your panels and the keyboard. Those panels then stop passing clicks to the window behind them, and stay put under the pointer. The mouse panel changes only once it has shrunk: a touch on its icon brings it back.' }} />
    </div>}

    </div>
    <SettingGroup section="appearance" title="Appearance" description="Choose a highlight that is easy to see.">
    {area === 'shared' && <OptionGroup<PanelSize>
      setting="panel-size" legend="Panel size" disabled={disabled} value={resolved.panelSize}
      options={sizeOptions}
      onChange={panelSize => update('scanPreferences', { ...settings, panelSize })}
      note={{ about: 'panel size', summary: 'Sizes the keyboard, the mouse panel, Home and the action menus.', detail: 'Each panel fits its controls and shrinks to fit the screen.' }}
    />}
    {area === 'shared' && <OptionGroup<PanelTheme>
      setting="panel-theme" legend="Panel theme" columns="three" disabled={disabled} value={resolved.panelTheme}
      options={[{ value: 'system', label: 'Match system' }, { value: 'light', label: 'Light' }, { value: 'dark', label: 'Dark' }]}
      onChange={panelTheme => update('scanPreferences', { ...settings, panelTheme })}
      note={{ about: 'panel theme', summary: 'Colours the keyboard, the mouse panel, Home and the action menus.', detail: 'Match system follows your computer\'s light or dark setting. On light panels the scanner colour is a deeper shade so it stays easy to see.' }}
    />}
    {area === 'shared' && <OptionGroup<number>
      setting="panel-opacity" legend="Panel opacity" columns="three" disabled={disabled} value={resolved.panelOpacity}
      options={[100, 90, 80, 70, 60, 50].map(value => ({ value, label: value + '%' }))}
      onChange={panelOpacity => update('scanPreferences', { ...settings, panelOpacity })}
      note={{ about: 'panel opacity', summary: 'Lower the percentage to see through the whole panel.', detail: 'At 100% the panel is solid. Lower values also fade the keys, labels and scan highlight.' }}
    />}
    {area === 'shared' && <div className="scanner-preference" data-setting="panel-colours">
      <Toggle label="Colour the built-in panels" checked={resolved.panelColors} disabled={disabled} onChange={panelColors => update('scanPreferences', { ...settings, panelColors })} />
    </div>}
    {field('color', 'Scanner colour', locked => <ColourSwatches<ScannerColor> legend="Scanner colour" colours={scannerColors} disabled={locked} value={effective.color} onChange={colour => change('color', colour)} />)}
    {field('thickness', 'Highlight thickness', locked => <OptionGroup<ScanOptions['thickness']> legend="Highlight thickness" disabled={locked} value={effective.thickness} options={(['thin', 'standard', 'thick'] as const).map(value => ({ value, label: value[0].toUpperCase() + value.slice(1) }))} onChange={value => change('thickness', value)} />)}
    <div className={`scanner-sample ${effective.color}${lightPanels(settings.panelTheme) ? ' light' : ''}`} role="img" aria-label={`${effective.color} scanner highlight sample`}>
      <span className={`scanner-sample-selection ${effective.thickness}`}>Selected area</span>
    </div>
    </SettingGroup>
    </MoreOptions>
    {area !== 'shared' && <Button type="button" className="secondary" disabled={disabled || Object.values(resolved[area]).every(value => value == null)} onClick={() => update('scanPreferences', { ...settings, [area]: {} })}>Reset scanning overrides</Button>}
    <p className="setting-note scanner-save-note">Press Select to scan again.</p>
  </div>;
}

// Switches pause while the delay has focus, so a switch on a digit or
// Backspace edits it instead of running its action.
function AutoSelectDelayField({ disabled, delayMs, onChange }: { disabled: boolean; delayMs: number; onChange: (next: number) => void }) {
  const fieldRef = useRef<HTMLDivElement>(null);
  const typing = useTypingPauseField({ field: "auto-select-delay", fieldRef });
  return <div ref={fieldRef}>
    <label className="exact-speed">
      <span>Auto select delay (seconds)</span>
      <Input type="number" min={autoSelectDelayRange.min / 1000} max={autoSelectDelayRange.max / 1000} step={autoSelectDelayRange.step / 1000} disabled={disabled} value={delayMs / 1000}
        onChange={(event) => { if (event.currentTarget.validity.valid && event.currentTarget.value !== "") onChange(Math.round(event.currentTarget.valueAsNumber * 1000)); }} />
    </label>
    <TypingPauseControl typing={typing} />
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


function StartPanelPicker({ value, panels, builtins, kept, disabled, onChange }: { value: StartPanel; panels: CustomPanel[] | null; builtins: BuiltinPanelView[]; /** The panel stays on screen between scans. */ kept: boolean; disabled: boolean; onChange: (value: StartPanel) => void }) {
  const noteId = useId();
  const chosen = typeof value === 'object' && 'custom' in value ? value.custom : null;
  // Until the panels load, a chosen panel is named but not yet called unavailable.
  const missing = chosen !== null && !panels?.some(panel => panel.id === chosen);
  // A menu or panel that is there but has no way back to Home gives way to Home.
  const stuck = !missing && !startPanelOpens(value, { panels, builtins });
  return <div className="scanner-preference" data-setting="start-panel">
    <label className="exact-speed">
      <span>{startPanelLabel}</span>
      <Select disabled={disabled} aria-describedby={noteId} value={encodeStartPanel(value)} onChange={event => { const next = decodeStartPanel(event.target.value); if (next) onChange(next); }}>
        <optgroup label="Panels"><option value="mouse">{modeCardNames.mouse}</option><option value="keyboard">Keyboard</option></optgroup>
        <optgroup label="Menus"><MenuOptions encode={menu => `menu:${menu}`} except={notStartMenus} /></optgroup>
        <MyPanelOptions panels={panels ?? []} encode={custom => `custom:${custom}`} missing={missing ? { value: encodeStartPanel(value), label: panels ? undefined : 'Your panel' } : undefined} />
      </Select>
    </label>
    <SettingNote id={noteId} about="the start panel" summary={kept ? `With ${keepPanelLabel}, this panel stays on screen.` : `With ${selectStartsLabels.lastMode}, Select opens this after ${modeNames.mouse}.`}
      detail={`${kept ? '' : `${selectStartsLabels.lastMode} is a choice under ${selectStartsLabels.legend}. `}Back leads to Home, which has Pause and Open Switchify. If your panel is deleted, Home opens instead.`} />
    {stuck && <p role="status" className="setting-note">{startPanelTitle(value, panels)} has no Back or Home tile, so Home opens instead. Add a Back tile on the Panels page to start on it.</p>}
  </div>;
}
