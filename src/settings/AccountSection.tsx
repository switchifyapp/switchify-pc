import { FeedbackMessage } from "../ui/patterns";
import { PageIcon } from "../ui/PageIcon";
import { useEffect, useId, useRef, useState, type FormEvent, type ReactNode } from "react";
import { CircleUserRound, LockKeyhole, MailCheck, RefreshCw, Trash2 } from "lucide-react";
import { api } from "../api";
import { Button, Input, StatusIcon } from "../ui/controls";
import type { AccountView, AppSettings, SyncView } from "../types";
import { Toggle } from "./controls";
import { useTypingPauseField } from "../scanning/usePauseSwitchesForTyping";
import { TypingPauseControl } from "../scanning/TypingPauseControl";

// The page names only the kinds of thing that sync. The full list, and what
// stays on this computer, is on the docs site's Account page.
const syncedContent = ["Panels", "Abbreviations"];
const syncedWithSwitches = ["Settings", "Switches", ...syncedContent];
const syncedWithoutSwitches = ["Settings", ...syncedContent];

type FocusTarget = "email" | "code" | "signOut" | "deleteAccount" | "keepAccount";
type Screen = "loading" | "unavailable" | "keychain" | "signedIn" | "google" | "pending" | "signedOut";

function screenOf(account: AccountView | null): Screen {
  if (!account) return "loading";
  if (!account.available) return "unavailable";
  if (account.keychainUnavailable) return "keychain";
  if (account.signedIn) return "signedIn";
  if (account.googlePending) return "google";
  return account.pendingEmail ? "pending" : "signedOut";
}

// A status band and grouped rows, as on the Mobile connection, so the page reads like the
// rest of the app.
function Band({ ok, icon, title, children, action }: { ok?: boolean; icon: ReactNode; title: ReactNode; children: ReactNode; action?: ReactNode }) {
  return <section className="connection-band account-band" aria-labelledby="account-title">
    <StatusIcon ok={ok}>{icon}</StatusIcon>
    <div><h2 id="account-title">{title}</h2>{children}</div>
    {action}
  </section>;
}

// What sync carries, as a row of chips under the sync status.
function SyncedChips({ syncSwitches = true }: { syncSwitches?: boolean }) {
  const labelId = useId();
  return <div className="sync-chips">
    <span id={labelId}>Syncs:</span>
    <ul aria-labelledby={labelId}>{(syncSwitches ? syncedWithSwitches : syncedWithoutSwitches).map((kind) => <li key={kind}>{kind}</li>)}</ul>
  </div>;
}

/** Leaves this computer's switches out of sync, for a computer with its own switch interface. */
function SyncSwitchesRow({ settings, onChange }: { settings: AppSettings; onChange: (next: AppSettings) => void }) {
  const headingId = useId();
  const noteId = useId();
  return <article data-setting="sync-switches">
    <StatusIcon><PageIcon page="switches" size={19} /></StatusIcon>
    <div><h3 id={headingId}>Sync switches</h3><p id={noteId}>Turn off if this computer has a different switch interface.</p></div>
    <Toggle labelledBy={headingId} describedBy={noteId} checked={settings.syncSwitches} onChange={(value) => onChange({ ...settings, syncSwitches: value })} />
  </article>;
}

/** Approves pairing from phones that prove they are signed into this account. */
function AccountPairingRow({ settings, onChange }: { settings: AppSettings; onChange: (next: AppSettings) => void }) {
  const headingId = useId();
  const noteId = useId();
  return <article data-setting="auto-approve">
    <StatusIcon><PageIcon page="mobile" size={19} /></StatusIcon>
    <div><h3 id={headingId}>Approve phones on this account automatically</h3><p id={noteId}>A phone signed in to this account pairs with this computer without comparing codes. Turn this off if other people share the account.</p></div>
    <Toggle labelledBy={headingId} describedBy={noteId} checked={settings.autoApproveAccountDevices} onChange={(value) => onChange({ ...settings, autoApproveAccountDevices: value })} />
  </article>;
}

export function AccountSection({ settings, onSettingsChange }: { settings?: AppSettings; onSettingsChange?: (next: AppSettings) => void } = {}) {
  const [account, setAccount] = useState<AccountView | null>(null);
  const [email, setEmail] = useState("");
  const [code, setCode] = useState("");
  // Where an error is shown: beside the control that failed, so it is seen
  // by whoever pressed it, not off screen at the bottom of the page.
  type ErrorPlace = "google" | "form" | "signOut" | "delete";
  const [actionError, setError] = useState<{ text: string; id: number; place: ErrorPlace } | null>(null);
  const [busy, setBusy] = useState(false);
  const [confirmDelete, setConfirmDelete] = useState(false);
  // Set only by the user's own actions, so opening the page never moves focus.
  const [focusNext, setFocusNext] = useState<FocusTarget | null>(null);
  const googleRef = useRef<HTMLButtonElement>(null);
  const cancelGoogleRef = useRef<HTMLButtonElement>(null);
  const emailRef = useRef<HTMLInputElement>(null);
  const codeRef = useRef<HTMLInputElement>(null);
  const signOutRef = useRef<HTMLButtonElement>(null);
  const deleteRef = useRef<HTMLButtonElement>(null);
  const keepRef = useRef<HTMLButtonElement>(null);
  const removeHeadingId = useId();
  const targets: Record<FocusTarget, () => HTMLElement | null> = {
    email: () => emailRef.current,
    code: () => codeRef.current,
    signOut: () => signOutRef.current,
    deleteAccount: () => deleteRef.current,
    keepAccount: () => keepRef.current,
  };

  useEffect(() => {
    let active = true;
    void api.account().then((view) => { if (active) setAccount(view); });
    const unlisten = api.onAccount((view) => setAccount(view));
    return () => { active = false; void unlisten.then((stop) => stop()); };
  }, []);

  // The backend can change screens on its own, e.g. a session rejected in the
  // middle of an action. Never carry a delete confirmation or a code into
  // another screen, and if the focused control vanished, focus the new
  // screen instead of leaving focus on the page. Focus that is still on a
  // control (such as the sidebar) is left alone.
  const keychainRef = useRef<HTMLParagraphElement>(null);
  const screen = screenOf(account);
  const previousScreen = useRef<Screen>(screen);
  // Switches pause while the email or code has focus. Both screens of
  // signing in are one field, so moving from the email to the code keeps
  // the pause, and a choice to keep switches on lasts for the whole sign-in.
  const formRef = useRef<HTMLFormElement>(null);
  const typing = useTypingPauseField({ field: screen === "pending" || screen === "signedOut" ? "sign-in" : null, fieldRef: formRef });
  useEffect(() => {
    const previous = previousScreen.current;
    previousScreen.current = screen;
    if (previous === screen) return;
    if (screen !== "signedIn") setConfirmDelete(false);
    if (screen !== "pending") setCode("");
    const active = document.activeElement;
    if (previous === "loading" || (active && active !== document.body)) return;
    const first: Partial<Record<Screen, () => HTMLElement | null>> = {
      signedOut: () => previous === "google" ? googleRef.current : emailRef.current,
      google: () => cancelGoogleRef.current,
      pending: () => codeRef.current,
      signedIn: () => signOutRef.current,
      keychain: () => keychainRef.current,
    };
    first[screen]?.()?.focus();
  }, [screen]);

  useEffect(() => {
    if (!focusNext) return;
    targets[focusNext]()?.focus();
    setFocusNext(null);
  });

  // Controls stay enabled while busy so focus is never dropped to the page;
  // repeated presses are ignored instead.
  const run = async (action: () => Promise<AccountView>, next: (view: AccountView) => FocusTarget | null, place: ErrorPlace = "form") => {
    if (busy) return false;
    setBusy(true);
    setError(null);
    try {
      const view = await action();
      setAccount(view);
      setFocusNext(next(view));
      return true;
    } catch (failure) {
      setError({ text: failure instanceof Error ? failure.message : String(failure), id: Date.now(), place });
      return false;
    } finally {
      setBusy(false);
    }
  };
  const afterSignOut = (view: AccountView): FocusTarget | null => view.signedIn ? null : "email";

  const requestCode = (event: FormEvent) => {
    event.preventDefault();
    if (!email.trim()) return;
    void run(() => api.requestSignInCode(email), () => "code").then((ok) => { if (ok) setCode(""); });
  };
  const verifyCode = (event: FormEvent) => {
    event.preventDefault();
    if (!code.trim()) return;
    void run(() => api.verifySignInCode(code), () => "signOut").then((ok) => { if (ok) setCode(""); });
  };

  if (!account) return <p className="setting-note">Loading…</p>;

  const error = actionError ?? (account.googleError && !busy
    ? { place: "google", text: account.googleError, id: "google" }
    : null);
  // Keyed by occurrence so the same message is announced again.
  // Off the signed-in screen (e.g. a session rejected mid-delete) the
  // failed control is gone, so the error joins the form that replaced it.
  const errorAt = (place: ErrorPlace) => error && (account.signedIn || error.place === "google" ? error.place : "form") === place && <FeedbackMessage key={error.id} variant="inline" className="field-error" id="account-error">{error.text}</FeedbackMessage>;
  const errorText = errorAt("form");
  const errorProps = { "aria-invalid": Boolean(errorText), "aria-describedby": errorText ? "account-error" : undefined };

  if (!account.available) {
    return <Band icon={<CircleUserRound size={26} />} title="Accounts are unavailable in this build"><p>This build was made without account support.</p></Band>;
  }

  if (account.keychainUnavailable) {
    return <Band ok={false} icon={<LockKeyhole size={26} />} title="Can't read your saved sign-in">
      <p ref={keychainRef} tabIndex={-1} role="status">Your saved sign-in can't be read because this computer's keychain is locked or unavailable. Unlock it, then open this page again.</p>
    </Band>;
  }

  if (account.signedIn) {
    return <div className="account-page">
      <Band ok icon={<CircleUserRound size={26} />} title={<span className="account-email">{account.email}</span>}
        action={<Button ref={signOutRef} className="secondary" aria-disabled={busy} onClick={() => void run(api.signOut, afterSignOut, "signOut")}>Sign out</Button>}>
        <p role="status">Signed in.</p>
        {errorAt("signOut")}
      </Band>
      <div className="status-list sync-card"><SyncRow />{settings && onSettingsChange && <SyncSwitchesRow settings={settings} onChange={onSettingsChange} />}<SyncedChips syncSwitches={settings?.syncSwitches ?? true} /></div>
      {settings && onSettingsChange && <div className="status-list"><AccountPairingRow settings={settings} onChange={onSettingsChange} /></div>}
      <section className="account-remove" aria-labelledby={removeHeadingId}>
        <h3 id={removeHeadingId}>Remove account</h3>
        {confirmDelete
          ? <div className="account-remove-confirm" role="group" aria-label="Confirm account deletion">
            <p>This deletes your account and its saved settings from every device. It cannot be undone.</p>
            {errorAt("delete")}
            <div className="privacy-choice">
              <Button className="primary danger" aria-disabled={busy} onClick={() => void run(api.deleteAccount, afterSignOut, "delete").then((ok) => { if (ok) setConfirmDelete(false); })}>Delete permanently</Button>
              <Button ref={keepRef} className="secondary" aria-disabled={busy} onClick={() => { if (busy) return; setError(null); setConfirmDelete(false); setFocusNext("deleteAccount"); }}>Keep account</Button>
            </div>
          </div>
          : <div className="account-remove-row">
            <p>Deletes your account and its saved settings from every device.</p>
            <Button ref={deleteRef} className="text-button danger-icon" aria-disabled={busy} onClick={() => { if (busy) return; setError(null); setConfirmDelete(true); setFocusNext("keepAccount"); }}><Trash2 size={18} aria-hidden="true" />Delete account…</Button>
          </div>}
      </section>
    </div>;
  }

  if (account.googlePending) {
    return <Band icon={<CircleUserRound size={26} />} title="Finish signing in with Google"
      action={<Button ref={cancelGoogleRef} className="secondary" onClick={() => {
        void api.cancelSignIn().then(setAccount).catch(() => setError({ text: "Could not cancel sign-in. Try again.", id: Date.now(), place: "form" }));
      }}>Cancel sign-in</Button>}>
      <p role="status">Choose your Google account in your browser, then return to Switchify PC.</p>
      {errorText}
    </Band>;
  }

  if (account.pendingEmail) {
    return <div className="account-page">
      <Band icon={<MailCheck size={26} />} title="Check your email">
        <p role="status">We sent a code to <strong>{account.pendingEmail}</strong>. It can take a minute to arrive.</p>
      </Band>
      <div className="status-list">
        <form ref={formRef} className="account-form" onSubmit={verifyCode} aria-busy={busy}>
          <label className="field"><span>Code from the email</span>
            <Input ref={codeRef} value={code} inputMode="numeric" autoComplete="one-time-code" maxLength={12} readOnly={busy}
              {...errorProps} onChange={(event) => setCode(event.target.value)} />
          </label>
          {errorText}
          <div className="privacy-choice">
            <Button className="primary" type="submit" aria-disabled={busy || !code.trim()}>Sign in</Button>
            <Button className="secondary" aria-disabled={busy} onClick={() => void run(api.cancelSignIn, () => "email")}>Use a different email</Button>
          </div>
          <TypingPauseControl typing={typing} />
        </form>
      </div>
    </div>;
  }

  return <div className="account-page">
    <Band icon={<CircleUserRound size={26} />} title="Sign in to sync your settings"
      action={<Button ref={googleRef} className="secondary" aria-disabled={busy}
        onClick={() => void run(api.signInWithGoogle, () => null, "google")}>Sign in with Google</Button>}>
      <p>Use Google in your browser or get a code by email.</p>
      {errorAt("google")}
    </Band>
    <div className="status-list">
      <form ref={formRef} className="account-form" onSubmit={requestCode} aria-busy={busy}>
        <label className="field"><span>Email</span>
          <Input ref={emailRef} type="email" value={email} autoComplete="email" maxLength={254} readOnly={busy}
            {...errorProps} onChange={(event) => setEmail(event.target.value)} />
        </label>
        {errorText}
        <div className="privacy-choice">
          <Button className="primary" type="submit" aria-disabled={busy || !email.trim()}>Email me a code</Button>
        </div>
        <TypingPauseControl typing={typing} />
      </form>
    </div>
    <div className="status-list sync-card"><SyncedChips syncSwitches={settings?.syncSwitches ?? true} /></div>
  </div>;
}

const syncText: Record<SyncView["status"], string> = {
  off: "Settings sync is starting.",
  syncing: "Syncing settings…",
  upToDate: "Settings are up to date.",
  needsChoice: "This computer and your account have different settings. Choose which to keep; the other is replaced.",
  updateRequired: "",
  error: "",
};

function syncOk(status: SyncView["status"]): boolean | undefined {
  if (status === "upToDate") return true;
  if (status === "error" || status === "updateRequired" || status === "needsChoice") return false;
  return undefined;
}

/** The settings sync row: status, last sync, Sync now or the first-sync choice. */
function SyncRow() {
  const [sync, setSync] = useState<SyncView | null>(null);
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState<string | null>(null);
  const syncNowRef = useRef<HTMLButtonElement>(null);
  const firstChoiceRef = useRef<HTMLButtonElement>(null);
  const restoreFocus = useRef(false);
  const previousStatus = useRef(sync?.status);

  useEffect(() => {
    let active = true;
    void api.settingsSync().then((view) => { if (active) setSync(view); });
    const unlisten = api.onSettingsSync((view) => setSync(view));
    return () => { active = false; void unlisten.then((stop) => stop()); };
  }, []);

  useEffect(() => {
    if (restoreFocus.current && sync?.status !== "needsChoice") {
      restoreFocus.current = false;
      syncNowRef.current?.focus();
    }
  });

  // Entering or leaving the choice swaps the buttons; if the focused one
  // went with them, focus the buttons that replaced it.
  useEffect(() => {
    const previous = previousStatus.current;
    previousStatus.current = sync?.status;
    if (!previous || previous === sync?.status) return;
    const active = document.activeElement;
    if (active && active !== document.body) return;
    (sync?.status === "needsChoice" ? firstChoiceRef : syncNowRef).current?.focus();
  }, [sync?.status]);

  const run = async (action: () => Promise<SyncView>, fromChoice = false) => {
    if (busy) return;
    setBusy(true);
    setError(null);
    try {
      restoreFocus.current = fromChoice;
      setSync(await action());
    } catch (failure) {
      setError(failure instanceof Error ? failure.message : String(failure));
    } finally {
      setBusy(false);
    }
  };

  const status = sync?.status ?? "off";
  const last = sync?.lastSyncedAt ? new Date(sync.lastSyncedAt).toLocaleString([], { dateStyle: "medium", timeStyle: "short" }) : null;
  const text = sync ? sync.message ?? syncText[status] : "Checking settings sync…";
  return <article className={status === "needsChoice" ? "sync-row stacked-row" : "sync-row"} aria-busy={busy || status === "syncing"}>
    <StatusIcon ok={sync ? syncOk(status) : undefined}><RefreshCw size={19} /></StatusIcon>
    <div>
      <h3>Settings sync</h3>
      {sync
        ? <p role="status">{text}{status === "upToDate" && last && <> Last synced {last}.</>}</p>
        : <p>{text}</p>}
      {error && <FeedbackMessage variant="inline" className="field-error">{error}</FeedbackMessage>}
    </div>
    {sync && (status === "needsChoice"
      ? <div className="privacy-choice row-actions" role="group" aria-label="Choose which settings to keep">
        <Button ref={firstChoiceRef} className="secondary" aria-disabled={busy} onClick={() => void run(() => api.resolveSettingsSync("cloud"), true)}>Use my account&apos;s settings</Button>
        <Button className="secondary" aria-disabled={busy} onClick={() => void run(() => api.resolveSettingsSync("local"), true)}>Keep this computer&apos;s settings</Button>
      </div>
      : <Button ref={syncNowRef} className="secondary" aria-disabled={busy || status === "syncing"} onClick={() => { if (status !== "syncing") void run(api.syncSettingsNow); }}>Sync now</Button>)}
  </article>;
}
