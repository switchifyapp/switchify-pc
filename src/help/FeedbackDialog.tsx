import { useEffect, useRef, useState } from "react";
import { X } from "lucide-react";
import { api } from "../api";
import contract from "../settings/settingsContract.json";
import type { FeedbackKind, TelemetryState } from "../types";
import { Button, IconButton, Input, Select, Textarea } from "../ui/controls";
import { Dialog } from "../ui/Dialog";
import { FeedbackMessage, FormField } from "../ui/patterns";

/** The kinds of feedback, in menu order, as on Android. */
const feedbackKinds: readonly { kind: FeedbackKind; label: string; description: string }[] = [
  { kind: "bugReport", label: "Bug report", description: "Something is not working as it should." },
  { kind: "featureRequest", label: "Feature request", description: "Something new you would like Switchify PC to do." },
  { kind: "suggestion", label: "Suggestion", description: "An idea to make something better." },
  { kind: "other", label: "Other", description: "Anything else you want to tell us." },
];

const isFeedbackKind = (value: string): value is FeedbackKind => feedbackKinds.some((entry) => entry.kind === value);

type Progress = { step: "editing"; error: string | null } | { step: "sending" } | { step: "sent" };

/** Why sending is blocked by the diagnostics choice, or null when it is not. */
function consentBlock(telemetry: TelemetryState): string | null {
  if (!telemetry.available) return "Feedback cannot be sent from this build.";
  if (telemetry.consent !== "enabled") return "Feedback is sent with anonymous diagnostics, so they need to be on. This also sends anonymous error reports, which you can turn off in Settings, Privacy.";
  return null;
}

export function FeedbackDialog({ telemetry, busy, shareDiagnostics, onClose, returnFocus }: { telemetry: TelemetryState; busy: boolean; shareDiagnostics: () => void; onClose: () => void; returnFocus: HTMLElement | null }) {
  const [kind, setKind] = useState<FeedbackKind>("suggestion");
  const [message, setMessage] = useState("");
  const [email, setEmail] = useState("");
  const [progress, setProgress] = useState<Progress>({ step: "editing", error: null });
  const doneRef = useRef<HTMLButtonElement>(null);
  const messageRef = useRef<HTMLTextAreaElement>(null);
  const sendRef = useRef<HTMLButtonElement>(null);
  const wasBlocked = useRef(false);
  const dialogRef = useRef<HTMLElement>(null);
  const blocked = consentBlock(telemetry);
  const sending = progress.step === "sending";
  const description = feedbackKinds.find((entry) => entry.kind === kind)?.description;

  const send = async () => {
    setProgress({ step: "sending" });
    try {
      await api.sendFeedback({ kind, message: message.trim(), contactEmail: email.trim() || null });
      setProgress({ step: "sent" });
    } catch (reason) {
      setProgress({ step: "editing", error: String(reason) });
    }
  };

  const close = () => { if (!sending) onClose(); };
  // A stray press beside the dialog must not throw away a written message or email.
  const pressBackdrop = () => { if (progress.step === "sent" || (message.trim() === "" && email.trim() === "")) close(); };

  // Focus would fall back to the top of the dialog when the focused control
  // goes away or is disabled, so a scanning user would start over. Move it to
  // the next useful control instead: Done once sent, Send again after a
  // failure, and the message or Send once diagnostics are turned on here.
  useEffect(() => {
    if (progress.step === "sent") doneRef.current?.focus();
    else if (progress.step === "editing" && progress.error) sendRef.current?.focus();
  }, [progress]);
  useEffect(() => {
    // Only when focus was lost with the button, not if the user moved on.
    const lost = document.activeElement === document.body || document.activeElement === dialogRef.current;
    if (wasBlocked.current && blocked === null && lost) (message.trim() === "" ? messageRef : sendRef).current?.focus();
    wasBlocked.current = blocked !== null;
  }, [blocked, message]);

  return <Dialog className="feedback-dialog" aria-labelledby="feedback-title" aria-describedby="feedback-intro" dialogRef={dialogRef} returnFocus={returnFocus} onEscape={close} onBackdropPress={pressBackdrop}>
    {progress.step === "sent" ? <>
      <header><div><h2 id="feedback-title">Thank you</h2><p id="feedback-intro" role="status">Your feedback has been sent.</p></div></header>
      <footer><span /><Button ref={doneRef} className="primary" onClick={onClose}>Done</Button></footer>
    </> : <>
      <header><div><h2 id="feedback-title">Send feedback</h2><p id="feedback-intro">Tell us what is working, what is not, and what you would like next.</p></div><IconButton label="Close" disabled={sending} onClick={close}><X size={18} /></IconButton></header>
      {blocked && <div className="feedback-consent">
        <FeedbackMessage tone="status">{blocked}</FeedbackMessage>
        {telemetry.available && <Button className="secondary" disabled={busy} onClick={shareDiagnostics}>Share diagnostics</Button>}
      </div>}
      {progress.step === "editing" && progress.error && <FeedbackMessage>{progress.error}</FeedbackMessage>}
      <FormField label="Type" hint={description}>{(field) => <Select {...field} value={kind} disabled={sending} onChange={(event) => { if (isFeedbackKind(event.target.value)) setKind(event.target.value); }}>
        {feedbackKinds.map((entry) => <option key={entry.kind} value={entry.kind}>{entry.label}</option>)}
      </Select>}</FormField>
      <FormField label="Your feedback">{(field) => <Textarea {...field} ref={messageRef} rows={6} maxLength={contract.feedback.maxMessageChars} value={message} disabled={sending} onChange={(event) => setMessage(event.target.value)} />}</FormField>
      <FormField label="Email (optional)" hint="Only used if we need to reply to you.">{(field) => <Input {...field} type="email" autoComplete="email" maxLength={contract.feedback.maxEmailChars} value={email} disabled={sending} onChange={(event) => setEmail(event.target.value)} />}</FormField>
      <p className="setting-note">The type, your message and email, the app version, whether you use Windows or a Mac, and an anonymous ID are sent to Sentry.</p>
      <footer><span /><Button className="secondary" disabled={sending} onClick={close}>Cancel</Button><Button ref={sendRef} className="primary" disabled={blocked !== null || sending || message.trim() === ""} onClick={() => void send()}>{sending ? "Sending…" : "Send feedback"}</Button></footer>
    </>}
  </Dialog>;
}
