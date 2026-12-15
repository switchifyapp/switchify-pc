import { useCallback, useEffect, useRef, useState } from "react";
import { api, noOutsideChanges } from "../api";
import type { BuiltinPanelView, CustomPanel, EditorOutcome, OutsideChanges, PanelCell, PanelExtrasView, TrialTarget } from "../types";

/** Publishes the list an editor change brought back, whatever it came to. */
const listOf = <T,>(publish: (list: T) => void) => (result: EditorOutcome<T>) => publish(result.list);

type TransferRequest = { kind: "import"; queued: boolean } | { kind: "export"; ids: string[] };

/** The user's panels, kept current while settings sync changes them. A
 *  refresh never lands while an edit is open, which it would discard. */
export function usePanels() {
  const [transfer, setTransfer] = useState<TransferRequest | null>(null);
  const [editorOpen, setEditorOpen] = useState(false);
  const [imported, setImported] = useState<string | null>(null);
  const [panels, setPanels] = useState<CustomPanel[] | null>(null);
  const [builtins, setBuiltins] = useState<BuiltinPanelView[]>([]);
  const [extras, setExtras] = useState<PanelExtrasView[]>([]);
  const [outside, setOutside] = useState<OutsideChanges>(noOutsideChanges);
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState<string | null>(null);
  const editing = useRef(false);
  // A load that started before a save or a newer load is ignored, so a stale
  // list never overwrites a fresh one.
  const generation = useRef(0);
  // Marks load both with the page and on their own event; only the newest
  // fetch may land.
  const marksGeneration = useRef(0);
  const loadMarks = useCallback(() => {
    const mine = ++marksGeneration.current;
    void api.listOutsideChanges().then((changes) => { if (mine === marksGeneration.current) setOutside(changes); })
      // The marks are notes beside the panels; the page works without them,
      // and the next change or reload fetches them again.
      .catch(() => undefined);
  }, []);
  const load = useCallback(() => {
    const mine = ++generation.current;
    void api.listBuiltinPanels().then((list) => { if (mine === generation.current) setBuiltins(list); }).catch((reason) => { if (mine === generation.current) setError(String(reason)); });
    loadMarks();
    void api.listPanelExtras().then((list) => { if (mine === generation.current) setExtras(list); }).catch((reason) => { if (mine === generation.current) setError(String(reason)); });
    return api.listPanels().then((list) => { if (mine === generation.current) setPanels(list); }).catch((reason) => {
      if (mine !== generation.current) return;
      setError(String(reason));
      // A page that never loaded still offers New panel, with the error beside it.
      setPanels((current) => current ?? []);
    });
  }, [loadMarks]);
  useEffect(() => {
    void load();
    const stop = api.onPanelsChanged(() => { if (!editing.current) void load(); });
    // A mark lands just after the change it describes; fetch it on its own.
    const stopMarks = api.onOutsideChanges(loadMarks);
    return () => { void stop.then((unlisten) => unlisten()); void stopMarks.then((unlisten) => unlisten()); };
  }, [load, loadMarks]);
  // Stable, so the page's unmount cleanup runs once rather than on every render.
  const setEditing = useCallback((open: boolean) => { editing.current = open; setEditorOpen(open); if (!open) void load(); }, [load]);
  const run = async <T,>(operation: () => Promise<T>, publish: (result: T) => void) => {
    setBusy(true); setError(null);
    generation.current++;
    try { const result = await operation(); publish(result); return result; }
    catch (reason) { setError(String(reason)); throw reason; }
    finally { setBusy(false); }
  };
  return {
    panels,
    builtins,
    extras,
    /** When another app last changed each panel and menu that still stands as it left it. */
    outside,
    busy,
    error,
    clearError: () => setError(null),
    setEditing,
    editorOpen, transfer, setTransfer, imported, setImported,
    refresh: load,
    // The panel and menu changes pass the version the editor opened. Either
    // way the list comes back as it stands, so the page shows it.
    create: (panel: CustomPanel) => run(() => api.createPanel(panel), listOf(setPanels)),
    save: (panel: CustomPanel, expectedVersion: number) => run(() => api.savePanel(panel, expectedVersion), listOf(setPanels)),
    remove: (panelId: string, expectedVersion: number) => run(() => api.deletePanel(panelId, expectedVersion), listOf(setPanels)),
    saveBuiltin: (kind: string, panel: CustomPanel, expectedVersion: number) => run(() => api.saveBuiltinPanel(kind, panel, expectedVersion), listOf(setBuiltins)),
    resetBuiltin: (kind: string, expectedVersion: number) => run(() => api.resetBuiltinPanel(kind, expectedVersion), listOf(setBuiltins)),
    saveExtras: (target: string, rows: PanelCell[][], columns: PanelCell[][], expectedRevision?: string) => run(() => api.savePanelExtras(target, rows, columns, expectedRevision), setExtras),
    tryPanel: (target: TrialTarget) => run(() => api.tryPanel(target), () => undefined),
  };
}
export type PanelsController = ReturnType<typeof usePanels>;
