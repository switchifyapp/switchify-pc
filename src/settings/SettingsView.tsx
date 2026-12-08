import { useEffect, useLayoutEffect, useRef } from "react";
import type { AppSettings, AppState, UpdateState } from "../types";
import { GeneralSection } from "./GeneralSection";
import { InputSection } from "./InputSection";
import { PrivacySection } from "./PrivacySection";
import { OtherAppsSection } from "./OtherAppsSection";
import { UpdatesSection, type UpdateAction } from "./UpdatesSection";
import { LicenceSection } from "./LicenceSection";
import { AboutSection } from "./AboutSection";
import { AccountSection } from "./AccountSection";
import { MobileSection, type MobileControls } from "./MobileSection";
import { PageHead, type Jump } from "../find/Find";
import { Button } from "../ui/controls";
import { accountsAvailable, mobileCategory, settingsCategories, settingsCategory, shownCategory, type FindContext } from "../find/index";

export function SettingsView({ section, onSectionChange, arriving, state, updater, settings, onChange, chooseTelemetry, updateAction, cancelUpdate, busy, focusUpdates, onUpdatesFocused, onUpdatesShown, ctx, jump, mobile }: { section: string | null; onSectionChange: (section: string | null) => void; arriving: boolean; state: AppState; updater: UpdateState; settings: AppSettings; onChange: (next: AppSettings) => void; chooseTelemetry: (enabled: boolean) => void; updateAction: (action: UpdateAction) => void; cancelUpdate: () => void; busy: boolean; focusUpdates: boolean; onUpdatesFocused: () => void; onUpdatesShown: (shown: boolean) => void; ctx: FindContext; jump: Jump; mobile: MobileControls }) {
  const updatesRef = useRef<HTMLElement>(null);
  const root = useRef<HTMLDivElement>(null);
  const previous = useRef<string | null | undefined>(undefined);
  const category = settingsCategory(section);
  const showAccount = accountsAvailable(ctx.account);
  const updatesVisible = category === "updates";

  useEffect(() => {
    onUpdatesShown(updatesVisible);
    return () => onUpdatesShown(false);
  }, [onUpdatesShown, updatesVisible]);

  useLayoutEffect(() => {
    // Mounting after Find is cleared must leave focus in Find. Only category
    // changes move focus; Find arrivals and update notices own their focus.
    if (previous.current !== undefined && previous.current !== category && !arriving && !focusUpdates) {
      const target = category ? root.current?.querySelector<HTMLElement>("h2") : previous.current ? root.current?.querySelector<HTMLElement>(`[data-category="${previous.current}"]`) : null;
      if (target) { target.tabIndex = category ? -1 : 0; target.focus(); target.scrollIntoView?.({ block: "nearest" }); }
    }
    previous.current = category;
  }, [category]);

  useEffect(() => {
    if (!focusUpdates) return;
    updatesRef.current?.scrollIntoView?.({ block: "start" });
    updatesRef.current?.focus({ preventScroll: true });
    onUpdatesFocused();
  }, [focusUpdates, onUpdatesFocused]);

  const update = <K extends keyof AppSettings>(key: K, value: AppSettings[K]) => onChange({ ...settings, [key]: value });

  return <div ref={root} className="view settings-view">
    <PageHead title="Settings" blurb="How Switchify PC behaves on this computer, your account, and an optional phone or tablet." />
    {!category ? <>
      <nav className="grid settings-categories" aria-label="Settings categories">
        {settingsCategories.map((item) => { const shown = shownCategory(item, ctx); return <Button key={item.id} className="tile tile-jump" data-category={item.id} aria-label={shown.title} onClick={() => onSectionChange(item.id)}>
          <span className="tile-title">{shown.title}</span>
          <span className="tile-note">{shown.description}</span>
        </Button>; })}
      </nav>
    </> : <>
    <div><Button className="secondary" onClick={() => onSectionChange(null)}>Back to settings</Button></div>
    {category === "general" && <GeneralSection settings={settings} update={update} platform={state.capabilities.platform} />}
    {category === "input" && <InputSection settings={settings} update={update} />}
    {category === "other-apps" && <OtherAppsSection settings={settings} update={update} platform={state.capabilities.platform} />}
    {category === "privacy" && <PrivacySection state={state} settings={settings} update={update} chooseTelemetry={chooseTelemetry} busy={busy} />}
    {category === "updates" && <UpdatesSection state={state} settings={settings} change={update} update={updater} run={updateAction} cancel={cancelUpdate} sectionRef={updatesRef} />}
    {category === mobileCategory.id && <MobileSection state={state} settings={settings} update={update} busy={busy} controls={mobile} ctx={ctx} jump={jump} />}
    {category === "about" && <AboutSection state={state} />}
    {category === "account" && <>
    {showAccount && <section className="setting-group" data-section="account" data-setting="account" aria-labelledby="settings-account-heading">
      <header><h2 id="settings-account-heading">Account</h2><p>Bring your settings to your other computers.</p></header>
      <div className="setting-controls"><AccountSection settings={settings} onSettingsChange={onChange} /></div>
    </section>}
    <LicenceSection state={state} />
    </>}
    </>}
  </div>;
}
