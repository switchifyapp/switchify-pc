import { useEffect, useLayoutEffect, useRef, useState } from "react";
import { api } from "../api";
import type { CustomPanel, PanelActionEntry, PanelImportMode, PanelReview, PanelTheme } from "../types";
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
  | { kind: "review"; review: PanelReview; catalogue: PanelActionEntry[]; refreshed: boolean };

function TransferDialog({ request, controller, theme, onImported }: FileProps & { request: Request }) {
  const { setTransfer, panels, setImported, refresh } = controller;
  const choices = panels ?? [];
  const [mode, setMode] = useState<PanelImportMode>("copies");
  const updating = mode === "update";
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
  const review = (source: Request) => run(async () => {
    const catalogue = await api.panelActions();
    const result = source.kind === "import" ? await api.reviewPanelImport(source.queued) : await api.reviewPanelExport(source.ids);
    if (!result) setTransfer(null);
    else setStep({ kind: "review", review: result, catalogue, refreshed: false });
  });
  useEffect(() => {
    if (started.current) return;
    started.current = true;
    if (request.kind === "import" || request.ids.length) void review(request);
  }, [request]);
  useLayoutEffect(() => { if (!busy) cancel.current?.focus(); }, [busy, step]);
  const dismiss = () => {
    if (busy) return;
    if (step.kind !== "review") { setTransfer(null); return; }
    void run(async () => { await api.cancelPanelTransfer(step.review.token); setTransfer(null); });
  };
  const confirm = () => {
    if (step.kind !== "review") return;
    const { token, roots } = step.review;
    void run(async () => {
      if (importing) {
        const updated = await api.confirmPanelImport(token, mode);
        if (updated) { setMode("copies"); setStep({ ...step, review: updated, refreshed: true }); return; }
        const rootIndex = step.review.panels.findIndex((panel) => panel.id === roots[0]);
        setImported(updating ? step.review.matches[rootIndex]?.id ?? roots[0] : roots[0]);
        void refresh();
        onImported();
      } else if (!await api.savePanelExport(token)) {
        setStep(step);
        return;
      }
      setTransfer(null);
    });
  };
  const currentReview = step.kind === "review" ? step.review : null;
  const displayed = currentReview?.panels.map((panel, index) => updating
    ? { ...panel, name: currentReview.matches[index]?.name ?? currentReview.originalNames[index] }
    : panel) ?? [];
  return <Dialog className="panel-files" aria-labelledby="panel-file-title" initialFocus={cancel} onEscape={dismiss}>
    <header className="panel-header-actions">
      <h2 id="panel-file-title">{!importing && step.kind === "review" ? "Review panels to export" : title}</h2>
      <Button ref={cancel} className="secondary" disabled={busy} onClick={dismiss}>Cancel</Button>
    </header>
    {busy && <p role="status">Please wait...</p>}
    {step.kind === "error" && <FeedbackMessage>{step.message}</FeedbackMessage>}
    {step.kind === "choose" && <fieldset>
      <legend>Saved panels</legend>
      <Button className="secondary" onClick={() => setSelected(choices.map((panel) => panel.id))}>Select all</Button>
      {choices.map((panel) => <label key={panel.id}><Input type="checkbox" checked={ids.includes(panel.id)} onChange={(event) => setSelected(event.target.checked ? [...ids, panel.id] : ids.filter((id) => id !== panel.id))} />{panel.name}</label>)}
    </fieldset>}
    {step.kind === "review" && <>
      {step.refreshed && <FeedbackMessage>Your saved panels changed. Check the updated names and choose how to import again.</FeedbackMessage>}
      {importing ? <>
        <p>Check the tile actions before importing. Built-in links open this computer's menus.</p>
        {step.review.matches.some(Boolean) && <>
          <label><Input type="checkbox" checked={updating} onChange={(event) => setMode(event.target.checked ? "update" : "copies")} />Update existing panels</label>
          <p role="status">{updating
            ? "This replaces the tiles and descriptions of all panels with matching names, including linked panels. Your edits to those panels will be lost."
            : "Importing copies leaves your saved panels unchanged. Updates match by name, ignoring capital letters."}</p>
        </>}
        {!updating && step.review.copyLimit && <FeedbackMessage>{step.review.copyLimit}</FeedbackMessage>}
      </> : <p>This file is not encrypted. Check all panels, including linked panels, for private phrases and key combinations before sharing.</p>}
      {displayed.map((panel, index) => <section key={panel.id}>
        <h3>{panel.name}</h3>
        {importing && <p>{updating && step.review.matches[index] ? "Replace saved panel" : "Add new panel"}</p>}
        <p>{step.review.roots.includes(panel.id) ? "Selected" : "Included by a link"}</p>
        {panel.name !== step.review.originalNames[index] && <p>Name in file: {step.review.originalNames[index]}</p>}
        <InspectPanel panel={panel} theme={theme} catalogue={step.catalogue} panels={displayed} />
      </section>)}
    </>}
    <div className="panel-header-actions">
      {step.kind === "choose" && <Button className="primary" disabled={!ids.length} onClick={() => void review({ kind: "export", ids })}>Review export</Button>}
      {step.kind === "review" && <Button className="primary" disabled={!updating && !!step.review.copyLimit} onClick={confirm}>{!importing ? "Save as..." : updating ? "Confirm updates" : "Import copies"}</Button>}
    </div>
  </Dialog>;
}

function InspectPanel({ panel, theme, catalogue, panels }: { panel: CustomPanel; theme?: PanelTheme; catalogue: PanelActionEntry[]; panels: CustomPanel[] }) {
  return <>
    {panel.description && <p>{panel.description}</p>}
    <PanelPicture catalogue={catalogue} panel={panel} theme={theme} />
    <MoreOptions label="Tile actions" accessibleLabel={`Tile actions for ${panel.name}`}>
      <ol>{panel.rows.flat().map((cell, index) => <li key={index}>
        <strong>{cell.label}</strong>{cell.action.type === "sequence"
          ? <ol aria-label={`Actions for ${cell.label}`}>{cell.action.steps.map((step, position) =>
              <li key={position}>{describeAction(step, catalogue, panels)}</li>)}</ol>
          : `: ${describeAction(cell.action, catalogue, panels)}`}
      </li>)}</ol>
    </MoreOptions>
  </>;
}
