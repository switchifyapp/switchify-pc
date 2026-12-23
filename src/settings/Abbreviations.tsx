import { useEffect, useLayoutEffect, useRef, useState, type FormEvent, type ReactNode } from "react";
import { api } from "../api";
import { TypingPauseControl } from "../scanning/TypingPauseControl";
import { useTypingPauseField } from "../scanning/usePauseSwitchesForTyping";
import type { Abbreviation, AbbreviationAction, AbbreviationResult } from "../types";
import { Button, Input } from "../ui/controls";
import { ConfirmDialog, Dialog } from "../ui/Dialog";
import { ActionRow, FeedbackMessage, FormField, SectionHeader } from "../ui/patterns";

type Limits = AbbreviationResult["limits"];
type Draft = { shortcut: string; text: string };
/** Saves a draft. Resolves to why it was refused, or null once it is saved. */
type Submit = (draft: Draft) => Promise<string | null>;
type FieldName = keyof Draft;
/** How a change ended. `stale` means the abbreviation had changed elsewhere, and the list has been reloaded. */
type Outcome = { kind: "saved" } | { kind: "stale" } | { kind: "refused"; reason: string };
const refusal = (outcome: Outcome) => outcome.kind === "refused" ? outcome.reason : null;

/** The list is searchable once it is longer than this. */
const searchFrom = 7;
const empty: Draft = { shortcut: "", text: "" };

export function Abbreviations({ disabled }: { disabled: boolean }) {
  const [open, setOpen] = useState(false);
  return <>
    <Button className="secondary" disabled={disabled} onClick={() => setOpen(true)}>Manage abbreviations</Button>
    {open && <AbbreviationManager close={() => setOpen(false)} />}
  </>;
}

/** The backend keeps shortcuts in lowercase and in this order. */
function sorted(entries: readonly Abbreviation[]) {
  return [...entries].sort((a, b) => a.shortcut < b.shortcut ? -1 : a.shortcut > b.shortcut ? 1 : 0);
}

/** What stops a draft being saved, per field. Empty fields only count once saving was tried. */
function problems(draft: Draft, limits: Limits, taken: ReadonlySet<string>, tried: boolean): Partial<Record<FieldName, string>> {
  const key = draft.shortcut.trim();
  const length = Array.from(draft.text).length;
  return {
    shortcut: !key ? (tried ? "Enter a shortcut." : undefined)
      : !/^[a-z0-9]+$/i.test(key) ? "Use letters (A-Z) and digits only, with no spaces."
      : key.length > limits.maxShortcut ? `Shorten the shortcut to ${limits.maxShortcut} characters or fewer.`
      : taken.has(key.toLowerCase()) ? `${key.toLowerCase()} is already saved. Select it in the list to change it.`
      : undefined,
    text: !draft.text.trim() ? (tried ? "Enter the full text." : undefined)
      : length > limits.maxText ? `Shorten the full text to ${limits.maxText} characters or fewer. It has ${length}.`
      : undefined,
  };
}

function AbbreviationManager({ close }: { close: () => void }) {
  const [book, setBook] = useState<AbbreviationResult | null>(null);
  const [loadError, setLoadError] = useState("");
  const [status, setStatus] = useState("");
  const [editing, setEditing] = useState<Abbreviation | null>(null);
  const [deleting, setDeleting] = useState<{ busy: boolean; error: string } | null>(null);
  const [query, setQuery] = useState("");
  const saved = useRef<HTMLElement>(null);
  // Where focus goes once the list has been drawn again: a row, or the list when the row has gone.
  const focusNext = useRef<string | null>(null);

  // Counts changes made here, so a list that was asked for before one never replaces its result.
  const changes = useRef(0);
  const load = () => {
    const asked = changes.current;
    return api.manageAbbreviations({ kind: "list" }).then(
      (list) => {
        if (asked === changes.current) setBook(list);
        setLoadError("");
        return list;
      },
      (reason: unknown) => { setLoadError(String(reason)); return null; },
    );
  };
  useEffect(() => {
    // Another computer or app may have changed the list while this window was in the background.
    const refresh = () => void load();
    refresh();
    window.addEventListener("focus", refresh);
    return () => window.removeEventListener("focus", refresh);
  }, []);

  useLayoutEffect(() => {
    const shortcut = focusNext.current;
    if (shortcut === null) return;
    focusNext.current = null;
    (saved.current?.querySelector<HTMLElement>(`[data-shortcut="${shortcut}"]`) ?? saved.current)?.focus();
  });

  const entries = book?.entries ?? [];
  const limits = book?.limits;
  // The copy that was opened, so a save names the version the person saw.
  const open = editing && entries.some((entry) => entry.shortcut === editing.shortcut) ? editing : null;
  const needle = query.trim().toLowerCase();
  const shown = needle ? entries.filter((entry) => entry.shortcut.includes(needle) || entry.text.toLowerCase().includes(needle)) : entries;

  /** Runs a change and puts its result in the list. A refused change reloads the list, which may be why it was refused. */
  const change = async (action: Exclude<AbbreviationAction, { kind: "list" }>, done: string): Promise<Outcome> => {
    try {
      const result = await api.manageAbbreviations(action);
      changes.current += 1;
      const replaced = action.kind === "create" ? [] : [action.shortcut];
      setBook((current) => current && { ...current, entries: sorted([...current.entries.filter((entry) => !replaced.includes(entry.shortcut) && result.entries.every((kept) => kept.shortcut !== entry.shortcut)), ...result.entries]) });
      setStatus(done);
      return { kind: "saved" };
    } catch (reason) {
      const fresh = await load();
      if (action.kind !== "create" && fresh && fresh.entries.find((entry) => entry.shortcut === action.shortcut)?.version !== action.ifVersion) {
        setEditing(null);
        setDeleting(null);
        focusNext.current = action.shortcut;
        setStatus(`${action.shortcut} was changed somewhere else, so your change was not saved. The list now shows the latest.`);
        return { kind: "stale" };
      }
      return { kind: "refused", reason: String(reason) };
    }
  };

  const stopEditing = (shortcut: string) => {
    focusNext.current = shortcut;
    setEditing(null);
  };
  const remove = async (entry: Abbreviation) => {
    setDeleting({ busy: true, error: "" });
    const next = shown[shown.findIndex((other) => other.shortcut === entry.shortcut) + 1]?.shortcut ?? "";
    const outcome = await change({ kind: "delete", shortcut: entry.shortcut, ifVersion: entry.version }, `Deleted ${entry.shortcut}.`);
    if (outcome.kind === "refused") return setDeleting({ busy: false, error: outcome.reason });
    setDeleting(null);
    if (outcome.kind === "saved") stopEditing(next);
  };

  return <Dialog className="standard-dialog abbreviations-dialog" aria-label="Abbreviations" onEscape={close}>
    <header><div><h2>Abbreviations</h2>
      <p>Type a shortcut on the scanning keyboard, then select the first suggestion to type its full text. Word prediction must be on.</p>
    </div></header>
    <div>
      {loadError && <FeedbackMessage>{loadError} <Button className="secondary" onClick={() => void load()}>Reload list</Button></FeedbackMessage>}
      {!book && !loadError && <p role="status">Loading abbreviations…</p>}
      {limits && <>
        <section className="abbreviation-section" aria-label="Add an abbreviation">
          <SectionHeader level={3} title="Add an abbreviation" />
          {entries.length >= limits.maxEntries
            ? <p>You have saved all {limits.maxEntries} abbreviations. Delete one to add another.</p>
            : <AbbreviationFields limits={limits} taken={new Set(entries.map((entry) => entry.shortcut))} action="Add abbreviation" clearOnSave
              submit={async ({ shortcut, text }) => refusal(await change({ kind: "create", shortcut, text }, `Added ${shortcut.toLowerCase()}.`))} />}
        </section>
        <section ref={saved} tabIndex={-1} className="abbreviation-section" aria-label="Saved abbreviations">
          <SectionHeader level={3} title="Saved abbreviations" description={`${entries.length} of ${limits.maxEntries} saved`} />
          <FeedbackMessage tone="status" variant="inline">{status}</FeedbackMessage>
          {entries.length === 0 && <div className="empty-state"><h4>No abbreviations yet</h4>
            <p>Add a shortcut for something you type often, such as <strong>brb</strong> for <strong>Be right back</strong>.</p></div>}
          {entries.length >= searchFrom && <SearchAbbreviations query={query} onChange={setQuery} />}
          {entries.length > 0 && shown.length === 0 && <p>No abbreviation matches “{query.trim()}”.</p>}
          <ul className="abbreviation-list">{shown.map((entry) => <li key={entry.shortcut}>
            {open && entry.shortcut === open.shortcut
              ? <EditAbbreviation entry={open} limits={limits} taken={new Set(entries.map((other) => other.shortcut).filter((shortcut) => shortcut !== open.shortcut))}
                submit={async ({ shortcut, text }) => {
                  const newShortcut = shortcut.toLowerCase();
                  const outcome = await change({ kind: "update", shortcut: open.shortcut, newShortcut, text, ifVersion: open.version }, `Saved ${newShortcut}.`);
                  if (outcome.kind === "saved") stopEditing(newShortcut);
                  return refusal(outcome);
                }}
                cancel={() => stopEditing(entry.shortcut)} remove={() => setDeleting({ busy: false, error: "" })} />
              : <ActionRow data-shortcut={entry.shortcut} aria-label={`Edit ${entry.shortcut} ${entry.text}`} title={entry.shortcut} description={entry.text}
                onClick={() => { setStatus(""); setEditing(entry); }} />}
          </li>)}</ul>
        </section>
      </>}
    </div>
    <footer>
      <p className="setting-note">When you are signed in, abbreviations sync to your other computers.</p>
      <span />
      <Button className="primary" onClick={close}>Done</Button>
    </footer>
    {deleting && open && <ConfirmDialog title={`Delete ${open.shortcut}?`} description={open.text} action="Delete abbreviation"
      busy={deleting.busy} error={deleting.error} onCancel={() => setDeleting(null)} onConfirm={() => void remove(open)} />}
  </Dialog>;
}

function SearchAbbreviations({ query, onChange }: { query: string; onChange: (query: string) => void }) {
  const search = useRef<HTMLDivElement>(null);
  const typing = useTypingPauseField({ field: "abbreviation-search", fieldRef: search });
  return <div ref={search}>
    <FormField label="Search abbreviations">{(props) =>
      <Input {...props} type="search" value={query} onChange={(event) => onChange(event.currentTarget.value)} />}</FormField>
    <TypingPauseControl typing={typing} pausedMessage="Switches paused while you search." buttons={false} />
  </div>;
}

/** An abbreviation open for editing in its place in the list. Focus starts on the group, so a switch is not paused for typing until a field is chosen. */
function EditAbbreviation({ entry, limits, taken, submit, cancel, remove }: {
  entry: Abbreviation; limits: Limits; taken: ReadonlySet<string>; submit: Submit; cancel: () => void; remove: () => void;
}) {
  const group = useRef<HTMLDivElement>(null);
  useEffect(() => group.current?.focus(), []);
  return <div ref={group} tabIndex={-1} role="group" aria-label={`Edit ${entry.shortcut}`} className="abbreviation-editing">
    <AbbreviationFields limits={limits} taken={taken} initial={entry} action="Save" submit={submit}>
      <Button className="secondary" onClick={cancel}>Cancel</Button>
      <span />
      <Button className="secondary danger" onClick={remove}>Delete</Button>
    </AbbreviationFields>
  </div>;
}

/** The shortcut and full text of one abbreviation, checked as they are typed, with the action that saves them. */
function AbbreviationFields({ limits, taken, initial = empty, action, clearOnSave = false, submit, children }: {
  limits: Limits;
  /** Shortcuts other abbreviations already use. */
  taken: ReadonlySet<string>;
  initial?: Draft; action: string;
  /** Empty the fields after a save, ready for the next abbreviation. */
  clearOnSave?: boolean;
  submit: Submit; children?: ReactNode;
}) {
  const [draft, setDraft] = useState<Draft>({ shortcut: initial.shortcut, text: initial.text });
  const [tried, setTried] = useState(false);
  const [error, setError] = useState("");
  const form = useRef<HTMLFormElement>(null);
  // Each form says where switches stand beside its own fields, which a long list would otherwise push out of view.
  const typing = useTypingPauseField({ field: "abbreviation", fieldRef: form });
  // One save at a time. Nothing is disabled meanwhile, so focus stays where it is.
  const saving = useRef(false);
  const found = problems(draft, limits, taken, tried);
  const field = (name: FieldName) => form.current?.querySelector<HTMLInputElement>(`input[name="${name}"]`);

  const save = async (event: FormEvent) => {
    event.preventDefault();
    if (saving.current) return;
    const blocking = problems(draft, limits, taken, true);
    const invalid = (["shortcut", "text"] as const).find((name) => blocking[name]);
    if (invalid) {
      setTried(true);
      field(invalid)?.focus();
      return;
    }
    saving.current = true;
    setError("");
    const refused = await submit({ shortcut: draft.shortcut.trim(), text: draft.text });
    saving.current = false;
    if (refused) return setError(refused);
    if (!clearOnSave) return;
    setDraft(empty);
    setTried(false);
    // Someone typing carries on with the next shortcut. Focus on the button stays there, so switches are not paused again.
    if (form.current?.contains(document.activeElement) && document.activeElement instanceof HTMLInputElement) field("shortcut")?.focus();
  };

  return <form ref={form} className="abbreviation-form" noValidate onSubmit={(event) => void save(event)}>
    <div className="abbreviation-fields">
      <FormField label="Shortcut" hint={`Letters or digits, up to ${limits.maxShortcut}.`} error={found.shortcut}>{(props) =>
        <Input {...props} name="shortcut" autoComplete="off" autoCapitalize="none" spellCheck={false} value={draft.shortcut} onChange={(event) => setDraft({ ...draft, shortcut: event.currentTarget.value })} />}</FormField>
      <FormField label="Full text" hint={`Up to ${limits.maxText} characters. A space is typed after it.`} error={found.text}>{(props) =>
        <Input {...props} name="text" autoComplete="off" value={draft.text} onChange={(event) => setDraft({ ...draft, text: event.currentTarget.value })} />}</FormField>
    </div>
    {error && <FeedbackMessage>{error}</FeedbackMessage>}
    <TypingPauseControl typing={typing} />
    <div className="abbreviation-actions">
      <Button type="submit" className="primary">{action}</Button>
      {children}
    </div>
  </form>;
}
