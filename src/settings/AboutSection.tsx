import type { AppState } from "../types";
import { SettingGroup } from "./controls";
import { externalUrls } from "../externalUrls";
import { WebLink } from "../ui/patterns";

export function AboutSection({ state }: { state: AppState }) {
  return <SettingGroup id="settings-about" section="about" setting="about" title="About" description={`Switchify PC ${state.version}`}><p className="setting-note">Switchify PC is open source software, licensed under the <WebLink href={externalUrls.licenceText}>GNU Affero General Public License v3</WebLink>. It comes with no warranty.</p><p className="setting-note"><WebLink href={externalUrls.sourceCode}>Source code</WebLink> · <WebLink href={externalUrls.licenceAndCredits}>Licence and credits</WebLink> · <WebLink href={externalUrls.onlineGuide}>Online guide</WebLink></p></SettingGroup>;
}
