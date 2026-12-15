import { FeedbackMessage, WebLink } from "../ui/patterns";
import { externalUrls } from "../externalUrls";
import { useEffect, useRef, useState } from "react";
import { api, hasBackend } from "../api";
import { Check, KeyRound } from "lucide-react";
import type { AppState, LicenceView } from "../types";
import { Button, Textarea } from "../ui/controls";
import { SettingGroup, SettingNote } from "./controls";
import { BuyLicence } from "../licensing/BuyLicence";

export function LicenceSection({ state }: { state: AppState }) {
  const [updated, setUpdated] = useState<LicenceView | null>(null);
  const [key, setKey] = useState("");
  const [error, setError] = useState<string | null>(null);
  const [busy, setBusy] = useState(false);
  const [confirm, setConfirm] = useState(false);
  const [confirmTransfer, setConfirmTransfer] = useState(false);
  const [recoveryPaused, setRecoveryPaused] = useState(false);
  const scope = useRef<HTMLDivElement>(null);
  const fileInput = useRef<HTMLInputElement>(null);
  const highlighted = useRef<HTMLButtonElement | null>(null);
  const view = updated ?? state.licence;
  const locked = view?.configured && (view.locked ?? ["expired", "unavailable", "lease_expired", "revoked", "deactivated"].includes(view.status));
  useEffect(() => { setUpdated(null); }, [state.licence]);
  useEffect(() => {
    if (!locked || recoveryPaused || !hasBackend()) return;
    void api.setLicenceRecovery(true);
    // Automatic scanning stays inside the licence page, without native mouse
    // or keyboard injection. Any configured local switch selects the focus.
    const onKeyDown = (event: KeyboardEvent) => {
      if (event.key === "Tab") setRecoveryPaused(true);
    };
    window.addEventListener("keydown", onKeyDown);
    let index = -1;
    const timer = window.setInterval(() => {
      const buttons = Array.from(scope.current?.querySelectorAll<HTMLButtonElement>("button:not(:disabled)") ?? []);
      if (!buttons.length) return;
      index = (index + 1) % buttons.length;
      highlighted.current = buttons[index];
      buttons[index].focus();
    }, 1500);
    let alive = true;
    const stop = api.onLicenceRecoverySelect(() => { if (alive) highlighted.current?.click(); });
    return () => {
      alive = false;
      window.clearInterval(timer);
      window.removeEventListener("keydown", onKeyDown);
      highlighted.current = null;
      void stop.then((unlisten) => unlisten()).catch(() => undefined);
      void api.setLicenceRecovery(false);
    };
  }, [locked, recoveryPaused]);
  const run = async (action: () => Promise<LicenceView>) => {
    setBusy(true); setError(null);
    try {
      const next = await action();
      setUpdated(next); setKey(""); setConfirm(false); setConfirmTransfer(false);
    } catch (e) { setError(String(e)); }
    finally { setBusy(false); }
  };
  return <SettingGroup id="settings-licence" section="licence" setting="licence" title="Licence" description="Your purchase and trial on this computer">
    <div className="licence-panel" ref={scope} onPointerDownCapture={() => setRecoveryPaused(true)} onFocusCapture={(event) => {
      if (event.target.matches("textarea,input,select")) setRecoveryPaused(true);
    }}>
      <div className="licence-status" data-licensed={view?.status === "licensed"}>
        {view?.status === "licensed" ? <Check aria-hidden="true" /> : <KeyRound aria-hidden="true" />}
        <div>
          <p role="status">{view?.message ?? "Licensing is not enabled in this build."}</p>
          {view?.licenceId && <p className="licence-id">Licence ID: {view.licenceId}</p>}
        </div>
      </div>
      {view?.lastCheckedAt != null && <p className="licence-supporting">Last checked: {new Date(view.lastCheckedAt * 1000).toLocaleDateString()}</p>}
      {view?.offlineDaysRemaining != null && <p className="licence-supporting">Offline allowance: {view.offlineDaysRemaining} {view.offlineDaysRemaining === 1 ? "day" : "days"} remaining.</p>}
      {(view?.licenceId || view?.canTransfer) && <Button disabled={busy} onClick={() => void run(api.checkLicence)}>Check licence now</Button>}
      {view?.canTransfer && <div className="licence-notice">{confirmTransfer ? <>
        <p>Move this licence here? The previous computer loses access when it next checks online or its offline allowance ends. You can replace an active computer twice in 30 days.</p>
        <Button disabled={busy} onClick={() => void run(api.transferLicence)}>Confirm move</Button>
        <Button disabled={busy} onClick={() => setConfirmTransfer(false)}>Cancel move</Button>
      </> : <Button disabled={busy} onClick={() => setConfirmTransfer(true)}>Move licence here</Button>}</div>}
      {view?.storageWarning && <p className="licence-notice">Your licence storage is unavailable or its backup needs updating. Unlock your keychain and try Check licence now. Your current offline allowance is unchanged.</p>}
      {locked && <div className="licence-notice"><SettingNote about="choosing buttons with a switch" summary="A saved local switch chooses the highlighted button."
        detail="The buttons here are highlighted in turn. Copy your key first, then choose Paste and activate. Using the mouse, the Tab key or the key field pauses this; choose Resume automatic button scanning to use your switch again." /></div>}
      {locked && recoveryPaused && <Button onClick={() => setRecoveryPaused(false)}>Resume automatic button scanning</Button>}
      {view?.configured && <>
        {/* Once a licence is active the page's job is done: no key entry until it is removed. */}
        {view.status !== "licensed" && <div className="licence-activation">
          <div>
            <h3>Activate your licence</h3>
            <p className="licence-supporting">Already bought from a reseller? Copy the key from your order and choose Paste and activate. If you lost the key, contact the seller with your order number. You do not need to buy again.</p>
            <p className="licence-supporting">Activate one computer online, without a Switchify account. Each successful check allows up to 30 days offline.</p>
          </div>
          <div className="licence-key-field">
            <label htmlFor="licence-key">Licence key</label>
            <Textarea id="licence-key" rows={4} value={key} maxLength={2048} spellCheck={false} autoComplete="off" onChange={(e) => setKey(e.target.value)} />
          </div>
          <div className="licence-actions">
            <Button className={key.trim() ? "primary" : "secondary"} disabled={busy || !key.trim()} onClick={() => void run(() => api.redeemLicence(key))}>Activate key</Button>
            <Button className={key.trim() ? "secondary" : "primary"} disabled={busy} onClick={() => void run(api.pasteLicence)}>Paste and activate</Button>
          </div>
          <div className="licence-import">
            <p className="licence-supporting">Have your key saved in a text file?</p>
            <Button disabled={busy} onClick={() => fileInput.current?.click()}>Import licence file</Button>
          </div>
          <BuyLicence />
        </div>}
        {view.status !== "licensed" && <input ref={fileInput} aria-label="Licence file" type="file" accept=".txt,.licence" hidden disabled={busy} onChange={(e) => {
          const file = e.target.files?.[0];
          e.target.value = "";
          if (!file) return;
          if (file.size > 4096) { setError("This licence file is too large."); return; }
          void file.text().then((text) => run(() => api.redeemLicence(text))).catch(() => setError("Could not read this licence file."));
        }} />}
        {view.status === "licensed" && <div className="licence-removal">{confirm ? <>
          <p>Connect to the internet to deactivate this computer and free its place. This does not refund your purchase or restart your trial.</p>
          <div className="licence-actions">
            <Button className="secondary danger" disabled={busy} onClick={() => void run(api.removeLicence)}>Remove key</Button>
            <Button disabled={busy} onClick={() => setConfirm(false)}>Keep key</Button>
          </div>
        </> : <Button className="text-button" disabled={busy} onClick={() => setConfirm(true)}>Remove licence from this computer</Button>}</div>}
      </>}
      {error && <FeedbackMessage>{error}</FeedbackMessage>}
      <p className="licence-supporting">For a lost key or help entering one, contact <WebLink href={externalUrls.supportEmail}>info@theswitchify.app</WebLink>.</p>
    </div>
  </SettingGroup>;
}
