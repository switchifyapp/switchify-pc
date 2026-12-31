//! Remote switch sessions carry edges, never keyboard input. Transport validation
//! and authentication happen before this bounded, generation-scoped mailbox.
use crate::{
    scanning::Action,
    switches::{Binding, Settings, MAX_ANDROID_SWITCHES},
};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::{
    collections::{HashSet, VecDeque},
    hash::{DefaultHasher, Hash, Hasher},
    sync::Mutex,
    time::Instant,
};
use tauri::{AppHandle, Manager};
pub const PROFILE_ID: &str = "builtin.switchify-scanning";
pub const PC_SWITCH_VERSION: u32 = 1;
pub const REMOTE_STARTING: &str = "Starting remote scanning...";
pub const REMOTE_STOPPED: &str = "Remote scanning stopped. Restart PC Switches on Android.";
const MAX_EVENTS: usize = 64;
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct Slot {
    pub press_action: Option<Action>,
    pub hold_actions: Vec<Action>,
    /// User-facing name; falls back to "Remote switch N".
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub name: Option<String>,
}
impl Slot {
    pub fn display_name(&self, index: usize) -> String {
        self.name
            .as_deref()
            .map(str::trim)
            .filter(|n| !n.is_empty())
            .map_or_else(|| format!("Remote switch {}", index + 1), str::to_string)
    }
}
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct Config {
    pub schema_version: u32,
    pub revision: u32,
    pub slots: Vec<Slot>,
}
impl Default for Config {
    fn default() -> Self {
        Self {
            schema_version: 1,
            revision: 1,
            slots: [
                Some(Action::Select),
                Some(Action::Next),
                Some(Action::Back),
                Some(Action::Pause),
                Some(Action::Reverse),
                Some(Action::Stop),
                None,
                None,
            ]
            .into_iter()
            .map(|press_action| Slot {
                press_action,
                hold_actions: vec![],
                name: None,
            })
            .collect(),
        }
    }
}
impl Config {
    pub fn validate(&self) -> Result<(), String> {
        if self.schema_version != 1
            || self.revision == 0
            || self.slots.len() != MAX_ANDROID_SWITCHES
            || self.slots.iter().any(|s| {
                s.name.as_ref().is_some_and(|n| n.chars().count() > 64)
                    || s.hold_actions.len() > 32
                    || s.press_action == Some(Action::Cancel)
                    || s.hold_actions.iter().any(|a| !a.valid_assignment())
                    || s.press_action
                        .as_ref()
                        .is_some_and(|a| !a.valid_assignment())
                    || (s.press_action.is_none() && !s.hold_actions.is_empty())
            })
        {
            return Err("Choose valid actions for eight remote switch slots.".into());
        }
        Ok(())
    }
}
#[derive(Clone, Debug, PartialEq)]
pub enum Edge {
    Down(u8),
    Up(u8),
    Reset,
}
/// Wire positions are scoped to one session. Reordering or renaming a saved
/// switch must never redirect an Android press.
fn selected_settings(saved: &Settings, ids: &[String]) -> Result<Settings, String> {
    let mut settings = Settings {
        hold_interval_ms: saved.hold_interval_ms,
        ..Settings::default()
    };
    for (index, id) in ids.iter().enumerate() {
        let binding = saved
            .bindings
            .iter()
            .find(|b| b.is_local() && b.id == *id)
            .ok_or("PC switch unavailable. Refresh PC Switches.")?;
        settings.bindings.push(Binding {
            id: (index + 1).to_string(),
            key: String::new(),
            ..binding.clone()
        });
    }
    Ok(settings)
}
/// Why a selection cannot drive scanning.
enum Unusable {
    /// A scanner is manual and the selection lacks Next or Previous.
    Manual(String),
    Other(String),
}
impl Unusable {
    fn message(self) -> String {
        match self {
            Self::Manual(message) | Self::Other(message) => message,
        }
    }
    /// What to keep of a selection turned down for this.
    fn refusal(&self, switch_ids: Vec<String>) -> Option<Refused> {
        match self {
            Self::Manual(message) => Some(Refused {
                switch_ids,
                message: message.clone(),
            }),
            Self::Other(_) => None,
        }
    }
}
/// The switches a session with this selection uses. `manual` is what to say
/// when a scanner is manual and the selection lacks Next or Previous. It is
/// `None` while every scanner is automatic.
fn usable(saved: &Settings, ids: &[String], manual: Option<&str>) -> Result<Settings, Unusable> {
    let settings = selected_settings(saved, ids).map_err(Unusable::Other)?;
    // Select first, so only Next or Previous can be missing after it.
    settings.required_actions(true).map_err(Unusable::Other)?;
    match manual {
        Some(message) if settings.required_actions(false).is_err() => {
            Err(Unusable::Manual(message.into()))
        }
        _ => Ok(settings),
    }
}
/// A selection turned down for lacking Next or Previous, and why.
struct Refused {
    switch_ids: Vec<String>,
    message: String,
}
struct Session {
    switch_ids: Vec<String>,
    device: String,
    id: String,
    sequence: i64,
    count: u8,
    pressed: HashSet<u8>,
    neutral: bool,
    last_seen: u64,
    settings: Settings,
}
pub struct Mailbox {
    pub config: Config,
    session: Option<Session>,
    generation: u64,
    queue: VecDeque<Edge>,
    cleanup_required: bool,
    /// The selection this computer last turned down for lacking Next or
    /// Previous, whether at a start or by ending a session that a settings
    /// change left without them. `apply` keeps it true as settings change.
    /// Only ever set while no session runs. Scanning stopped on this
    /// computer leaves it, as the phone is still turned down.
    refused: Option<Refused>,
}
impl Mailbox {
    fn new(config: Config) -> Self {
        Self {
            config,
            session: None,
            generation: 0,
            queue: VecDeque::new(),
            cleanup_required: false,
            refused: None,
        }
    }
    /// The phone's control of this computer ended, or it went on to another
    /// kind of session, so what was turned down for it explains nothing now.
    /// One step with the stop, so no settings change in between can end the
    /// session and leave a reason behind.
    fn phone_left(&mut self) {
        self.stop();
        self.refused = None;
    }
    fn stop(&mut self) {
        self.cleanup_required |= self.session.is_some();
        self.session = None;
        self.queue.clear();
        self.generation = self.generation.wrapping_add(1);
    }
    fn expire(&mut self, now: u64) {
        if self
            .session
            .as_ref()
            .is_some_and(|s| now.saturating_sub(s.last_seen) >= 5000)
        {
            self.stop();
        }
    }
    fn start(
        &mut self,
        device: &str,
        payload: &Value,
        saved: &Settings,
        manual: Option<&str>,
        now: u64,
    ) -> Result<(), String> {
        let count = payload["switchCount"]
            .as_u64()
            .filter(|n| (1..=MAX_ANDROID_SWITCHES as u64).contains(n))
            .ok_or("Invalid remote switch count")? as u8;
        let id = payload["sessionId"]
            .as_str()
            .filter(|id| uuid::Uuid::parse_str(id).is_ok())
            .ok_or("Invalid session ID")?;
        let switch_ids: Vec<String> = serde_json::from_value(payload["switchIds"].clone())
            .map_err(|_| "Invalid PC switch selection.")?;
        // What is kept is about the last selection asked for, so whatever
        // this one comes to replaces it. With a session running nothing is
        // kept.
        self.refused = None;
        let settings = match usable(saved, &switch_ids, manual) {
            Ok(settings) => settings,
            Err(unusable) => {
                // A session already running carries on, so nothing was
                // turned down that leaves the phone without scanning.
                if self.session.is_none() {
                    self.refused = unusable.refusal(switch_ids);
                }
                return Err(unusable.message());
            }
        };
        self.stop();
        self.session = Some(Session {
            switch_ids,
            device: device.into(),
            id: id.into(),
            count,
            sequence: 0,
            pressed: HashSet::new(),
            neutral: true,
            last_seen: now,
            settings,
        });
        Ok(())
    }
    /// Applies the current config to a live session so edits take effect on the
    /// next press instead of ending the session. A config the mode can no longer
    /// use ends it, since scanning could not continue anyway. A selection
    /// turned down before is checked again, so the reason kept for it is
    /// dropped once the settings cover it.
    fn apply(&mut self, saved: &Settings, manual: Option<&str>) {
        if let Some(session) = self.session.as_mut() {
            match usable(saved, &session.switch_ids, manual) {
                Ok(settings) => session.settings = settings,
                Err(unusable) => {
                    let switch_ids = std::mem::take(&mut session.switch_ids);
                    self.stop();
                    self.refused = unusable.refusal(switch_ids);
                }
            }
        } else if let Some(refused) = self.refused.take() {
            if let Err(unusable) = usable(saved, &refused.switch_ids, manual) {
                self.refused = unusable.refusal(refused.switch_ids);
            }
        }
    }
    fn accept(
        &mut self,
        device: &str,
        command: &str,
        payload: &Value,
        now: u64,
    ) -> Result<(), String> {
        let session = self
            .session
            .as_mut()
            .ok_or("Remote scanning stopped. Start again.")?;
        if session.device != device || payload["sessionId"].as_str() != Some(&session.id) {
            return Err("Remote scanning session does not match.".into());
        }
        let sequence = payload["sequence"]
            .as_i64()
            .filter(|n| *n > 0)
            .ok_or("Invalid switch sequence")?;
        if sequence <= session.sequence {
            return Ok(());
        }
        if command == "switch.session.stop" {
            self.stop();
            return Ok(());
        }
        if command == "switch.sync" {
            let pressed: HashSet<u8> = payload["pressedSwitchIds"]
                .as_array()
                .ok_or("Invalid held switches")?
                .iter()
                .map(|v| {
                    v.as_u64()
                        .filter(|n| *n > 0 && *n <= session.count as u64)
                        .map(|n| n as u8)
                        .ok_or("Invalid switch slot")
                })
                .collect::<Result<_, _>>()?;
            if pressed != session.pressed {
                self.queue.clear();
                self.queue.push_back(Edge::Reset);
                session.neutral = true;
            }
            session.pressed = pressed;
            if session.pressed.is_empty() {
                session.neutral = false;
            }
        } else {
            let id = payload["switchId"]
                .as_u64()
                .filter(|n| *n > 0 && *n <= session.count as u64)
                .ok_or("Invalid switch slot")? as u8;
            let down = match payload["state"].as_str() {
                Some("down") => true,
                Some("up") => false,
                _ => return Err("Invalid switch state".into()),
            };
            if sequence != session.sequence + 1 {
                self.queue.clear();
                self.queue.push_back(Edge::Reset);
                session.neutral = true;
            }
            let changed = if down {
                session.pressed.insert(id)
            } else {
                session.pressed.remove(&id)
            };
            if !session.neutral && changed {
                self.queue
                    .push_back(if down { Edge::Down(id) } else { Edge::Up(id) });
            }
            if session.neutral && session.pressed.is_empty() {
                session.neutral = false;
            }
        }
        session.sequence = sequence;
        session.last_seen = now;
        if self.queue.len() > MAX_EVENTS {
            self.stop();
            return Err("Remote switch queue overflow. Start again.".into());
        }
        Ok(())
    }
}
pub struct Controller {
    data: Mutex<Mailbox>,
    clock: Instant,
}
fn path(app: &AppHandle) -> Result<std::path::PathBuf, String> {
    Ok(app
        .path()
        .app_config_dir()
        .map_err(|e| e.to_string())?
        .join(crate::switches::LEGACY_REMOTE_FILE))
}
pub fn install(app: &AppHandle) {
    let config = path(app)
        .ok()
        .and_then(|p| std::fs::read(p).ok())
        .and_then(|b| serde_json::from_slice::<Config>(&b).ok())
        .filter(|c| c.validate().is_ok())
        .unwrap_or_default();
    app.manage(Controller {
        data: Mutex::new(Mailbox::new(config)),
        clock: Instant::now(),
    });
}
pub fn config(app: &AppHandle) -> Config {
    app.state::<Controller>()
        .data
        .lock()
        .unwrap_or_else(|p| p.into_inner())
        .config
        .clone()
}
pub fn save(app: &AppHandle, mut config: Config) -> Result<Config, String> {
    config.validate()?;
    let controller = app.state::<Controller>();
    let mut data = controller.data.lock().unwrap_or_else(|p| p.into_inner());
    config.revision = data
        .config
        .revision
        .checked_add(1)
        .ok_or("Scanning profile revision exhausted")?;
    let p = path(app)?;
    std::fs::create_dir_all(p.parent().ok_or("Missing switch settings folder")?)
        .map_err(|e| e.to_string())?;
    std::fs::write(
        p,
        serde_json::to_vec_pretty(&config).map_err(|e| e.to_string())?,
    )
    .map_err(|e| e.to_string())?;
    data.config = config.clone();
    drop(data);
    apply(app);
    Ok(config)
}
/// Re-derives a live session's settings from the saved remote config, the
/// shared hold interval and the current scan mode.
pub fn apply(app: &AppHandle) {
    let Some(c) = app.try_state::<Controller>() else {
        return;
    };
    let saved = app.state::<crate::switch_runtime::Controller>().settings();
    let manual = app
        .state::<crate::point_scan_runtime::Controller>()
        .view()
        .config
        .phone_scanning_blocked();
    c.data
        .lock()
        .unwrap_or_else(|p| p.into_inner())
        .apply(&saved, manual.as_deref());
}
pub fn cancel(app: &AppHandle) {
    if let Some(c) = app.try_state::<Controller>() {
        c.data.lock().unwrap_or_else(|p| p.into_inner()).stop();
    }
}
/// Ends the session of a phone that has gone and forgets what was turned
/// down for it.
pub fn phone_left(app: &AppHandle) {
    if let Some(c) = app.try_state::<Controller>() {
        c.data
            .lock()
            .unwrap_or_else(|p| p.into_inner())
            .phone_left();
    }
}
/// Why the phone's scanning is off while it is connected: the selection it
/// last asked to start with, or the one a settings change ended, lacks Next
/// or Previous for manual scanning. `None` when nothing was turned down.
pub fn refused(app: &AppHandle) -> Option<String> {
    let controller = app.try_state::<Controller>()?;
    let data = controller.data.lock().unwrap_or_else(|p| p.into_inner());
    data.refused.as_ref().map(|refused| refused.message.clone())
}
pub fn active(app: &AppHandle) -> bool {
    with_session(app, |_| ()).is_some()
}
pub fn active_device_id(app: &AppHandle) -> Option<String> {
    with_session(app, |session| session.device.clone())
}
fn with_session<T>(app: &AppHandle, read: impl FnOnce(&Session) -> T) -> Option<T> {
    let controller = app.try_state::<Controller>()?;
    let data = controller.data.lock().unwrap_or_else(|p| p.into_inner());
    data.session.as_ref().map(read)
}
pub fn input_available(session_active: bool, cleanup_required: bool) -> bool {
    !session_active && !cleanup_required
}
pub fn allow_direct(app: &AppHandle) -> Result<(), String> {
    if crate::switch_practice::active(app) {
        return Err("Finish switch practice before using other PC controls.".into());
    }
    let c = app.state::<Controller>();
    let d = c.data.lock().unwrap_or_else(|p| p.into_inner());
    if !input_available(d.session.is_some(), d.cleanup_required) {
        Err("Stop Switchify scanning before using other PC controls.".into())
    } else {
        Ok(())
    }
}
pub fn record_cleanup(app: &AppHandle, success: bool) {
    if let Some(c) = app.try_state::<Controller>() {
        c.data
            .lock()
            .unwrap_or_else(|p| p.into_inner())
            .cleanup_required = !success;
    }
}
pub fn active_generation(app: &AppHandle, generation: u64) -> bool {
    app.try_state::<Controller>().is_some_and(|c| {
        let d = c.data.lock().unwrap_or_else(|p| p.into_inner());
        d.session.is_some() && d.generation == generation
    })
}
pub fn poll(app: &AppHandle) -> Option<(u64, Settings, Vec<Edge>, u64)> {
    let c = app.state::<Controller>();
    let now = c.clock.elapsed().as_millis() as u64;
    let mut d = c.data.lock().unwrap_or_else(|p| p.into_inner());
    d.expire(now);
    let settings = d.session.as_ref()?.settings.clone();
    let generation = d.generation;
    let edges = d.queue.drain(..).collect();
    Some((generation, settings, edges, now))
}
/// Called only for authenticated commands. Native input is released by the caller
/// before a start is routed here; actual scanning runs on the next main-thread tick.
/// `session` fails once the phone's control session has ended. It is
/// checked first and again under the controller lock, which the session end
/// takes to stop remote scanning after it advances the session: a start
/// either comes before that stop, which then ends it, or is refused.
pub fn route(
    app: &AppHandle,
    device: &str,
    command: &str,
    payload: &Value,
    session: impl Fn() -> Result<(), String>,
) -> Option<Result<(), String>> {
    if let Err(error) = session() {
        return Some(Err(error));
    }
    if command == "switch.session.start" && crate::switch_practice::active(app) {
        return Some(Err(
            "Exit switch practice before starting PC Switches.".into()
        ));
    }
    let scanning_start = command == "switch.session.start" && payload["profileId"] == PROFILE_ID;
    if command == "switch.session.start" {
        if scanning_start {
            crate::point_scan_runtime::phone_session_changed(app, REMOTE_STARTING);
        } else {
            crate::point_scan_runtime::pause(app);
        }
        if let Err(error) = crate::scan_executor::cleanup() {
            return Some(Err(error));
        }
    }
    if scanning_start {
        let view = app.state::<crate::point_scan_runtime::Controller>().view();
        let c = app.state::<Controller>();
        let now = c.clock.elapsed().as_millis() as u64;
        if app
            .state::<crate::state::AppModel>()
            .snapshot()
            .accessibility
            != crate::state::AccessibilityState::Granted
        {
            return Some(Err("Grant input access before remote scanning.".into()));
        }
        let mut data = c.data.lock().unwrap_or_else(|p| p.into_inner());
        if let Err(error) = session() {
            return Some(Err(error));
        }
        // Read after locking the mailbox so a concurrent save cannot finish
        // applying a revocation before this session starts with stale IDs.
        let saved = app.state::<crate::switch_runtime::Controller>().settings();
        let started = data.start(
            device,
            payload,
            &saved,
            view.config.phone_scanning_blocked().as_deref(),
            now,
        );
        drop(data);
        // The scanning settings were read before the lock. A save on the
        // main thread since then has run its own `apply`, which this start
        // came after, so what it left is checked against the settings as
        // they are now.
        let handle = app.clone();
        let _ = app.run_on_main_thread(move || apply(&handle));
        return Some(started);
    }
    if command == "switch.session.start" || command == "connection.disconnecting" {
        phone_left(app);
        return None;
    }
    if command == "switch.profile.list" || allow_direct(app).is_ok() {
        return None;
    }
    if matches!(
        command,
        "switch.edge" | "switch.sync" | "switch.session.stop"
    ) {
        let c = app.state::<Controller>();
        let now = c.clock.elapsed().as_millis() as u64;
        let result = {
            let mut data = c.data.lock().unwrap_or_else(|p| p.into_inner());
            session().and_then(|()| data.accept(device, command, payload, now))
        };
        if command == "switch.session.stop" && result.is_ok() && !active(app) {
            crate::point_scan_runtime::phone_session_changed(app, REMOTE_STOPPED);
            let cleanup = crate::scan_executor::cleanup();
            record_cleanup(app, cleanup.is_ok());
            return Some(cleanup);
        }
        return Some(result);
    }
    Some(Err(
        "Stop Switchify scanning before using other PC controls.".into(),
    ))
}
fn pc_catalog(saved: &Settings, offset: usize, response: &mut Value) {
    response["payload"]["profiles"] = json!([{"id": PROFILE_ID, "version": PC_SWITCH_VERSION, "name":"PC Switches", "kind":"scanning", "bindings":[]}]);
    // Older Android clients read only the first page. Keep their saved assignments visible.
    let mut learned: Vec<_> = saved.bindings.iter().filter(|b| b.is_local()).collect();
    learned.sort_by_key(|b| !b.use_with_android);
    // Android discards a refresh if the ordered list changes between pages.
    let mut revision = DefaultHasher::new();
    for binding in &learned {
        (&binding.id, &binding.name, binding.press_action.label()).hash(&mut revision);
    }
    response["payload"]["catalogRevision"] = json!(revision.finish() >> 1);
    let next = offset + MAX_ANDROID_SWITCHES;
    if next < learned.len() {
        response["payload"]["nextPcSwitchOffset"] = json!(next);
    }
    response["payload"]["pcSwitches"] = Value::Array(
        learned
            .into_iter()
            .skip(offset)
            .take(MAX_ANDROID_SWITCHES)
            .map(|b| json!({"id":b.id,"name":b.name,"action":b.press_action.label()}))
            .collect(),
    );
}
pub fn catalog(app: &AppHandle, payload: &Value, mut response: Value) -> String {
    if payload["includePcSwitches"] == true {
        let saved = app.state::<crate::switch_runtime::Controller>().settings();
        let offset = payload["pcSwitchOffset"].as_u64().unwrap_or_default() as usize;
        pc_catalog(&saved, offset, &mut response);
    }
    response.to_string()
}

#[cfg(test)]
mod tests {
    use super::*;
    const ID: &str = "00000000-0000-4000-8000-000000000001";
    /// What a test gives as the reason manual scanning lacks its switches.
    const MANUAL: &str = "Manual scanning is on for menus.";
    /// Why the mailbox says the phone's scanning is off.
    fn refused(m: &Mailbox) -> Option<&str> {
        m.refused.as_ref().map(|refused| refused.message.as_str())
    }
    /// The first `count` switches of `learned`, which are Select, Next and
    /// Previous in that order.
    fn start(count: u8) -> Value {
        json!({"sessionId":ID,"profileVersion":1,"switchCount":count,"switchIds":(1..=count).map(|id| id.to_string()).collect::<Vec<_>>()})
    }
    fn learned() -> Settings {
        let mut settings = Settings::default();
        let mut config = Config::default();
        config.slots[0].name = Some("Head".into());
        settings.migrate_remote(&config.slots);
        for (index, binding) in settings.bindings.iter_mut().enumerate() {
            binding.key = format!("Gamepad{}", index + 1);
            binding.id = (index + 1).to_string();
        }
        settings
    }
    fn edge(seq: i64, id: u8, state: &str) -> Value {
        json!({"sessionId":ID,"sequence":seq,"switchId":id,"state":state})
    }
    fn sync(seq: i64, held: Vec<u8>) -> Value {
        json!({"sessionId":ID,"sequence":seq,"pressedSwitchIds":held})
    }
    fn ready() -> Mailbox {
        let mut m = Mailbox::new(Config::default());
        m.start("peer", &start(6), &learned(), None, 0).unwrap();
        m.accept("peer", "switch.sync", &sync(1, vec![]), 0)
            .unwrap();
        m
    }
    fn catalog_page(saved: &Settings, offset: usize) -> Value {
        let mut response = crate::protocol::switch_profile_catalog_response(
            "id",
            &crate::state::built_in_profiles(),
        );
        pc_catalog(saved, offset, &mut response);
        response
    }
    #[test]
    fn paged_catalog_prioritizes_legacy_assignments_and_limits_each_response() {
        let mut saved = learned();
        let template = saved.bindings[0].clone();
        saved.bindings = (0..crate::switches::MAX_LOCAL_SWITCHES)
            .map(|i| Binding {
                id: format!("{i:03}{}", "\u{1}".repeat(125)),
                name: format!("{i:03}{}", "\u{1}".repeat(61)),
                ..template.clone()
            })
            .collect();
        saved.bindings.last_mut().unwrap().use_with_android = true;
        let mut saved: Settings =
            serde_json::from_value(serde_json::to_value(saved).unwrap()).unwrap();
        let revision = catalog_page(&saved, 0)["payload"]["catalogRevision"].clone();
        let mut offset = 0;
        let mut ids = HashSet::new();
        loop {
            let response = catalog_page(&saved, offset);
            assert_eq!(response["payload"]["catalogRevision"], revision);
            assert!(response.to_string().len() <= crate::protocol::MAX_MESSAGE_BYTES);
            let page = response["payload"]["pcSwitches"].as_array().unwrap();
            assert_eq!(page.len(), MAX_ANDROID_SWITCHES);
            if offset == 0 {
                assert_eq!(page[0]["id"], saved.bindings.last().unwrap().id);
            }
            for entry in page {
                assert!(ids.insert(entry["id"].as_str().unwrap().to_owned()));
            }
            let Some(next) = response["payload"]["nextPcSwitchOffset"].as_u64() else {
                break;
            };
            offset = next as usize;
            assert_eq!(offset, ids.len());
        }
        assert_eq!(ids.len(), saved.bindings.len());
        saved.bindings.remove(0);
        let refreshed = catalog_page(&saved, MAX_ANDROID_SWITCHES);
        assert_ne!(refreshed["payload"]["catalogRevision"], revision);
    }
    #[test]
    fn pc_switches_share_learned_names_and_actions_and_follow_ids() {
        let mut saved = learned();
        saved.bindings.truncate(2);
        saved.bindings[1].key.clear();
        let mut m = Mailbox::new(Config::default());
        let mut request = start(2);
        request["switchIds"] = json!(["2", "1"]);
        let catalog = catalog_page(&saved, 0);
        assert!(catalog["payload"].get("nextPcSwitchOffset").is_none());
        assert_eq!(
            catalog["payload"]["profiles"],
            json!([{"id":"builtin.switchify-scanning","version":1,"name":"PC Switches","kind":"scanning","bindings":[]}])
        );
        assert_eq!(
            catalog["payload"]["pcSwitches"],
            json!([{"id":"1","name":"Head","action":"Select"}])
        );
        assert!(m.start("peer", &request, &saved, None, 0).is_err());
        saved.bindings[1].key = "Enter".into();
        m.start("peer", &request, &saved, None, 0).unwrap();
        saved.bindings.swap(0, 1);
        saved.bindings[0].name = "Foot".into();
        saved.bindings[0].hold_actions = vec![Action::Pause];
        m.apply(&saved, None);
        let bindings = &m.session.as_ref().unwrap().settings.bindings;
        assert_eq!(bindings[0].name, "Foot");
        assert_eq!(bindings[0].id, "1");
        assert_eq!(bindings[0].hold_actions, vec![Action::Pause]);
        assert_eq!(bindings[1].press_action, Action::Select);
        saved.bindings.remove(0);
        m.apply(&saved, None);
        assert!(m.session.is_none());
        assert!(m.cleanup_required);
    }
    #[test]
    fn timeout_invalidates_polled_work_and_never_restores_a_session() {
        let mut m = ready();
        m.accept("peer", "switch.edge", &edge(2, 1, "down"), 10)
            .unwrap();
        let polled_generation = m.generation;
        let polled: Vec<_> = m.queue.drain(..).collect();
        assert_eq!(polled, vec![Edge::Down(1)]);
        m.expire(5009);
        assert!(m.session.is_some());
        m.expire(5010);
        assert!(m.session.is_none());
        assert_ne!(m.generation, polled_generation);
        assert!(m
            .accept("peer", "switch.sync", &sync(3, vec![]), 5011)
            .is_err());
    }
    #[test]
    fn legacy_scanning_cannot_start_without_an_explicit_selection() {
        let mut m = Mailbox::new(Config::default());
        let legacy = json!({"sessionId":ID,"profileVersion":1,"switchCount":1});
        assert!(m
            .start("peer", &legacy, &Settings::default(), None, 0)
            .is_err());
        assert!(m.start("peer", &legacy, &learned(), None, 0).is_err());
        assert!(m.session.is_none());
        assert!(m
            .start("peer", &start(1), &learned(), Some(MANUAL), 0)
            .is_err());
        m.start("peer", &start(3), &learned(), Some(MANUAL), 0)
            .unwrap();
    }
    #[test]
    fn legacy_config_still_validates_for_migration() {
        let mut m = Mailbox::new(Config::default());
        m.config.slots[0].name = Some("x".repeat(65));
        assert!(m.config.validate().is_err());
        m.config.slots[0].name = None;
        serde_json::from_slice::<Config>(&serde_json::to_vec(&m.config).unwrap())
            .unwrap()
            .validate()
            .unwrap();
    }
    #[test]
    fn duplicates_wrong_owner_and_invalid_slots_do_not_select() {
        let mut m = ready();
        assert!(m
            .accept("other", "switch.edge", &edge(2, 1, "down"), 1)
            .is_err());
        assert!(m
            .accept("peer", "switch.edge", &edge(2, 9, "down"), 1)
            .is_err());
        for (seq, state) in [(2, "down"), (2, "down"), (3, "up"), (3, "up")] {
            m.accept("peer", "switch.edge", &edge(seq, 1, state), seq as u64)
                .unwrap();
        }
        assert_eq!(m.queue, VecDeque::from([Edge::Down(1), Edge::Up(1)]));
    }
    #[test]
    fn missing_edges_and_resync_cancel_instead_of_selecting() {
        let mut m = ready();
        m.accept("peer", "switch.edge", &edge(2, 1, "down"), 1)
            .unwrap();
        m.accept("peer", "switch.sync", &sync(3, vec![]), 2)
            .unwrap();
        assert_eq!(m.queue, VecDeque::from([Edge::Reset]));
        m.queue.clear();
        m.accept("peer", "switch.edge", &edge(5, 1, "up"), 3)
            .unwrap();
        assert_eq!(m.queue, VecDeque::from([Edge::Reset]));
        m.accept("peer", "switch.edge", &edge(6, 1, "down"), 4)
            .unwrap();
        m.accept("peer", "switch.edge", &edge(7, 1, "up"), 5)
            .unwrap();
        assert_eq!(
            m.queue,
            VecDeque::from([Edge::Reset, Edge::Down(1), Edge::Up(1)])
        );
    }
    #[test]
    fn a_withdrawn_press_followed_by_a_new_press_resets_then_presses() {
        // Remote reports a replacement press as a sync without the switch and
        // then a fresh down, so the PC never sees a release it could act on.
        let mut m = ready();
        m.accept("peer", "switch.edge", &edge(2, 1, "down"), 1)
            .unwrap();
        m.queue.clear();
        m.accept("peer", "switch.sync", &sync(3, vec![]), 2)
            .unwrap();
        m.accept("peer", "switch.edge", &edge(4, 1, "down"), 3)
            .unwrap();
        assert_eq!(m.queue, VecDeque::from([Edge::Reset, Edge::Down(1)]));
    }
    #[test]
    fn stop_and_overflow_discard_queued_input() {
        let mut m = ready();
        let generation = m.generation;
        m.accept("peer", "switch.edge", &edge(2, 1, "down"), 1)
            .unwrap();
        m.accept(
            "peer",
            "switch.session.stop",
            &json!({"sessionId":ID,"sequence":3}),
            2,
        )
        .unwrap();
        assert!(m.queue.is_empty());
        assert!(m.session.is_none());
        assert_ne!(generation, m.generation);
        let mut m = ready();
        for seq in 2..=66 {
            let _ = m.accept(
                "peer",
                "switch.edge",
                &edge(seq, 1, if seq % 2 == 0 { "down" } else { "up" }),
                seq as u64,
            );
        }
        assert!(m.session.is_none());
        assert!(m.queue.is_empty());
    }
    #[test]
    fn applying_config_updates_a_live_session_or_ends_an_unusable_one() {
        let mut m = ready();
        let mut saved = learned();
        saved.bindings[0].hold_actions = vec![Action::Stop];
        m.apply(&saved, None);
        assert_eq!(
            m.session.as_ref().unwrap().settings.bindings[0].hold_actions,
            vec![Action::Stop]
        );
        saved.bindings[0].press_action = Action::Next;
        m.apply(&saved, None);
        assert!(m.session.is_none(), "no Select left, so the session ends");
        assert_eq!(refused(&m), None, "only missing Next or Previous is kept");
    }
    #[test]
    fn a_start_without_next_or_previous_says_which_scanners_are_manual() {
        let mut m = Mailbox::new(Config::default());
        // Select alone, then Select and Next: each lacks a switch that
        // manual scanning needs.
        for count in [1, 2] {
            assert_eq!(
                m.start("peer", &start(count), &learned(), Some(MANUAL), 0),
                Err(MANUAL.into())
            );
            assert!(m.session.is_none());
            assert_eq!(refused(&m), Some(MANUAL));
        }
        // A selection with no Select is told that, and it replaces the
        // reason kept for the selection before it.
        let mut next_only = start(1);
        next_only["switchIds"] = json!(["2"]);
        let error = m
            .start("peer", &next_only, &learned(), Some(MANUAL), 0)
            .unwrap_err();
        assert!(error.contains("Select action"), "{error}");
        assert_eq!(refused(&m), None);
        // With every scanner automatic the same selection of Select starts.
        m.start("peer", &start(1), &learned(), None, 0).unwrap();
        assert_eq!(refused(&m), None);
    }
    #[test]
    fn a_start_with_a_selection_replaces_the_reason() {
        let mut m = Mailbox::new(Config::default());
        let turn_down = |m: &mut Mailbox| {
            m.start("peer", &start(1), &learned(), Some(MANUAL), 0)
                .unwrap_err();
            assert_eq!(refused(m), Some(MANUAL));
        };
        turn_down(&mut m);
        m.start("peer", &start(3), &learned(), Some(MANUAL), 0)
            .unwrap();
        assert_eq!(refused(&m), None);
        m.stop();
        assert!(m.session.is_none());

        // A start that is not a selection at all.
        turn_down(&mut m);
        let mut invalid = start(1);
        invalid["sessionId"] = json!("not a session");
        assert_eq!(
            m.start("peer", &invalid, &learned(), Some(MANUAL), 0),
            Err("Invalid session ID".into())
        );
        assert_eq!(refused(&m), Some(MANUAL), "nothing was asked for");

        // A selection of a switch that is gone is turned down for that.
        turn_down(&mut m);
        let mut missing = start(1);
        missing["switchIds"] = json!(["gone"]);
        assert_eq!(
            m.start("peer", &missing, &learned(), Some(MANUAL), 0),
            Err("PC switch unavailable. Refresh PC Switches.".into())
        );
        assert_eq!(refused(&m), None);
    }
    #[test]
    fn the_phone_leaving_ends_its_session_and_drops_the_reason() {
        let mut m = Mailbox::new(Config::default());
        m.start("peer", &start(1), &learned(), Some(MANUAL), 0)
            .unwrap_err();
        assert_eq!(refused(&m), Some(MANUAL));
        m.phone_left();
        assert_eq!(refused(&m), None);
        assert!(!m.cleanup_required, "no session was running");

        let mut m = ready();
        let generation = m.generation;
        m.phone_left();
        assert!(m.session.is_none());
        assert!(m.cleanup_required);
        assert_ne!(m.generation, generation);
        // A settings change after it left has no session to end, so it
        // leaves no reason for the next phone to find.
        m.apply(&learned(), Some(MANUAL));
        assert_eq!(refused(&m), None);
    }
    #[test]
    fn scanning_stopped_on_this_computer_keeps_the_reason() {
        let mut m = Mailbox::new(Config::default());
        m.start("peer", &start(1), &learned(), Some(MANUAL), 0)
            .unwrap_err();
        let generation = m.generation;
        m.stop();
        assert_ne!(m.generation, generation);
        assert!(!m.cleanup_required, "no session was running");
        assert_eq!(refused(&m), Some(MANUAL));
    }
    #[test]
    fn a_start_turned_down_leaves_a_running_session_and_keeps_no_reason() {
        let mut m = ready();
        let generation = m.generation;
        assert_eq!(
            m.start("peer", &start(1), &learned(), Some(MANUAL), 0),
            Err(MANUAL.into())
        );
        assert!(m.session.is_some());
        assert_eq!(m.generation, generation);
        assert_eq!(refused(&m), None);
    }
    #[test]
    fn a_settings_change_that_ends_a_session_says_why_until_settings_cover_it() {
        const OTHER: &str = "Manual scanning is on for the keyboard.";
        // A scanner set to manual ends a session that has Select alone.
        let ended = || {
            let mut m = Mailbox::new(Config::default());
            m.start("peer", &start(1), &learned(), None, 0).unwrap();
            m.apply(&learned(), Some(MANUAL));
            assert!(m.session.is_none());
            assert!(m.cleanup_required);
            assert_eq!(refused(&m), Some(MANUAL));
            m
        };
        // Another scanner set to manual changes which ones are named.
        let mut m = ended();
        m.apply(&learned(), Some(OTHER));
        assert_eq!(refused(&m), Some(OTHER));
        // Every scanner automatic again.
        m.apply(&learned(), None);
        assert_eq!(refused(&m), None);
        // It does not come back: the session is over, not waiting.
        m.apply(&learned(), Some(MANUAL));
        assert_eq!(refused(&m), None);
        assert!(m.session.is_none());

        // The switch gains Next and Previous on a hold.
        let mut m = ended();
        let mut saved = learned();
        saved.bindings[0].hold_actions = vec![Action::Next];
        m.apply(&saved, Some(MANUAL));
        assert_eq!(refused(&m), Some(MANUAL), "Previous is still missing");
        saved.bindings[0].hold_actions = vec![Action::Next, Action::Back];
        m.apply(&saved, Some(MANUAL));
        assert_eq!(refused(&m), None);

        // The switch is removed, or loses Select: no longer the reason.
        let mut m = ended();
        let mut saved = learned();
        saved.bindings.remove(0);
        m.apply(&saved, Some(MANUAL));
        assert_eq!(refused(&m), None);
        let mut m = ended();
        let mut saved = learned();
        saved.bindings[0].press_action = Action::Pause;
        m.apply(&saved, Some(MANUAL));
        assert_eq!(refused(&m), None);

        // A session with Next and Previous carries on through the change.
        let mut m = Mailbox::new(Config::default());
        m.start("peer", &start(3), &learned(), None, 0).unwrap();
        m.apply(&learned(), Some(MANUAL));
        assert!(m.session.is_some());
        assert_eq!(refused(&m), None);
    }

    #[test]
    fn remote_edges_use_shared_release_and_hold_gestures() {
        let mut m = ready();
        let mut settings = learned();
        settings.bindings[0].hold_actions = vec![Action::Next];
        let mut g = crate::switch_gestures::Gestures::default();
        m.accept("peer", "switch.edge", &edge(2, 1, "down"), 10)
            .unwrap();
        for e in m.queue.drain(..) {
            if let Edge::Down(id) = e {
                g.pressed(&id.to_string(), 10, &settings);
            }
        }
        assert!(g.held());
        assert_eq!(g.prompt(1010).unwrap().action, Action::Next);
        m.accept("peer", "switch.edge", &edge(3, 1, "up"), 1010)
            .unwrap();
        for e in m.queue.drain(..) {
            if let Edge::Up(id) = e {
                assert_eq!(g.released(&id.to_string(), 1010), Some(Action::Next));
            }
        }
        g.pressed("1", 2000, &settings);
        g.cancel();
        assert_eq!(g.released("1", 2200), None);
    }
}
