import { useEffect, useLayoutEffect, useRef, useState } from "react";
import { api } from "../api";
import type { CustomPanel, PanelActionEntry, PanelPreview, PanelTheme } from "../types";
import { Button, Input, MoreOptions } from "../ui/controls";
import { Dialog } from "../ui/Dialog";
import { FeedbackMessage } from "../ui/patterns";
import { describeAction } from "./actions";
import { PanelPicture } from "./PanelPicture";
import type { PanelsController } from "./usePanels";

type FileProps = { controller: PanelsController; theme?: PanelTheme; onImported: () => void };
type Request = NonNullable<PanelsController["transfer"]>;

export function PanelFiles({ blocked, ...props }: FileProps & { blocked: boolean }) {
  const { transfer, setTransfer, editorOpen, busy } = props.controller;
  const [wake, setWake] = useState(0);
  const [error, setError] = useState<string | null>(null);
  useEffect(() => {
    let active = true;
    const check = () => { if (active) setWake((previous) => previous + 1); };
    let unsubscribe: (() => void) | undefined;
    void api.onPanelFileOpen(check).then((stop) => {
      if (!active) { stop(); return; }
      unsubscribe = stop;
      check();
    }, (reason) => { if (active) setError(String(reason)); });
    return () => { active = false; unsubscribe?.(); };
  }, []);
  const waiting = blocked || editorOpen || busy || transfer !== null;
  useEffect(() => {
    if (waiting || !wake) return;
    let active = true;
    const show = () => {
      if (document.querySelector("[data-dialog-backdrop]")) {
        observer.observe(document.body, { childList: true });
        return;
      }
      observer.disconnect();
      setTransfer((current) => current ?? { kind: "import", queued: true });
    };
    const observer = new MutationObserver(show);
    void api.panelFilePending().then((pending) => {
      if (!active) return;
      setError(null);
      if (pending) show();
    }).catch((reason) => { if (active) setError(String(reason)); });
    return () => { active = false; observer.disconnect(); };
  }, [waiting, wake, setTransfer]);
  if (transfer) return <TransferDialog {...props} request={transfer} />;
  return error && <FeedbackMessage>{error}</FeedbackMessage>;
}

type Step = { kind: "choose" } | { kind: "working" } | { kind: "error"; message: string }
  | { kind: "preview"; preview: PanelPreview; catalogue: PanelActionEntry[]; refreshed: boolean };

function TransferDialog({ request, controller, theme, onImported }: FileProps & { request: Request }) {
  const { setTransfer, panels, setImported, refresh } = controller;
  const choices = panels ?? [];
  const [selected, setSelected] = useState<string[]>([]);
  const ids = selected.filter((id) => choices.some((panel) => panel.id === id));
  const [step, setStep] = useState<Step>(request.kind === "export" && !request.ids.length ? { kind: "choose" } : { kind: "working" });
  const cancel = useRef<HTMLButtonElement>(null);
  const started = useRef(false);
  const importing = request.kind === "import";
  const busy = step.kind === "working";
  const title = importing ? "Review panels to import" : "Choose panels to export";
  const run = async (operation: () => Promise<void>) => {
    setStep({ kind: "working" });
    try { await operation(); }
    catch (reason) { setStep({ kind: "error", message: String(reason) }); }
  };
  const preview = (source: Request) => run(async () => {
    const catalogue = source.kind === "import" ? await api.panelActions() : [];
    const result = source.kind === "import" ? await api.previewPanelImport(source.queued) : await api.previewPanelExport(source.ids);
    if (!result) setTransfer(null);
    else setStep({ kind: "preview", preview: result, catalogue, refreshed: false });
  });
  useEffect(() => {
    if (started.current) return;
    started.current = true;
    if (request.kind === "import" || request.ids.length) void preview(request);
  }, [request]);
  useLayoutEffect(() => { if (!busy) cancel.current?.focus(); }, [busy, step]);
  const dismiss = () => {
    if (busy) return;
    if (step.kind !== "preview") { setTransfer(null); return; }
    void run(async () => { await api.cancelPanelTransfer(step.preview.token); setTransfer(null); });
  };
  const confirm = () => {
    if (step.kind !== "preview") return;
    const { token, roots } = step.preview;
    void run(async () => {
      if (importing) {
        const updated = await api.confirmPanelImport(token);
        if (updated) { setStep({ ...step, preview: updated, refreshed: true }); return; }
        setImported(roots[0]);
        void refresh();
        onImported();
      } else if (!await api.savePanelExport(token)) {
        setStep(step);
        return;
      }
      setTransfer(null);
    });
  };
  return <Dialog className="panel-files" aria-labelledby="panel-file-title" initialFocus={cancel} onEscape={dismiss}>
    <header className="panel-header-actions">
      <h2 id="panel-file-title">{!importing && step.kind === "preview" ? "Review panels to export" : title}</h2>
      <Button ref={cancel} className="secondary" disabled={busy} onClick={dismiss}>Cancel</Button>
    </header>
    {busy && <p role="status">Please wait...</p>}
    {step.kind === "error" && <FeedbackMessage>{step.message}</FeedbackMessage>}
    {step.kind === "choose" && <fieldset>
      <legend>Saved panels</legend>
      <Button className="secondary" onClick={() => setSelected(choices.map((panel) => panel.id))}>Select all</Button>
      {choices.map((panel) => <label key={panel.id}><Input type="checkbox" checked={ids.includes(panel.id)} onChange={(event) => setSelected(event.target.checked ? [...ids, panel.id] : ids.filter((id) => id !== panel.id))} />{panel.name}</label>)}
    </fieldset>}
    {step.kind === "preview" && <>
      {step.refreshed && <FeedbackMessage>Your saved panels changed. Check the updated names before importing.</FeedbackMessage>}
      <p>{importing ? "These panels will be added as copies. Check the tile actions before importing. Built-in links open this computer's menus." : "This file is not encrypted. Check all panels, including linked panels, for private phrases and key combinations before sharing."}</p>
      {step.preview.panels.map((panel, index) => <section key={panel.id}>
        <h3>{panel.name}</h3>
        <p>{step.preview.roots.includes(panel.id) ? "Selected" : "Included by a link"}</p>
        {panel.name !== step.preview.originalNames[index] && <p>Name in file: {step.preview.originalNames[index]}</p>}
        {importing && <InspectPanel panel={panel} theme={theme} catalogue={step.catalogue} panels={step.preview.panels} />}
      </section>)}
    </>}
    <div className="panel-header-actions">
      {step.kind === "choose" && <Button className="primary" disabled={!ids.length} onClick={() => void preview({ kind: "export", ids })}>Review export</Button>}
      {step.kind === "preview" && <Button className="primary" onClick={confirm}>{importing ? "Import copies" : "Save as..."}</Button>}
    </div>
  </Dialog>;
}

function InspectPanel({ panel, theme, catalogue, panels }: { panel: CustomPanel; theme?: PanelTheme; catalogue: PanelActionEntry[]; panels: CustomPanel[] }) {
  return <>
    {panel.description && <p>{panel.description}</p>}
    <PanelPicture panel={panel} theme={theme} />
    <MoreOptions label="Tile actions" accessibleLabel={`Tile actions for ${panel.name}`}>
      <ol>{panel.rows.flat().map((cell, index) => <li key={index}><strong>{cell.label}</strong>: {describeAction(cell.action, catalogue, panels)}</li>)}</ol>
    </MoreOptions>
  </>;
}
