import { FeedbackMessage, PageHeader, SectionHeader, ActionRow } from "../ui/patterns";
import { PageIcon } from "../ui/PageIcon";
import { useEffect, useRef, useState, type ReactNode } from "react";
import { Plus } from "lucide-react";
import { Button } from "../ui/controls";
import { newTile } from "./actions";
import { ActionLibraryError, usePanelActions } from "./usePanelActions";
import { PanelPicture } from "./PanelPicture";
import { PanelEditor, type BuiltinEditing, type ExtrasEditing, type PanelChange } from "./PanelEditor";
import type { PanelsController } from "./usePanels";
import { scanPreferenceDefaults } from "../scanning/preferences";
import type { BuiltinPanelView, CustomPanel, EditorOutcome, PanelExtrasView, PanelTheme, TileColor } from "../types";

/** A first panel to build on: the two panels people open most, then Back and Close. */
export function starterPanel(existing: CustomPanel[]): CustomPanel {
  const taken = new Set(existing.map((panel) => panel.name.trim().toLowerCase()));
  let name = "New panel";
  for (let n = 2; taken.has(name.toLowerCase()); n++) name = `New panel ${n}`;
  return {
    id: crypto.randomUUID(),
    version: 1,
    name,
    description: "",
    rows: [
      [newTile("Keyboard", { type: "openPanel", panel: "keyboard" }), newTile("Mouse", { type: "openPanel", panel: "mouse" })],
      [newTile(), newTile("Close", { type: "close" })],
    ],
  };
}

export function tileCount(panel: CustomPanel) {
  return panel.rows.reduce((count, row) => count + row.length, 0);
}

/** What a native panel's row says about the tiles around its keys. */
export function extrasSummary(view: PanelExtrasView) {
  const count = (n: number, noun: string) => `${n} ${noun}${n === 1 ? "" : "s"}`;
  const parts = [view.rows.length > 0 && count(view.rows.length, "extra row"), view.columns.length > 0 && count(view.columns.length, "column")].filter((part): part is string => Boolean(part));
  return parts.length === 0 ? "keys only" : parts.join(" and ");
}

/** The rows below a native panel's keys, in the shape the editor edits. */
function extrasPanel(view: PanelExtrasView): CustomPanel {
  return { id: `extras-${view.target}`, version: 1, name: view.name, description: "", rows: view.rows };
}

/**
 * Where each built-in menu is reached from, so the page can list it under
 * the menu that opens it. Home lists every app menu; More clicks follows a
 * point and is also on the mouse panel's Speed and more page; Tabs sits inside Browser.
 */
const HOME_MENUS = ["navigation", "windows", "editing", "browser", "media", "zoom", "displays", "scanning"];
const POINT_MENUS = ["mouse"];
const INSIDE: Record<string, string> = { tabs: "browser", moveWindow: "windows" };
const ALSO: Record<string, string> = { mouse: "also on the mouse panel" };

/** A menu as shipped without the colours Home's tiles wear, as it scans with built-in colours off. */
export function plainPanel(panel: CustomPanel): CustomPanel {
  return { ...panel, rows: panel.rows.map((row) => row.map(({ color: _color, ...cell }) => cell)) };
}

/** When another app changed something, as the Panels page says it: today's time, or the date and time. */
export function changedByAnotherApp(atMs: number, now = new Date()) {
  const at = new Date(atMs);
  const today = at.toDateString() === now.toDateString();
  const time = at.toLocaleTimeString(undefined, { hour: "numeric", minute: "2-digit" });
  // No commas: the row's summary splits its parts at commas.
  const when = today ? `today at ${time}` : `on ${at.toLocaleDateString(undefined, { day: "numeric", month: "short" }).replace(/,/g, "")} at ${time}`;
  return `changed by another app ${when}`;
}

/** The small text under a built-in menu's name: its state, then where else it lives, then whether another app changed it. */
export function builtinSummary(menu: BuiltinPanelView, outsideAt?: number) {
  const state = menu.override ? "rearranged" : "not changed";
  const place = INSIDE[menu.kind] ? "in Browser" : ALSO[menu.kind] ?? null;
  const parts = [state, place, outsideAt === undefined ? null : changedByAnotherApp(outsideAt)].filter((part): part is string => part !== null);
  return parts.join(", ");
}

/** The summary as the row shows it: each part capitalised, with a dot between. */
function sentence(text: string) {
  return text.split(", ").map((part) => part.charAt(0).toUpperCase() + part.slice(1)).join(" · ");
}

export function PanelsView({ controller, theme, panelColors = scanPreferenceDefaults.panelColors, onDirtyChange, strip, alsoSee }: { controller: PanelsController; theme?: PanelTheme;
  /** Built-in panels wear their own colour; off, a menu as shipped is plain. */
  panelColors?: boolean; onDirtyChange: (dirty: boolean) => void; strip?: ReactNode; alsoSee?: ReactNode }) {
  const { panels, builtins, extras, outside, busy, error, clearError, create, save, remove, saveBuiltin, resetBuiltin, saveExtras, tryPanel, setEditing } = controller;
  const library = usePanelActions();
  const [open, setOpen] = useState<CustomPanel | null>(null);
  const [builtin, setBuiltin] = useState<BuiltinEditing | null>(null);
  const [accent, setAccent] = useState<TileColor | null>(null);
  const [extra, setExtra] = useState<ExtrasEditing | null>(null);
  // The card or row that opened the editor, found again by id once the list is back.
  const openerRef = useRef<string | null>(null);
  const importedCard = useRef<HTMLButtonElement>(null);
  const { imported, setImported, setTransfer } = controller;
  useEffect(() => {
    if (imported && importedCard.current) {
      importedCard.current.focus();
      setImported(null);
    }
  }, [imported, panels, setImported]);
  // Leaving the page by any route lets sync refresh the list again.
  useEffect(() => () => setEditing(false), [setEditing]);
  const openPanel = (panel: CustomPanel, opener: string | null) => { openerRef.current = opener; clearError(); setEditing(true); setBuiltin(null); setExtra(null); setOpen(panel); };
  /** A menu as the editor opens it: rearranged, or as shipped (plain when built-in colours are off), with the version a change expects. */
  const menuCopy = (menu: BuiltinPanelView) => ({ panel: menu.override ?? (panelColors ? menu.default : plainPanel(menu.default)), version: menu.override?.version ?? 0 });
  const openBuiltin = (menu: BuiltinPanelView) => { openerRef.current = `builtin-${menu.kind}`; clearError(); setEditing(true); const copy = menuCopy(menu); setBuiltin({ kind: menu.kind, version: copy.version }); setExtra(null); setOpen(copy.panel); setAccent(menu.color ?? null); };
  const openExtras = (view: PanelExtrasView) => { openerRef.current = `extras-${view.target}`; clearError(); setEditing(true); setBuiltin(null); setExtra({ revision: view.revision, target: view.target, title: view.title, fixed: view.fixed, columns: view.columns, hasTiles: view.rows.length > 0 || view.columns.length > 0 }); setOpen(extrasPanel(view)); setAccent(view.color ?? null); };
  const closePanel = () => {
    setEditing(false);
    setOpen(null);
    setBuiltin(null);
    setExtra(null);
    requestAnimationFrame(() => (document.querySelector<HTMLButtonElement>(`[data-opener="${openerRef.current ?? "new-panel"}"]`) ?? document.querySelector<HTMLButtonElement>('[data-opener="new-panel"]'))?.focus());
  };
  const createPanel = async () => {
    const panel = starterPanel(panels ?? []);
    const saved = await create(panel).then((result) => result.outcome === "done" ? result.list.find((candidate) => candidate.id === panel.id) ?? panel : null, () => null);
    if (saved === null) return;
    openPanel(saved, null);
  };
  /** Closes the editor once its change is made. When the saved copy changed
   *  first, resolves with how it is now, for the editor to ask about. */
  const settle = <T,>(now: (list: T) => PanelChange) => (result: EditorOutcome<T>): PanelChange | undefined => {
    switch (result.outcome) {
      case "done": closePanel(); return undefined;
      case "changed": return now(result.list);
      default: { const unhandled: never = result; return unhandled; }
    }
  };
  // A failed change shows its error in the editor, which stays open.
  const failed = () => undefined;
  const panelNow = (id: string) => (list: CustomPanel[]): PanelChange => {
    const panel = list.find((candidate) => candidate.id === id);
    return panel ? { kind: "changed", panel, version: panel.version } : { kind: "deleted" };
  };
  const menuNow = (kind: string) => (list: BuiltinPanelView[]): PanelChange => {
    const menu = list.find((candidate) => candidate.kind === kind);
    if (!menu) return { kind: "deleted" };
    const copy = menuCopy(menu);
    return menu.override ? { kind: "changed", ...copy } : { kind: "reset", panel: copy.panel };
  };
  const extrasDone = () => { closePanel(); return undefined; };
  if (open && extra) return <PanelEditor library={library} key={open.id} panel={open} panels={panels ?? []} theme={theme} accent={panelColors ? accent : null} busy={busy} error={error} extras={extra} onDirtyChange={onDirtyChange} onClearError={clearError} onClose={closePanel} onSave={(panel) => saveExtras(extra.target, panel.rows, extra.columns, extra.revision).then(extrasDone, failed)} onSaveExtras={(rows, columns) => saveExtras(extra.target, rows, columns, extra.revision).then(closePanel, () => undefined)} onDelete={() => saveExtras(extra.target, [], [], extra.revision).then(extrasDone, failed)} onTry={() => tryPanel({ kind: "native", panel: extra.target as "mouse" | "keyboard" }).then(() => undefined, () => undefined)} />;
  if (open && builtin) return <PanelEditor library={library} key={open.id} panel={open} panels={panels ?? []} theme={theme} accent={panelColors ? accent : null} busy={busy} error={error} builtin={builtin} onDirtyChange={onDirtyChange} onClearError={clearError} onClose={closePanel}
    onSave={(panel, expected) => saveBuiltin(builtin.kind, panel, expected ?? 0).then(settle(menuNow(builtin.kind)), failed)}
    onDelete={(expected) => resetBuiltin(builtin.kind, expected).then(settle(menuNow(builtin.kind)), failed)}
    onLoad={(copy) => { setBuiltin({ kind: builtin.kind, version: copy.version }); setOpen(copy.panel); }}
    onTry={() => tryPanel({ kind: "menu", menu: builtin.kind }).then(() => undefined, () => undefined)} />;
  if (open) return <PanelEditor library={library} key={open.id} panel={open} panels={panels ?? []} theme={theme} busy={busy} error={error} onDirtyChange={onDirtyChange} onClearError={clearError} onClose={closePanel}
    // No expected version: the panel was deleted meanwhile and the user chose to save it again.
    onSave={(panel, expected) => (expected === null ? create(panel) : save(panel, expected)).then(settle(panelNow(panel.id)), failed)}
    onDelete={(expected) => remove(open.id, expected).then(settle(panelNow(open.id)), failed)}
    onLoad={(copy) => setOpen(copy.panel)}
    onExport={() => setTransfer({ kind: "export", ids: [open.id] })}
    onTry={() => tryPanel({ kind: "panel", id: open.id }).then(() => undefined, () => undefined)} />;
  // The built-in menus and panels are a list, one row each, under the menu that opens them.
  const menu = (kind: string) => builtins.find((candidate) => candidate.kind === kind);
  const row = (id: string, name: string, summary: string, onClick: () => void) => <ActionRow className="menu-row" data-opener={id} onClick={onClick} aria-label={`${name}, ${summary}`} title={name} description={sentence(summary)} />;
  const builtinItem = (kind: string): ReactNode => {
    const view = menu(kind);
    if (!view) return null;
    const inside = builtins.filter((candidate) => INSIDE[candidate.kind] === kind);
    return <li key={kind}>
      {row(`builtin-${kind}`, view.name, builtinSummary(view, outside.menus[kind]), () => openBuiltin(view))}
      {inside.length > 0 && <ul className="menu-list-inside" aria-label={`Inside ${view.name}`}>{inside.map((child) => <li key={child.kind}>{row(`builtin-${child.kind}`, child.name, builtinSummary(child, outside.menus[child.kind]), () => openBuiltin(child))}</li>)}</ul>}
    </li>;
  };
  const extrasItem = (view: PanelExtrasView) => <li key={view.target}>{row(`extras-${view.target}`, view.name, [extrasSummary(view), outside.extras?.[view.target] === undefined ? null : changedByAnotherApp(outside.extras[view.target])].filter(Boolean).join(", "), () => openExtras(view))}</li>;
  // A menu inside another counts as placed only while its parent is there to list it under.
  const placed = new Set(["home", ...HOME_MENUS, ...POINT_MENUS, ...Object.keys(INSIDE).filter((kind) => menu(INSIDE[kind]))]);
  const unplaced = builtins.filter((candidate) => !placed.has(candidate.kind));
  const onHome = menu("home") !== undefined || extras.length > 0 || HOME_MENUS.some(menu);
  const afterPoint = POINT_MENUS.some(menu);
  return <div className="view">
    <PageHeader title="Panels" description="Panels of your own, which Home lists under My panels, then the built-in menus and panels." action={<Button data-opener="new-panel" className="primary" disabled={busy || panels === null} onClick={() => void createPanel()}><Plus size={16} />New panel</Button>} />
    {strip}
    {error && <FeedbackMessage>{error}</FeedbackMessage>}
    <ActionLibraryError library={library} />
    <section className="panel-group panel-group-yours" data-section="yours" data-setting="your-panels" aria-label="Your panels">
    <div className="panel-header-actions">
      <Button className="secondary" disabled={busy} onClick={() => setTransfer({ kind: "import", queued: false })}>Import panels</Button>
      {panels && panels.length > 0 && <Button className="secondary" disabled={busy} onClick={() => setTransfer({ kind: "export", ids: [] })}>Export panels</Button>}
    </div>
    {panels === null ? <p className="capability-note">Loading your panels...</p>
      : panels.length === 0 ? <section className="empty-state" aria-label="No panels yet"><PageIcon page="panels" size={32} /><h2>Your first panel starts here</h2><p>Put the actions you use together on one panel. Start with Keyboard, Mouse, Back and Close, then make it your own.</p><Button className="primary" disabled={busy} onClick={() => void createPanel()}>Create your first panel</Button></section>
      : <ul className="panel-grid" aria-label="Your panels">{panels.map((panel) => {
        const changed = outside.panels[panel.id] === undefined ? null : sentence(changedByAnotherApp(outside.panels[panel.id]));
        return <li key={panel.id}>
          <Button className="panel-card" ref={panel.id === imported ? importedCard : undefined} data-opener={panel.id} onClick={() => openPanel(panel, panel.id)} aria-label={`${panel.name}, ${tileCount(panel)} tiles${changed ? `, ${changed}` : ""}`}>
            <PanelPicture catalogue={library.catalogue} panel={panel} theme={theme} />
            <span className="panel-card-text"><strong>{panel.name}</strong><small>{panel.description.trim() || `${tileCount(panel)} ${tileCount(panel) === 1 ? "tile" : "tiles"}`}</small>{changed && <small className="panel-card-changed">{changed}</small>}</span>
          </Button>
        </li>;
      })}</ul>}
    </section>
    {(onHome || afterPoint || unplaced.length > 0) && <section className="panel-group" data-section="builtin" data-setting="builtin-menus" aria-labelledby="builtin-heading">
      <SectionHeader headingId="builtin-heading" title="Built-in menus and panels" />
      <div className="menu-lists">
        {onHome && <section>
          <h3 id="home-list-heading">On Home</h3>
          <ul className="menu-list" aria-labelledby="home-list-heading">
            {builtinItem("home")}
            {extras.map(extrasItem)}
            {HOME_MENUS.map(builtinItem)}
          </ul>
        </section>}
        {afterPoint && <section>
          <h3 id="point-list-heading">After choosing a point</h3>
          <ul className="menu-list" aria-labelledby="point-list-heading">
            {POINT_MENUS.map(builtinItem)}
          </ul>
        </section>}
        {unplaced.length > 0 && <section>
          <h3 id="other-list-heading">Other menus</h3>
          <ul className="menu-list" aria-labelledby="other-list-heading">{unplaced.map((view) => builtinItem(view.kind))}</ul>
        </section>}
      </div>
    </section>}
    {alsoSee}
  </div>;
}
