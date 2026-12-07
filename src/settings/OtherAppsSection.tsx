import { useEffect, useState } from "react";
import { api } from "../api";
import { useOpenUrl } from "../ui/useOpenUrl";
import { Button, Textarea } from "../ui/controls";
import { FeedbackMessage, FormField } from "../ui/patterns";
import type { AppSettings, CommandLineToolChange, CommandLineToolView, PlatformCapabilities } from "../types";
import { SettingGroup, SettingNote, Toggle, type NoteProps, type SettingsUpdate } from "./controls";

export const assistantSetupGuideUrl = "https://pc.theswitchify.app/using/other-apps/";

export const assistantSetupMessage = "Install the Switchify PC skill from https://pc.theswitchify.app/skills/switchify-panels/SKILL.md";

const allowNote: NoteProps = {
  about: "other apps editing panels",
  summary: "Other apps on this computer can see and change your panels.",
  detail: "Such an app could be an AI agent your therapist or teacher uses. It can see your panels and the text on them, make new panels, change them, delete them and rearrange the built-in menus. Other apps use the switchify command-line tool. Changes sync to your other computers like your own. This setting stays on this computer, and the Panels page shows which panels another app changed.",
};

const toolAbout = "the command-line tool";

/** What the setting says about the command-line tool once it is known. */
function toolNote(tool: CommandLineToolView, platform: PlatformCapabilities["platform"]): NoteProps {
  if (!tool.included) return { summary: "This copy of Switchify PC does not include the command-line tool." };
  switch (tool.installed) {
    case "byApp": {
      const summary = "Terminals you open from now on can run switchify.";
      return platform === "macos" ? { about: toolAbout, summary, detail: "If yours can't find it, add ~/.local/bin to your PATH." } : { summary };
    }
    case "outside": return { about: toolAbout, summary: "The Switchify PC folder is already on your PATH.", detail: "Terminals can run switchify. Switchify PC didn't add it, so it leaves it there. To take it away, edit your PATH yourself." };
    case "no": return { about: toolAbout, summary: "Lets a terminal or an AI agent run switchify.", detail: `${platform === "macos" ? "Adds a link to it in ~/.local/bin" : "Adds the Switchify PC folder to your PATH"}. No administrator needed.` };
    default: {
      const unhandled: never = tool.installed;
      return unhandled;
    }
  }
}

/** Lets other apps edit panels through the switchify command-line tool, and puts the tool where a terminal finds it. */
export function OtherAppsSection({ settings, update, platform }: { settings: AppSettings; update: SettingsUpdate; platform: PlatformCapabilities["platform"] }) {
  const guide = useOpenUrl(assistantSetupGuideUrl);
  const [copyState, setCopyState] = useState<"idle" | "copying" | "copied" | "failed">("idle");
  const copySetup = async () => {
    setCopyState("copying");
    try { await api.copyText(assistantSetupMessage); setCopyState("copied"); }
    catch { setCopyState("failed"); }
  };
  const [tool, setTool] = useState<CommandLineToolView | null>(null);
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState<string | null>(null);
  useEffect(() => {
    let live = true;
    void api.getCommandLineTool().then((view) => { if (live) setTool(view); }, (reason) => { if (live) setError(String(reason)); });
    return () => { live = false; };
  }, []);
  const change = (next: CommandLineToolChange) => {
    setBusy(true); setError(null);
    api.setCommandLineTool(next).then(setTool, (reason) => setError(String(reason))).finally(() => setBusy(false));
  };
  // Until the tool is known, say it is being checked, unless checking failed: the error says so.
  const note = !tool ? (error ? null : { summary: "Checking for the command-line tool..." }) : toolNote(tool, platform);
  return <>
    <SettingGroup section="other-apps" setting="other-apps" title="Other apps" description="Let other apps, such as an AI agent, build and change your panels.">
      <Toggle label="Let other apps edit my panels" checked={settings.otherAppsEditPanels} onChange={(value) => update("otherAppsEditPanels", value)} note={allowNote} />
      {settings.otherAppsEditPanels && tool && !tool.reachable && <FeedbackMessage>Other apps can't reach Switchify PC at the moment. Quit Switchify PC and open it again.</FeedbackMessage>}
    </SettingGroup>
    <SettingGroup section="other-apps" title="Command-line tool" description="The switchify command reads and changes panels while Switchify PC is running. To see how, run switchify help in a terminal.">
      {/* A PATH entry added outside Switchify PC is the user's to take away, so it has no button. */}
      {tool?.included && tool.installed !== "outside" && <div><Button className="secondary" type="button" disabled={busy} onClick={() => change(tool.installed === "byApp" ? "remove" : "add")}>{tool.installed === "byApp" ? (platform === "macos" ? "Remove the link" : "Remove from PATH") : (platform === "macos" ? "Add the link" : "Add to PATH")}</Button></div>}
      {note && <SettingNote {...note} />}
      {error && <FeedbackMessage>{error}</FeedbackMessage>}
    </SettingGroup>
    <SettingGroup section="other-apps" title="Set up an AI assistant" description="Ask for changes in your own words, such as adding arrow keys and Tab to your keyboard, making those keys repeat, or creating a panel with your most-used phrases.">
      <ol className="setting-note">
        <li>Turn on Let other apps edit my panels above.</li>
        <li>Choose {platform === "macos" ? "Add the link" : "Add to PATH"} above if the tool is not already added.{platform === "windows" && " Restart an assistant or terminal that was already open afterwards."}</li>
        <li>Copy this message and paste it into your assistant. Follow its installation guidance, then start a new session if it needs one to load the skill.</li>
      </ol>
      <FormField label="Message for your assistant">{(props) => <Textarea {...props} readOnly rows={3} value={assistantSetupMessage} />}</FormField>
      <div><Button className="secondary" disabled={copyState === "copying"} onClick={() => void copySetup()}>Copy setup message</Button></div>
      {copyState === "copied" && <FeedbackMessage tone="status">Copied. Paste the message into your assistant.</FeedbackMessage>}
      {copyState === "failed" && <FeedbackMessage>Could not copy the message. Select and copy the text above, or try again.</FeedbackMessage>}
      <SettingNote about="choosing an assistant" summary="Use an assistant that can run commands on this computer."
        detail="It must be able to install skills and run commands as the same user. A chat-only assistant cannot change your panels. Keep Switchify PC open while it works. Installing the skill does not turn on the permission above; you can turn that permission off anytime." />
      <p className="setting-note"><a href={assistantSetupGuideUrl} target="_blank" rel="noreferrer" onClick={(event) => { event.preventDefault(); if (!guide.busy) void guide.open(); }}>Read the assistant setup guide</a></p>
      {guide.failed && <FeedbackMessage>Could not open the guide in your browser. Try again when your browser is available.</FeedbackMessage>}
    </SettingGroup>
  </>;
}
