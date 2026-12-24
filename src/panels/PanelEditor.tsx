import { ConfirmDialog } from "../ui/Dialog";
import { FeedbackMessage, PageHeader, FormField } from "../ui/patterns";
import { useEffect, useId, useMemo, useRef, useState } from "react";
import { ArrowDown, ArrowLeft, ArrowRight, ArrowUp, ChevronLeft, Play, Plus, RotateCcw, Save, Trash2 } from "lucide-react";
import { Textarea, IconButton, Button, Input, Select } from "../ui/controls";
import { ActionIcon } from "./ActionIcon";
import { ActionLibraryError, usePanelActions, type ActionLibrary } from "./usePanelActions";
import { PanelPicture, TileIcon, tileColors, toolbarAction, type TilePlace } from "./PanelPicture";
import { PanelChooser } from "./PanelChooser";
import { Toggle } from "../settings/controls";
import { hasAWayOut } from "../scanning/useScanning";
import { useTypingPauseField } from "../scanning/usePauseSwitchesForTyping";
import { TypingPauseControl } from "../scanning/TypingPauseControl";
import { customPanelIcon, newTile, actionProblem, canChain, canHoldKey, maxSteps, chordFromEvent, columnProblems, defaultLabel, describeAction, friendlyKey, keyAction, keysRepeat, limitCharacters, maxColumnTiles, maxExtraColumns, maxExtraRows, maxLabelChars, maxRows, maxSpan, maxTilesPerRow, openedPanelName, opensPanel, panelChoices, panelProblems, sameAction, searchActions } from "./actions";
import type { CustomPanel, PanelAction, PanelActionEntry, PanelCell, PanelTheme, PictureCell, TileColor } from "../types";

/** A tile in a row, or (`column` set) a tile in one of a native panel's
 *  columns, where `row` is the column's index. */
type Selection = TilePlace;

function withColor(cell: PanelCell, color: PanelCell["color"]): PanelCell {
  const next = { ...cell };
  if (color) next.color = color; else delete next.color;
  return next;
}

/** Edits one panel: its name, its rows of tiles, and what each tile does.
 *  Nothing is saved until Save; leaving with changes asks first. */
/** A built-in menu being rearranged: its name stays, and Reset replaces
 *  Delete. `version` is its rearranged copy's, or 0 as shipped. */
export type BuiltinEditing = { kind: string; version: number };
/** A saved copy and the version the next change to it must expect. */
export type SavedCopy = { panel: CustomPanel; version: number };
/** The saved copy as it is now, when a save, delete or reset found that it
 *  changed after the editor opened it: changed, a built-in menu put back as
 *  shipped (`panel` is the menu as it came), or deleted. */
export type PanelChange = { kind: "changed"; panel: CustomPanel; version: number } | { kind: "reset"; panel: CustomPanel } | { kind: "deleted" };
/** What the editor was doing when it found the saved copy had changed. */
type Conflict = { action: "save" | "delete"; change: PanelChange };

/** The copy a change found, or null when the panel was deleted. A menu put back as shipped is at version 0. */
function savedCopy(change: PanelChange): SavedCopy | null {
  switch (change.kind) {
    case "changed": return { panel: change.panel, version: change.version };
    case "reset": return { panel: change.panel, version: 0 };
    case "deleted": return null;
    default: { const unhandled: never = change; return unhandled; }
  }
}

/** Restoring an optional field can change its position in the saved object. */
function sameTiles(left: PanelCell[][], right: PanelCell[][]) {
  return left.length === right.length && left.every((line, index) => {
    const other = right[index];
    return line.length === other.length && line.every((cell, place) => {
      const saved = other[place];
      return cell === saved || (cell.label === saved.label && cell.span === saved.span &&
        cell.color === saved.color &&
        sameAction(cell.action, saved.action));
    });
  });
}

/** Whether two copies scan the same, whatever their versions. */
const sameContent = (a: CustomPanel, b: CustomPanel) =>
  a.name === b.name && a.description === b.description && sameTiles(a.rows, b.rows);
/** The tiles around a native panel's keys being edited: the keys are shown
 *  but fixed, there may be no rows or columns, and Remove tiles replaces
 *  Delete. */
export type ExtrasEditing = { revision?: string; target: string; title: string; fixed: PictureCell[][]; columns: PanelCell[][]; hasTiles: boolean };

export function PanelEditor({ panel, panels, library: suppliedLibrary, theme, accent, busy, error, builtin, extras, onClose, onSave, onSaveExtras, onDelete, onLoad, onTry, onExport, onDirtyChange, onClearError }: {
  library?: ActionLibrary;
  onExport?: () => void;
  panel: CustomPanel; panels: CustomPanel[]; theme?: PanelTheme;
  /** The colour a built-in panel shows on its band, when built-in colours are on. */
  accent?: TileColor | null; busy: boolean; error: string | null; builtin?: BuiltinEditing; extras?: ExtrasEditing;
  onClose: () => void;
  /** Saves the panel if its saved copy is still at `expectedVersion`, or (null) makes it again after it was deleted.
   *  Resolves with how the saved copy is now when it changed first; otherwise with nothing. */
  onSave: (panel: CustomPanel, expectedVersion: number | null) => Promise<PanelChange | undefined>;
  onSaveExtras?: (rows: PanelCell[][], columns: PanelCell[][]) => Promise<void>;
  /** Deletes or resets, as `onSave` saves. */
  onDelete: (expectedVersion: number) => Promise<PanelChange | undefined>;
  /** Shows the newer saved copy in place of the editor's own. */
  onLoad?: (copy: SavedCopy) => void;
  onTry?: () => Promise<void>; onDirtyChange: (dirty: boolean) => void; onClearError?: () => void;
}) {
  const [draft, setDraft] = useState(panel);
  // The version of the saved copy the editor opened, which every change
  // expects, so a change another app or sync made meanwhile is caught.
  const [base, setBase] = useState<number | null>(builtin ? builtin.version : panel.version);
  const [conflict, setConflict] = useState<Conflict | null>(null);
  // A menu is rearranged once its saved copy is above version 0, as the
  // editor last knew it, so Reset follows a save over a newer copy.
  const rearranged = base !== null && base > 0;
  const [columns, setColumns] = useState<PanelCell[][]>(extras?.columns ?? []);
  const [selected, setSelected] = useState<Selection | null>(null);
  // Counts the times a tile was chosen afresh, so the inspector's search is
  // cleared then and not when the same tile moves.
  const [pick, setPick] = useState(0);
  const choose = (selection: Selection) => { setSelected(selection); setPick((count) => count + 1); };
  const [confirmation, setConfirmation] = useState<"discard" | "delete" | null>(null);
  const named = !builtin && !extras;
  const actions = usePanelActions(suppliedLibrary);
  const library = useMemo(() => actions.status === "failed" || extras?.target === "keyboard"
    ? actions
    : { ...actions, catalogue: actions.catalogue.filter(({ action }) =>
      action.type !== "predictions" && (named || action.type !== "prediction")) },
  [actions, extras?.target, named]);
  const { catalogue } = library;
  const backRef = useRef<HTMLButtonElement>(null);
  const deleteRef = useRef<HTMLButtonElement>(null);
  const saveRef = useRef<HTMLButtonElement>(null);
  const descriptionRef = useRef<HTMLInputElement>(null);
  const nameRef = useRef<HTMLInputElement>(null);
  // Switches pause while the name or description has focus, so a switch on
  // a letter or Space types there instead of running its action.
  const detailsRef = useRef<HTMLFormElement>(null);
  const typingDetails = useTypingPauseField({ field: named ? panel.id : null, fieldRef: detailsRef });
  const rowsRef = useRef<HTMLElement>(null);
  const ids = useId();
  const dirty = !sameContent(draft, panel) || !sameTiles(columns, extras?.columns ?? []);
  const problems = { ...panelProblems(draft, panels, builtin?.kind, extras !== undefined), ...(extras ? columnProblems(columns, panels, draft.id) : {}) };
  const canSave = dirty && Object.keys(problems).length === 0;
  const rowLimit = extras ? maxExtraRows : maxRows;
  const saveLabel = extras || builtin ? "Save changes" : "Save panel";
  /** Brings an element into view and gives it focus. */
  const reveal = (element: HTMLElement | null) => { element?.scrollIntoView?.({ block: "center" }); element?.focus(); };
  const tileId = (selection: Selection) => `${ids}-${selection.column ? "ctile" : "tile"}-${selection.row}-${selection.cell}`;
  /** The add button at the end of a row or column, or (no index) the one that adds a new row or column. */
  const addId = (column: boolean, index?: number) => `${ids}-add-${column ? "column" : "row"}${index === undefined ? "" : `-${index}`}`;
  /** What stops the panel saving, each with a way to the place it is about,
   *  so a problem out of view is never a mystery. */
  const attention = Object.entries(problems).map(([key, message]) => {
    const tile = key.match(/^(c?)tile-(\d+)-(\d+)$/);
    if (tile) {
      const selection: Selection = { row: Number(tile[2]), cell: Number(tile[3]), ...(tile[1] ? { column: true as const } : {}) };
      return { label: `${selection.column ? "Column" : "Row"} ${selection.row + 1}, tile ${selection.cell + 1}: ${message}`, go: () => { choose(selection); requestAnimationFrame(() => reveal(document.getElementById(tileId(selection)))); } };
    }
    const line = key.match(/^(row|column)-(\d+)$/);
    if (line) {
      const place = `${line[1] === "row" ? "Row" : "Column"} ${Number(line[2]) + 1}`;
      const first: Selection = { row: Number(line[2]), cell: 0, ...(line[1] === "column" ? { column: true as const } : {}) };
      return { label: `${place}: ${message}`, go: () => reveal(document.getElementById(tileId(first)) ?? document.getElementById(addId(line[1] === "column", first.row)) ?? rowsRef.current) };
    }
    const section = key === "name" ? nameRef : key === "description" ? descriptionRef : rowsRef;
    return { label: `To save: ${message}`, go: () => reveal(section.current) };
  });

  useEffect(() => { onDirtyChange(dirty); return () => onDirtyChange(false); }, [dirty, onDirtyChange]);

  const update = (next: CustomPanel) => setDraft(next);
  const updateRows = (rows: PanelCell[][]) => update({ ...draft, rows });
  const current = selected ? (selected.column ? columns : draft.rows)[selected.row]?.[selected.cell] ?? null : null;
  const replaceIn = (lines: PanelCell[][], selection: Selection, cell: PanelCell) => lines.map((line, r) => r === selection.row ? line.map((candidate, c) => c === selection.cell ? cell : candidate) : line);
  const setCell = (selection: Selection, cell: PanelCell) => selection.column ? setColumns(replaceIn(columns, selection, cell)) : updateRows(replaceIn(draft.rows, selection, cell));
  const problemOf = (selection: Selection) => problems[selection.column ? `ctile-${selection.row}-${selection.cell}` : `tile-${selection.row}-${selection.cell}`] ?? null;
  /** Once the tile that had focus is gone, focus goes to the add button
   *  where it was: the end of its row or column if that is still there,
   *  otherwise the one that adds a new row or column. */
  const focusAfterRemoval = (column: boolean, index?: number) => requestAnimationFrame(() => {
    const target = (index === undefined ? null : document.getElementById(addId(column, index))) ?? document.getElementById(addId(column));
    (target ?? rowsRef.current)?.focus();
  });

  const addTile = (rowIndex: number) => {
    if (draft.rows[rowIndex].length >= maxTilesPerRow) return;
    updateRows(draft.rows.map((row, r) => r === rowIndex ? [...row, newTile()] : row));
    choose({ row: rowIndex, cell: draft.rows[rowIndex].length });
  };
  const addRow = () => {
    if (draft.rows.length >= rowLimit) return;
    updateRows([...draft.rows, [newTile()]]);
    choose({ row: draft.rows.length, cell: 0 });
  };
  const removeTile = (selection: Selection) => {
    const before = selection.column ? columns : draft.rows;
    const lines = before.map((line, r) => r === selection.row ? line.filter((_, c) => c !== selection.cell) : line).filter((line) => line.length > 0);
    if (selection.column) setColumns(lines); else updateRows(lines);
    setSelected(null);
    // A line left empty goes, and the lines after it move up, so only a line that stays keeps its place.
    focusAfterRemoval(selection.column === true, before[selection.row].length > 1 ? selection.row : undefined);
  };
  const addColumnTile = (columnIndex: number) => {
    if (columns[columnIndex].length >= maxColumnTiles) return;
    setColumns(columns.map((column, c) => c === columnIndex ? [...column, newTile()] : column));
    choose({ row: columnIndex, cell: columns[columnIndex].length, column: true });
  };
  const addColumn = () => {
    if (columns.length >= maxExtraColumns) return;
    setColumns([...columns, [newTile()]]);
    choose({ row: columns.length, cell: 0, column: true });
  };
  const removeColumn = (columnIndex: number) => {
    setColumns(columns.filter((_, c) => c !== columnIndex));
    setSelected(null);
    focusAfterRemoval(true);
  };
  const moveColumn = (columnIndex: number, direction: -1 | 1) => {
    const target = columnIndex + direction;
    if (target < 0 || target >= columns.length) return;
    const next = [...columns];
    [next[columnIndex], next[target]] = [next[target], next[columnIndex]];
    setColumns(next);
    setSelected(selected?.column && selected.row === columnIndex ? { ...selected, row: target } : selected?.column && selected.row === target ? { ...selected, row: columnIndex } : selected);
  };
  const removeRow = (rowIndex: number) => {
    updateRows(draft.rows.filter((_, r) => r !== rowIndex));
    setSelected(null);
    focusAfterRemoval(false);
  };
  /** Moves a tile to the end of another row or column, or a new one. A row
   *  or column left empty goes with it. */
  const moveTileTo = (selection: Selection, target: number | "new") => {
    const lines = selection.column ? columns : draft.rows;
    const cell = lines[selection.row]?.[selection.cell];
    if (!cell) return;
    let next = lines.map((line, r) => r === selection.row ? line.filter((_, c) => c !== selection.cell) : line);
    let index = target === "new" ? next.length : target;
    if (target === "new") next = [...next, []];
    next = next.map((line, r) => r === index ? [...line, cell] : line);
    if (next[selection.row].length === 0) {
      next = next.filter((_, r) => r !== selection.row);
      if (index > selection.row) index -= 1;
    }
    if (selection.column) setColumns(next); else updateRows(next);
    setSelected({ ...selection, row: index, cell: next[index].length - 1 });
  };
  const moveTile = (selection: Selection, direction: -1 | 1) => {
    const lines = selection.column ? columns : draft.rows;
    const line = [...lines[selection.row]];
    const target = selection.cell + direction;
    if (target < 0 || target >= line.length) return;
    [line[selection.cell], line[target]] = [line[target], line[selection.cell]];
    const next = lines.map((candidate, r) => r === selection.row ? line : candidate);
    if (selection.column) setColumns(next); else updateRows(next);
    setSelected({ ...selection, cell: target });
  };
  const moveRow = (rowIndex: number, direction: -1 | 1) => {
    const target = rowIndex + direction;
    if (target < 0 || target >= draft.rows.length) return;
    const rows = [...draft.rows];
    [rows[rowIndex], rows[target]] = [rows[target], rows[rowIndex]];
    updateRows(rows);
    // The chosen tile travels with its row, whichever of the two it is in.
    if (selected?.column) return;
    setSelected(selected?.row === rowIndex ? { ...selected, row: target } : selected?.row === target ? { ...selected, row: rowIndex } : selected);
  };
  /** Gives the tile a new action. A label the user wrote stays; one that
   *  only echoed the old action follows the new one. */
  const chooseAction = (selection: Selection, cell: PanelCell, action: PanelAction) => {
    // Until the library loads, a panel's default label is unknown, so the tile's label stays.
    if (catalogue.length === 0 && (opensPanel(action) || opensPanel(cell.action))) { setCell(selection, { ...cell, action }); return; }
    const own = cell.label.trim() !== "" && cell.label !== defaultLabel(cell.action, catalogue, panels);
    const label = own ? cell.label : limitCharacters(defaultLabel(action, catalogue, panels), maxLabelChars);
    setCell(selection, { ...cell, action, label });
  };

  /** A + drawn in the picture where a tile can be created; the new row's one says so in words. */
  const addButton = (id: string, label: string, onClick: () => void, wide = false) => <Button id={id} className="panel-editor-add" aria-label={label} title={label} onClick={onClick}><Plus size={20} aria-hidden="true" />{wide && <span aria-hidden="true">{label}</span>}</Button>;

  const requestClose = () => { if (!dirty) { onClose(); return; } onClearError?.(); setConfirmation("discard"); };
  const requestDelete = () => { onClearError?.(); setConfirmation("delete"); };
  const keepEditing = () => {
    const opener = confirmation === "delete" ? deleteRef.current : backRef.current;
    setConfirmation(null);
    requestAnimationFrame(() => opener?.focus());
  };
  const trimmed = (lines: PanelCell[][]) => lines.map((line) => line.map((cell) => ({ ...cell, label: cell.label.trim() })));
  /** The button that started `action`, which focus returns to. */
  const openerOf = (action: Conflict["action"]) => action === "delete" ? deleteRef.current : saveRef.current;
  /** Puts focus back on the button that started `action` if it was lost,
   *  as when that button was off while the change ran and it then failed. */
  const recoverFocus = (action: Conflict["action"]) => requestAnimationFrame(() => {
    const focused = document.activeElement;
    if (!focused || focused === document.body) openerOf(action)?.focus();
  });
  // Whether this user action already went ahead once without asking; a
  // second version-only change in a row is shown, so it can never loop.
  const retriedSilently = useRef(false);
  /** Asks what to do when a change found the saved copy changed first. */
  const settle = (action: Conflict["action"]) => (change: PanelChange | undefined) => {
    if (!change) { recoverFocus(action); return; }
    const copy = savedCopy(change);
    // Only the version moved (sync keeping the higher one, say): nothing
    // differs from what the editor opened, so go ahead without asking.
    if (copy && !retriedSilently.current && sameContent(copy.panel, panel)) {
      retriedSilently.current = true;
      goAhead({ action, change });
      return;
    }
    setConfirmation(null);
    setConflict({ action, change });
  };
  const saveExpecting = (expected: number | null) => {
    if (extras && onSaveExtras) void onSaveExtras(trimmed(draft.rows), trimmed(columns));
    else void onSave({ ...draft, name: draft.name.trim(), description: draft.description.trim(), rows: trimmed(draft.rows) }, expected).then(settle("save"));
  };
  const save = () => { if (!canSave) return; retriedSilently.current = false; saveExpecting(base); };
  // With no version, the panel was deleted elsewhere and not saved again: it is already gone.
  const remove = () => { retriedSilently.current = false; if (base === null) onClose(); else void onDelete(base).then(settle("delete")); };
  /** The user's choice to go ahead over the newer copy. */
  const confirmGoAhead = (current: Conflict) => { retriedSilently.current = false; goAhead(current); };
  /** Goes ahead over the newer copy: saves the draft or deletes after all. */
  const goAhead = (current: Conflict) => {
    const expected = savedCopy(current.change)?.version ?? null;
    setConflict(null);
    setBase(expected);
    if (current.action === "save") saveExpecting(expected);
    else if (expected === null) onClose();
    else void onDelete(expected).then(settle("delete"));
  };
  /** Gives up the draft: shows the newer copy, or leaves when there is none. */
  const giveUp = (current: Conflict) => {
    setConflict(null);
    const copy = savedCopy(current.change);
    if (!copy) { onClose(); return; }
    setBase(copy.version);
    setDraft(copy.panel);
    setSelected(null);
    onLoad?.(copy);
    requestAnimationFrame(() => backRef.current?.focus());
  };
  /** Back to the draft, with focus on the button that found the change. */
  const keepDraft = (current: Conflict) => {
    setConflict(null);
    const opener = openerOf(current.action);
    requestAnimationFrame(() => opener?.focus());
  };
  const conflictText = conflict && conflictWords(conflict, panel.name, builtin !== undefined);

  return <div className="view panel-editor">
    {confirmation && <ConfirmDialog
      title={confirmation === "delete" ? (extras ? `Remove the tiles added to ${panel.name}?` : builtin ? `Reset ${panel.name} to default?` : `Delete ${panel.name}?`) : "Discard unsaved changes?"}
      description={confirmation === "delete" ? (extras ? "The panel goes back to its keys alone." : builtin ? "The menu goes back to the way it came." : "Tiles on other panels that open it will say it no longer exists.") : "Your changes to this panel have not been saved."}
      action={confirmation === "delete" ? (extras ? "Remove tiles" : builtin ? "Reset to default" : "Delete panel") : "Discard changes"}
      busy={busy} error={error} onCancel={keepEditing} onConfirm={() => { if (confirmation === "delete") remove(); else onClose(); }}
    />}
    {conflict && conflictText && <ConfirmDialog title={conflictText.title} description={conflictText.description} action={conflictText.action}
      alternative={{ label: conflictText.alternative, onChoose: () => giveUp(conflict) }} destructive={conflict.action === "delete"}
      busy={busy} error={error} onCancel={() => keepDraft(conflict)} onConfirm={() => confirmGoAhead(conflict)} />}
    <div inert={confirmation !== null || conflict !== null || undefined}>
      <PageHeader title={panel.name} before={<Button ref={backRef} className="text-button panel-back" onClick={requestClose}><ChevronLeft size={18} aria-hidden="true" />All panels</Button>} description={<>{extras ? "Add rows of your own above the last row of keys, or columns beside them. The keys stay as they are; your tiles scan with them." : builtin ? (builtin.kind === "home" ? "Rearrange Home. Keep a Close tile, which ends scanning." : "Rearrange this built-in menu. Keep a Back or Close tile so it can be left.") : "Choose a tile to change what it says and does. Rows share their width between their tiles."}</>} action={
        <div className="panel-header-actions">
          {onExport && <Button className="secondary" disabled={busy || dirty} onClick={onExport}>{dirty ? "Save before exporting" : "Export panel"}</Button>}
          {onTry && <Button className="secondary" disabled={busy || dirty} title={dirty ? "Save first, then try" : "Open this panel in the scanner"} onClick={() => { onClearError?.(); void onTry(); }}><Play size={16} aria-hidden="true" />Try it</Button>}{extras
          ? <Button ref={deleteRef} className="secondary danger" disabled={busy || !extras.hasTiles} title={extras.hasTiles ? undefined : "No tiles added yet"} onClick={requestDelete}><Trash2 size={16} aria-hidden="true" />Remove tiles</Button>
          : builtin
          ? <Button ref={deleteRef} className="secondary" disabled={busy || !rearranged} title={rearranged ? undefined : "Not changed yet"} onClick={requestDelete}><RotateCcw size={16} aria-hidden="true" />Reset to default</Button>
          : <Button ref={deleteRef} className="secondary danger" disabled={busy} onClick={requestDelete}><Trash2 size={16} aria-hidden="true" />Delete panel</Button>}<Button ref={saveRef} className="primary" disabled={busy || !canSave} onClick={save}><Save size={16} aria-hidden="true" />{saveLabel}</Button></div>} />
      {/* Always present, so screen readers hear a problem appear. */}
      <p className="save-hint" role="status" data-empty={attention.length === 0 || undefined}>{attention.length > 0 && <Button className="text-button" onClick={attention[0].go}>{attention.length === 1 ? attention[0].label : `${attention.length} things need attention. Go to the first`}</Button>}</p>
      <ActionLibraryError library={library} />
      {error && !confirmation && !conflict && <FeedbackMessage>{error}</FeedbackMessage>}
      <div className="panel-editor-layout">
        <div className="panel-editor-main">
          <form ref={detailsRef} className="panel-fields" onSubmit={(event) => { event.preventDefault(); save(); }}>
            {named && <>
              <FormField label="Panel name" error={problems.name}>{(field) => <Input {...field} ref={nameRef} value={draft.name} onChange={(event) => update({ ...draft, name: event.target.value })} />}</FormField>
              <FormField label="Description" error={problems.description}>{(field) => <Input {...field} ref={descriptionRef} value={draft.description} placeholder="What this panel is for" onChange={(event) => update({ ...draft, description: event.target.value })} />}</FormField>
              <TypingPauseControl typing={typingDetails} />
            </>}
          </form>
          <section ref={rowsRef} tabIndex={-1} className="panel-grid-editor" aria-label="Tiles">
            <h2>As it will scan</h2>
            <p className="capability-note">{extras ? "Choose one of your tiles to change it, or a + to add one where it shows. Row tools sit beside the picture; labelled column tools sit below it." : "Choose a tile to change it, or a + to add one where it shows. Each row has its tools beside it."} Wide pictures scroll sideways while you edit.</p>
            {!builtin && !extras && !hasAWayOut(draft) && <p className="capability-note">This panel has no Back, Home or Close tile, so scanning adds a Back tile in a row of its own below it.</p>}
            {problems.rows && <p className="field-error">{problems.rows}</p>}
            {problems.columns && <p className="field-error">{problems.columns}</p>}
            {[...draft.rows.map((_, index) => [`row-${index}`, `Row ${index + 1}`]), ...columns.map((_, index) => [`column-${index}`, `Column ${index + 1}`])].map(([key, place]) => problems[key] && <p key={key} className="field-error">{place}: {problems[key]}</p>)}
            <PanelPicture panel={draft} fixed={extras?.fixed} columns={extras ? columns : undefined} theme={theme} accent={accent} title={extras ? extras.title : builtin ? panel.name : draft.name.trim() || panel.name} className="panel-picture-large panel-picture-editing" editing={{
              tile: (cell, place, colours) => {
                const here = selected?.column === place.column && selected?.row === place.row && selected?.cell === place.cell;
                const problem = problemOf(place);
                const where = `${place.column ? "Column" : "Row"} ${place.row + 1}, tile ${place.cell + 1}`;
                const colour = tileColors.find((candidate) => candidate.value === cell.color);
                // A coloured tile is drawn as the panel will draw it, in the panel theme's shade and text colour.
                return <Button id={tileId(place)} className="panel-editor-tile" data-selected={here || undefined} data-toolbar={toolbarAction(cell.action) || undefined} data-color={cell.color} data-invalid={problem ? true : undefined} style={cell.color ? { background: colours.tiles[cell.color], color: colours.text } : undefined} aria-pressed={here} aria-label={`${where}: ${cell.label.trim() || "no label"}, ${describeAction(cell.action, catalogue, panels)}${colour ? `, ${colour.label.toLowerCase()}` : ""}${problem ? `, ${problem}` : ""}`} onClick={() => choose(place)}><TileIcon cell={cell} catalogue={catalogue} />{cell.label.trim() || <em>No label</em>}</Button>;
              },
              rowEnd: (rowIndex) => draft.rows[rowIndex].length < maxTilesPerRow && addButton(addId(false, rowIndex), `Add tile to row ${rowIndex + 1}`, () => addTile(rowIndex)),
              columnEnd: (columnIndex) => columns[columnIndex].length < maxColumnTiles && addButton(addId(true, columnIndex), `Add tile to column ${columnIndex + 1}`, () => addColumnTile(columnIndex)),
              newRow: draft.rows.length < rowLimit && addButton(addId(false), "Add row", addRow, true),
              newColumn: extras !== undefined && columns.length < maxExtraColumns && addButton(addId(true), "Add column", addColumn),
              rowTools: (rowIndex) => <>
                <IconButton disabled={rowIndex === 0} label={`Move row ${rowIndex + 1} up`} onClick={() => moveRow(rowIndex, -1)}><ArrowUp size={16} /></IconButton>
                <IconButton disabled={rowIndex === draft.rows.length - 1} label={`Move row ${rowIndex + 1} down`} onClick={() => moveRow(rowIndex, 1)}><ArrowDown size={16} /></IconButton>
                <IconButton className="danger-icon" label={`Remove row ${rowIndex + 1}`} onClick={() => removeRow(rowIndex)}><Trash2 size={16} /></IconButton>
              </>,
              columnTools: (columnIndex) => <>
                <IconButton disabled={columnIndex === 0} label={`Move column ${columnIndex + 1} left`} onClick={() => moveColumn(columnIndex, -1)}><ArrowLeft size={16} /></IconButton>
                <IconButton disabled={columnIndex === columns.length - 1} label={`Move column ${columnIndex + 1} right`} onClick={() => moveColumn(columnIndex, 1)}><ArrowRight size={16} /></IconButton>
                <IconButton className="danger-icon" label={`Remove column ${columnIndex + 1}`} onClick={() => removeColumn(columnIndex)}><Trash2 size={16} /></IconButton>
              </>,
            }} />
            {extras && draft.rows.length === 0 && columns.length === 0 && <p className="capability-note">No tiles of your own yet. Choose Add row above the last row of keys, or the + beside the keys for a column, then give its tiles labels and actions.</p>}
          </section>
        </div>
        <aside className="panel-inspector" aria-label="Selected tile">
          {selected && current
            ? <TileInspector pick={pick} selection={selected} cell={current} library={library} panels={panels} self={draft.id} problem={problemOf(selected)} lines={selected.column ? columns : draft.rows} lineLimit={selected.column ? maxExtraColumns : rowLimit} tileLimit={selected.column ? maxColumnTiles : maxTilesPerRow}
              onChange={(cell) => setCell(selected, cell)} onAction={(action) => chooseAction(selected, current, action)} onMove={(direction) => moveTile(selected, direction)} onMoveTo={(target) => moveTileTo(selected, target)} onRemove={() => removeTile(selected)} />
            : <div className="panel-inspector-empty"><h2>No tile chosen</h2><p>Choose a tile on the left to change its label, width, colour and action, or a + to add one.</p></div>}
        </aside>
      </div>
    </div>
  </div>;
}

/** What the prompt says when a change found the saved copy changed first:
 *  plain words, and buttons that say what they do. */
function conflictWords({ action, change }: Conflict, name: string, menu: boolean) {
  const who = "Another app, or settings sync from one of your other computers,";
  const what = menu ? "menu" : "panel";
  if (change.kind === "deleted") return { title: `${name} was deleted`, description: `${who} deleted this ${what} while you were editing it. Save it again to keep your changes, or discard them.`, action: "Save it again", alternative: "Discard changes" };
  // Only a save meets this: putting back a menu already as shipped is done.
  if (change.kind === "reset") return { title: `${name} was reset to default`, description: `${who} put this menu back the way it came while you were editing it. Save your changes to rearrange it again, or load the menu as it came. Loading it loses your changes.`, action: "Save my changes", alternative: "Load default menu" };
  if (action === "delete") return { title: `${name} has changed`, description: `${who} changed this ${what} after you opened it. ${menu ? "Reset it" : "Delete it"} anyway, or load the newer copy to see the change.`, action: menu ? "Reset anyway" : "Delete anyway", alternative: "Load newer copy" };
  return { title: `${name} has changed`, description: `${who} saved a newer copy of this ${what} while you were editing it. Save your changes over it, or load the newer copy. Loading it loses your changes.`, action: "Save my changes", alternative: "Load newer copy" };
}

function TileInspector({ pick, selection, cell, library, panels, self, problem, lines, lineLimit, tileLimit, onChange, onAction: updateAction, onMove, onMoveTo, onRemove }: {
  pick: number; selection: Selection; cell: PanelCell; library: ActionLibrary; panels: CustomPanel[]; self: string; problem: string | null;
  /** The rows, or the columns when the tile is in one, and how many of each may exist. */
  lines: PanelCell[][]; lineLimit: number; tileLimit: number;
  onChange: (cell: PanelCell) => void; onAction: (action: PanelAction) => void; onMove: (direction: -1 | 1) => void; onMoveTo: (target: number | "new") => void; onRemove: () => void;
}) {
  const { catalogue } = library;
  const rowLength = lines[selection.row].length;
  const lineNoun = selection.column ? "column" : "row";
  const [query, setQuery] = useState("");
  // The button that opened the panel chooser, which focus returns to; null while it is closed.
  const [choosing, setChoosing] = useState<HTMLElement | null>(null);
  const ids = useId();
  // Switches pause while any of its text fields has focus: the label, the
  // keys, the text to type, and the action search. The key recorder needs
  // it most: a key a switch uses never reaches it while switches listen.
  const inspectorRef = useRef<HTMLDivElement>(null);
  const typing = useTypingPauseField({ field: self, fieldRef: inspectorRef });
  const [stepIndex, setStepIndex] = useState(0);
  // A newly chosen tile starts with an empty search; the inspector itself stays mounted so focus does.
  useEffect(() => { setQuery(""); setChoosing(null); setStepIndex(0); }, [pick]);
  const steps = cell.action.type === "sequence" ? cell.action.steps : [cell.action];
  const chained = steps.length > 1;
  const index = Math.min(stepIndex, steps.length - 1);
  const currentAction = steps[index];
  const selectStep = (next: number) => {
    setStepIndex(next);
    setQuery("");
  };
  const updateSteps = (next: PanelAction[], selected: number) => {
    updateAction(next.length === 1 ? next[0] : { type: "sequence", steps: next });
    selectStep(selected);
  };
  const onAction = (action: PanelAction) => {
    updateAction(chained ? { type: "sequence", steps: steps.map((step, i) => i === index ? action : step) } : action);
  };
  const moveStep = (target: number) => {
    const next = [...steps];
    next.splice(index, 1);
    next.splice(target, 0, currentAction);
    updateSteps(next, target);
  };
  const results = useMemo(() => {
    const matches = searchActions(catalogue, query);
    return chained ? matches.filter((entry) => canChain(entry.action)) : matches;
  }, [catalogue, query, chained]);
  const grouped = useMemo(() => {
    const groups = new Map<string, PanelActionEntry[]>();
    for (const entry of results) groups.set(entry.categoryLabel, [...(groups.get(entry.categoryLabel) ?? []), entry]);
    return [...groups.entries()];
  }, [results]);
  const chosenEntry = catalogue.find((entry) => entry.parameter?.kind === "panel" ? opensPanel(currentAction) : entry.parameter ? entry.action.type === currentAction.type : sameAction(entry.action, currentAction));
  const parameterProblem = actionProblem(currentAction, panels, self);
  const sequenceProblem = chained ? actionProblem(cell.action, panels, self) : null;
  const labelProblem = problem && !parameterProblem && !sequenceProblem ? problem : null;
  const recordKeys = (event: React.KeyboardEvent<HTMLInputElement>) => {
    // Tab on its own still moves focus, so the field never traps a keyboard user.
    if (event.key === "Tab" && !event.ctrlKey && !event.altKey && !event.metaKey) return;
    event.preventDefault();
    const keys = chordFromEvent(event);
    if (keys && currentAction.type === "key") onAction(keyAction(keys, currentAction.hold ? "hold" : currentAction.repeat ? "repeat" : "once"));
  };
  return <div ref={inspectorRef} className="tile-inspector">
    <h2>{selection.column ? "Column" : "Row"} {selection.row + 1}, tile {selection.cell + 1}</h2>
    <label className="field"><span>Label</span><Input value={cell.label} aria-invalid={labelProblem ? true : undefined} aria-describedby={labelProblem ? `${ids}-label-error` : undefined} onChange={(event) => onChange({ ...cell, label: event.target.value })} /></label>
    {labelProblem && <p id={`${ids}-label-error`} className="field-error">{labelProblem}</p>}
    <label className="field"><span>Width</span><Select value={cell.span} aria-label="Tile width" onChange={(event) => onChange({ ...cell, span: Number(event.target.value) })}>{Array.from({ length: maxSpan }, (_, index) => index + 1).map((span) => <option key={span} value={span}>{span === 1 ? "Normal" : `${span} tiles wide`}</option>)}</Select></label>
    <label className="field"><span>Colour</span><Select value={cell.color ?? ""} aria-label="Tile colour" onChange={(event) => onChange(withColor(cell, tileColors.find((colour) => colour.value === event.target.value)?.value))}><option value="">Default</option>{tileColors.map((colour) => <option key={colour.value} value={colour.value}>{colour.label}</option>)}</Select></label>
    <label className="field"><span>{selection.column ? "Column" : "Row"}</span><Select value={String(selection.row)} aria-label={`Move tile to ${lineNoun}`} onChange={(event) => { const value = event.target.value; if (value === "new") onMoveTo("new"); else if (Number(value) !== selection.row) onMoveTo(Number(value)); }}>
      {lines.map((line, index) => <option key={index} value={index} disabled={index !== selection.row && line.length >= tileLimit}>{selection.column ? "Column" : "Row"} {index + 1}{index === selection.row ? " (here)" : line.length >= tileLimit ? " (full)" : ""}</option>)}
      <option value="new" disabled={lines.length >= lineLimit}>New {lineNoun}{lines.length >= lineLimit ? " (no room)" : ""}</option>
    </Select></label>
    <div className="tile-inspector-actions">
      <IconButton disabled={selection.cell === 0} label={selection.column ? "Move tile up" : "Move tile left"} onClick={() => onMove(-1)}>{selection.column ? <ArrowUp size={18} /> : <ArrowLeft size={18} />}</IconButton>
      <IconButton disabled={selection.cell === rowLength - 1} label={selection.column ? "Move tile down" : "Move tile right"} onClick={() => onMove(1)}>{selection.column ? <ArrowDown size={18} /> : <ArrowRight size={18} />}</IconButton>
      <Button className="secondary danger" onClick={onRemove}><Trash2 size={16} aria-hidden="true" />Remove tile</Button>
    </div>
    <section className="tile-action" aria-labelledby={`${ids}-action`}>
      <h3 id={`${ids}-action`}>Action</h3>
      {chained && <label className="field"><span>Action to edit</span>
        <Select value={index} onChange={(event) => selectStep(Number(event.target.value))}>
          {steps.map((step, i) => <option key={i} value={i}>{i + 1}. {describeAction(step, catalogue, panels)}</option>)}
        </Select>
      </label>}
      <p className="tile-action-current" aria-live="polite">{describeAction(currentAction, catalogue, panels)}</p>
      {currentAction.type === "prediction" && <p className="capability-note">Shows one suggested word when word prediction is on. Only Prediction tiles count, from left to right and top to bottom. The scan skips empty tiles.</p>}
      {currentAction.type === "predictions" && <p className="capability-note">Opens suggested words on the Letters page when word prediction is on.</p>}
      {currentAction.type === "myPanels" && <p className="capability-note">Shown once you have made a panel.</p>}
      {currentAction.type === "key" && <label className="field"><span>Keys</span><Input className="key-recorder" placeholder="Select, then press the keys" value={currentAction.keys.map(friendlyKey).join(" + ")} readOnly aria-invalid={parameterProblem ? true : undefined} aria-describedby={parameterProblem ? `${ids}-parameter-error` : undefined} onKeyDown={recordKeys} /></label>}
      {!chained && currentAction.type === "key" && keysRepeat(currentAction.keys) && <Toggle label="Repeat this key" checked={currentAction.repeat === true} onChange={(repeat) => { if (currentAction.type === "key") onAction(keyAction(currentAction.keys, repeat ? "repeat" : "once")); }}
        note={{ about: "repeating this key", summary: "Keeps pressing the key until you press a switch.", detail: "It uses the key repeat timing in Settings, Input, and the Stop repeating setting in Mouse, Mouse pointer." }} />}
      {!chained && currentAction.type === "key" && canHoldKey(currentAction.keys) && <Toggle label="Hold this key" checked={currentAction.hold === true} onChange={(hold) => { if (currentAction.type === "key") onAction(keyAction(currentAction.keys, hold ? "hold" : "once")); }}
        note={{ about: "holding this key", summary: "Holds the key down until you use a switch.", detail: "For example, hold W to walk forward in a game. Scanning waits until you stop. Choose whether to stop on switch press or release under Mouse, Mouse pointer, Stop repeating." }} />}
      {currentAction.type === "text" && <label className="field"><span>Text to type</span><Textarea rows={3} value={currentAction.text} aria-invalid={parameterProblem ? true : undefined} aria-describedby={parameterProblem ? `${ids}-parameter-error` : undefined} onChange={(event) => onAction({ type: "text", text: event.target.value })} /></label>}
      {opensPanel(currentAction) && <div className="field"><span>Panel to open</span><Button className="secondary" aria-describedby={parameterProblem ? `${ids}-parameter-error` : undefined} disabled={catalogue.length === 0} aria-label={`Panel to open: ${openedPanelName(currentAction, catalogue, panels) ?? "none chosen"}. Change`} onClick={(event) => setChoosing(event.currentTarget)}>{openedPanelName(currentAction, catalogue, panels) ?? "Choose a panel"}</Button></div>}
      {choosing && <PanelChooser choices={panelChoices(catalogue)} customPanelIcon={customPanelIcon(catalogue)} panels={panels} self={self} current={currentAction} returnFocus={choosing} onCancel={() => setChoosing(null)} onChoose={(action) => { setChoosing(null); onAction(action); }} />}
      {parameterProblem && <p id={`${ids}-parameter-error`} className="field-error">{parameterProblem}</p>}
      {!parameterProblem && sequenceProblem && <p className="field-error">{sequenceProblem}</p>}
      <div className="tile-inspector-actions">
        {canChain(currentAction) && <Button className="secondary" disabled={steps.length >= maxSteps || Boolean(parameterProblem || sequenceProblem)} onClick={() => updateSteps([...steps, { type: "text", text: "" }], steps.length)}>Add action</Button>}
        {chained && <>
          <IconButton label="Move action up" disabled={index === 0} onClick={() => moveStep(index - 1)}><ArrowUp size={18} /></IconButton>
          <IconButton label="Move action down" disabled={index === steps.length - 1} onClick={() => moveStep(index + 1)}><ArrowDown size={18} /></IconButton>
          <Button className="secondary danger" onClick={() => updateSteps(steps.filter((_, i) => index !== i), Math.max(0, index - 1))}>Remove action</Button>
        </>}
      </div>
      <label className="field"><span>Change action</span><Input type="search" placeholder="Search actions, for example copy or volume" value={query} onChange={(event) => setQuery(event.target.value)} /></label>
      <div className="action-list" aria-label="Actions">
        {grouped.length === 0 && library.status !== "failed" && <p className="capability-note">{library.status === "loading" ? "The action library is loading." : "No actions match. Try another word."}</p>}
        {grouped.map(([category, entries]) => <div className="action-group" role="group" aria-label={category} key={category}><h4>{category}</h4>
          {entries.map((entry) => <Button key={entry.id} className="action-option" aria-pressed={chosenEntry?.id === entry.id} onClick={(event) => { if (entry.parameter?.kind === "panel") setChoosing(event.currentTarget); else onAction(entry.parameter && entry.action.type === currentAction.type ? currentAction : entry.action); }}><ActionIcon name={entry.icon} />{entry.name}{entry.needsPoint && <small>at the pointer</small>}</Button>)}
        </div>)}
      </div>
    </section>
    {/* Last, so appearing when a field is first used moves nothing else. */}
    <TypingPauseControl typing={typing} />
  </div>;
}
