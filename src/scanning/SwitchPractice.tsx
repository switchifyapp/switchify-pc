import { Dialog } from "../ui/Dialog";
import { FeedbackMessage } from "../ui/patterns";
import { Button, Select } from "../ui/controls";
import { useEffect, useRef, useState } from "react";
import { api, hasBackend } from "../api";
import { actionLabel } from "./useSwitches";
import type { PracticeView } from "../types";
import { SettingNote } from "../settings/controls";

/** Whether this window can run practice, which needs the Tauri backend. */
export const practiceAvailable = hasBackend;

/**
 * A safe practice session in the backend: real switch input moves a highlight
 * among blocks, and nothing reaches other apps. Practice ends when the owner
 * unmounts, so leaving a page or setup step never leaves input captured.
 */
export function usePractice({ onClosed }: { onClosed?: () => void } = {}) {
  const [open, setOpen] = useState(false);
  const [view, setView] = useState<PracticeView | null>(null);
  const [error, setError] = useState<string | null>(null);
  const [pending, setPending] = useState(false);
  const request = useRef(0);
  const closed = useRef(onClosed);
  closed.current = onClosed;
  useEffect(() => () => { request.current++; if (practiceAvailable()) void api.endSwitchPractice().catch(() => {}); }, []);
  const close = async () => {
    const id = ++request.current; setPending(true);
    try { await api.endSwitchPractice(); if (id === request.current) { setOpen(false); setView(null); closed.current?.(); } }
    catch (e) { if (id === request.current) setError(String(e)); }
    finally { if (id === request.current) setPending(false); }
  };
  useEffect(() => {
    if (!open) return;
    let alive = true;
    let polling = false;
    const timer = window.setInterval(() => {
      if (polling) return;
      polling = true;
      void api.switchPractice().then(async v => { if (alive) { setView(v); if (!v.active) { await close(); } } }).catch(async e => {
        if (alive) {
          setError(`Practice feedback is unavailable. Ending the test safely. ${String(e)}`);
          await close();
        }
      }).finally(() => { polling = false; });
    }, 100);
    return () => { alive = false; window.clearInterval(timer); };
  }, [open]);
  const begin = async (remote: boolean) => {
    const id = ++request.current;
    setError(null); setPending(true);
    try {
      const next = await api.beginSwitchPractice(remote);
      if (id !== request.current) { await api.endSwitchPractice(); return; }
      setView(next); setOpen(true);
    } catch (e) { if (id === request.current) setError(String(e)); }
    finally { if (id === request.current) setPending(false); }
  };
  return { open, view, error, pending, begin, close };
}

/** A practice session and the controls for it. */
export type Practice = ReturnType<typeof usePractice>;

export function practiceInstructions(automatic: boolean | undefined) {
  return automatic
    ? "Use Select to start. The highlight moves by itself at your menu scan rate; use Select again to choose a block."
    : "Use Select to start, Next and Previous to move among the blocks, then Select to choose one.";
}

export function SwitchPractice({ disabled = false, hasLocal = true, hasAndroid = true }: { disabled?: boolean; hasLocal?: boolean; hasAndroid?: boolean }) {
  const [preferAndroid, setPreferAndroid] = useState(false);
  const remote = hasAndroid && (!hasLocal || preferAndroid);
  const trigger = useRef<HTMLButtonElement>(null);
  const restoreFocus = useRef(false);
  const { open, view, error, pending, begin, close } = usePractice({ onClosed: () => { restoreFocus.current = true; } });
  useEffect(() => { if (!open && !pending && restoreFocus.current) { restoreFocus.current = false; trigger.current?.focus(); } }, [open, pending]);
  const highlighted = view?.blocks.filter(block => block.selected).map(block => block.label).join(", ");
  return <div className="switch-practice-entry" data-section="practice" data-setting="practice">
    <p>Try your saved switches safely.</p>
    <label>Test source <Select aria-label="Test source" value={remote ? "remote" : "local"} disabled={open || pending || disabled} onChange={e => setPreferAndroid(e.target.value === "remote")}><option value="local" disabled={!hasLocal}>Switches on this computer</option><option value="remote" disabled={!hasAndroid}>Switches from Android</option></Select></label>
    <Button ref={trigger} type="button" className="secondary" disabled={pending || disabled || !(remote ? hasAndroid : hasLocal) || !practiceAvailable()} onClick={() => void begin(remote)}>Test switches</Button>
    {!open && error && <FeedbackMessage>{error}</FeedbackMessage>}
    {open && <Dialog className="switch-practice-dialog" aria-labelledby="practice-title" onEscape={() => { if (!pending) void close(); }}>
      <h2 id="practice-title">Safe switch practice</h2>
      <p>{practiceInstructions(view?.automatic)} Nothing here clicks, types or changes settings.</p>
      <SettingNote about="stopping practice" summary="Escape or hold any switch to stop."
        detail="Exit practice stops it too. Practice also stops by itself when Switchify loses focus, when a phone you are testing disconnects, or after two minutes. Your PC Switches session stops when practice ends." />
      <p role="status" aria-live="polite">{view?.message ?? "Starting practice…"}</p>
      <p>{view?.source} · {view?.input ? `Last input: ${view.input}` : "No input received yet"}{view?.action && ` · ${actionLabel(view.action)}`} · Completed: {view?.completed ?? 0}</p>
      <ul className="switch-practice-blocks" aria-label="Practice blocks">
        {(view?.blocks ?? []).map(block => <li key={block.id} data-selected={block.selected}>{block.label}</li>)}
      </ul>
      <p aria-live="polite">Highlighted: {highlighted || "None — use Select to start"}</p>
      {error && <FeedbackMessage>{error}</FeedbackMessage>}
      <div className="switch-practice-buttons"><Button type="button" className="primary" disabled={pending} onClick={() => void close()}>Exit practice</Button></div>
    </Dialog>}
  </div>;
}
