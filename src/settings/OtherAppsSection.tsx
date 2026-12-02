import { useEffect, useState } from "react";
import { api } from "../api";
import { Button } from "../ui/controls";
import { FeedbackMessage } from "../ui/patterns";
import type { AppSettings, CommandLineToolChange, CommandLineToolView, PlatformCapabilities } from "../types";
import { SettingGroup, Toggle, type SettingsUpdate } from "./controls";

const allowNote = "Other apps on this computer, such as an AI agent your therapist or teacher uses, can see your panels and the text on them, make new panels, change them, delete them and rearrange the built-in menus. They use the switchify command-line tool. Changes sync to your other computers like your own. This setting stays on this computer, and the Panels page shows which panels another app changed.";

/** Lets other apps edit panels through the switchify command-line tool, and puts the tool where a terminal finds it. */
export function OtherAppsSection({ settings, update, platform }: { settings: AppSettings; update: SettingsUpdate; platform: PlatformCapabilities["platform"] }) {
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
  const toolNote = !tool ? (error ? null : "Checking for the command-line tool...")
    : !tool.included ? "This copy of Switchify PC does not include the command-line tool."
    : tool.installed ? `Terminals you open from now on can run switchify.${platform === "macos" ? " If yours can't find it, add ~/.local/bin to your PATH." : ""}`
    : `${platform === "macos" ? "Adds a link to it in ~/.local/bin" : "Adds the Switchify PC folder to your PATH"}, so a terminal or an AI agent can run switchify. No administrator needed.`;
  return <>
    <SettingGroup section="other-apps" setting="other-apps" title="Other apps" description="Let other apps, such as an AI agent, build and change your panels.">
      <Toggle label="Let other apps edit my panels" checked={settings.otherAppsEditPanels} onChange={(value) => update("otherAppsEditPanels", value)} note={allowNote} />
      {settings.otherAppsEditPanels && tool && !tool.reachable && <FeedbackMessage>Other apps can't reach Switchify PC at the moment. Quit Switchify PC and open it again.</FeedbackMessage>}
    </SettingGroup>
    <SettingGroup section="other-apps" title="Command-line tool" description="The switchify command reads and changes panels while Switchify PC is running. To see how, run switchify help in a terminal.">
      {tool?.included && <div><Button className="secondary" type="button" disabled={busy} onClick={() => change(tool.installed ? "remove" : "add")}>{tool.installed ? (platform === "macos" ? "Remove the link" : "Remove from PATH") : (platform === "macos" ? "Add the link" : "Add to PATH")}</Button></div>}
      {toolNote && <p className="setting-note">{toolNote}</p>}
      {error && <FeedbackMessage>{error}</FeedbackMessage>}
    </SettingGroup>
  </>;
}
