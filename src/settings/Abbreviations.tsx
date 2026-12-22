import { useEffect, useRef, useState } from "react";
import { api } from "../api";
import { TypingPauseControl } from "../scanning/TypingPauseControl";
import { useTypingPauseField } from "../scanning/usePauseSwitchesForTyping";
import type { Abbreviation, AbbreviationAction, AbbreviationResult } from "../types";
import { Button, Input } from "../ui/controls";
import { ConfirmDialog, Dialog } from "../ui/Dialog";
import { ActionRow, FeedbackMessage, FormField } from "../ui/patterns";

export function Abbreviations({ disabled }: { disabled: boolean }) {
  const [open, setOpen] = useState(false);
  return <>
    <Button className="secondary" disabled={disabled} onClick={() => setOpen(true)}>Manage abbreviations</Button>
    {open && <AbbreviationList close={() => setOpen(false)} />}
  </>;
}

function AbbreviationList({ close }: { close: () => void }) {
  const [book, setBook] = useState<AbbreviationResult | null>(null);
  const [error, setError] = useState("");
  const [busy, setBusy] = useState(true);
  const [editing, setEditing] = useState<Abbreviation | "new" | null>(null);
  const [revision, setRevision] = useState(0);
  const add = useRef<HTMLButtonElement>(null);

  useEffect(() => {
    let live = true;
    void api.manageAbbreviations({ kind: "list" }).then(
      list => { if (live) setBook(list); },
      reason => { if (live) setError(String(reason)); },
    ).finally(() => { if (live) setBusy(false); });
    return () => { live = false; };
  }, [revision]);

  const refresh = () => {
    setBusy(true);
    setBook(null);
    setError("");
    setRevision(value => value + 1);
  };

  return <Dialog className="standard-dialog" aria-label="Abbreviations" onEscape={close}>
    <header><div><h2>Abbreviations</h2>
      <p>With Word prediction on, type a shortcut and select the first suggestion to replace it. For example, use brb for Be right back.</p>
      <p>If you are signed in, your shortcuts and their full text sync to your other computers.</p>
    </div></header>
    {error && <FeedbackMessage>{error}</FeedbackMessage>}
    {busy ? <p role="status">Loading abbreviations...</p> : book?.entries.map(entry =>
      <ActionRow key={entry.shortcut} aria-label={`Edit ${entry.shortcut} ${entry.text}`} title={entry.shortcut} description={entry.text} onClick={() => setEditing(entry)} />)}
    {book && <p>{book.entries.length} of {book.limits.maxEntries} abbreviations saved</p>}
    <footer>
      <Button ref={add} className="primary" disabled={!book || book.entries.length >= book.limits.maxEntries} onClick={() => setEditing("new")}>Add abbreviation</Button>
      <Button className="secondary" disabled={busy} onClick={refresh}>Reload list</Button>
      <Button className="secondary" onClick={close}>Done</Button>
    </footer>
    {editing && book && <AbbreviationEditor limits={book.limits} entry={editing === "new" ? null : editing} fallback={add.current}
      close={() => setEditing(null)} saved={() => { setEditing(null); refresh(); }} />}
  </Dialog>;
}

function AbbreviationEditor({ entry, limits, fallback, close, saved }: {
  limits: AbbreviationResult["limits"];
  entry: Abbreviation | null; fallback: HTMLElement | null; close: () => void; saved: () => void;
}) {
  const [shortcut, setShortcut] = useState(entry?.shortcut ?? "");
  const [text, setText] = useState(entry?.text ?? "");
  const [deleting, setDeleting] = useState(false);
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState("");
  const fieldRef = useRef<HTMLDivElement>(null);
  const typing = useTypingPauseField({ field: "abbreviation", fieldRef });
  const key = shortcut.trim();
  const shortcutTooLong = key.length > limits.maxShortcut;
  const textTooLong = Array.from(text).length > limits.maxText;
  const title = entry ? "Edit abbreviation" : "Add abbreviation";
  const change = async (action: AbbreviationAction) => {
    setBusy(true);
    setError("");
    try { await api.manageAbbreviations(action); saved(); }
    catch (reason) { setError(String(reason)); setBusy(false); }
  };
  return <Dialog className="standard-dialog" aria-label={title} fallbackFocus={fallback} onEscape={() => { if (!busy) close(); }}>
    <header><h2>{title}</h2></header>
    <div ref={fieldRef}>
      <FormField label="Shortcut" hint={`Use 1 to ${limits.maxShortcut} letters (A-Z) or digits. Capitals match too.`} error={shortcutTooLong ? "Shorten the shortcut to save it." : undefined}>{props =>
        <Input {...props} disabled={busy} value={shortcut} onChange={event => setShortcut(event.currentTarget.value)} />}</FormField>
      <FormField label="Full text" hint={`One line, up to ${limits.maxText} characters. Switchify PC adds a space.`} error={textTooLong ? "Shorten the full text to save it." : undefined}>{props =>
        <Input {...props} disabled={busy} value={text} onChange={event => setText(event.currentTarget.value)} />}</FormField>
      <TypingPauseControl typing={typing} />
    </div>
    {error && !deleting && <FeedbackMessage>{error}</FeedbackMessage>}
    <footer>
      {entry && <Button className="secondary danger" disabled={busy} onClick={() => { setError(""); setDeleting(true); }}>Delete</Button>}
      <Button className="secondary" disabled={busy} onClick={close}>Cancel</Button>
      <Button className="primary" disabled={busy || !key || !text.trim() || shortcutTooLong || textTooLong} onClick={() => void change(entry
        ? { kind: "update", shortcut: entry.shortcut, newShortcut: key, text, ifVersion: entry.version }
        : { kind: "create", shortcut: key, text })}>Save</Button>
    </footer>
    {deleting && entry && <ConfirmDialog title={`Delete ${entry.shortcut}?`} description={entry.text} action="Delete abbreviation"
      busy={busy} error={error} onCancel={() => { setDeleting(false); setError(""); }}
      onConfirm={() => void change({ kind: "delete", shortcut: entry.shortcut, ifVersion: entry.version })} />}
  </Dialog>;
}
