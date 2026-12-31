//! Shared desktop scan controller. Adapters supply configuration, environment and activation.
use crate::{
    scan_host::Host,
    scanning::{Action, Session, SwitchSettings, Technique, TICK_MS},
};
use serde::{de::DeserializeOwned, Serialize};
pub trait Adapter: Send + Sync + 'static {
    type Config: Clone + Default + Serialize + DeserializeOwned + Send + Sync;
    type Technique: Technique + Send;
    type Environment: Clone + Send;
    const EVENT: &'static str;
    const FILE: &'static str;
    fn deferred(_request: &<Self::Technique as Technique>::Selection) -> bool {
        false
    }
    /// Whether the scan panels stay on screen while `request` runs.
    fn preserve_visuals(
        _app: &AppHandle,
        _technique: &Self::Technique,
        _request: &<Self::Technique as Technique>::Selection,
    ) -> bool {
        false
    }
    fn cursor_feedback(_technique: &Self::Technique) -> Option<crate::input::PointerFeedback> {
        None
    }
    fn sync_mode(_config: &mut Self::Config, _technique: &Self::Technique) -> bool {
        false
    }
    fn retain_panel(technique: &mut Self::Technique) -> bool;
    /// Whether the user keeps a panel on screen between scans, which the
    /// technique then shows with `Technique::rest`.
    fn rests(_config: &Self::Config) -> bool {
        false
    }
    fn set_remote_scanning(app: &AppHandle, technique: &mut Self::Technique);
    /// Carries what a finished scan leaves behind into the scan Select starts next.
    fn carry_over(_previous: &Self::Technique, _next: &mut Self::Technique) {}
    /// Carries state the runtime owns, such as the saved mode, into settings saved by the UI.
    fn keep_runtime_config(_next: &mut Self::Config, _current: &Self::Config) {}
    /// Applies a switch action that only flips a saved scanning setting, such as
    /// Auto select on / off, to the config and the running technique. Returns
    /// whether the action was one; the runtime then saves the config.
    fn apply_setting_action(
        _action: &Action,
        _config: &mut Self::Config,
        _technique: Option<&mut Self::Technique>,
    ) -> bool {
        false
    }
    /// The request a switch action runs straight away, outside the scan, such
    /// as Left click at the pointer. The technique never sees the action.
    fn immediate_selection(_action: &Action) -> Option<<Self::Technique as Technique>::Selection> {
        None
    }
    /// Shows that an immediate request was refused, such as a click during a
    /// drag, without changing what the technique is doing.
    fn immediate_refused(_technique: &mut Self::Technique) {}
    /// Saves local, unsynced state an action changed, such as the panel position.
    fn remember(_app: &AppHandle, _technique: &mut Self::Technique) {}
    fn cursor_action_feedback(
        _request: &<Self::Technique as Technique>::Selection,
    ) -> Option<crate::input::PointerFeedback> {
        None
    }
    /// Keeps the technique up to date with work going on outside the scan,
    /// such as word prediction. Called with the scanner locked, so it must
    /// not call into the platform's input: work that does is handed back,
    /// and the runtime runs it with the scanner unlocked.
    fn poll(
        _app: &AppHandle,
        _technique: &mut Self::Technique,
    ) -> Option<Unlocked<Self::Technique>> {
        None
    }
    /// Whether a tick plays each time the scan highlight moves.
    fn scan_sound(_config: &Self::Config) -> bool {
        false
    }
    fn hud_style(
        config: &Self::Config,
        active_color: Option<crate::scanning::ScannerColor>,
    ) -> crate::scan_tile::HudStyle;
    fn panel_opacity(_config: &Self::Config) -> u8 {
        100
    }
    fn holding_key(technique: &Self::Technique) -> bool;
    fn release_scan_keys() -> Result<(), String>;
    fn cleanup_input() -> Result<(), String>;
    fn validate(config: &Self::Config) -> Result<(), String>;
    fn switches(config: &Self::Config) -> SwitchSettings;
    /// Why scanning stays off while the switches lack Next or Previous, when
    /// the config can say more than that manual scanning needs them.
    fn manual_scanning_blocked(_config: &Self::Config) -> Option<String> {
        None
    }
    fn create(
        app: &AppHandle,
        config: Self::Config,
    ) -> Result<(Self::Technique, Self::Environment), String>;
    fn validate_environment(
        app: &AppHandle,
        environment: Option<&Self::Environment>,
    ) -> Result<(), String>;
    /// Pure check that the environment allows scanning, polled while it is off.
    fn ready(app: &AppHandle) -> Result<(), String>;
    /// Side effects needed right before scanning uses the desktop.
    fn prepare(app: &AppHandle) -> Result<(), String>;
    fn activate(
        app: &AppHandle,
        selection: <Self::Technique as Technique>::Selection,
    ) -> Result<Option<Self::Environment>, String>;
    /// Brings the environment and the technique up to date with the
    /// desktop. Called with the scanner locked, so it must not call into the
    /// platform's input: it answers `Settled::ReleaseInput` instead, having
    /// changed nothing that being asked again would not change the same way,
    /// and is called again with `input_released` once the runtime has
    /// released input with the scanner unlocked. It must not ask for that a
    /// second time: with `input_released` it settles or fails.
    fn settle_environment(
        app: &AppHandle,
        environment: Option<&mut Self::Environment>,
        technique: Option<&mut Self::Technique>,
        input_released: bool,
    ) -> Result<Settled, String>;
}
/// What `Adapter::settle_environment` found.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Settled {
    /// The environment is up to date.
    Ready,
    /// What the scan holds down belongs to a window that is no longer in
    /// front, and has to be let go before settling goes on.
    ReleaseInput,
}
/// Work `Adapter::poll` leaves to be done with the scanner unlocked, such as
/// typing an accepted suggestion. It returns what to do with the result once
/// the scanner is locked again.
pub type Unlocked<T> = Box<dyn FnOnce() -> Finish<T>>;
/// Applies the result of `Unlocked` work to the technique that was polled.
/// It is given none if that technique's session was replaced, reset or
/// stopped, or scanning was cancelled, while the work ran.
pub type Finish<T> = Box<dyn FnOnce(Option<&mut T>)>;

use crate::switch_input::Event;
use crate::{switch_gestures::Gestures, switch_runtime, switches::Settings};
use std::{
    cell::RefCell,
    collections::HashSet,
    sync::{
        atomic::{AtomicBool, AtomicU64, Ordering},
        Mutex,
    },
    time::Instant,
};
use tauri::{AppHandle, Emitter, Manager};

thread_local! {static COUNTDOWN: RefCell<(Option<Host>, Option<crate::scanning::Countdown>)> = const { RefCell::new((None, None)) }; static HOST:RefCell<Option<Host>>=const{RefCell::new(None)}; static PROMPT:RefCell<Option<Host>>=const{RefCell::new(None)}; static LABEL:RefCell<Option<Host>>=const{RefCell::new(None)}; static SKETCH: RefCell<(SketchHosts, Option<crate::scan_sketch::Sketch>)> = const { RefCell::new((SketchHosts::new(), None)) };}
thread_local! {
    static TILES: RefCell<(TileHosts, TileCache)> = RefCell::new((NO_TILE_HOSTS, TileCache::default()));
}
#[derive(Default)]
struct TileCache {
    tiles: Vec<crate::scanning::FrameTile>,
    opacity: u8,
    /// The part of the panel that was told to take clicks.
    clicks: crate::scanning::ClickArea,
    #[cfg(target_os = "windows")]
    pixels: Vec<tiny_skia::Pixmap>,
}
// macOS shows every tile in one panel, so each frame reaches the screen at
// once. Windows uses one window per tile for solid panels and composites
// translucent panels into a single bitmap with a separate Settings hit area.
#[cfg(target_os = "macos")]
type TileHosts = Option<crate::scan_host::TilePanel>;
#[cfg(target_os = "macos")]
const NO_TILE_HOSTS: TileHosts = None;
#[cfg(not(target_os = "macos"))]
type TileHosts = Vec<Host>;
#[cfg(not(target_os = "macos"))]
const NO_TILE_HOSTS: TileHosts = Vec::new();
/// Scanning has no on/off switch beyond releasing the switch keys. It is armed
/// whenever the saved switches can drive the current mode and the environment
/// allows it, and the tick loop re-arms it after anything that stopped it: a
/// save, key learning, Escape, a Mobile session or a failed key reservation.
/// Failed attempts back off by this
/// much so a key held by another application is not hammered every tick.
const RETRY_MS: u64 = 2000;
/// Switches captured by a repeating Mouse action. The first press owns the
/// stop gesture; all overlapping releases are consumed as well.
#[derive(Default)]
struct RepeatStop {
    owner: Option<String>,
    held: HashSet<String>,
    stop_on_release: bool,
}
impl RepeatStop {
    /// None means an ordinary press; Some records whether to stop now.
    fn down(
        &mut self,
        id: &str,
        repeating: bool,
        edge: crate::point_scan::MouseRepeatStopEdge,
    ) -> Option<bool> {
        if self.owner.is_none() && !repeating && self.held.is_empty() {
            return None;
        }
        self.held.insert(id.to_owned());
        let first = self.owner.is_none() && repeating;
        if first {
            self.owner = Some(id.to_owned());
            self.stop_on_release = edge == crate::point_scan::MouseRepeatStopEdge::Release;
        }
        Some(first && !self.stop_on_release)
    }
    /// None means the release belongs to ordinary switch handling.
    fn up(&mut self, id: &str) -> Option<bool> {
        if !self.held.remove(id) {
            return None;
        }
        let stop = self.owner.as_deref() == Some(id);
        if stop {
            self.owner = None;
        }
        Some(stop && self.stop_on_release)
    }
    fn press<T: Technique>(&mut self, id: &str, mut technique: Option<&mut T>) -> Option<bool> {
        let repeating = technique.as_ref().is_some_and(|t| t.mouse_repeating());
        let edge = technique
            .as_ref()
            .map_or(Default::default(), |t| t.mouse_repeat_stop_edge());
        self.down(id, repeating, edge)
            .map(|stop| stop && technique.as_mut().is_some_and(|t| t.stop_mouse_repeat()))
    }
    fn release<T: Technique>(&mut self, id: &str, mut technique: Option<&mut T>) -> Option<bool> {
        self.up(id)
            .map(|stop| stop && technique.as_mut().is_some_and(|t| t.stop_mouse_repeat()))
    }
    fn held(&self) -> bool {
        !self.held.is_empty()
    }
    fn clear(&mut self) {
        self.owner = None;
        self.held.clear();
    }
}
/// A switch going down, from this computer or forwarded by a phone. While
/// something repeats, the press belongs to stopping it, and it is taken here
/// before press timing sees it: a press too short or too soon to count still
/// stops the repeat. Returns whether the repeat stopped on this press.
fn switch_pressed<T: Technique>(
    repeat_stop: &mut RepeatStop,
    gestures: &mut Gestures,
    mut technique: Option<&mut T>,
    id: &str,
    now_ms: u64,
    settings: &Settings,
) -> bool {
    if let Some(stopped) = repeat_stop.press(id, technique.as_deref_mut()) {
        gestures.cancel();
        return stopped;
    }
    let countdown = technique.is_some_and(|technique| technique.auto_selecting());
    gestures.pressed_for_scan(id, now_ms, settings, countdown);
    false
}
/// A switch coming up: the action its press chose, and whether a repeat
/// stopped on this release. A release that belongs to stopping a repeat runs
/// no action.
fn switch_released<T: Technique>(
    repeat_stop: &mut RepeatStop,
    gestures: &mut Gestures,
    technique: Option<&mut T>,
    id: &str,
    now_ms: u64,
) -> (Option<Action>, bool) {
    match repeat_stop.release(id, technique) {
        Some(stopped) => (None, stopped),
        None => (gestures.released(id, now_ms), false),
    }
}
pub struct Controller<A: Adapter> {
    enabled: AtomicBool,
    halted: AtomicBool,
    stop_pending: AtomicBool,
    generation: AtomicU64,
    data: Mutex<Data<A>>,
}
struct Data<A: Adapter> {
    cursor_suppression: Option<(u64, Instant)>,
    cursor_mouse: Option<(crate::input::PointerFeedback, crate::state::AppSettings)>,
    config: A::Config,
    engine: Option<Session<A::Technique>>,
    /// Counts each session installed and each reset of the one installed.
    /// It is part of `Controller::standing`.
    session: u64,
    display: Option<A::Environment>,
    pressed: Gestures,
    repeat_stop: RepeatStop,
    switches: Settings,
    input_generation: u64,
    remote: bool,
    remote_hold_started: Option<u64>,
    /// The remote session whose Escape capture is still starting.
    remote_starting: Option<u64>,
    last_tick: Instant,
    sound: crate::scan_sound::Follower,
    message: String,
    next_attempt: Option<Instant>,
    /// When to try again to show a panel kept on screen that could not be made.
    rest_retry: Option<Instant>,
    /// Why the connected phone's scanning is off, as `remote_scan::refused`
    /// last gave it.
    phone_refused: Option<String>,
}
#[derive(Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct View<C, P> {
    pub config: C,
    pub enabled: bool,
    pub phase: P,
    pub paused: bool,
    pub message: String,
    pub supported: bool,
    pub remote: bool,
    /// The next Select starts the mode used last whatever the scan is set to
    /// start with, so Home does not say that it opens Home.
    pub resumes_last_mode: bool,
    /// Why the connected phone's scanning is off, when this computer turned
    /// its switches down. Home says it while the phone is connected.
    pub phone_refused: Option<String>,
}
impl<A: Adapter> Controller<A> {
    pub fn new(app: &AppHandle) -> Self {
        let config = config_path::<A>(app)
            .ok()
            .and_then(|p| std::fs::read(p).ok())
            .and_then(|b| serde_json::from_slice::<A::Config>(&b).ok())
            .filter(|c| A::validate(c).is_ok())
            .unwrap_or_default();
        Self::with_config(config)
    }
    fn with_config(config: A::Config) -> Self {
        Self {
            enabled: AtomicBool::new(false),
            halted: AtomicBool::new(false),
            stop_pending: AtomicBool::new(false),
            generation: AtomicU64::new(0),
            data: Mutex::new(Data {
                cursor_suppression: None,
                cursor_mouse: None,
                config,
                engine: None,
                session: 0,
                display: None,
                pressed: Gestures::default(),
                repeat_stop: RepeatStop::default(),
                switches: Settings::default(),
                input_generation: 0,
                remote: false,
                remote_hold_started: None,
                remote_starting: None,
                last_tick: Instant::now(),
                sound: Default::default(),
                message: "Starting switch scanning...".into(),
                next_attempt: None,
                rest_retry: None,
                phone_refused: None,
            }),
        }
    }
    pub fn view(&self) -> View<A::Config, <A::Technique as Technique>::Phase> {
        let d = self.data.lock().unwrap_or_else(|p| p.into_inner());
        View {
            config: d.config.clone(),
            enabled: self.enabled.load(Ordering::SeqCst),
            phase: d
                .engine
                .as_ref()
                .map_or_else(Default::default, |e| e.technique.phase()),
            paused: d.engine.as_ref().is_some_and(|e| e.paused()),
            message: d.message.clone(),
            remote: d.remote,
            supported: cfg!(any(target_os = "windows", target_os = "macos")),
            resumes_last_mode: d
                .engine
                .as_ref()
                .is_some_and(|e| e.technique.resumes_last_mode()),
            phone_refused: d.phone_refused.clone(),
        }
    }
    /// Takes the reason the phone's switches were turned down, or that there
    /// is none now. Says whether it changed.
    fn note_phone_refusal(&self, refused: Option<String>) -> bool {
        let mut d = self.data.lock().unwrap_or_else(|p| p.into_inner());
        let changed = d.phone_refused != refused;
        d.phone_refused = refused;
        changed
    }
}
fn config_path<A: Adapter>(app: &AppHandle) -> Result<std::path::PathBuf, String> {
    app.path()
        .app_config_dir()
        .map(|p| p.join(A::FILE))
        .map_err(|e| e.to_string())
}
/// Replaces the settings file whole so an interrupted save never leaves it truncated.
fn write_config(path: &std::path::Path, config: &impl Serialize) -> Result<(), String> {
    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent).map_err(|_| "Cannot save scanning settings.")?;
    }
    let bytes =
        serde_json::to_vec_pretty(config).map_err(|_| "Cannot encode scanning settings.")?;
    let temp = path.with_extension("json.tmp");
    let saved = (|| {
        use std::io::Write;
        let mut file = std::fs::File::create(&temp)?;
        file.write_all(&bytes)?;
        file.sync_all()?;
        std::fs::rename(&temp, path)
    })();
    if saved.is_err() {
        let _ = std::fs::remove_file(&temp);
    }
    saved.map_err(|_| "Cannot save scanning settings.".to_string())
}
fn publish<A: Adapter>(app: &AppHandle) {
    let _ = app.emit(A::EVENT, app.state::<Controller<A>>().view());
}
// One local technique owns the switch keys and overlay at a time.
struct ScanService {
    cancel: fn(&AppHandle, Reset),
    release: fn(&AppHandle),
    halt: fn(&AppHandle),
}
/// Whether the person handed the switch keys back to other applications from
/// the tray or Home. Local scanning stays off until they resume. The flag lives
/// for this run only, so a restart never leaves a switch user without keys.
#[derive(Clone, Copy, Default)]
pub(crate) enum Listening {
    #[default]
    Active,
    Paused,
    Until {
        deadline: Instant,
        display_ms: i64,
    },
}

/// The longest pause that ends by itself.
pub(crate) const MAX_PAUSE_SECONDS: u32 = 3600;

impl Listening {
    pub(crate) fn from_request(
        released: bool,
        seconds: Option<u32>,
        now: Instant,
    ) -> Result<Self, String> {
        match (released, seconds) {
            (false, None) => Ok(Self::Active),
            (true, None) => Ok(Self::Paused),
            // Use elapsed time for expiry. The wall clock is only for display.
            (true, Some(delay @ 1..=MAX_PAUSE_SECONDS)) => Ok(Self::Until {
                deadline: now + std::time::Duration::from_secs(delay.into()),
                display_ms: crate::state::now_ms() + i64::from(delay) * 1000,
            }),
            _ => Err("Choose a pause of up to one hour.".into()),
        }
    }

    pub(crate) fn released(self) -> bool {
        !matches!(self, Self::Active)
    }

    fn expired(self, now: Instant) -> bool {
        matches!(self, Self::Until { deadline, .. } if now >= deadline)
    }
}

#[derive(Default)]
struct SwitchKeysRelease(Mutex<Listening>);

fn listening(app: &AppHandle) -> Listening {
    app.try_state::<SwitchKeysRelease>()
        .map(|state| *state.0.lock().unwrap_or_else(|p| p.into_inner()))
        .unwrap_or_default()
}
/// Shown on Home while the keys are released; it names where to resume.
pub const SWITCH_KEYS_RELEASED_MESSAGE: &str =
    "Listening paused. Resume listening from the tray or menu bar, or on Home.";
pub fn switch_keys_released(app: &AppHandle) -> bool {
    listening(app).released()
}
/// Releases the switch keys, stopping local scanning now, or lets the tick
/// loop re-arm it. A live remote session is left alone: its key broker holds
/// no switch keys, and the release takes effect once the session ends.
pub(crate) fn set_listening(app: &AppHandle, next: Listening) {
    if let Some(flag) = app.try_state::<SwitchKeysRelease>() {
        *flag.0.lock().unwrap_or_else(|p| p.into_inner()) = next;
    }
    if next.released() {
        if let Some(service) = app.try_state::<ScanService>() {
            (service.release)(app);
        }
    }
}
/// Stops scanning now; the tick loop re-arms it once conditions allow.
pub(crate) fn cancel(app: &AppHandle, reason: crate::control_session::EndReason) {
    if let Some(service) = app.try_state::<ScanService>() {
        (service.cancel)(app, Reset::from(reason));
    }
    // Both reasons end the phone's control of this computer. After the
    // cancel, which raises `stop_pending` before it stops the session.
    crate::remote_scan::phone_left(app);
}
/// Stops scanning for good, for application exit.
pub fn halt(app: &AppHandle) {
    if let Some(service) = app.try_state::<ScanService>() {
        (service.halt)(app);
    }
}
fn halt_for<A: Adapter>(app: &AppHandle) {
    if let Some(c) = app.try_state::<Controller<A>>() {
        c.halted.store(true, Ordering::SeqCst);
    }
    cancel_for::<A>(app, Reset::Stop);
}
// The session itself is the gate, not the scanner's `remote` flag: that flag
// is clear between a session starting and its first tick, after an in-place
// restart, and during remote switch practice, and `cancel_for` would end the
// session in each of those windows.
fn release_for<A: Adapter>(app: &AppHandle) {
    if !crate::remote_scan::active(app) {
        cancel_for::<A>(app, Reset::Stop);
    }
}
fn cancel_for<A: Adapter>(app: &AppHandle, reset: Reset) {
    let controller = app.try_state::<Controller<A>>();
    // A tick or delayed unsubscribe can run before the queued stop.
    // The first reset must still clear the panel after sleep or radio loss.
    if let Some(c) = &controller {
        if reset == Reset::Stop {
            c.stop_pending.store(true, Ordering::SeqCst);
        }
    }
    crate::remote_scan::cancel(app);
    let Some(c) = controller else {
        return;
    };
    let generation = c.cancel();
    let handle = app.clone();
    let _ = app.run_on_main_thread(move || {
        if handle
            .state::<Controller<A>>()
            .generation
            .load(Ordering::SeqCst)
            == generation
        {
            reset_scanner_for_capture::<A>(&handle, "Scanning stopped.", reset);
        }
    });
}
fn disable<A: Adapter>(app: &AppHandle, message: &str) {
    crate::remote_scan::cancel(app);
    reset_scanner::<A>(app, message);
}
fn reset_scanner<A: Adapter>(app: &AppHandle, message: &str) {
    reset_scanner_for_capture::<A>(app, message, Reset::Stop);
}
#[derive(Clone, Copy, PartialEq, Eq)]
enum Reset {
    Stop,
    Recover,
    Phone,
}

impl From<crate::control_session::EndReason> for Reset {
    fn from(reason: crate::control_session::EndReason) -> Self {
        use crate::control_session::EndReason;
        match reason {
            EndReason::PhoneDisconnected => Self::Phone,
            EndReason::TransportReset => Self::Stop,
        }
    }
}
impl<A: Adapter> Controller<A> {
    /// Marks scanning cancelled, which any thread may do without the
    /// scanner's lock. The reset that follows runs on the main thread.
    /// Returns the generation that reset is for.
    fn cancel(&self) -> u64 {
        self.enabled.store(false, Ordering::SeqCst);
        self.generation.fetch_add(1, Ordering::SeqCst) + 1
    }
    /// What tells the scanner as it stands from the scanner after a session
    /// was installed or reset, or scanning was cancelled. Work done with the
    /// scanner unlocked reads it under the lock it gives up and again under
    /// the lock it takes: the same answer means the session it began on is
    /// still here and still wanted.
    ///
    /// The generation is read before `enabled`, and a cancel writes them
    /// the other way round. So a cancel under way shows in one or the other:
    /// if `enabled` still read as on, the generation is raised after it was
    /// read here, and the next reading differs.
    fn standing(&self, data: &Data<A>) -> Standing {
        let generation = self.generation.load(Ordering::SeqCst);
        (
            data.session,
            generation,
            self.enabled.load(Ordering::SeqCst),
        )
    }
    /// The scanner's standing for work about to be admitted, or none if
    /// scanning is off: cancelled, with its reset still to run.
    fn admitted(&self, data: &Data<A>) -> Option<Standing> {
        Some(self.standing(data)).filter(|(.., enabled)| *enabled)
    }
    fn reset_capture(&self, reset: Reset, message: &str) {
        let retained = {
            let mut data = self.data.lock().unwrap_or_else(|p| p.into_inner());
            data.reset_capture(self.effective_reset(reset));
            data.message = message.into();
            data.engine.is_some()
        };
        if retained {
            // Cancel pending insertions. The next poll checks focus and outside
            // input before asking for suggestions for the unfinished word.
            crate::prediction::close();
        } else {
            crate::prediction::stop();
        }
    }
    fn effective_reset(&self, reset: Reset) -> Reset {
        if self.stop_pending.swap(false, Ordering::SeqCst) || self.halted.load(Ordering::SeqCst) {
            Reset::Stop
        } else {
            reset
        }
    }
}
impl<A: Adapter> Data<A> {
    // Either source can lose control between selection and dispatch.
    fn failure_reset(&self, phone_connected: bool, current: impl FnOnce(u64) -> bool) -> Reset {
        let changed = if self.remote {
            !current(self.input_generation)
        } else {
            phone_connected
        };
        if changed {
            Reset::Phone
        } else {
            Reset::Stop
        }
    }
    /// Takes back a session that was installed and never started, if it is
    /// still the one installed: `installed` is the session count from when
    /// it was. A session that took its place is left alone. Says whether it
    /// was taken back.
    fn withdraw(&mut self, installed: u64) -> bool {
        let still_installed = self.session == installed;
        if still_installed {
            self.reset_capture(Reset::Stop);
        }
        still_installed
    }
    fn reset_capture(&mut self, reset: Reset) {
        // Gone, or kept with its panel opened afresh: either way it is not
        // the session that was here.
        self.session = self.session.wrapping_add(1);
        if reset != Reset::Phone
            || !self
                .engine
                .as_mut()
                .is_some_and(|engine| engine.active() && engine.begin_with(A::retain_panel))
        {
            self.engine = None;
            self.display = None;
        }
        self.pressed.cancel();
        self.repeat_stop.clear();
        self.remote = false;
        self.remote_hold_started = None;
        self.remote_starting = None;
        // Scanning armed again, as after a settings change, shows the kept
        // panel at once. It does not wait out a failure from before the stop.
        self.rest_retry = None;
    }
    /// A switch action arrived. Whatever it goes on to do, it is use of the
    /// open panel, including the actions `switch` runs without the scan.
    /// Returns what the action does now, which for a panel that hid unused
    /// is only to bring it back, and whether Auto select is counting down.
    fn switch_arrived(&mut self, action: Action) -> (Action, bool) {
        let Some(engine) = self.engine.as_mut() else {
            return (action, false);
        };
        engine.switch_used();
        (engine.waking(action), engine.technique.auto_selecting())
    }
    /// The hold message for what releasing will do now. Over a panel that
    /// hid unused, an action that would only show it is named as that.
    fn offered(
        &self,
        mut prompt: crate::switch_gestures::Prompt,
    ) -> crate::switch_gestures::Prompt {
        if let Some(engine) = &self.engine {
            prompt.action = engine.waking(prompt.action);
            if let Some(next) = &mut prompt.upcoming {
                next.action = engine.waking(next.action.clone());
            }
        }
        prompt
    }
    /// Whether `action` does no more than bring back the panel that hid unused.
    fn wakes_panel(&self, action: &Action) -> bool {
        self.engine
            .as_ref()
            .is_some_and(|engine| engine.only_wakes(action))
    }
    /// Scanning is off and a retained panel waits for switches. A phone can
    /// be the only switch source, so the wait can last, and the panel's time
    /// to shrink counts through it. Returns whether the panel shrank.
    fn retained_panel_waited(&mut self, now: Instant) -> bool {
        let elapsed_ms = now.duration_since(self.last_tick).as_millis() as u64;
        self.last_tick = now;
        self.engine
            .as_mut()
            .is_some_and(|engine| engine.wait_unused(elapsed_ms))
    }
    /// Whether `action` starts a scan in place of whatever is there: a switch
    /// that opens a panel, unless the open panel takes it as a step back, or
    /// Select with no scan running. A touch never starts a scan: it only
    /// chooses from a panel on screen.
    fn starts_scan(&self, action: &Action, touched: bool) -> bool {
        let steps_back = self
            .engine
            .as_ref()
            .is_some_and(|e| e.technique.steps_back(action.clone()));
        (action.opens_panel() && !steps_back)
            || (self.engine.as_ref().is_none_or(|e| !e.active())
                && *action == Action::Select
                && !touched)
    }
    /// Whether the switches that asked for a scan still drive the scanner:
    /// scanning is armed, by the same source and the same capture of it.
    /// Asked under the lock that starts the scan, because input is released
    /// for it with the scanner unlocked.
    fn driven_by(&self, armed: bool, input_generation: u64, remote: bool) -> bool {
        armed && self.input_generation == input_generation && self.remote == remote
    }
    /// Whether a press that was to start a scan still starts one, asked once
    /// input has been released for it: its switches still drive the scanner,
    /// and `action` still starts a scan in place of whatever is there now.
    fn still_starts_scan(
        &self,
        armed: bool,
        input_generation: u64,
        remote: bool,
        action: &Action,
        touched: bool,
    ) -> bool {
        self.driven_by(armed, input_generation, remote) && self.starts_scan(action, touched)
    }
    /// Whether the panel kept on screen should be shown now: scanning is
    /// armed, the user keeps one, no scan is running, and a panel that could
    /// not be made a moment ago is not tried again every tick.
    fn rest_due(&self, armed: bool, now: Instant) -> bool {
        armed && self.rest_wanted() && self.rest_retry.is_none_or(|at| now >= at)
    }
    /// The user keeps a panel on screen and no scan is running, so the panel
    /// is what belongs there. A session that cannot be made now is that
    /// panel's failure, whether its retry or a switch asked for the session.
    fn rest_wanted(&self) -> bool {
        A::rests(&self.config) && !self.engine.as_ref().is_some_and(Session::active)
    }
    /// The panel kept on screen could not be made. It is tried again
    /// shortly, with scanning still armed: stopping scanning for it would
    /// only arm scanning again to fail the same way. Home says why meanwhile.
    /// The scan that ended has nothing on screen, so its environment goes:
    /// checking its display and window every tick would stop scanning for a
    /// change that no longer matters to anything.
    fn rest_failed(&mut self, error: &str, now: Instant) {
        self.display = None;
        self.message = format!("{KEPT_PANEL_FAILED} {error}");
        self.rest_retry = Some(now + std::time::Duration::from_millis(RETRY_MS));
    }
    /// The panel kept on screen could not be made last time and is being
    /// tried again.
    fn rest_retrying(&self) -> bool {
        self.rest_retry.is_some()
    }
    /// Rests on a session made for the panel kept on screen, in place of the
    /// scan that ended. Returns whether its technique keeps anything there.
    fn rest_on(&mut self, mut session: Session<A::Technique>) -> bool {
        if !session.rest() {
            return false;
        }
        self.install(session);
        true
    }
    /// Puts a session that was just made in place of the one before. A
    /// session could be made, so the panel kept on screen can be too: a
    /// failure to make it is over, whichever of Select, trying a panel or the
    /// retry made this one. Anything said since the failure, such as why
    /// scanning stopped and started again, stands.
    fn install(&mut self, session: Session<A::Technique>) {
        if self.rest_retry.take().is_some() && self.message.starts_with(KEPT_PANEL_FAILED) {
            self.message = READY_MESSAGE.into();
        }
        self.engine = Some(session);
        self.session = self.session.wrapping_add(1);
    }
    fn update_prediction_capture(&self) {
        crate::prediction::set_captured_keys(&prediction_captured_keys(
            self.remote,
            &self.switches,
        ));
    }
    fn arm_local(&mut self, settings: Settings, generation: u64) {
        self.switches = settings;
        self.pressed = Gestures::default();
        self.repeat_stop.clear();
        self.input_generation = generation;
        self.last_tick = Instant::now();
    }
}
pub fn phone_session_changed<A: Adapter>(app: &AppHandle, message: &str) {
    reset_scanner_for_capture::<A>(app, message, Reset::Phone);
}
fn reset_scanner_for_capture<A: Adapter>(app: &AppHandle, message: &str, reset: Reset) {
    let c = app.state::<Controller<A>>();
    c.cancel();
    crate::prediction::set_captured_keys(&[]);
    c.reset_capture(reset, message);
    let cleanup = A::cleanup_input();
    crate::remote_scan::record_cleanup(app, cleanup.is_ok());
    if cleanup.is_err() {
        c.data.lock().unwrap_or_else(|p| p.into_inner()).message =
            "Input cleanup will be retried before scanning resumes.".into();
    }
    if reset == Reset::Recover {
        app.state::<switch_runtime::Controller>()
            .stop_for_recovery();
    } else {
        app.state::<switch_runtime::Controller>().stop();
    }
    hide_scan_feedback();
    // A phone can be the only switch source. Leave just the panel tiles
    // visible while capture is off, without reserving the cursor.
    let mut data = c.data.lock().unwrap_or_else(|p| p.into_inner());
    if let Err(error) = render_retained_panel(&data) {
        data.message = error;
    }
    let token = data.cursor_suppression.take();
    data.cursor_mouse = None;
    drop(data);
    let cursor = app.state::<crate::overlay::CursorOverlay>();
    if let Some((token, _)) = token {
        cursor.end_scan_mouse(token);
        cursor.release_scan(token);
    }
    publish::<A>(app);
}
/// Pauses scanning so settings can be saved. Must run on the main thread, as
/// the commands that call it do. A live remote session survives: only the
/// scanner and the local key broker reset, and the next tick restarts the
/// session with the freshly applied settings.
pub fn pause<A: Adapter>(app: &AppHandle) {
    reset_scanner::<A>(app, "Scanning paused while switches change.");
}
/// Stops scanning outright, ending any remote session, so the local key
/// broker is free for learning a key.
pub fn interrupt<A: Adapter>(app: &AppHandle) {
    disable::<A>(app, "Scanning paused while a switch is learned.");
}
/// Saves new settings and re-arms scanning with them. A failure to arm is not
/// an error here: the settings are saved and the view's message says why
/// scanning is off, and the tick loop keeps trying.
pub fn configure<A: Adapter>(
    app: &AppHandle,
    mut config: A::Config,
) -> Result<View<A::Config, <A::Technique as Technique>::Phase>, String> {
    A::validate(&config)?;
    let path = config_path::<A>(app)?;
    reset_scanner::<A>(app, "Applying scanning settings...");
    let c = app.state::<Controller<A>>();
    {
        let mut d = c.data.lock().unwrap_or_else(|p| p.into_inner());
        A::keep_runtime_config(&mut config, &d.config);
        if let Err(error) = write_config(&path, &config) {
            drop(d);
            disable::<A>(app, "Scanning settings could not be saved.");
            return Err(error);
        }
        d.config = config;
        d.next_attempt = None;
    }
    ensure::<A>(app);
    publish::<A>(app);
    Ok(c.view())
}
/// Why scanning should stay off, if it should. Pure, so it is safe every tick.
fn wanted<A: Adapter>(app: &AppHandle, config: &A::Config) -> Result<(), String> {
    if !crate::licensing::allowed(app) {
        return Err(crate::licensing::LOCKED.into());
    }
    if !cfg!(any(target_os = "windows", target_os = "macos")) {
        return Err("Switch scanning is not available on this platform.".into());
    }
    if switch_keys_released(app) {
        return Err(SWITCH_KEYS_RELEASED_MESSAGE.into());
    }
    let controller = app.state::<switch_runtime::Controller>();
    if let Some(message) = controller.paused() {
        return Err(message.into());
    }
    let switches = controller.view();
    if let Some(error) = switches.error {
        return Err(error);
    }
    if switches.capture.active {
        return Err("Learning a switch. Scanning resumes afterwards.".into());
    }
    switches_cover::<A>(&switches.settings.into_local(), config)?;
    A::ready(app)
}
/// Whether `local`, this computer's switches, can drive the scanning
/// `config` asks for. Manual scanning needs Next and Previous as well as
/// Select, and one manual scanner is enough to need them.
fn switches_cover<A: Adapter>(local: &Settings, config: &A::Config) -> Result<(), String> {
    local.validate_actions(true)?;
    if A::switches(config).automatic {
        return Ok(());
    }
    // Select is covered, so only Next or Previous can be missing now.
    local
        .required_actions(false)
        .map_err(|error| A::manual_scanning_blocked(config).unwrap_or(error))
}
/// Reserves the switch keys and readies the overlay. Leaves nothing behind on
/// failure: the broker only enables after every key registered. Only failures
/// here start the retry backoff; environment conditions are re-read each tick.
///
/// On Windows the capture worker takes seconds to start, so this returns
/// `Armed::Starting` instead of waiting, and the next tick asks again. The
/// main thread never waits for the worker.
fn arm<A: Adapter>(app: &AppHandle, config: &A::Config) -> Result<Armed, String> {
    let switches = app.state::<switch_runtime::Controller>();
    // Prepared before the first attempt, or once the worker that attempt
    // started is ready, but never each tick while it starts.
    let prepared = !switches.starting();
    if prepared {
        A::prepare(app)?;
    }
    HOST.with(|slot| {
        if slot.borrow().is_none() {
            *slot.borrow_mut() = Some(Host::new()?);
        }
        Ok::<_, String>(())
    })?;
    let generation = match switches.enable(A::switches(config).automatic)? {
        switch_runtime::Begun::Starting(_) => return Ok(Armed::Starting),
        switch_runtime::Begun::Active(generation) => generation,
    };
    if !prepared {
        if let Err(error) = A::prepare(app) {
            switches.stop();
            return Err(error);
        }
    }
    let c = app.state::<Controller<A>>();
    let mut d = c.data.lock().unwrap_or_else(|p| p.into_inner());
    d.arm_local(switches.settings().into_local(), generation);
    d.update_prediction_capture();
    Ok(Armed::Ready)
}
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Armed {
    Ready,
    /// The capture worker is still starting. Not a failure: no backoff.
    Starting,
}
/// A Windows unsubscribe can invalidate the session while capture starts,
/// before Bluetooth reports the phone gone. Ignore even a successful start
/// in that case, along with any edges polled for the old session.
enum RemoteStart {
    Cancelled,
    Failed(String),
    Capture(Armed),
}
fn remote_start_outcome(start: Result<Armed, String>, current: bool) -> RemoteStart {
    match start {
        _ if !current => RemoteStart::Cancelled,
        Err(error) => RemoteStart::Failed(error),
        Ok(state) => RemoteStart::Capture(state),
    }
}
const STARTING_MESSAGE: &str = "Starting switch capture...";
const READY_MESSAGE: &str = "Ready. Press the select switch to begin.";
/// Leads the reason a panel kept on screen could not be shown.
const KEPT_PANEL_FAILED: &str = "The panel kept on screen could not be shown.";
/// What `ensure` does with an attempt's outcome: the message to show,
/// whether to wait before the next attempt, and whether scanning is on.
fn settle_attempt(outcome: Result<Armed, (String, bool)>) -> (String, bool, bool) {
    match outcome {
        Ok(Armed::Ready) => (READY_MESSAGE.into(), false, true),
        Ok(Armed::Starting) => (STARTING_MESSAGE.into(), false, false),
        Err((message, failed)) => (message, failed, false),
    }
}
/// Arms scanning if it is wanted and not already running. Main thread only.
fn ensure<A: Adapter>(app: &AppHandle) {
    let c = app.state::<Controller<A>>();
    if c.enabled.load(Ordering::SeqCst) || c.halted.load(Ordering::SeqCst) {
        return;
    }
    let (config, due) = {
        let d = c.data.lock().unwrap_or_else(|p| p.into_inner());
        (
            d.config.clone(),
            d.next_attempt.is_none_or(|at| Instant::now() >= at),
        )
    };
    let outcome = match wanted::<A>(app, &config) {
        Err(reason) => {
            // A worker still starting for scanning must not outlive the
            // reason scanning stopped wanting it.
            app.state::<switch_runtime::Controller>().abandon_start();
            Err((reason, false))
        }
        Ok(()) if !due => return,
        Ok(()) => arm::<A>(app, &config).map_err(|e| (e, true)),
    };
    let (message, failed, ready) = settle_attempt(outcome);
    let mut d = c.data.lock().unwrap_or_else(|p| p.into_inner());
    if failed {
        d.next_attempt = Some(Instant::now() + std::time::Duration::from_millis(RETRY_MS));
    } else if ready {
        d.next_attempt = None;
    }
    let changed = ready || d.message != message;
    d.message = if ready && d.engine.is_some() {
        "Local scanning resumed.".into()
    } else {
        message
    };
    drop(d);
    if ready {
        c.enabled.store(true, Ordering::SeqCst);
    }
    if changed {
        publish::<A>(app);
    }
}
fn prediction_captured_keys(remote: bool, settings: &Settings) -> Vec<String> {
    let mut keys = vec!["Escape".to_owned()];
    if !remote {
        keys.extend(settings.bindings.iter().map(|b| b.key.clone()));
    }
    keys
}
/// Remote input never passes through local switch capture, so a capture
/// failure only restarts remote scanning in place. Escape and the local
/// emergency hold still end the session.
fn local_stop_ends_remote(reason: crate::switch_input::StopReason) -> bool {
    use crate::switch_input::StopReason;
    !matches!(
        reason,
        StopReason::CaptureLost | StopReason::HeartbeatTimeout | StopReason::QueueOverflow
    )
}
fn source_is_current(remote: bool, remote_current: bool, local_current: bool) -> bool {
    if remote {
        remote_current
    } else {
        local_current
    }
}
fn input_active(app: &AppHandle, generation: u64, remote: bool) -> bool {
    source_is_current(
        remote,
        crate::remote_scan::active_generation(app, generation),
        app.state::<switch_runtime::Controller>()
            .active_generation(generation),
    )
}
const LOCAL_PAUSED: &str = "Mobile device connected. Local scanning stopped.";
fn phone_connected(app: &AppHandle) -> bool {
    app.state::<crate::state::AppModel>().snapshot().bluetooth
        == crate::state::BluetoothState::Connected
}
fn pending_local_events(events: &mut Vec<Event>, paused: bool) {
    // Escape and capture failures still take priority over a connection.
    if paused {
        events.retain(|event| !matches!(event, Event::Switch { .. }));
    }
}
fn reset_after_failure<A: Adapter>(app: &AppHandle, error: &str) {
    let connected = phone_connected(app);
    let reset = app
        .state::<Controller<A>>()
        .data
        .lock()
        .unwrap_or_else(|p| p.into_inner())
        .failure_reset(connected, |generation| {
            crate::remote_scan::active_generation(app, generation)
        });
    if reset == Reset::Phone && crate::licensing::allowed(app) {
        phone_session_changed::<A>(
            app,
            if connected {
                LOCAL_PAUSED
            } else {
                crate::remote_scan::REMOTE_STOPPED
            },
        );
    } else {
        disable::<A>(app, error);
    }
}
fn switch<A: Adapter>(app: &AppHandle, action: Action, input_generation: u64, remote: bool) {
    press::<A>(app, action, None, input_generation, remote);
}
/// A mouse click or touch on a tile of the panel. It acts as a press of
/// Select on that tile, from whichever source is driving the scan, so it is
/// refused wherever a switch press would be.
fn touch<A: Adapter>(app: &AppHandle, at: (f64, f64)) {
    let c = app.state::<Controller<A>>();
    let (input_generation, remote, switch_held) = {
        let d = c.data.lock().unwrap_or_else(|p| p.into_inner());
        (
            d.input_generation,
            d.remote,
            d.pressed.held() || d.repeat_stop.held(),
        )
    };
    if !takes_touch(
        remote,
        crate::remote_scan::active(app),
        phone_connected(app),
        switch_held,
    ) {
        return;
    }
    press::<A>(app, Action::Select, Some(at), input_generation, remote);
}
/// Whether a touch may act now. A phone that has connected takes over from
/// the local switches, and until its session is running nothing drives the
/// scan. A switch that is held down has yet to act, and what it does on
/// release was meant for the panel as it is, not one a touch opens.
fn takes_touch(
    remote: bool,
    phone_session: bool,
    phone_connected: bool,
    switch_held: bool,
) -> bool {
    remote == phone_session && (remote || !phone_connected) && !switch_held
}
/// Handles a switch action, or, with `touched`, a touch at that point that
/// stands for Select.
fn press<A: Adapter>(
    app: &AppHandle,
    action: Action,
    touched: Option<(f64, f64)>,
    input_generation: u64,
    remote: bool,
) {
    if touched.is_none() {
        // A switch may put another panel under a press that is still held.
        crate::panel_clicks::forget();
    }
    if !crate::licensing::allowed(app) {
        return;
    }
    let c = app.state::<Controller<A>>();
    if !c.enabled.load(Ordering::SeqCst) {
        return;
    }
    if !input_active(app, input_generation, remote) {
        // Capture that stopped is dealt with by its own event. A touch only
        // goes unanswered.
        if touched.is_some() {
            return;
        }
        if remote {
            phone_session_changed::<A>(app, crate::remote_scan::REMOTE_STOPPED);
        } else {
            reset_scanner_for_capture::<A>(app, "Switch capture stopped.", Reset::Recover);
        }
        return;
    }
    // The gestures keep a press action whose switch also has a panel on
    // hold, so a click arriving now still yields to the countdown.
    // A touch is not a switch. It counts as use only once it has chosen a
    // tile, which the session sees to.
    let (action, counting_down) = if touched.is_some() {
        (action, false)
    } else {
        c.data
            .lock()
            .unwrap_or_else(|p| p.into_inner())
            .switch_arrived(action)
    };
    let runs_now = A::immediate_selection(&action).is_some();
    let action = during_countdown(action, runs_now, counting_down);
    if action == Action::ToggleMouseBlocks {
        // A saved preference, not a scan step: the scan keeps its place and
        // the next tick reads the new movement into an open mouse panel.
        let model = app.state::<crate::state::AppModel>();
        match model.toggle_mouse_movement() {
            Ok(_) => crate::state::emit_state(app, &model.shared),
            Err(_) => eprintln!("Switchify could not save the mouse movement."),
        }
        return;
    }
    {
        let mut d = c.data.lock().unwrap_or_else(|p| p.into_inner());
        let Data { config, engine, .. } = &mut *d;
        let mut next = config.clone();
        if A::apply_setting_action(
            &action,
            &mut next,
            engine.as_mut().map(|e| &mut e.technique),
        ) {
            // Like the saved mode, the change holds in memory if the file
            // cannot be written, and the next save persists it.
            if config_path::<A>(app)
                .and_then(|path| write_config(&path, &next))
                .is_err()
            {
                eprintln!("Switchify could not save the scanning settings.");
            }
            *config = next;
            drop(d);
            publish::<A>(app);
            return;
        }
    }
    if let Some(request) = A::immediate_selection(&action) {
        // A refused or failed click says why and leaves scanning running. A
        // held drag refuses the click rather than being dropped.
        if let Err(error) = immediate::<A>(app, request) {
            let mut d = c.data.lock().unwrap_or_else(|p| p.into_inner());
            d.message = error;
            if let Some(engine) = d.engine.as_mut().filter(|engine| engine.active()) {
                A::immediate_refused(&mut engine.technique);
            }
        }
        publish::<A>(app);
        return;
    }
    if matches!(action, Action::Cancel | Action::Stop) {
        // Escape resets the scan; the next tick re-arms the keys.
        disable::<A>(app, "Escape pressed. Scanning reset.");
        return;
    }
    // Do not act on a scan the user cannot see during the native handoff.
    // A press that only brings back the panel that hid unused acts on
    // nothing, so it need not wait: dropping it would leave the panel hidden.
    let d = c.data.lock().unwrap_or_else(|p| p.into_inner());
    let acts_unseen = !d.wakes_panel(&action)
        && d.cursor_suppression.is_some_and(|(token, _)| {
            !app.state::<crate::overlay::CursorOverlay>()
                .scan_ready(token)
        });
    drop(d);
    if acts_unseen {
        return;
    }
    if touched.is_none() {
        hide_prompt();
    }
    let result = (|| -> Result<(), String> {
        let mut d = c.data.lock().unwrap_or_else(|p| p.into_inner());
        if d.starts_scan(&action, touched.is_some()) {
            if matches!(action, Action::OpenMenu(_) | Action::OpenCustomPanel(_)) {
                crate::prediction::close();
            }
            // While input is released the scanner can stop or change hands,
            // or the capture this press came from can end. Whatever did that
            // sees to the scanner, so the press then does nothing. Nothing
            // today changes what the action would start while input is
            // released: asking that again guards against a change that does.
            let Some(admitted) = released(
                &c,
                d,
                || release_input::<A>(app, input_generation, remote),
                |d| {
                    d.still_starts_scan(
                        c.enabled.load(Ordering::SeqCst),
                        input_generation,
                        remote,
                        &action,
                        touched.is_some(),
                    )
                },
            )?
            else {
                return Ok(());
            };
            d = admitted;
            // Made in the lock scope that installs it, so it has any panels
            // and settings saved while input was released.
            let (session, display) = match next_session(app, &d) {
                Ok(made) => made,
                // With a panel kept on screen and none showing, this is the
                // failure its retry already deals with. Scanning stays armed
                // for it: stopping would end a phone's session as well.
                Err(error) if d.rest_wanted() => {
                    d.rest_failed(&error, Instant::now());
                    return Ok(());
                }
                Err(error) => return Err(error),
            };
            d.install(session);
            d.display = Some(display);
        }
        // If the scanner changed hands while input was released for a
        // window that lost focus, the press does nothing, as above.
        let Some(mut d) = settle_environment(app, &c, d)? else {
            return Ok(());
        };
        A::validate_environment(app, d.display.as_ref())?;
        let point = match touched {
            // The touch chose from the panel as it was drawn. If settling
            // or anything since has changed the panel, it chose nothing.
            Some(at) => {
                let open = d.engine.as_ref().map(|e| e.technique.open_panel());
                let taken = d.engine.as_mut().and_then(|e| {
                    TILES
                        .with(|slot| slot.borrow().1.tiles == e.frame().tiles)
                        .then(|| e.touched(at))
                        .flatten()
                });
                // A touch that took nothing leaves the scan, its timing
                // and what is on screen as they were.
                let Some(chosen) = taken else {
                    return Ok(());
                };
                // If it opened another panel, a second press that began
                // before this one was read was not made on that panel, even
                // if the two look alike. On the same panel the press stands,
                // so quick taps on a keyboard are all typed.
                if d.engine.as_ref().map(|e| e.technique.open_panel()) != open {
                    crate::panel_clicks::cancelled();
                }
                chosen
            }
            None => d.engine.as_mut().and_then(|e| e.action(action)),
        };
        if let Some(engine) = d.engine.as_mut() {
            A::remember(app, &mut engine.technique);
        }
        if let Some(mode) = d.engine.as_ref().map(|e| &e.technique) {
            let mut config = d.config.clone();
            if A::sync_mode(&mut config, mode) {
                // The mode is a preference: keep it in memory and let the action run
                // even if the file cannot be written; the next save persists it.
                if config_path::<A>(app)
                    .and_then(|path| write_config(&path, &config))
                    .is_err()
                {
                    eprintln!("Switchify could not save the scanning mode.");
                }
                d.config = config;
            }
        }
        d.last_tick = Instant::now();
        let display = d.display.clone();
        drop(d);
        if let Some(point) = point {
            dispatch::<A>(app, point, display.as_ref(), input_generation, remote)?;
        }
        // Before drawing, so a panel kept on screen never leaves it when
        // the action ended the scan.
        rest_between_scans::<A>(app)?;
        render::<A>(app, None)
    })();
    if let Err(error) = result {
        reset_after_failure::<A>(app, &error);
    } else {
        publish::<A>(app);
    }
}
/// The scanner, locked.
type Locked<'c, A> = std::sync::MutexGuard<'c, Data<A>>;
/// The session counter, the controller's generation and whether scanning is
/// on: see `Controller::standing`.
type Standing = (u64, u64, bool);
/// Gives up the scanner's lock for `release`, a call into the platform, and
/// takes it again. Another thread can change the scanner meanwhile, so what
/// was decided under the lock given up is asked again. The lock is handed
/// back only if `release` says to go on and `still_wanted` holds under the
/// new lock. Otherwise, and on an error, the scanner is left unlocked.
fn released<'c, A: Adapter>(
    controller: &'c Controller<A>,
    data: Locked<'c, A>,
    release: impl FnOnce() -> Result<bool, String>,
    still_wanted: impl FnOnce(&Data<A>) -> bool,
) -> Result<Option<Locked<'c, A>>, String> {
    drop(data);
    if !release()? {
        return Ok(None);
    }
    let data = controller.data.lock().unwrap_or_else(|p| p.into_inner());
    Ok(still_wanted(&data).then_some(data))
}
/// Releases input for a scan that a switch asked for, and says whether the
/// capture that switch came from is still the one running.
fn release_input<A: Adapter>(
    app: &AppHandle,
    input_generation: u64,
    remote: bool,
) -> Result<bool, String> {
    A::prepare(app)?;
    Ok(input_active(app, input_generation, remote))
}
/// Settles the environment under the lock. When settling asks for input to
/// be released, `release` does that with the scanner unlocked and settling
/// is asked again. Returns the lock, or `None`, with the scanner left
/// unlocked, when the session was replaced, reset or stopped, or scanning was
/// cancelled, while input was released: whatever did that sees to the
/// scanner.
fn settled<'c, A: Adapter>(
    controller: &'c Controller<A>,
    mut data: Locked<'c, A>,
    mut settle: impl FnMut(&mut Data<A>, bool) -> Result<Settled, String>,
    release: impl FnOnce() -> Result<(), String>,
) -> Result<Option<Locked<'c, A>>, String> {
    if settle(&mut data, false)? == Settled::Ready {
        return Ok(Some(data));
    }
    let standing = controller.standing(&data);
    let same_session = |data: &Data<A>| controller.standing(data) == standing;
    let Some(mut data) = released(controller, data, || release().map(|()| true), same_session)?
    else {
        return Ok(None);
    };
    // Input has just been released, so asking for that again adds nothing:
    // an environment left unsettled is settled by the next call.
    settle(&mut data, true)?;
    Ok(Some(data))
}
/// `settled` for the adapter's environment and its input.
fn settle_environment<'c, A: Adapter>(
    app: &AppHandle,
    controller: &'c Controller<A>,
    data: Locked<'c, A>,
) -> Result<Option<Locked<'c, A>>, String> {
    let settle = |data: &mut Data<A>, input_released: bool| {
        let Data {
            display, engine, ..
        } = data;
        A::settle_environment(
            app,
            display.as_mut(),
            engine.as_mut().map(|e| &mut e.technique),
            input_released,
        )
    };
    settled(controller, data, settle, A::cleanup_input)
}
/// Runs `work`, which a poll left to be done with the scanner unlocked, then
/// takes the lock again and gives the result to the technique that was
/// polled. `standing` is the scanner's when the poll was admitted. If its session was replaced, reset or stopped meanwhile, or
/// scanning was cancelled, the result is given to no technique. Returns the
/// lock and whether the session is still the one that was polled, and still
/// wanted.
fn unlocked<'c, A: Adapter>(
    controller: &'c Controller<A>,
    data: Locked<'c, A>,
    standing: Standing,
    work: Unlocked<A::Technique>,
) -> (Locked<'c, A>, bool) {
    drop(data);
    let finish = work();
    let mut data = controller.data.lock().unwrap_or_else(|p| p.into_inner());
    let same = controller.standing(&data) == standing;
    finish(
        data.engine
            .as_mut()
            .filter(|_| same)
            .map(|engine| &mut engine.technique),
    );
    (data, same)
}
/// A session for the scan that follows the one before, with what that one
/// left behind, and the environment it starts in.
fn next_session<A: Adapter>(
    app: &AppHandle,
    data: &Data<A>,
) -> Result<(Session<A::Technique>, A::Environment), String> {
    let (mut technique, environment) = A::create(app, data.config.clone())?;
    if let Some(previous) = data.engine.as_ref() {
        A::carry_over(&previous.technique, &mut technique);
    }
    Ok((
        Session::new(technique, A::switches(&data.config).automatic),
        environment,
    ))
}
/// With a panel kept on screen, shows it whenever scanning is on and no scan
/// is running: once scanning is ready, and as soon as a scan ends. It is a
/// new session, as the one Select starts is. Main thread only.
fn rest_between_scans<A: Adapter>(app: &AppHandle) -> Result<(), String> {
    let c = app.state::<Controller<A>>();
    let now = Instant::now();
    // Whether scanning is armed is read here, not before the scan acted:
    // what it did can have stopped scanning, and the reset that follows
    // would take the panel away again.
    let due = |d: &Data<A>| d.rest_due(c.enabled.load(Ordering::SeqCst), now);
    // The session, or none with the failure noted for Home and the retry.
    let make = |d: &mut Data<A>| {
        next_session(app, d)
            .map_err(|error| d.rest_failed(&error, now))
            .ok()
    };
    let mut d = c.data.lock().unwrap_or_else(|p| p.into_inner());
    if !due(&d) {
        return Ok(());
    }
    // A panel that could not be made last time is tried before input is
    // released, so a failure that lasts releases nothing on each retry.
    if d.rest_retrying() && make(&mut d).is_none() {
        drop(d);
        publish::<A>(app);
        return Ok(());
    }
    // Whether the panel is still due is asked again once input is released.
    let Some(mut d) = released(&c, d, || A::prepare(app).map(|()| true), due)? else {
        return Ok(());
    };
    // Made in the lock scope that installs it, so it has any panels and
    // settings saved while input was released.
    let Some((session, environment)) = make(&mut d) else {
        drop(d);
        publish::<A>(app);
        return Ok(());
    };
    if !d.rest_on(session) {
        return Ok(());
    }
    d.display = Some(environment);
    if let Some(d) = settle_environment(app, &c, d)? {
        A::validate_environment(app, d.display.as_ref())?;
    }
    Ok(())
}
/// Whether a local or phone switch was pressed down among what one tick read.
fn switch_went_down(local: &[Event], phone: Option<&[crate::remote_scan::Edge]>) -> bool {
    local.iter().any(|event| {
        matches!(
            event,
            Event::Switch {
                action: crate::switch_input::Action::Pressed,
                ..
            }
        )
    }) || phone.is_some_and(|edges| {
        edges
            .iter()
            .any(|edge| matches!(edge, crate::remote_scan::Edge::Down(_)))
    })
}
/// During an Auto select countdown every switch opens the action menu, so a
/// click that would run outside the scan becomes Select there.
fn during_countdown(action: Action, immediate: bool, counting_down: bool) -> Action {
    if immediate && counting_down {
        Action::Select
    } else {
        action
    }
}
/// Runs a request outside the scan: the technique is neither told nor moved,
/// so the scan carries on where it was, idle or not. It skips the cursor
/// handoff check `switch` makes, because nothing here depends on the scan's
/// visuals being on screen.
fn immediate<A: Adapter>(
    app: &AppHandle,
    request: <A::Technique as Technique>::Selection,
) -> Result<(), String> {
    A::validate_environment(app, None)?;
    let c = app.state::<Controller<A>>();
    let (preserve, mouse_token, active_feedback) = {
        let d = c.data.lock().unwrap_or_else(|p| p.into_inner());
        let technique = d.engine.as_ref().map(|engine| &engine.technique);
        (
            technique.is_none_or(|technique| A::preserve_visuals(app, technique, &request)),
            d.cursor_suppression
                .map(|(token, _)| token)
                .filter(|_| d.cursor_mouse.is_some()),
            technique.and_then(A::cursor_feedback),
        )
    };
    if !preserve {
        hide_scan_visuals();
    }
    let feedback = mouse_action_feedback(A::cursor_action_feedback(&request), active_feedback);
    A::activate(app, request)?;
    // The click has happened, so a cue the overlay cannot show now, such as
    // during the cursor handoff, is not reported as a failed click.
    if let (Some(token), Some(feedback)) = (mouse_token, feedback) {
        let overlay = app.state::<crate::overlay::CursorOverlay>();
        if overlay.scan_ready(token) {
            let settings = app.state::<crate::state::AppModel>().snapshot().settings;
            let _ = overlay.show_scan_mouse(token, feedback, settings);
        }
    }
    Ok(())
}
fn dispatch<A: Adapter>(
    app: &AppHandle,
    request: <A::Technique as Technique>::Selection,
    environment: Option<&A::Environment>,
    input_generation: u64,
    remote: bool,
) -> Result<(), String> {
    if !crate::licensing::allowed(app) {
        return Err(crate::licensing::LOCKED.into());
    }
    A::validate_environment(app, environment)?;
    let c = app.state::<Controller<A>>();
    if !c.enabled.load(Ordering::SeqCst) || !input_active(app, input_generation, remote) {
        return Err("Scan action was cancelled.".into());
    }
    let preserve = {
        let d = c.data.lock().unwrap_or_else(|p| p.into_inner());
        d.engine
            .as_ref()
            .is_some_and(|engine| A::preserve_visuals(app, &engine.technique, &request))
    };
    if !preserve {
        hide_scan_visuals();
    }
    let deferred = A::deferred(&request);
    let pointer_feedback = A::cursor_action_feedback(&request);
    match A::activate(app, request) {
        Ok(environment) => {
            let mut d = c.data.lock().unwrap_or_else(|p| p.into_inner());
            if let Some(environment) = environment {
                d.display = Some(environment);
            }
            if let Some(engine) = d.engine.as_mut() {
                if !deferred {
                    engine.technique.execution_succeeded();
                }
            }
            let pointer_feedback = mouse_action_feedback(
                pointer_feedback,
                d.engine
                    .as_ref()
                    .and_then(|engine| A::cursor_feedback(&engine.technique)),
            );
            let mouse_token = d
                .cursor_suppression
                .map(|(token, _)| token)
                .filter(|_| d.cursor_mouse.is_some());
            drop(d);
            if let (Some(token), Some(feedback)) = (mouse_token, pointer_feedback) {
                let settings = app.state::<crate::state::AppModel>().snapshot().settings;
                app.state::<crate::overlay::CursorOverlay>()
                    .show_scan_mouse(token, feedback, settings)?;
            }
        }
        Err(error) => {
            crate::prediction::stop();
            A::cleanup_input()?;
            let mut d = c.data.lock().unwrap_or_else(|p| p.into_inner());
            d.message = error.clone();
            if let Some(engine) = d.engine.as_mut() {
                engine.execution_failed(error);
            }
        }
    }
    {
        let mut d = c.data.lock().unwrap_or_else(|p| p.into_inner());
        if d.engine.as_ref().is_some_and(|e| !e.active()) {
            d.display = None;
        }
    }
    Ok(())
}

fn mouse_action_feedback(
    action: Option<crate::input::PointerFeedback>,
    active: Option<crate::input::PointerFeedback>,
) -> Option<crate::input::PointerFeedback> {
    match (action, active) {
        (
            Some(crate::input::PointerFeedback::Scroll { .. }),
            Some(repeat @ crate::input::PointerFeedback::RepeatScroll { .. }),
        ) => Some(repeat),
        (feedback, _) => feedback,
    }
}
type PictureSlot<Content> = RefCell<(Option<Host>, Option<Content>)>;
thread_local! {
    static FOREGROUND: PictureSlot<crate::scan_sketch::Sketch> = const { RefCell::new((None, None)) };
}
fn render_picture<Content: Clone + PartialEq>(
    slot: &PictureSlot<Content>,
    content: Option<&Content>,
    present: impl FnOnce(&mut Host, &Content) -> Result<(), String>,
) -> Result<(), String> {
    let mut slot = slot.borrow_mut();
    if slot.1.as_ref() == content {
        return Ok(());
    }
    slot.1 = None;
    if let Some(content) = content {
        let host = match &mut slot.0 {
            Some(host) => host,
            empty => empty.insert(Host::new()?),
        };
        present(host, content)?;
        slot.1 = Some(content.clone());
    } else if let Some(host) = slot.0.as_mut() {
        host.hide();
    }
    Ok(())
}
fn hide_picture<Content>(slot: &PictureSlot<Content>) {
    clear_cached_visual(&mut slot.borrow_mut(), |host| {
        if let Some(host) = host {
            host.hide();
        }
    });
}

/// Shows each cell of the sketch in a window of its own and hides the rest.
fn render_sketch(
    sketch: Option<&crate::scan_sketch::Sketch>,
    under: &[crate::scanning::PaintedRect],
) -> Result<(), String> {
    SKETCH.with(|slot| {
        let mut slot = slot.borrow_mut();
        let (hosts, last) = &mut *slot;
        // The highlight's fill is presented first and can end up above cells
        // that are not redrawn: macOS orders its panels front on every
        // presentation, and Windows puts a window it shows again on top.
        let raise = !under.is_empty() && (cfg!(target_os = "macos") || hosts.under != under);
        hosts.under.clear();
        hosts.under.extend_from_slice(under);
        if last.as_ref() == sketch {
            if raise {
                hosts.raise_all();
            }
            return Ok(());
        }
        // Forgotten while drawing, so a failure part way never leaves a
        // half-drawn sketch to compare the next one against.
        let previous = last.take();
        let cells = sketch.map_or_else(Vec::new, crate::scan_sketch::Sketch::cells);
        hosts.retire(|place| cells.iter().any(|&cell| SketchHosts::place(cell) == place));
        if let Some(sketch) = sketch {
            for &cell in &cells {
                let place = SketchHosts::place(cell);
                // A shown cell whose shapes have not changed already has its
                // pixels, so it is neither drawn nor compared again. The
                // display's scale is not part of this: a display that changes
                // scale changes the bounds Radar is drawn in.
                if hosts.shows(place)
                    && previous
                        .as_ref()
                        .is_some_and(|previous| sketch.draws_alike(previous, cell))
                {
                    continue;
                }
                hosts
                    .at(place)?
                    .picture(cell, |ratio| sketch.draw(cell, ratio))?;
            }
        }
        if raise {
            hosts.raise_all();
        }
        *last = sketch.cloned();
        Ok(())
    })
}

/// Sketch windows, each kept for one place on the display while something
/// is drawn there. A cell that has not changed keeps its window, rect and
/// pixels, so it is not sent again when the foreground moves elsewhere.
struct SketchHosts {
    shown: Vec<((i64, i64), Host)>,
    spare: Vec<Host>,
    /// What the scan host last presented under the sketch.
    under: Vec<crate::scanning::PaintedRect>,
}
impl SketchHosts {
    const fn new() -> Self {
        Self {
            shown: Vec::new(),
            spare: Vec::new(),
            under: Vec::new(),
        }
    }
    fn shows(&self, place: (i64, i64)) -> bool {
        self.shown.iter().any(|(p, _)| *p == place)
    }
    fn raise_all(&self) {
        for (_, host) in &self.shown {
            host.raise();
        }
    }
    fn place(cell: crate::scanning::Rect) -> (i64, i64) {
        (cell.x.round() as i64, cell.y.round() as i64)
    }
    /// Hides and sets aside every window whose place is no longer drawn.
    fn retire(&mut self, keep: impl Fn((i64, i64)) -> bool) {
        let mut index = 0;
        while index < self.shown.len() {
            if keep(self.shown[index].0) {
                index += 1;
            } else {
                let (_, mut host) = self.shown.swap_remove(index);
                host.hide();
                self.spare.push(host);
            }
        }
    }
    fn hide_all(&mut self) {
        self.under.clear();
        self.retire(|_| false);
        for host in &mut self.spare {
            host.hide();
        }
    }
    fn at(&mut self, place: (i64, i64)) -> Result<&mut Host, String> {
        let index = match self.shown.iter().position(|(p, _)| *p == place) {
            Some(index) => index,
            None => {
                let host = match self.spare.pop() {
                    Some(host) => host,
                    None => Host::new()?,
                };
                self.shown.push((place, host));
                self.shown.len() - 1
            }
        };
        Ok(&mut self.shown[index].1)
    }
}

// Rendering can fail after a native window is shown but before its cache is
// committed. Cleanup must never rely on that cache to decide whether to hide.
fn clear_cached_visual<H, C: Default>(state: &mut (H, C), hide: impl FnOnce(&mut H)) {
    hide(&mut state.0);
    state.1 = C::default();
}

fn hide_tiles(state: &mut (TileHosts, TileCache)) {
    crate::panel_clicks::shown(None);
    clear_cached_visual(state, |hosts| {
        for host in hosts.iter_mut() {
            host.hide();
        }
    });
}

fn idle_tiles(technique: &impl Technique) -> Vec<crate::scanning::FrameTile> {
    let mut tiles = technique.frame().tiles;
    for tile in &mut tiles {
        tile.selected = false;
        if let Some(style) = &mut tile.style {
            style.row_scan = None;
        }
    }
    tiles
}
fn render_retained_panel<A: Adapter>(data: &Data<A>) -> Result<(), String> {
    if let Some(engine) = &data.engine {
        // Nothing can be chosen while scanning is off, so only Settings
        // takes clicks.
        let result = render_tiles(
            &idle_tiles(&engine.technique),
            A::panel_opacity(&data.config),
            crate::scanning::ClickArea::MenuBar,
        );
        if result.is_err() {
            TILES.with(|slot| hide_tiles(&mut slot.borrow_mut()));
        }
        result
    } else {
        TILES.with(|slot| hide_tiles(&mut slot.borrow_mut()));
        Ok(())
    }
}
fn hide_scan_visuals() {
    hide_scan_feedback();
    TILES.with(|slot| hide_tiles(&mut slot.borrow_mut()));
}
fn hide_scan_feedback() {
    for slot in [&HOST, &PROMPT, &LABEL] {
        slot.with(|host| {
            if let Some(host) = host.borrow_mut().as_mut() {
                host.hide();
            }
        });
    }
    COUNTDOWN.with(hide_picture);
    FOREGROUND.with(hide_picture);
    SKETCH.with(|slot| clear_cached_visual(&mut slot.borrow_mut(), SketchHosts::hide_all));
}
#[cfg_attr(
    target_os = "macos",
    allow(dead_code, reason = "macOS renders the whole panel through TilePanel")
)]
fn update_tiles(
    previous: &[crate::scanning::FrameTile],
    tiles: &[crate::scanning::FrameTile],
    host_count: usize,
    mut present: impl FnMut(usize, Option<&crate::scanning::FrameTile>) -> Result<(), String>,
) -> Result<(), String> {
    let background_changed = tiles
        .iter()
        .enumerate()
        .any(|(index, tile)| tile.is_panel_background() && previous.get(index) != Some(tile));
    for index in 0..host_count {
        let tile = tiles.get(index);
        if !background_changed && previous.get(index) == tile {
            continue;
        }
        present(index, tile)?;
    }
    Ok(())
}
/// How much of a panel on screen is drawn again for the next one.
#[cfg(not(target_os = "macos"))]
#[derive(Debug, PartialEq)]
enum Redraw {
    /// The tiles that differ.
    Changed,
    /// Every tile, in the windows it already has, so the panel does not blink.
    Every,
    /// Every tile, with all windows hidden first.
    Afresh,
}
#[cfg(not(target_os = "macos"))]
fn redraw(
    shown: &TileCache,
    tiles: usize,
    opacity: u8,
    clicks: crate::scanning::ClickArea,
) -> Redraw {
    if shown.opacity != opacity {
        Redraw::Afresh
    } else if shown.clicks == clicks {
        Redraw::Changed
    } else if tiles < shown.tiles.len() {
        // Drawing every tile forgets which windows the last panel used, so
        // the ones left over have to be hidden before that.
        Redraw::Afresh
    } else {
        Redraw::Every
    }
}
fn render_tiles(
    tiles: &[crate::scanning::FrameTile],
    opacity: u8,
    clicks: crate::scanning::ClickArea,
) -> Result<(), String> {
    TILES.with(|slot| {
        let mut slot = slot.borrow_mut();
        if slot.1.tiles == tiles
            && (tiles.is_empty() || (slot.1.opacity == opacity && slot.1.clicks == clicks))
        {
            return Ok(());
        }
        #[cfg(target_os = "macos")]
        {
            if slot.0.is_none() {
                slot.0 = Some(crate::scan_host::TilePanel::new()?);
            }
            if let Some(panel) = &mut slot.0 {
                panel.present(tiles, opacity, clicks)?;
            }
        }
        #[cfg(not(target_os = "macos"))]
        {
            // Unchanged tiles are not presented again, so a change that
            // reaches every tile has to forget them first.
            match redraw(&slot.1, tiles.len(), opacity, clicks) {
                Redraw::Changed => {}
                Redraw::Every => slot.1.tiles.clear(),
                Redraw::Afresh => hide_tiles(&mut slot),
            }
            let (hosts, previous) = &mut *slot;
            if let Err(error) = present_tiles(hosts, previous, tiles, opacity, clicks) {
                hide_tiles(&mut slot);
                return Err(error);
            }
        }
        slot.1.tiles = tiles.to_vec();
        slot.1.opacity = opacity;
        slot.1.clicks = clicks;
        crate::panel_clicks::shown(Some((tiles, clicks)));
        Ok(())
    })
}
#[cfg(not(target_os = "macos"))]
fn present_tiles(
    hosts: &mut Vec<Host>,
    previous: &mut TileCache,
    tiles: &[crate::scanning::FrameTile],
    _opacity: u8,
    clicks: crate::scanning::ClickArea,
) -> Result<(), String> {
    #[cfg(target_os = "windows")]
    if _opacity < 100 && !tiles.is_empty() {
        while hosts.len() < 2 {
            hosts.push(Host::new()?);
        }
        return crate::scan_host::present_translucent(
            hosts,
            tiles,
            _opacity,
            clicks,
            &previous.tiles,
            &mut previous.pixels,
        );
    }
    #[cfg(target_os = "windows")]
    previous.pixels.clear();
    while hosts.len() < tiles.len() {
        hosts.push(Host::new()?);
    }
    update_tiles(&previous.tiles, tiles, hosts.len(), |index, tile| {
        if let Some(tile) = tile {
            hosts[index].tile(tile, clicks)
        } else {
            hosts[index].hide();
            Ok(())
        }
    })
}
fn render<A: Adapter>(
    app: &AppHandle,
    prompt: Option<&crate::switch_gestures::Prompt>,
) -> Result<(), String> {
    let c = app.state::<Controller<A>>();
    let mut d = c.data.lock().unwrap_or_else(|p| p.into_inner());
    let cursor = app.state::<crate::overlay::CursorOverlay>();
    if !c.enabled.load(Ordering::SeqCst) {
        return render_retained_panel(&d);
    }
    let scanning = d.engine.as_ref().is_some_and(Session::active);
    let active = scanning || prompt.is_some();
    if !active {
        hide_scan_visuals();
        d.sound.clear();
        if let Some((token, _)) = d.cursor_suppression.take() {
            cursor.end_scan_mouse(token);
            cursor.release_scan(token);
        }
        d.cursor_mouse = None;
        return Ok(());
    }
    if active {
        let (token, started) = match d.cursor_suppression {
            Some(lease) => lease,
            None => {
                let lease = (cursor.suppress_for_scan()?, Instant::now());
                d.cursor_suppression = Some(lease);
                d.cursor_mouse = None;
                lease
            }
        };
        if !cursor.scan_ready(token) {
            if started.elapsed() >= std::time::Duration::from_secs(2) {
                return Err("Cursor overlay could not be hidden for scanning.".into());
            }
            d.last_tick = Instant::now();
            return Ok(());
        }
    }
    if let Some((token, _)) = d.cursor_suppression {
        let feedback = d
            .engine
            .as_ref()
            .and_then(|engine| A::cursor_feedback(&engine.technique));
        if let Some(feedback) = feedback {
            let settings = app.state::<crate::state::AppModel>().snapshot().settings;
            let next = (feedback, settings);
            if d.cursor_mouse.as_ref() != Some(&next) {
                cursor.show_scan_mouse(token, feedback, next.1.clone())?;
                d.cursor_mouse = Some(next);
            }
        } else if d.cursor_mouse.take().is_some() {
            cursor.end_scan_mouse(token);
        }
    }
    let frame = d
        .engine
        .as_ref()
        .map_or_else(Default::default, Session::frame);
    if d.sound.moved(&frame) && A::scan_sound(&d.config) {
        crate::scan_sound::play();
    }
    let rectangles = frame.rectangles();
    HOST.with(|host| {
        if let Some(host) = host.borrow_mut().as_mut() {
            host.render(&rectangles)
        } else {
            Ok(())
        }
    })?;
    render_tiles(&frame.tiles, A::panel_opacity(&d.config), frame.clicks)?;
    render_sketch(frame.sketch.as_ref(), &rectangles)?;
    FOREGROUND.with(|slot| {
        render_picture(slot, frame.foreground.as_ref(), |host, foreground| {
            host.picture(foreground.bounds, |ratio| {
                foreground.draw(foreground.bounds, ratio)
            })
        })?;
        // A grid, panel or Radar outline can come to the front even when
        // the foreground picture stays at the same bounds or is cached.
        if frame.foreground.is_some() {
            if let Some(host) = &slot.borrow().0 {
                host.raise();
            }
        }
        Ok::<(), String>(())
    })?;
    COUNTDOWN.with(|slot| render_picture(slot, frame.countdown.as_ref(), Host::countdown))?;
    let style = A::hud_style(&d.config, scanning.then_some(frame.color));
    render_label(
        frame
            .label_for_prompt(prompt.is_some())
            .map(|label| (label, style)),
    )?;
    show_prompt(app, prompt, style)?;
    Ok(())
}
fn tick<A: Adapter>(app: &AppHandle) {
    // The main thread serializes this check with Home and tray changes.
    // Check before scan_tick, which can return early while paused or connected.
    if listening(app).expired(Instant::now())
        && !app.state::<Controller<A>>().halted.load(Ordering::SeqCst)
    {
        crate::set_switch_keys_released_inner(
            app,
            &app.state::<crate::state::AppModel>(),
            Listening::Active,
        );
    }
    // Also before scan_tick, so none of its early returns leaves Home saying
    // why a phone was turned down after that stopped being so.
    if app
        .state::<Controller<A>>()
        .note_phone_refusal(crate::remote_scan::refused(app))
    {
        publish::<A>(app);
    }
    scan_tick::<A>(app);
    // Reconcile after every exit, including a stopped repeat, panel replacement or pause.
    // Only release scan keys here so an unrelated mouse drag survives.
    let controller = app.state::<Controller<A>>();
    let holding = controller
        .data
        .lock()
        .unwrap_or_else(|p| p.into_inner())
        .engine
        .as_ref()
        .is_some_and(|engine| engine.active() && A::holding_key(&engine.technique));
    if !holding {
        if let Err(error) = A::release_scan_keys() {
            disable::<A>(app, &error);
        }
    }
}
/// Scanning is off, or a phone's capture is still starting, and a retained
/// panel waits on screen. Counts its time to shrink and draws its icon then.
fn wait_with_retained_panel<A: Adapter>(app: &AppHandle) {
    let c = app.state::<Controller<A>>();
    let mut d = c.data.lock().unwrap_or_else(|p| p.into_inner());
    if !d.retained_panel_waited(Instant::now()) {
        return;
    }
    if let Err(error) = render_retained_panel(&d) {
        d.message = error;
    }
    drop(d);
    publish::<A>(app);
}
fn scan_tick<A: Adapter>(app: &AppHandle) {
    if !crate::licensing::allowed(app) {
        let controller = app.state::<Controller<A>>();
        if controller.enabled.load(Ordering::SeqCst)
            || controller
                .data
                .lock()
                .unwrap_or_else(|p| p.into_inner())
                .engine
                .is_some()
        {
            disable::<A>(app, crate::licensing::LOCKED);
        }
        crate::licensing::recovery_tick(app);
        return;
    }
    crate::licensing::recovery_tick(app);
    // What a click chose is read from the panel as it was drawn, before
    // anything below can change it.
    let clicked = crate::panel_clicks::take_click().and_then(|click| {
        TILES.with(|slot| {
            let (_, shown) = &*slot.borrow();
            crate::panel_clicks::target(&shown.tiles, shown.clicks, click)
        })
    });
    if clicked == Some(crate::panel_clicks::Target::Settings) {
        crate::show_main_window(app, Some(crate::panel_clicks::DESTINATION));
    }
    if crate::switch_practice::tick(app) {
        return;
    }
    let c = app.state::<Controller<A>>();
    let remote = crate::remote_scan::poll(app);
    let (mut events, local_now, _) = app.state::<switch_runtime::Controller>().poll(app);
    let now_ms = remote.as_ref().map_or(local_now, |r| r.3);
    let was_remote = {
        let mut d = c.data.lock().unwrap_or_else(|p| p.into_inner());
        if remote.is_none() {
            // The session ended before its capture started. Local scanning
            // below replaces that start.
            d.remote_starting = None;
        }
        d.remote
    };
    if remote.is_none() && was_remote {
        phone_session_changed::<A>(app, crate::remote_scan::REMOTE_STOPPED);
        return;
    }
    // A switch going down ends a press held on a tile, and a click that
    // arrived with it: the switch is about to act on the panel.
    let switch_down = switch_went_down(&events, remote.as_ref().map(|remote| remote.2.as_slice()));
    if switch_down {
        crate::panel_clicks::forget();
    }
    // After the phone session was polled, so a touch never acts for a
    // session that this tick has just ended.
    if let Some(crate::panel_clicks::Target::Tile(at)) = clicked.filter(|_| !switch_down) {
        touch::<A>(app, at);
    }
    if let Some((generation, settings, edges, _)) = remote {
        let needs_start = {
            let d = c.data.lock().unwrap_or_else(|p| p.into_inner());
            !d.remote || d.input_generation != generation
        };
        if needs_start {
            events.clear();
            // A start still under way for this session is asked again, not
            // reset: resetting would cancel its worker every tick.
            let resuming = c
                .data
                .lock()
                .unwrap_or_else(|p| p.into_inner())
                .remote_starting
                == Some(generation);
            if !resuming {
                phone_session_changed::<A>(app, crate::remote_scan::REMOTE_STARTING);
            }
            let start = (|| -> Result<Armed, String> {
                if !resuming {
                    A::prepare(app)?;
                }
                let begun = app.state::<switch_runtime::Controller>().enable_escape()?;
                if let switch_runtime::Begun::Starting(_) = begun {
                    c.data
                        .lock()
                        .unwrap_or_else(|p| p.into_inner())
                        .remote_starting = Some(generation);
                    return Ok(Armed::Starting);
                }
                if resuming {
                    A::prepare(app)?;
                }
                HOST.with(|slot| {
                    if slot.borrow().is_none() {
                        *slot.borrow_mut() = Some(Host::new()?);
                    }
                    Ok::<_, String>(())
                })?;
                let mut d = c.data.lock().unwrap_or_else(|p| p.into_inner());
                d.switches = settings.clone();
                d.input_generation = generation;
                if let Some(engine) = d.engine.as_mut() {
                    A::set_remote_scanning(app, &mut engine.technique);
                }
                d.remote = true;
                d.update_prediction_capture();
                d.remote_starting = None;
                d.last_tick = Instant::now();
                d.message = if d.engine.is_some() {
                    "Remote scanning resumed."
                } else {
                    "Remote scanning ready. Press Select on Android."
                }
                .into();
                c.enabled.store(true, Ordering::SeqCst);
                Ok(Armed::Ready)
            })();
            match remote_start_outcome(
                start,
                crate::remote_scan::active_generation(app, generation),
            ) {
                RemoteStart::Cancelled => {
                    phone_session_changed::<A>(app, crate::remote_scan::REMOTE_STOPPED);
                    return;
                }
                RemoteStart::Failed(error) => {
                    disable::<A>(app, &error);
                    return;
                }
                // Edges are not scanned until the session is ready.
                RemoteStart::Capture(Armed::Starting) => {
                    if !resuming {
                        publish::<A>(app);
                    }
                    wait_with_retained_panel::<A>(app);
                    return;
                }
                RemoteStart::Capture(Armed::Ready) => publish::<A>(app),
            }
        }
        for edge in edges {
            if matches!(edge, crate::remote_scan::Edge::Reset) {
                reset_scanner::<A>(app, "Remote switches changed. Scan reset.");
                return;
            }
            let (action, stopped) = {
                let mut d = c.data.lock().unwrap_or_else(|p| p.into_inner());
                match edge {
                    crate::remote_scan::Edge::Reset => unreachable!(),
                    crate::remote_scan::Edge::Down(id) => {
                        if d.remote_hold_started.is_none() {
                            d.remote_hold_started = Some(now_ms);
                        }
                        let Data {
                            repeat_stop,
                            pressed,
                            engine,
                            ..
                        } = &mut *d;
                        let stopped = switch_pressed(
                            repeat_stop,
                            pressed,
                            engine.as_mut().map(|engine| &mut engine.technique),
                            &id.to_string(),
                            now_ms,
                            &settings,
                        );
                        if stopped {
                            d.last_tick = Instant::now();
                        }
                        (None, stopped)
                    }
                    crate::remote_scan::Edge::Up(id) => {
                        let Data {
                            repeat_stop,
                            pressed,
                            engine,
                            ..
                        } = &mut *d;
                        let (action, stopped) = switch_released(
                            repeat_stop,
                            pressed,
                            engine.as_mut().map(|engine| &mut engine.technique),
                            &id.to_string(),
                            now_ms,
                        );
                        if stopped {
                            d.last_tick = Instant::now();
                        }
                        if !d.pressed.held() && !d.repeat_stop.held() {
                            d.remote_hold_started = None;
                        }
                        (action, stopped)
                    }
                }
            };
            if stopped {
                publish::<A>(app);
            }
            if let Some(action) = action {
                switch::<A>(app, action, generation, true);
            }
            if !c.enabled.load(Ordering::SeqCst) {
                return;
            }
        }
        let expired = {
            let d = c.data.lock().unwrap_or_else(|p| p.into_inner());
            d.remote_hold_started
                .is_some_and(|start| now_ms.saturating_sub(start) >= settings.escape_ms())
        };
        if expired {
            // Mirror the local emergency hold: reset the scan, keep the
            // session. The next tick restarts remote scanning in place.
            reset_scanner::<A>(app, "Switch held too long. Scan reset.");
            return;
        }
    }
    let local_paused = c.enabled.load(Ordering::SeqCst)
        && phone_connected(app)
        && !crate::remote_scan::active(app);
    pending_local_events(&mut events, local_paused);
    for event in events {
        if !c.enabled.load(Ordering::SeqCst) {
            break;
        }
        match event {
            Event::Stopped { generation, reason } => {
                // Read before reset_scanner_for_capture clears the flag.
                let remote = c.data.lock().unwrap_or_else(|p| p.into_inner()).remote;
                if !remote || local_stop_ends_remote(reason) {
                    crate::remote_scan::cancel(app);
                }
                reset_scanner_for_capture::<A>(
                    app,
                    app.state::<switch_runtime::Controller>()
                        .why_stopped(generation, reason),
                    if cfg!(target_os = "windows")
                        && reason == crate::switch_input::StopReason::CaptureLost
                    {
                        Reset::Recover
                    } else {
                        Reset::Stop
                    },
                );
                return;
            }
            Event::Switch {
                generation,
                switch_id,
                action,
                monotonic_ms,
            } => {
                let (selected, stopped) = {
                    let mut d = c.data.lock().unwrap_or_else(|p| p.into_inner());
                    if d.remote
                        || generation != d.input_generation
                        || !app
                            .state::<switch_runtime::Controller>()
                            .active_generation(generation)
                    {
                        continue;
                    }
                    let Data {
                        repeat_stop,
                        pressed,
                        engine,
                        switches,
                        ..
                    } = &mut *d;
                    let technique = engine.as_mut().map(|engine| &mut engine.technique);
                    let (selected, stopped) = if action == crate::switch_input::Action::Pressed {
                        let stopped = switch_pressed(
                            repeat_stop,
                            pressed,
                            technique,
                            &switch_id,
                            monotonic_ms,
                            switches,
                        );
                        (None, stopped)
                    } else {
                        switch_released(repeat_stop, pressed, technique, &switch_id, monotonic_ms)
                    };
                    if stopped {
                        d.last_tick = Instant::now();
                    }
                    (selected, stopped)
                };
                if stopped {
                    publish::<A>(app);
                }
                if let Some(action) = selected {
                    switch::<A>(app, action, generation, false);
                }
            }
            _ => {}
        }
    }
    if !c.enabled.load(Ordering::SeqCst) {
        // Retry input release while a retained panel waits for switches.
        let cleanup = A::cleanup_input();
        crate::remote_scan::record_cleanup(app, cleanup.is_ok());
        wait_with_retained_panel::<A>(app);
        ensure::<A>(app);
        return;
    }
    if local_paused {
        phone_session_changed::<A>(app, LOCAL_PAUSED);
        return;
    }
    let result = (|| -> Result<(), String> {
        let d = c.data.lock().unwrap_or_else(|p| p.into_inner());
        // Read before anything below can change it: settling the
        // environment and dispatching can end a repeat, for example.
        let before = d.engine.as_ref().map(|engine| engine.technique.phase());
        // A scanner that changed hands while input was released is left to
        // whatever changed it. The next tick finds it as it then stands.
        let Some(mut d) = settle_environment(app, &c, d)? else {
            return Ok(());
        };
        A::validate_environment(app, d.display.as_ref())?;
        let now = Instant::now();
        let elapsed = if d.cursor_suppression.is_some_and(|(token, _)| {
            !app.state::<crate::overlay::CursorOverlay>()
                .scan_ready(token)
        }) {
            0
        } else {
            now.duration_since(d.last_tick).as_millis() as u64
        };
        let mut request = None;
        // Time spent in `poll`, and in the work it leaves, such as typing an
        // accepted suggestion, is not scan time: the next highlight still
        // gets its full interval.
        let started = Instant::now();
        // Scanning cancelled since this tick began is not polled, so no
        // suggestion is taken for it: the reset the cancel queued runs when
        // this tick is over.
        let Some(standing) = c.admitted(&d) else {
            d.last_tick = Instant::now();
            return Ok(());
        };
        let work = d
            .engine
            .as_mut()
            .and_then(|engine| A::poll(app, &mut engine.technique));
        if let Some(work) = work {
            let (locked, same_session) = unlocked(&c, d, standing, work);
            d = locked;
            if !same_session {
                // The time counted above was for a session that is gone.
                d.last_tick = Instant::now();
                return Ok(());
            }
        }
        let polling = started.elapsed();
        // Read once nothing more gives up the lock before the scan moves.
        let held = d.pressed.held() || d.repeat_stop.held();
        let prompt = d.pressed.prompt(now_ms).map(|prompt| d.offered(prompt));
        if let Some(engine) = d.engine.as_mut() {
            engine.tick(elapsed, held);
            request = engine.take_selection();
        }
        d.last_tick = now + polling;
        let environment = d.display.clone();
        let input_generation = d.input_generation;
        let remote = d.remote;
        drop(d);
        if let Some(request) = request {
            dispatch::<A>(app, request, environment.as_ref(), input_generation, remote)?;
        }
        rest_between_scans::<A>(app)?;
        let after = c
            .data
            .lock()
            .unwrap_or_else(|p| p.into_inner())
            .engine
            .as_ref()
            .map(|engine| engine.technique.phase());
        if before != after {
            publish::<A>(app);
        }
        render::<A>(app, prompt.as_ref())
    })();
    if let Err(error) = result {
        if crate::remote_scan::active(app) && A::ready(app).is_ok() {
            reset_scanner::<A>(app, &error);
        } else {
            reset_after_failure::<A>(app, &error);
        }
    }
}
pub fn install<A: Adapter>(app: &AppHandle) {
    app.manage(Controller::<A>::new(app));
    app.manage(SwitchKeysRelease::default());
    app.manage(ScanService {
        cancel: cancel_for::<A>,
        release: release_for::<A>,
        halt: halt_for::<A>,
    });
    let app = app.clone();
    tauri::async_runtime::spawn(async move {
        loop {
            tokio::time::sleep(std::time::Duration::from_millis(TICK_MS)).await;
            let handle = app.clone();
            let (tx, rx) = tokio::sync::oneshot::channel();
            if app
                .run_on_main_thread(move || {
                    tick::<A>(&handle);
                    let _ = tx.send(());
                })
                .is_err()
                || rx.await.is_err()
            {
                break;
            }
        }
    });
}

fn render_label(
    label: Option<(&crate::scanning::FrameLabel, crate::scan_tile::HudStyle)>,
) -> Result<(), String> {
    LABEL.with(|slot| {
        let mut host = slot.borrow_mut();
        if let Some((label, style)) = label {
            let host = match &mut *host {
                Some(host) => host,
                empty => empty.insert(Host::new()?),
            };
            host.label(label, style)?;
        } else if let Some(host) = host.as_mut() {
            host.hide();
        }
        Ok(())
    })
}
fn hide_prompt() {
    COUNTDOWN.with(hide_picture);
    let _ = render_label(None);
    hide_hold_prompt();
}
fn hide_hold_prompt() {
    PROMPT.with(|p| {
        if let Some(host) = p.borrow_mut().as_mut() {
            host.hide();
        }
    });
}
fn show_prompt(
    app: &AppHandle,
    prompt: Option<&crate::switch_gestures::Prompt>,
    style: crate::scan_tile::HudStyle,
) -> Result<(), String> {
    let Some(prompt) = prompt else {
        hide_hold_prompt();
        return Ok(());
    };
    let panels = std::cell::LazyCell::new(|| crate::custom_panels::list(app));
    let label = |action: &Action| match action {
        Action::OpenCustomPanel(id) => panels
            .iter()
            .find(|panel| panel.id == *id)
            .map(|panel| format!("Open {}", panel.name))
            .unwrap_or_else(|| "Custom panel unavailable".into()),
        action => action.label().to_string(),
    };
    let next = prompt.upcoming.as_ref().map_or_else(
        || "Last action".to_owned(),
        |next| format!("Keep holding for {}", label(&next.action)),
    );
    let text = format!(
        "Release for {}\n{next}\n{}  |  Hold {} of {}",
        label(&prompt.action),
        prompt.switch_name,
        prompt.position,
        prompt.total
    );
    let (cursor, displays) = crate::display_navigation::displays(app).map_err(|e| e.message)?;
    let display = crate::display_navigation::current_display(cursor, &displays)
        .ok_or("No display for the switch prompt.")?;
    let scale = if cfg!(target_os = "windows") {
        display.scale_factor
    } else {
        1.0
    };
    let width = (720.0 * scale)
        .min(f64::from(display.width) - 32.0 * scale)
        .max(1.0);
    let rect = crate::scanning::Rect {
        x: f64::from(display.x) + (f64::from(display.width) - width) / 2.0,
        y: f64::from(display.y) + 20.0 * scale,
        width,
        height: (112.0 * scale).min(f64::from(display.height)),
    };
    PROMPT.with(|p| {
        let mut p = p.borrow_mut();
        let host = match &mut *p {
            Some(host) => host,
            empty => empty.insert(Host::new()?),
        };
        host.text_panel(
            &text,
            rect,
            scale,
            Some(crate::scanning::Rect {
                x: f64::from(display.x),
                y: f64::from(display.y),
                width: f64::from(display.width),
                height: f64::from(display.height),
            }),
            crate::scan_tile::HudStyle {
                progress: prompt.upcoming.as_ref().map(|next| next.progress),
                ..style
            },
        )
    })
}

/// The settings as a tile's setting leaves them, and whether the scan under
/// way restarts as a point scan. Such a scan is in Point scanning, which is
/// then the mode used last. The mode is saved with the setting, in one
/// write, so it is saved even when the scan ends with no further press.
fn with_setting(
    config: &crate::point_scan::Config,
    setting: crate::scan_menu::Setting,
    technique: Option<&crate::point_workflow::Workflow>,
) -> (crate::point_scan::Config, bool) {
    let mut config = config.clone();
    setting.apply(&mut config);
    let restarts = setting.chooses_method()
        && technique.is_some_and(|technique| technique.restarts_point_scan());
    // A panel kept on screen is where every scan starts, so the mode used
    // last stays as it was, as it does after a switch press.
    if restarts && !config.keeps_panel_on_screen() {
        config.control_mode = crate::point_scan::ControlMode::Point;
    }
    (config, restarts)
}
pub fn update_point_setting(
    app: &AppHandle,
    setting: crate::scan_menu::Setting,
) -> Result<(), String> {
    use crate::point_scan_runtime::PointScan;
    let controller = app.state::<Controller<PointScan>>();
    let mut data = controller.data.lock().unwrap_or_else(|p| p.into_inner());
    let (config, restarts) = with_setting(
        &data.config,
        setting,
        data.engine.as_ref().map(|engine| &engine.technique),
    );
    config.validate()?;
    write_config(&config_path::<PointScan>(app)?, &config)?;
    if let Some(engine) = data.engine.as_mut() {
        engine.technique.apply_config(config.point(), restarts);
    }
    data.config = config;
    drop(data);
    publish::<PointScan>(app);
    Ok(())
}
/// Gives a running point scan the user's panels as they are now saved.
pub fn refresh_custom_panels(app: &AppHandle) {
    use crate::point_scan_runtime::PointScan;
    let controller = app.state::<Controller<PointScan>>();
    let mut data = controller.data.lock().unwrap_or_else(|p| p.into_inner());
    let Some(engine) = data.engine.as_mut() else {
        return;
    };
    // A tile may now do something else while looking as it did, so a press
    // held on the panel as it was is not a touch on it as it is.
    crate::panel_clicks::forget();
    engine.technique.set_panels(crate::custom_panels::list(app));
    engine
        .technique
        .set_menu_overrides(crate::builtin_panels::by_kind(
            &crate::custom_panels::overrides(app),
        ));
    engine
        .technique
        .set_panel_extras(crate::panel_extras::by_target(
            &crate::custom_panels::extras(app),
        ));
    let active = engine.active();
    drop(data);
    // An open page has followed the change; draw it as it is now. The
    // overlays belong to the main thread.
    if active {
        let handle = app.clone();
        let _ = app.run_on_main_thread(move || {
            if let Err(error) = render::<PointScan>(&handle, None) {
                disable::<PointScan>(&handle, &error);
            }
        });
    }
}
/// Starts a point scan on the page the editor asked to try, as a switch
/// starting the scan would, but on that page rather than Home.
pub fn try_panel(
    app: &AppHandle,
    target: crate::point_workflow::TrialTarget,
) -> Result<(), String> {
    use crate::point_scan_runtime::PointScan;
    if !crate::licensing::allowed(app) {
        return Err(crate::licensing::LOCKED.into());
    }
    let c = app.state::<Controller<PointScan>>();
    const NOT_READY: &str = "Scanning is not ready. The Home page says why.";
    let ready = || -> Result<(), String> {
        if !c.enabled.load(Ordering::SeqCst) {
            return Err(NOT_READY.into());
        }
        if crate::remote_scan::active(app) {
            return Err("A phone is scanning. Try the panel from there, or stop it first.".into());
        }
        Ok(())
    };
    ready()?;
    hide_prompt();
    let d = c.data.lock().unwrap_or_else(|p| p.into_inner());
    // Opened once before input is released, so a page that cannot be tried
    // leaves a scan under way exactly as it is, with what it holds down.
    trial_session(app, &d, &target)?;
    let (input_generation, remote) = (d.input_generation, d.remote);
    // While input is released, scanning can stop or change hands. Whatever
    // did that sees to the scanner, so the trial is refused and nothing is
    // reset.
    let still_wanted = |d: &Data<PointScan>| {
        ready().is_ok() && d.driven_by(c.enabled.load(Ordering::SeqCst), input_generation, remote)
    };
    let prepare = || PointScan::prepare(app).map(|()| true);
    let mut d = match released(&c, d, prepare, still_wanted) {
        Ok(Some(d)) => d,
        Ok(None) => {
            ready()?;
            return Err(NOT_READY.into());
        }
        Err(error) => {
            disable::<PointScan>(app, &error);
            return Err(error);
        }
    };
    // Made again in the lock scope that installs it, so it has any panels
    // and settings saved while input was released.
    let (session, display, request) = match trial_session(app, &d, &target) {
        Ok(made) => made,
        Err(error) => {
            // The page opened a moment ago and cannot be now. Nothing is
            // installed, so with no scan under way nothing has changed. A
            // scan under way has had what it held down released, so it is
            // reset, as it is for any failure from here.
            let scanning = d.engine.as_ref().is_some_and(Session::active);
            drop(d);
            if scanning {
                disable::<PointScan>(app, &error);
            }
            return Err(error);
        }
    };
    // From here a failure resets the scanner as a switch action's failure
    // would, rather than leaving it half started.
    // It says whether the trial started.
    let result = (|| -> Result<bool, String> {
        d.install(session);
        d.display = Some(display);
        let installed = d.session;
        let Some(mut d) = settle_environment(app, &c, d)? else {
            // The trial never started, so it is not left for the reset that
            // follows a cancel to keep on screen.
            c.data
                .lock()
                .unwrap_or_else(|p| p.into_inner())
                .withdraw(installed);
            return Ok(false);
        };
        PointScan::validate_environment(app, d.display.as_ref())?;
        // Opening the mouse panel is a change of mode, kept as a preference.
        if let Some(mode) = d.engine.as_ref().map(|e| &e.technique) {
            let mut config = d.config.clone();
            if PointScan::sync_mode(&mut config, mode) {
                if config_path::<PointScan>(app)
                    .and_then(|path| write_config(&path, &config))
                    .is_err()
                {
                    eprintln!("Switchify could not save the scanning mode.");
                }
                d.config = config;
            }
        }
        let input_generation = d.input_generation;
        d.last_tick = Instant::now();
        let display = d.display.clone();
        drop(d);
        if let Some(request) = request {
            dispatch::<PointScan>(app, request, display.as_ref(), input_generation, false)?;
        }
        render::<PointScan>(app, None).map(|()| true)
    })();
    match result {
        Ok(true) => {
            publish::<PointScan>(app);
            Ok(())
        }
        // The scanner changed hands while input was released. Whatever
        // changed it sees to it, and the trial did not start.
        Ok(false) => Err(NOT_READY.into()),
        Err(error) => {
            disable::<PointScan>(app, &error);
            Err(error)
        }
    }
}
/// A session begun on the page the editor asked to try, the environment it
/// starts in, and what opening that page asks the scanner to do.
fn trial_session(
    app: &AppHandle,
    data: &Data<crate::point_scan_runtime::PointScan>,
    target: &crate::point_workflow::TrialTarget,
) -> Result<
    (
        Session<crate::point_workflow::Workflow>,
        crate::point_scan_runtime::Environment,
        Option<crate::point_workflow::Request>,
    ),
    String,
> {
    let (mut session, display) = next_session(app, data)?;
    let request = session.begin_with(|workflow| workflow.open_for_trial(target))?;
    Ok((session, display, request))
}
/// A point scan already under way, whatever Select would open.
fn point_session(
    technique: crate::point_workflow::Workflow,
    automatic: bool,
) -> Session<crate::point_workflow::Workflow> {
    let mut session = Session::new(technique, automatic);
    // The display changes before the scan starts; nothing is left to release.
    let _ = session.action(Action::OpenPoint);
    session
}
pub fn restart_point_on_display(app: &AppHandle, next: bool) -> Result<(), String> {
    use crate::point_scan_runtime::PointScan;
    let (cursor, displays) = crate::display_navigation::displays(app).map_err(|e| e.message)?;
    let target = crate::display_navigation::cycle_center(cursor, &displays, next)?;
    crate::scan_executor::move_to(target)?;
    let controller = app.state::<Controller<PointScan>>();
    let mut data = controller.data.lock().unwrap_or_else(|p| p.into_inner());
    let (technique, environment) = PointScan::create(app, data.config.clone())?;
    let session = point_session(technique, data.config.automatic);
    data.install(session);
    data.display = Some(environment);
    data.last_tick = Instant::now();
    Ok(())
}

#[cfg(test)]
fn test_workflow(config: &crate::point_scan::Config) -> crate::point_workflow::Workflow {
    let screen = crate::scanning::Rect {
        x: 0.0,
        y: 0.0,
        width: 1280.0,
        height: 720.0,
    };
    crate::point_workflow::Workflow::new(config.point(), screen, 1.0).unwrap()
}

#[cfg(test)]
mod config_file_tests {
    #[test]
    fn a_display_restart_resumes_point_scanning_instead_of_opening_home() {
        use crate::{
            point_scan::{Config, StartWith},
            point_workflow::Phase,
            scanning::Technique,
        };
        for start_with in [StartWith::Home, StartWith::LastMode] {
            let config = Config {
                start_with,
                control_mode: crate::point_scan::ControlMode::Point,
                ..Config::default()
            };
            let session = super::point_session(super::test_workflow(&config), true);
            assert!(session.active());
            assert!(!session.technique.home_open());
            assert!(matches!(session.technique.phase(), Phase::Point(_)));
        }
    }
    #[test]
    fn saving_replaces_the_file_without_leaving_a_temporary_copy() {
        let dir = std::env::temp_dir().join(format!(
            "switchify-scan-config-{}-{:?}",
            std::process::id(),
            std::thread::current().id()
        ));
        let path = dir.join("point-scan.json");
        super::write_config(
            &path,
            &serde_json::json!({ "speed": 1, "extra": "long value" }),
        )
        .unwrap();
        super::write_config(&path, &serde_json::json!({ "speed": 2 })).unwrap();
        let saved: serde_json::Value =
            serde_json::from_slice(&std::fs::read(&path).unwrap()).unwrap();
        assert_eq!(saved, serde_json::json!({ "speed": 2 }));
        assert!(!path.with_extension("json.tmp").exists());
        std::fs::remove_dir_all(dir).unwrap();
    }
}

#[cfg(test)]
mod listening_tests {
    use super::{Instant, Listening};
    use std::time::Duration;

    #[test]
    fn only_a_timed_pause_expires_at_its_deadline() {
        let now = Instant::now();
        let later = now + Duration::from_secs(30);
        let timed = Listening::from_request(true, Some(30), now).unwrap();
        assert!(timed.released());
        assert!(!timed.expired(later - Duration::from_millis(1)));
        assert!(timed.expired(later));

        for released in [false, true] {
            let replacement = Listening::from_request(released, None, now).unwrap();
            assert_eq!(replacement.released(), released);
            assert!(!replacement.expired(later));
        }
    }

    #[test]
    fn rejects_invalid_durations_and_timers_on_resume() {
        for (released, seconds) in [(true, 0), (true, 3601), (false, 30)] {
            assert!(Listening::from_request(released, Some(seconds), Instant::now()).is_err());
        }
    }
}

#[cfg(test)]
mod arming_tests {
    use super::{settle_attempt, Armed, STARTING_MESSAGE};

    /// The time the panels in these scans go unused before they hide.
    const HIDE_AFTER_MS: u64 = 5000;

    /// Puts a scan under way, as Select does on a scanner that waits.
    fn scan_under_way(
        data: &mut super::Data<crate::point_scan_runtime::PointScan>,
        automatic: bool,
    ) {
        let mut session = super::Session::new(super::test_workflow(&data.config), automatic);
        session.action(crate::scanning::Action::Select);
        data.engine = Some(session);
    }

    #[test]
    fn a_tile_that_restarts_the_scan_as_a_point_scan_saves_point_scanning_with_it() {
        use super::Adapter as _;
        use super::{with_setting, Session};
        use crate::point_scan::{Config, ControlMode, Mode, StartWith};
        use crate::point_scan_runtime::PointScan;
        use crate::scan_menu::Setting;
        use crate::scanning::{Action, Technique};
        let scanning = |config: &Config| {
            let mut session = Session::new(super::test_workflow(config), true);
            session.action(Action::Select);
            session
        };
        // Panel scanning, which Select starts on the mouse panel.
        let panel = Config {
            control_mode: ControlMode::Mouse,
            start_with: StartWith::LastMode,
            mode: Mode::Line,
            ..Config::default()
        };
        // Each tile, chosen while the other method is the saved one.
        for (from, tile, to) in [
            (Mode::Line, Setting::GridMode, Mode::Grid),
            (Mode::Grid, Setting::LineMode, Mode::Line),
        ] {
            let panel = Config {
                mode: from,
                ..panel.clone()
            };
            let mut session = scanning(&panel);
            let (saved, restarts) = with_setting(&panel, tile, Some(&session.technique));
            assert!(restarts, "{tile:?}");
            assert_eq!((saved.mode, saved.control_mode), (to, ControlMode::Point));
            // The scan and the saved settings agree, so nothing waits for a press to save it.
            session.technique.apply_config(saved.point(), restarts);
            assert_eq!(session.technique.control_mode(), ControlMode::Point);
            assert!(!PointScan::sync_mode(
                &mut saved.clone(),
                &session.technique
            ));
            // The scan ends with no further press. Select then starts from
            // what was saved: a point scan, not the mouse panel.
            let next = scanning(&saved);
            assert_eq!(next.technique.control_mode(), ControlMode::Point);
            assert!(matches!(
                next.technique.phase(),
                crate::point_workflow::Phase::Point(_)
            ));
        }

        // A setting that restarts nothing leaves the mode alone.
        let session = scanning(&panel);
        let (saved, restarts) = with_setting(&panel, Setting::FasterScan, Some(&session.technique));
        assert!(!restarts);
        assert_eq!(saved.control_mode, ControlMode::Mouse);
        // So does a tile chosen from Home: it is saved for the next point scan.
        let home = Config {
            start_with: StartWith::Home,
            ..panel.clone()
        };
        let session = scanning(&home);
        let (saved, restarts) = with_setting(&home, Setting::GridMode, Some(&session.technique));
        assert!(!restarts);
        assert_eq!(
            (saved.mode, saved.control_mode),
            (Mode::Grid, ControlMode::Mouse)
        );
        // With no scan there is nothing to restart.
        let (saved, restarts) = with_setting(&panel, Setting::GridMode, None);
        assert!(!restarts);
        assert_eq!(saved.control_mode, ControlMode::Mouse);
        // A panel kept on screen is where every scan starts: the scan
        // restarts, and the mode used last stays as it was.
        let mut kept = panel.clone();
        kept.scan_preferences.keep_panel_on_screen = true;
        let session = scanning(&kept);
        let (saved, restarts) = with_setting(&kept, Setting::GridMode, Some(&session.technique));
        assert!(restarts);
        assert_eq!(
            (saved.mode, saved.control_mode),
            (Mode::Grid, ControlMode::Mouse)
        );
    }

    #[test]
    fn the_window_is_told_when_the_next_select_resumes_the_mode_used_last() {
        use super::{Controller, Reset, Session};
        use crate::point_scan_runtime::PointScan;
        let controller = Controller::<PointScan>::with_config(Default::default());
        assert!(!controller.view().resumes_last_mode, "no scan yet");
        let install = |used: bool| {
            let mut data = controller.data.lock().unwrap();
            let mut workflow = super::test_workflow(&data.config);
            if used {
                workflow.use_point();
            }
            data.engine = Some(Session::new(workflow, true));
        };
        install(false);
        assert!(!controller.view().resumes_last_mode, "nothing done");
        install(true);
        assert!(controller.view().resumes_last_mode);
        // A scan that is stopped starts afresh.
        controller.data.lock().unwrap().reset_capture(Reset::Stop);
        assert!(!controller.view().resumes_last_mode);
    }

    #[test]
    fn only_a_phone_reset_keeps_an_active_panel_and_resumes_it_locally() {
        use super::{Controller, Reset, Session, Settings};
        use crate::control_session::EndReason;
        use crate::{point_scan::Config, point_scan_runtime::PointScan, scanning::Action};
        let mut config = Config {
            automatic: true,
            block_interval_ms: 250,
            ..Config::default()
        };
        config.scan_preferences.menu.interval_ms = Some(250);
        let controller = Controller::<PointScan>::with_config(config);
        let mut data = controller.data.lock().unwrap();
        for (reset, action, keep) in [
            (Reset::Stop, Some(Action::Select), false),
            (Reset::Recover, Some(Action::Select), false),
            (
                Reset::from(EndReason::TransportReset),
                Some(Action::Select),
                false,
            ),
            (Reset::Phone, None, false),
            (Reset::Phone, Some(Action::OpenPoint), false),
            (Reset::Phone, Some(Action::HidePanel), true),
            (Reset::Phone, Some(Action::Select), true),
            (
                Reset::from(EndReason::PhoneDisconnected),
                Some(Action::Select),
                true,
            ),
        ] {
            let mut session = Session::new(super::test_workflow(&data.config), true);
            let hidden = action == Some(Action::HidePanel);
            if let Some(action) = action {
                if hidden {
                    // Paused first: a hidden panel swallows a Pause.
                    session.action(Action::Select);
                    session.action(Action::Pause);
                    assert!(session.paused());
                }
                session.action(action);
                if !hidden {
                    session.action(Action::Pause);
                }
                assert!(session.paused());
            }
            data.remote = true;
            data.engine = Some(session);
            data.reset_capture(reset);
            assert!(!data.remote);
            assert_eq!(data.engine.is_some(), keep);
            data.arm_local(Settings::default(), 2);
            assert_eq!(data.engine.is_some(), keep);
            if let Some(engine) = data.engine.as_mut() {
                assert!(engine.technique.home_open());
                assert_eq!(super::idle_tiles(&engine.technique).is_empty(), hidden);
                if hidden {
                    // Kept off screen, as the user left it, until Select.
                    assert_eq!(engine.action(Action::Select), None);
                }
                assert!(!engine.paused());
                let idle = super::idle_tiles(&engine.technique);
                assert!(!idle.is_empty());
                assert!(idle.iter().all(|tile| !tile.selected
                    && tile.style.is_none_or(|style| style.row_scan.is_none())));
                let initial = engine.frame().tiles;
                for _ in 0..4 {
                    engine.tick(250, false);
                    if engine.frame().tiles != initial {
                        break;
                    }
                }
                assert_ne!(engine.frame().tiles, initial);
                // The phone may unsubscribe after local capture has restarted.
                data.reset_capture(Reset::from(EndReason::PhoneDisconnected));
                assert!(data.engine.as_ref().unwrap().technique.home_open());
                data.reset_capture(Reset::from(EndReason::TransportReset));
                assert!(data.engine.is_none());
            }
        }
    }

    #[test]
    fn a_switch_arriving_is_use_of_the_open_panel_whatever_its_action_does() {
        use super::Controller;
        use crate::{
            point_scan::Config,
            point_scan_runtime::PointScan,
            point_workflow::{Phase, WorkflowPhase},
            scanning::{Action, Technique},
        };
        let mut config = Config {
            automatic: false,
            ..Config::default()
        };
        config.scan_preferences.hide_panels = true;
        config.scan_preferences.hide_panel_after_ms = HIDE_AFTER_MS;
        let controller = Controller::<PointScan>::with_config(config);
        let mut data = controller.data.lock().unwrap();
        let click = Action::ClickAtPointer;
        // No scan yet, as when the first switch arrives.
        assert_eq!(data.switch_arrived(click.clone()), (click.clone(), false));
        scan_under_way(&mut data, false);
        let hidden = Phase::Workflow(WorkflowPhase::PanelShrunk);
        let unused_for = |data: &mut super::Data<PointScan>, ms: u64| {
            let engine = data.engine.as_mut().unwrap();
            for _ in 0..ms / 250 {
                engine.tick(250, false);
            }
            engine.technique.phase() == hidden
        };
        // A click at the pointer or a saved setting never reaches the scan.
        assert!(!unused_for(&mut data, HIDE_AFTER_MS - 250));
        assert_eq!(data.switch_arrived(click.clone()), (click.clone(), false));
        assert!(!unused_for(&mut data, HIDE_AFTER_MS - 250));
        assert!(unused_for(&mut data, 250));
        // Hidden for going unused, the same switch only brings the panel
        // back, also after a phone joined or left meanwhile.
        data.reset_capture(super::Reset::Phone);
        assert!(unused_for(&mut data, 0));
        let (wakes, _) = data.switch_arrived(click.clone());
        assert_eq!(wakes, Action::HidePanel);
        // That press acts on nothing, so the cursor handoff lets it through.
        // A switch that opens a panel waits for the handoff as it always has.
        assert!(data.wakes_panel(&wakes));
        for acts in [Action::OpenKeyboard, Action::Stop, Action::Cancel] {
            assert!(!data.wakes_panel(&acts), "{acts:?}");
        }
        // A hold message names what releasing will do now.
        let held = |action, next| crate::switch_gestures::Prompt {
            switch_name: "Switch".into(),
            action,
            position: 1,
            total: 2,
            upcoming: Some(crate::switch_gestures::Upcoming {
                action: next,
                progress: 0.5,
            }),
        };
        assert_eq!(
            data.offered(held(Action::Pause, Action::OpenKeyboard)),
            held(Action::HidePanel, Action::OpenKeyboard)
        );
        assert_eq!(
            data.offered(held(Action::OpenMouse, Action::Next)),
            held(Action::OpenMouse, Action::HidePanel)
        );
        let engine = data.engine.as_mut().unwrap();
        assert_eq!(engine.frame().tiles.len(), 1);
        assert_eq!(engine.action(wakes.clone()), None);
        assert!(engine.frame().tiles.len() > 1);
        assert!(!data.wakes_panel(&wakes));
        // A panel the user hid leaves that switch its click.
        let engine = data.engine.as_mut().unwrap();
        engine.action(Action::HidePanel);
        assert!(engine.frame().tiles.is_empty());
        assert_eq!(data.switch_arrived(click.clone()), (click, false));
        assert!(!data.wakes_panel(&Action::Select));
        let unchanged = held(Action::Pause, Action::Next);
        assert_eq!(data.offered(unchanged.clone()), unchanged);
    }

    #[test]
    fn a_panel_kept_on_screen_with_scanning_off_still_hides_and_a_switch_brings_it_back() {
        use super::{Controller, Reset, Session, Settings};
        use crate::{point_scan::Config, point_scan_runtime::PointScan, scanning::Action};
        use std::time::Duration;
        let mut config = Config {
            automatic: true,
            block_interval_ms: 250,
            ..Config::default()
        };
        config.scan_preferences.menu.interval_ms = Some(250);
        config.scan_preferences.hide_panels = true;
        config.scan_preferences.hide_panel_after_ms = HIDE_AFTER_MS;
        let controller = Controller::<PointScan>::with_config(config);
        let mut data = controller.data.lock().unwrap();
        let mut session = Session::new(super::test_workflow(&data.config), true);
        session.action(Action::Select);
        // Most of the time has passed when the phone, the only switch
        // source, disconnects. The panel stays, with its whole time again.
        for _ in 0..HIDE_AFTER_MS / 250 - 1 {
            session.tick(250, false);
        }
        data.remote = true;
        data.engine = Some(session);
        data.reset_capture(Reset::Phone);
        let kept = super::idle_tiles(&data.engine.as_ref().unwrap().technique);
        assert!(!kept.is_empty());
        let off = data.last_tick;
        let waited = |ms| off + Duration::from_millis(ms);
        // In steps shorter than a stalled tick counts for, so only time
        // that really passed between two ticks is counted.
        for ms in (100..HIDE_AFTER_MS).step_by(100) {
            assert!(!data.retained_panel_waited(waited(ms)), "{ms}");
        }
        // Nothing moved while it waited.
        assert_eq!(
            super::idle_tiles(&data.engine.as_ref().unwrap().technique),
            kept
        );
        assert!(data.retained_panel_waited(waited(HIDE_AFTER_MS)));
        let icon = super::idle_tiles(&data.engine.as_ref().unwrap().technique);
        assert_eq!(icon.len(), 1);
        assert_ne!(icon[0], kept[0]);
        assert!(!data.retained_panel_waited(waited(2 * HIDE_AFTER_MS)));
        // The phone comes back, and its first switch brings the panel back.
        data.reset_capture(Reset::Phone);
        data.arm_local(Settings::default(), 2);
        let (wakes, _) = data.switch_arrived(Action::Next);
        assert_eq!(wakes, Action::HidePanel);
        let engine = data.engine.as_mut().unwrap();
        assert_eq!(engine.frame().tiles.len(), 1);
        assert_eq!(engine.action(wakes), None);
        assert_eq!(engine.frame().tiles.len(), kept.len());
    }

    #[test]
    fn retained_keyboard_resumes_prediction_until_a_full_stop() {
        use super::{Controller, Reset, Session};
        use crate::{
            point_scan_runtime::PointScan,
            scanning::{Action, Technique},
        };
        let controller = Controller::<PointScan>::with_config(Default::default());
        let mut data = controller.data.lock().unwrap();
        let mut session = Session::new(super::test_workflow(&data.config), true);
        session.action(Action::OpenKeyboard);
        session.technique.execution_succeeded();
        data.engine = Some(session);
        drop(data);
        crate::prediction::assert_resumes_prediction(|| {
            controller.reset_capture(Reset::Phone, "Disconnected");
            controller.reset_capture(Reset::Phone, "Reconnected");
        });
        crate::prediction::assert_ends_prediction(|| {
            controller.reset_capture(Reset::Stop, "Stopped")
        });
    }

    #[test]
    fn input_is_released_with_the_scanner_unlocked() {
        use super::{released, Controller};
        use crate::point_scan_runtime::PointScan;
        let controller = Controller::<PointScan>::with_config(Default::default());
        let data = controller.data.lock().unwrap();
        assert!(controller.data.try_lock().is_err());
        // Anything else can take the lock during the call, and change what
        // was decided before it.
        let release = || {
            let mut other = controller
                .data
                .try_lock()
                .expect("the scanner is unlocked during the call");
            other.input_generation = 7;
            other.message = "Changed meanwhile.".into();
            Ok(true)
        };
        // What is asked afterwards sees the change, under the lock handed back.
        let still_wanted = |data: &super::Data<PointScan>| {
            assert!(controller.data.try_lock().is_err());
            data.input_generation == 7
        };
        let data = released(&controller, data, release, still_wanted)
            .expect("released")
            .expect("still wanted");
        assert!(controller.data.try_lock().is_err());
        assert_eq!(data.message, "Changed meanwhile.");
    }

    #[test]
    fn work_a_poll_leaves_runs_unlocked_and_only_the_session_polled_gets_its_result() {
        use super::{unlocked, Controller, Ordering, Reset, Session, Unlocked};
        use crate::{
            point_scan_runtime::PointScan,
            point_workflow::Workflow,
            scanning::{Action, Technique},
        };
        use std::{cell::Cell, rc::Rc};
        type Scanner = Controller<PointScan>;
        fn keyboard_session(data: &super::Data<PointScan>) -> Session<Workflow> {
            let mut session = Session::new(super::test_workflow(&data.config), true);
            session.action(Action::OpenKeyboard);
            session.technique.execution_succeeded();
            session
        }
        // A keyboard is polled and leaves work, as it does for a suggestion
        // to type. `polling` runs once the poll is admitted, with the
        // scanner still locked, and `meanwhile` runs while that work does. Says what the work's
        // result was given (whether the keyboard was open on the technique,
        // or none), whether the session counted as the same, and whether a
        // session was there afterwards.
        let polled_after = |polling: fn(&Scanner), meanwhile: fn(&Scanner)| {
            let controller = Rc::new(Scanner::with_config(Default::default()));
            controller.enabled.store(true, Ordering::SeqCst);
            let mut data = controller.data.lock().unwrap();
            let session = keyboard_session(&data);
            data.install(session);
            let standing = controller.admitted(&data).expect("scanning is on");
            polling(&controller);
            let given = Rc::new(Cell::new(None));
            let work: Unlocked<Workflow> = {
                let (controller, given) = (controller.clone(), given.clone());
                Box::new(move || {
                    // Fails at once, where a lock would wait for ever, if
                    // the scanner were still locked.
                    drop(
                        controller
                            .data
                            .try_lock()
                            .expect("the scanner is unlocked while the work runs"),
                    );
                    meanwhile(&controller);
                    Box::new(move |technique: Option<&mut Workflow>| {
                        assert!(
                            controller.data.try_lock().is_err(),
                            "the result is given under the lock"
                        );
                        given.set(Some(technique.map(|technique| technique.keyboard_open())));
                    })
                })
            };
            let (data, same_session) = unlocked(&controller, data, standing, work);
            assert!(
                controller.data.try_lock().is_err(),
                "the lock is handed back"
            );
            let given = given.get().expect("the result was handed over");
            (given, same_session, data.engine.is_some())
        };
        let polled = |meanwhile: fn(&Scanner)| polled_after(|_| {}, meanwhile);
        // Left alone, the keyboard that was polled gets the result.
        assert_eq!(polled(|_| {}), (Some(true), true, true));
        // So it does when something else about the scanner changed.
        assert_eq!(
            polled(|controller| {
                let mut data = controller.data.lock().unwrap();
                data.message = "Saved meanwhile.".into();
                data.input_generation = 9;
            }),
            (Some(true), true, true)
        );
        // Another session was installed: its keyboard never chose anything.
        assert_eq!(
            polled(|controller| {
                let mut data = controller.data.lock().unwrap();
                let session = keyboard_session(&data);
                data.install(session);
            }),
            (None, false, true)
        );
        // Scanning stopped: there is no session to give it to.
        assert_eq!(
            polled(|controller| controller.reset_capture(Reset::Stop, "Stopped")),
            (None, false, false)
        );
        // A phone left and the panel was kept: the session is still there,
        // with its keyboard opened afresh.
        assert_eq!(
            polled(|controller| controller.reset_capture(Reset::Phone, "Disconnected")),
            (None, false, true)
        );
        // Scanning was cancelled from another thread, as on a disconnect.
        // The reset it queued cannot run until this tick is over, so the
        // session is still there, and is told nothing.
        assert_eq!(
            polled(|controller| {
                controller.cancel();
            }),
            (None, false, true)
        );
        // So it is when the cancel had only got as far as turning scanning
        // off, and had not yet raised the generation.
        assert_eq!(
            polled(|controller| controller.enabled.store(false, Ordering::SeqCst)),
            (None, false, true)
        );
        // So it is when the cancel came while the poll itself ran, before
        // the scanner was unlocked.
        assert_eq!(
            polled_after(
                |controller| {
                    controller.cancel();
                },
                |_| {}
            ),
            (None, false, true)
        );
        // And nothing is polled for scanning already cancelled.
        let controller = Scanner::with_config(Default::default());
        controller.enabled.store(true, Ordering::SeqCst);
        let data = controller.data.lock().unwrap();
        assert_eq!(controller.admitted(&data), Some(controller.standing(&data)));
        controller.cancel();
        assert_eq!(controller.admitted(&data), None);
        drop(data);
        crate::prediction::stop();
    }

    #[test]
    fn input_that_settling_asks_to_release_is_released_with_the_scanner_unlocked() {
        use super::{settled, Controller, Ordering, Reset, Settled};
        use crate::point_scan_runtime::PointScan;
        let controller = Controller::<PointScan>::with_config(Default::default());
        // Settled at once: nothing is released, and the lock comes back.
        let data = controller.data.lock().unwrap();
        let mut asked = vec![];
        let settle = |_: &mut super::Data<PointScan>, released: bool| {
            asked.push(released);
            Ok(Settled::Ready)
        };
        let data = settled(&controller, data, settle, || {
            panic!("nothing asked for input to be released")
        })
        .expect("settled")
        .expect("the same session");
        assert_eq!(asked, [false]);
        assert!(controller.data.try_lock().is_err());
        // Asked to release: input goes with the scanner unlocked, and
        // settling is then asked again, told that it has gone.
        let mut asked = vec![];
        let settle = |data: &mut super::Data<PointScan>, released: bool| {
            asked.push(released);
            data.message = format!("Asked {} times.", asked.len());
            Ok(if released {
                Settled::Ready
            } else {
                Settled::ReleaseInput
            })
        };
        let mut unlocked_for_release = false;
        let release = || {
            let mut other = controller
                .data
                .try_lock()
                .expect("the scanner is unlocked while input is released");
            other.input_generation = 5;
            unlocked_for_release = true;
            Ok(())
        };
        let data = settled(&controller, data, settle, release)
            .expect("settled")
            .expect("the same session");
        assert!(unlocked_for_release);
        assert_eq!(asked, [false, true]);
        assert_eq!(data.message, "Asked 2 times.");
        assert_eq!(data.input_generation, 5);
        assert!(controller.data.try_lock().is_err());
        // Settling that still asks is not asked a third time: the next call
        // settles what this one left.
        let mut asked = vec![];
        let settle = |_: &mut super::Data<PointScan>, released: bool| {
            asked.push(released);
            Ok(Settled::ReleaseInput)
        };
        let data = settled(&controller, data, settle, || Ok(()))
            .expect("settled")
            .expect("the same session");
        assert_eq!(asked, [false, true]);
        drop(data);
        // The session changed, or scanning was cancelled, while input was
        // released: settling is not asked again, and nothing is left holding
        // the scanner.
        type Change = fn(&Controller<PointScan>, &mut super::Data<PointScan>);
        let changes: [Change; 5] = [
            |_, data| data.reset_capture(Reset::Stop),
            |_, data| data.reset_capture(Reset::Phone),
            |_, data| {
                let session = super::Session::new(super::test_workflow(&data.config), true);
                data.install(session);
            },
            // Cancelled from another thread, with its reset still to run.
            |controller, _| {
                controller.cancel();
            },
            // A cancel that has so far only turned scanning off.
            |controller, _| controller.enabled.store(false, Ordering::SeqCst),
        ];
        for change in changes {
            controller.enabled.store(true, Ordering::SeqCst);
            let data = controller.data.lock().unwrap();
            let mut asked = vec![];
            let settle = |_: &mut super::Data<PointScan>, released: bool| {
                asked.push(released);
                Ok(Settled::ReleaseInput)
            };
            let release = || {
                change(
                    &controller,
                    &mut controller.data.try_lock().expect("unlocked"),
                );
                Ok(())
            };
            assert!(settled(&controller, data, settle, release)
                .expect("no failure")
                .is_none());
            assert_eq!(asked, [false]);
            assert!(controller.data.try_lock().is_ok());
        }
        // A release that fails is the caller's failure, with the scanner
        // unlocked and settling not asked again.
        let data = controller.data.lock().unwrap();
        let mut asked = vec![];
        let settle = |_: &mut super::Data<PointScan>, released: bool| {
            asked.push(released);
            Ok(Settled::ReleaseInput)
        };
        let failed = settled(&controller, data, settle, || Err("Input is busy.".into()));
        assert_eq!(failed.err().as_deref(), Some("Input is busy."));
        assert_eq!(asked, [false]);
        assert!(controller.data.try_lock().is_ok());
        // So is settling that fails, before or after the release.
        for fails_after_release in [false, true] {
            let data = controller.data.lock().unwrap();
            let settle = |_: &mut super::Data<PointScan>, released: bool| {
                if released == fails_after_release {
                    Err("No display.".to_string())
                } else {
                    Ok(Settled::ReleaseInput)
                }
            };
            let failed = settled(&controller, data, settle, || Ok(()));
            assert_eq!(failed.err().as_deref(), Some("No display."));
            assert!(controller.data.try_lock().is_ok());
        }
    }

    #[test]
    fn a_session_that_never_started_is_taken_back_only_while_it_is_the_one_installed() {
        use super::{Controller, Reset, Session};
        use crate::point_scan_runtime::{Environment, PointScan};
        let controller = Controller::<PointScan>::with_config(Default::default());
        let mut data = controller.data.lock().unwrap();
        let trial = |data: &mut super::Data<PointScan>| {
            let session = Session::new(super::test_workflow(&data.config), true);
            data.install(session);
            data.display = Some(Environment::for_test());
            data.session
        };
        // Still the one installed: it goes, with its environment, and what
        // is left is no longer the session any unlocked work began on.
        let installed = trial(&mut data);
        assert!(data.withdraw(installed));
        assert!(data.engine.is_none());
        assert!(data.display.is_none());
        assert_ne!(data.session, installed);
        // Taken back once, it is not taken back again.
        assert!(!data.withdraw(installed));
        // Another session was installed in its place: that one stays.
        let installed = trial(&mut data);
        let replacement = trial(&mut data);
        assert!(!data.withdraw(installed));
        assert!(data.engine.is_some());
        assert!(data.display.is_some());
        assert_eq!(data.session, replacement);
        // It was reset meanwhile: whatever the reset left is left.
        let installed = trial(&mut data);
        data.reset_capture(Reset::Stop);
        let after_reset = data.session;
        assert!(!data.withdraw(installed));
        assert_eq!(data.session, after_reset);
        drop(data);
        crate::prediction::stop();
    }

    #[test]
    fn a_scan_is_not_started_once_the_scanner_changed_while_input_was_released() {
        use super::{released, Controller, Ordering, Settings};
        use crate::{point_scan_runtime::PointScan, scanning::Action};
        type Scanner = Controller<PointScan>;
        // A local Select from capture 3 starts a scan, as `press` asks it:
        // `meanwhile` runs while input is released, and says whether that
        // capture is still running.
        let starts = |meanwhile: fn(&Scanner) -> Result<bool, String>| {
            let controller = Scanner::with_config(Default::default());
            controller.enabled.store(true, Ordering::SeqCst);
            let mut data = controller.data.lock().unwrap();
            data.arm_local(Settings::default(), 3);
            assert!(data.starts_scan(&Action::Select, false));
            let started = released(
                &controller,
                data,
                || meanwhile(&controller),
                |data| {
                    data.still_starts_scan(
                        controller.enabled.load(Ordering::SeqCst),
                        3,
                        false,
                        &Action::Select,
                        false,
                    )
                },
            )
            .map(|admitted| admitted.is_some());
            // Refused or not, nothing is left holding the scanner.
            assert!(controller.data.try_lock().is_ok());
            started
        };
        fn change(
            controller: &Scanner,
            change: fn(&mut super::Data<PointScan>),
        ) -> Result<bool, String> {
            // Fails at once, where a lock would wait for ever, if the scanner
            // were still locked.
            change(
                &mut controller
                    .data
                    .try_lock()
                    .expect("the scanner is unlocked while input is released"),
            );
            Ok(true)
        }
        assert_eq!(starts(|_| Ok(true)), Ok(true));
        // The capture the press came from ended.
        assert_eq!(starts(|_| Ok(false)), Ok(false));
        // Scanning stopped.
        assert_eq!(
            starts(|controller| {
                controller.enabled.store(false, Ordering::SeqCst);
                Ok(true)
            }),
            Ok(false)
        );
        // Local capture started again: the press was made under the old one.
        assert_eq!(
            starts(|c| change(c, |data| data.arm_local(Settings::default(), 4))),
            Ok(false)
        );
        // A phone took over, with a session numbered as the capture was.
        assert_eq!(starts(|c| change(c, |data| data.remote = true)), Ok(false));
        // A scan started meanwhile takes Select itself.
        assert_eq!(
            starts(|c| change(c, |data| {
                scan_under_way(data, true);
            })),
            Ok(false)
        );
        // Input that could not be released is an error, and starts nothing.
        assert_eq!(
            starts(|_| Err("Input could not be released.".into())),
            Err("Input could not be released.".into())
        );
    }

    #[test]
    fn what_is_asked_again_is_not_asked_of_a_scanner_whose_capture_ended() {
        use super::{released, Controller};
        use crate::point_scan_runtime::PointScan;
        let controller = Controller::<PointScan>::with_config(Default::default());
        let data = controller.data.lock().unwrap();
        let admitted = released(
            &controller,
            data,
            || Ok(false),
            |_| panic!("asked of a scanner the press no longer drives"),
        );
        assert!(admitted.is_ok_and(|admitted| admitted.is_none()));
    }

    #[test]
    fn what_starts_a_scan_is_a_switch_that_opens_a_panel_or_select_with_no_scan() {
        use super::Controller;
        use crate::{
            point_scan_runtime::PointScan,
            scanning::{Action, Technique},
        };
        let controller = Controller::<PointScan>::with_config(Default::default());
        let mut data = controller.data.lock().unwrap();
        // No scan yet. A touch chooses from a panel, and there is none.
        assert!(data.starts_scan(&Action::Select, false));
        assert!(!data.starts_scan(&Action::Select, true));
        assert!(!data.starts_scan(&Action::Next, false));
        assert!(data.starts_scan(&Action::OpenKeyboard, false));

        // A scan under way takes Select itself. A switch that opens a panel
        // still starts afresh on that panel.
        scan_under_way(&mut data, true);
        assert!(!data.starts_scan(&Action::Select, false));
        assert!(!data.starts_scan(&Action::Next, false));
        assert!(data.starts_scan(&Action::OpenKeyboard, false));
        assert!(data.starts_scan(&Action::OpenMouse, false));

        // Inside the radar, Open Mouse is a step back in the scan there is.
        let engine = data.engine.as_mut().unwrap();
        engine.action(Action::OpenMouse);
        engine.technique.set_pointer(Some((640.0, 360.0)));
        engine
            .technique
            .choose_mouse_key(crate::scan_mouse::Key::Radar);
        engine.technique.handle(Action::Next);
        engine.technique.handle(Action::Select);
        assert!(engine.technique.steps_back(Action::OpenMouse));
        assert!(!data.starts_scan(&Action::OpenMouse, false));
        assert!(data.starts_scan(&Action::OpenKeyboard, false));

        // A scan that ended is no scan: Select starts the next.
        data.engine.as_mut().unwrap().reset();
        assert!(data.starts_scan(&Action::Select, false));
        assert!(!data.starts_scan(&Action::Select, true));
    }

    #[test]
    fn a_scan_is_not_started_for_switches_that_stopped_driving_the_scanner() {
        use super::{Controller, Reset, Settings};
        use crate::{point_scan_runtime::PointScan, scanning::Action};
        let controller = Controller::<PointScan>::with_config(Default::default());
        let mut data = controller.data.lock().unwrap();
        data.arm_local(Settings::default(), 3);
        // A local press from capture 3 decides to start a scan.
        assert!(data.starts_scan(&Action::Select, false));
        assert!(data.driven_by(true, 3, false));
        // Each of these can happen while input is released for that scan.
        // Scanning stopped.
        assert!(!data.driven_by(false, 3, false));
        // Local capture started again: the press was made under the old one.
        data.arm_local(Settings::default(), 4);
        assert!(!data.driven_by(true, 3, false));
        assert!(data.driven_by(true, 4, false));
        // A phone took over, with a session numbered as the capture was.
        data.remote = true;
        assert!(!data.driven_by(true, 4, false));
        assert!(data.driven_by(true, 4, true));
        // The phone's session was replaced by another.
        data.input_generation = 5;
        assert!(!data.driven_by(true, 4, true));
        // The phone left, and its press is no longer the scanner's.
        data.reset_capture(Reset::Phone);
        assert!(!data.driven_by(true, 5, true));
        // A scan started meanwhile takes Select itself, so the press that
        // was to start one starts nothing.
        data.arm_local(Settings::default(), 6);
        assert!(data.driven_by(true, 6, false));
        scan_under_way(&mut data, true);
        assert!(!data.starts_scan(&Action::Select, false));
    }

    #[test]
    fn a_kept_panel_is_shown_only_between_scans_and_not_before_its_retry() {
        use super::{Controller, Instant, Session, RETRY_MS};
        use crate::{point_scan::Config, point_scan_runtime::PointScan};
        use std::time::Duration;
        let now = Instant::now();
        let controller = Controller::<PointScan>::with_config(Config::default());
        let mut data = controller.data.lock().unwrap();
        assert!(!data.rest_due(true, now));
        assert!(!data.rest_wanted());
        data.config.scan_preferences.keep_panel_on_screen = true;
        assert!(data.rest_due(true, now));
        // Scanning that is not armed shows nothing.
        assert!(!data.rest_due(false, now));
        assert!(data.rest_wanted());

        // A panel that could not be made waits for its retry, to the millisecond.
        let retry = now + Duration::from_millis(RETRY_MS);
        data.rest_retry = Some(retry);
        assert!(!data.rest_due(true, retry - Duration::from_millis(1)));
        assert!(data.rest_due(true, retry));
        // The panel is wanted all the while, so a switch that finds no
        // session can be made before the retry leaves scanning armed for it.
        assert!(data.rest_wanted());
        data.rest_retry = None;

        let mut session = Session::new(super::test_workflow(&data.config), true);
        assert!(session.rest());
        data.engine = Some(session);
        assert!(!data.rest_due(true, now));
        assert!(!data.rest_wanted());
        data.engine.as_mut().unwrap().reset();
        assert!(data.rest_due(true, now));
        assert!(data.rest_wanted());
        data.config.scan_preferences.keep_panel_on_screen = false;
        assert!(!data.rest_due(true, now));
        assert!(!data.rest_wanted());
    }

    #[test]
    fn a_kept_panel_that_cannot_be_made_says_why_and_is_tried_again() {
        use super::{
            Controller, Instant, Reset, Session, KEPT_PANEL_FAILED, READY_MESSAGE, RETRY_MS,
        };
        use crate::{
            point_scan::Config, point_scan_runtime::PointScan, point_workflow::Phase,
            scanning::Technique,
        };
        use std::time::Duration;
        let now = Instant::now();
        let mut config = Config::default();
        config.scan_preferences.keep_panel_on_screen = true;
        let controller = Controller::<PointScan>::with_config(config);
        let mut data = controller.data.lock().unwrap();
        // The scan that ended is still there, and stays until a panel is made.
        let mut ended = Session::new(super::test_workflow(&data.config), true);
        ended.reset();
        data.engine = Some(ended);
        data.display = Some(crate::point_scan_runtime::Environment::for_test());
        data.message = READY_MESSAGE.into();

        assert!(!data.rest_retrying());
        data.rest_failed("No display.", now);
        assert!(data.rest_retrying());
        // Nothing of the ended scan is left to be checked while it waits.
        assert!(data.display.is_none());
        assert_eq!(data.message, format!("{KEPT_PANEL_FAILED} No display."));
        assert!(!data.engine.as_ref().unwrap().active());
        let retry = now + Duration::from_millis(RETRY_MS);
        assert!(!data.rest_due(true, retry - Duration::from_millis(1)));
        assert!(data.rest_due(true, retry));

        // Made at the retry, the panel takes the ended scan's place, waiting,
        // and the failure is no longer reported.
        let made = Session::new(super::test_workflow(&data.config), true);
        assert!(data.rest_on(made));
        let engine = data.engine.as_ref().unwrap();
        assert!(engine.active());
        assert!(matches!(
            engine.technique.phase(),
            Phase::Workflow(crate::point_workflow::WorkflowPhase::MouseSuspended)
        ));
        assert_eq!(data.message, READY_MESSAGE);
        assert!(!data.rest_retrying());
        assert!(!data.rest_due(true, retry));

        // A panel made with no failure before it leaves the message alone,
        // and so does one made after something else has been said.
        for failed_first in [false, true] {
            data.engine.as_mut().unwrap().reset();
            if failed_first {
                data.rest_failed("No display.", now);
            }
            data.message = "Local scanning resumed.".into();
            let made = Session::new(super::test_workflow(&data.config), true);
            assert!(data.rest_on(made));
            assert_eq!(data.message, "Local scanning resumed.");
            assert!(data.rest_retry.is_none());
        }

        // A scan that Select starts while the retry is pending shows the
        // panel could be made. Closed before the retry was due, it leaves
        // the panel to come back at once, and Home no longer reports the failure.
        data.engine.as_mut().unwrap().reset();
        data.rest_failed("No display.", now);
        let mut started = Session::new(super::test_workflow(&data.config), true);
        started.begin_with(|_| ());
        data.install(started);
        assert!(!data.rest_retrying());
        assert_eq!(data.message, READY_MESSAGE);
        assert!(!data.rest_due(true, now));
        data.engine.as_mut().unwrap().reset();
        assert!(data.rest_due(true, now));
        let made = Session::new(super::test_workflow(&data.config), true);
        assert!(data.rest_on(made));

        // Scanning that stops, for a settings change or a phone, forgets the
        // failure: armed again, it shows the panel without waiting.
        for reset in [Reset::Stop, Reset::Recover, Reset::Phone] {
            data.engine.as_mut().unwrap().reset();
            data.rest_failed("No display.", now);
            assert!(!data.rest_due(true, now));
            data.reset_capture(reset);
            assert!(data.rest_due(true, now));
            let made = Session::new(super::test_workflow(&data.config), true);
            assert!(data.rest_on(made));
        }
    }

    #[test]
    fn the_view_says_why_a_phone_was_turned_down_until_that_changes() {
        use super::Controller;
        use crate::point_scan_runtime::PointScan;
        let controller = Controller::<PointScan>::with_config(Default::default());
        assert_eq!(controller.view().phone_refused, None);
        assert!(!controller.note_phone_refusal(None));
        assert!(controller.note_phone_refusal(Some("menus".into())));
        assert_eq!(controller.view().phone_refused.as_deref(), Some("menus"));
        assert_eq!(
            serde_json::to_value(controller.view()).unwrap()["phoneRefused"],
            "menus"
        );
        assert!(!controller.note_phone_refusal(Some("menus".into())));
        assert!(controller.note_phone_refusal(Some("the keyboard".into())));
        assert_eq!(
            controller.view().phone_refused.as_deref(),
            Some("the keyboard")
        );
        assert!(controller.note_phone_refusal(None));
        assert_eq!(controller.view().phone_refused, None);
    }

    #[test]
    fn queued_stop_and_exit_override_a_late_phone_disconnect() {
        use super::{Controller, Ordering, Reset};
        use crate::point_scan_runtime::PointScan;
        let controller = Controller::<PointScan>::with_config(Default::default());
        controller.stop_pending.store(true, Ordering::SeqCst);
        assert!(controller.effective_reset(Reset::Phone) == Reset::Stop);
        assert!(controller.effective_reset(Reset::Phone) == Reset::Phone);
        controller.halted.store(true, Ordering::SeqCst);
        assert!(controller.effective_reset(Reset::Phone) == Reset::Stop);
    }

    #[test]
    fn disconnect_between_selection_and_dispatch_keeps_the_panel() {
        use super::{Controller, Reset, Session};
        use crate::{point_scan_runtime::PointScan, point_workflow::Request, scanning::Action};
        let controller = Controller::<PointScan>::with_config(Default::default());
        let mut data = controller.data.lock().unwrap();
        for (action, request) in [
            (Action::OpenMouse, Request::OpenMouse),
            (Action::OpenKeyboard, Request::OpenKeyboard),
        ] {
            let mut engine = Session::new(super::test_workflow(&data.config), true);
            assert_eq!(engine.action(action), Some(request));
            data.engine = Some(engine);
            data.remote = true;
            data.input_generation = 1;
            assert!(data.failure_reset(true, |generation| generation == 1) == Reset::Stop);
            let reset = data.failure_reset(false, |generation| generation == 2);
            data.reset_capture(reset);
            let panel = &data.engine.as_ref().unwrap().technique;
            assert!(panel.mouse_open() || panel.keyboard_open());
            assert!(!data.remote);
            assert!(data.failure_reset(false, |_| false) == Reset::Stop);
        }
    }

    #[test]
    fn connecting_discards_a_queued_local_release_but_keeps_emergency_stops() {
        use super::{Controller, Event, Reset};
        use crate::{
            point_scan_runtime::PointScan,
            switch_input::{Action, StopReason},
        };
        let mut events = vec![
            Event::Switch {
                generation: 1,
                switch_id: "select".into(),
                action: Action::Released,
                monotonic_ms: 10,
            },
            Event::Stopped {
                generation: 1,
                reason: StopReason::Escape,
            },
        ];
        // A touch acts for whichever source drives the scan, and never
        // while a switch is held.
        assert!(super::takes_touch(false, false, false, false));
        assert!(super::takes_touch(true, true, true, false));
        assert!(!super::takes_touch(false, false, false, true));
        assert!(!super::takes_touch(true, true, true, true));
        assert!(
            !super::takes_touch(false, true, true, false),
            "session starting"
        );
        assert!(
            !super::takes_touch(true, false, true, false),
            "session ended"
        );
        assert!(
            !super::takes_touch(false, false, true, false),
            "phone connected"
        );
        // A release and a stop are not a switch going down.
        assert!(!super::switch_went_down(&events, None));
        {
            use crate::remote_scan::Edge;
            assert!(!super::switch_went_down(
                &events,
                Some(&[Edge::Up(2), Edge::Reset])
            ));
            assert!(super::switch_went_down(
                &events,
                Some(&[Edge::Up(2), Edge::Down(3)])
            ));
            assert!(!super::switch_went_down(&[], Some(&[])));
            let pressed = [Event::Switch {
                generation: 1,
                switch_id: "next".into(),
                action: Action::Pressed,
                monotonic_ms: 11,
            }];
            assert!(super::switch_went_down(&pressed, None));
            assert!(super::switch_went_down(&pressed, Some(&[Edge::Up(2)])));
        }
        super::pending_local_events(&mut events, true);
        assert!(matches!(
            events.as_slice(),
            [Event::Stopped {
                reason: StopReason::Escape,
                ..
            }]
        ));
        let controller = Controller::<PointScan>::with_config(Default::default());
        let data = controller.data.lock().unwrap();
        assert!(data.failure_reset(true, |_| false) == Reset::Phone);
    }

    #[test]
    fn unsubscribe_during_remote_start_overrides_a_preparation_error_or_ready_capture() {
        use super::{remote_start_outcome, RemoteStart};
        let failure = Err("Capture failed.".to_string());
        assert!(matches!(
            remote_start_outcome(failure.clone(), true),
            RemoteStart::Failed(_)
        ));
        for result in [failure, Ok(Armed::Starting), Ok(Armed::Ready)] {
            assert!(matches!(
                remote_start_outcome(result, false),
                RemoteStart::Cancelled
            ));
        }
    }

    #[test]
    fn a_starting_worker_waits_without_backoff_or_enabling() {
        let (message, backoff, ready) = settle_attempt(Ok(Armed::Starting));
        assert_eq!(message, STARTING_MESSAGE);
        assert!(!backoff);
        assert!(!ready);
    }

    #[test]
    fn a_ready_worker_enables_scanning() {
        let (message, backoff, ready) = settle_attempt(Ok(Armed::Ready));
        assert_eq!(message, "Ready. Press the select switch to begin.");
        assert!(!backoff);
        assert!(ready);
    }

    #[test]
    fn only_a_failed_attempt_backs_off() {
        let failed = settle_attempt(Err(("Could not start.".into(), true)));
        assert_eq!(failed, ("Could not start.".into(), true, false));
        let unwanted = settle_attempt(Err(("Licence locked.".into(), false)));
        assert_eq!(unwanted, ("Licence locked.".into(), false, false));
    }
}

#[cfg(test)]
mod switch_cover_tests {
    use super::{switches_cover, Settings};
    use crate::point_scan::Config;
    use crate::point_scan_runtime::PointScan;
    use crate::scanning::Action;

    const NEEDS_SELECT: &str =
        "Scanning starts once a switch has the Select action. Add one in Settings → Switches.";
    const KEYBOARD_IS_MANUAL: &str = "Manual scanning is on for the mouse panel and the keyboard. Scanning starts once switches cover Select, Next and Previous.";
    const ALL_MANUAL: &str = "Manual scanning is on for every part. Scanning starts once switches cover Select, Next and Previous.";

    /// This computer's switches, keeping only those whose press does one of
    /// `actions`.
    fn switches(actions: &[Action]) -> Settings {
        let mut settings = Settings::migrate(&Config::default());
        settings
            .bindings
            .retain(|binding| actions.contains(&binding.press_action));
        settings
    }

    fn keyboard_manual() -> Config {
        let mut config = Config::default();
        config.scan_preferences.keyboard.automatic = Some(false);
        config
    }

    fn all_manual() -> Config {
        Config {
            automatic: false,
            ..Config::default()
        }
    }

    #[test]
    fn automatic_scanning_needs_only_select() {
        let config = Config::default();
        assert_eq!(
            switches_cover::<PointScan>(&switches(&[Action::Select]), &config),
            Ok(())
        );
        assert_eq!(
            switches_cover::<PointScan>(&switches(&[Action::Next, Action::Back]), &config),
            Err(NEEDS_SELECT.into())
        );
    }

    #[test]
    fn one_manual_scanner_needs_next_and_previous_and_the_message_names_it() {
        let config = keyboard_manual();
        for missing in [
            &[Action::Select][..],
            &[Action::Select, Action::Next],
            &[Action::Select, Action::Back],
        ] {
            assert_eq!(
                switches_cover::<PointScan>(&switches(missing), &config),
                Err(KEYBOARD_IS_MANUAL.into()),
                "{missing:?}"
            );
        }
        assert_eq!(
            switches_cover::<PointScan>(
                &switches(&[Action::Select, Action::Next, Action::Back]),
                &config
            ),
            Ok(())
        );
        // Select comes first whatever else is missing.
        assert_eq!(
            switches_cover::<PointScan>(&switches(&[Action::Next, Action::Back]), &config),
            Err(NEEDS_SELECT.into())
        );
    }

    #[test]
    fn a_hold_action_covers_next_or_previous() {
        let mut held = switches(&[Action::Select]);
        held.bindings[0].hold_actions = vec![Action::Next, Action::Back];
        assert_eq!(
            switches_cover::<PointScan>(&held, &keyboard_manual()),
            Ok(())
        );
    }

    #[test]
    fn every_scanner_manual_is_said_in_the_message() {
        assert_eq!(
            switches_cover::<PointScan>(&switches(&[Action::Select]), &all_manual()),
            Err(ALL_MANUAL.into())
        );
        assert_eq!(
            switches_cover::<PointScan>(
                &switches(&[Action::Select, Action::Next, Action::Back]),
                &all_manual()
            ),
            Ok(())
        );
    }

    #[test]
    fn switch_settings_that_do_not_validate_are_refused_before_the_actions_are_counted() {
        let mut twice = switches(&[Action::Select, Action::Next, Action::Back]);
        twice.bindings[1].key = twice.bindings[0].key.clone();
        assert_eq!(
            switches_cover::<PointScan>(&twice, &keyboard_manual()),
            Err("Each switch needs a different key. Escape is reserved for disable.".into())
        );
    }
}

#[cfg(test)]
mod repeat_stop_tests {
    use super::RepeatStop;
    use crate::scanning::Action;

    #[test]
    fn press_timing_does_not_hold_back_a_press_that_stops_a_repeat() {
        use super::{switch_pressed, switch_released, Gestures, Settings};
        use crate::{
            point_scan::MouseRepeatStopEdge::{Press, Release},
            scanning::Technique,
            switches::Binding,
        };
        let settings = Settings {
            accept_ms: 1000,
            ignore_repeat_ms: 2000,
            bindings: vec![Binding {
                id: "one".into(),
                name: "Head switch".into(),
                key: "Space".into(),
                use_with_android: false,
                press_action: Action::Next,
                hold_actions: vec![],
            }],
            ..Settings::default()
        };
        // A press held for the accept time counts and runs the switch's
        // action. It ends at 1000, so presses before 3000 come too soon.
        let counted = |gestures: &mut Gestures, stop: &mut RepeatStop| {
            let none = None::<&mut crate::point_workflow::Workflow>;
            assert!(!switch_pressed(stop, gestures, none, "one", 0, &settings));
            let none = None::<&mut crate::point_workflow::Workflow>;
            assert_eq!(
                switch_released(stop, gestures, none, "one", 1000),
                (Some(Action::Next), false)
            );
        };
        for edge in [Press, Release] {
            // With nothing repeating, a bump 50 ms long that comes 100 ms
            // after a counted press does nothing: it is both too short and
            // too soon.
            let mut gestures = Gestures::default();
            let mut stop = RepeatStop::default();
            counted(&mut gestures, &mut stop);
            let mut idle = repeating(edge, false);
            assert!(idle.technique.stop_mouse_repeat());
            assert!(!switch_pressed(
                &mut stop,
                &mut gestures,
                Some(&mut idle.technique),
                "one",
                1100,
                &settings
            ));
            assert_eq!(
                switch_released(
                    &mut stop,
                    &mut gestures,
                    Some(&mut idle.technique),
                    "one",
                    1150
                ),
                (None, false)
            );

            // The same bump stops a repeat, on the edge chosen, and runs no
            // action of its own.
            let mut gestures = Gestures::default();
            let mut stop = RepeatStop::default();
            counted(&mut gestures, &mut stop);
            let mut session = repeating(edge, false);
            assert_eq!(
                switch_pressed(
                    &mut stop,
                    &mut gestures,
                    Some(&mut session.technique),
                    "one",
                    1100,
                    &settings
                ),
                edge == Press
            );
            assert_eq!(session.technique.mouse_repeating(), edge == Release);
            assert_eq!(
                switch_released(
                    &mut stop,
                    &mut gestures,
                    Some(&mut session.technique),
                    "one",
                    1150
                ),
                (None, edge == Release)
            );
            assert!(!session.technique.mouse_repeating());
        }
    }

    fn repeating(
        edge: crate::point_scan::MouseRepeatStopEdge,
        scroll: bool,
    ) -> crate::scanning::Session<crate::point_workflow::Workflow> {
        use crate::{
            point_scan::Config,
            point_workflow::{Request, Workflow},
            scanning::{Rect, Session},
        };
        let config = Config {
            automatic: false,
            mouse_repeat_stop_edge: edge,
            ..Config::default()
        };
        let screen = Rect {
            x: 0.0,
            y: 0.0,
            width: 1280.0,
            height: 720.0,
        };
        let mut session = Session::new(Workflow::new(config.point(), screen, 1.0).unwrap(), false);
        session.action(Action::OpenMouse);
        session.action(Action::Next);
        session.action(Action::Select);
        if scroll {
            for _ in 0..3 {
                session.action(Action::Next);
            }
        }
        let request = session.action(Action::Select);
        assert!(
            matches!(
                request,
                Some(Request::MouseMove { .. }) | Some(Request::MouseScroll { .. })
            ),
            "{request:?}"
        );
        session
    }

    #[test]
    fn both_stop_choices_control_move_and_scroll_for_local_and_forwarded_switches() {
        use crate::{
            point_scan::MouseRepeatStopEdge::{Press, Release},
            scanning::Technique,
        };
        for edge in [Press, Release] {
            for scroll in [false, true] {
                for id in ["one", "remote:1"] {
                    let mut session = repeating(edge, scroll);
                    let frame = session.technique.frame();
                    assert!(frame.label.is_none() && frame.tiles.iter().all(|t| !t.selected));
                    let mut stop = RepeatStop::default();
                    assert_eq!(
                        stop.release("unmatched", Some(&mut session.technique)),
                        None
                    );
                    assert_eq!(
                        stop.press(id, Some(&mut session.technique)),
                        Some(edge == Press)
                    );
                    assert_eq!(session.technique.mouse_repeating(), edge == Release);
                    assert_eq!(
                        stop.press("overlap", Some(&mut session.technique)),
                        Some(false)
                    );
                    let mut repeated = false;
                    for _ in 0..20 {
                        session.tick(33, stop.held());
                        repeated |= session.take_selection().is_some();
                    }
                    assert_eq!(repeated, edge == Release);
                    assert_eq!(
                        stop.release("overlap", Some(&mut session.technique)),
                        Some(false)
                    );
                    assert_eq!(
                        stop.release(id, Some(&mut session.technique)),
                        Some(edge == Release)
                    );
                    assert!(!session.technique.mouse_repeating());
                    session.tick(250, false);
                    assert!(session.take_selection().is_none());
                    assert_eq!(stop.release(id, Some(&mut session.technique)), None);
                    assert_eq!(stop.press(id, Some(&mut session.technique)), None);
                }
            }
        }
    }

    #[test]
    fn both_stop_choices_stop_a_scanned_key_repeat_and_consume_the_switch() {
        use crate::{
            point_scan::{
                Config,
                MouseRepeatStopEdge::{Press, Release},
            },
            point_workflow::{Request, Workflow},
            scan_keyboard::Key,
            scanning::{Rect, Session, Technique},
        };
        for edge in [Press, Release] {
            for id in ["one", "remote:1"] {
                let config = Config {
                    automatic: false,
                    mouse_repeat_stop_edge: edge,
                    ..Config::default()
                };
                let screen = Rect {
                    x: 0.0,
                    y: 0.0,
                    width: 1280.0,
                    height: 720.0,
                };
                let mut session =
                    Session::new(Workflow::new(config.point(), screen, 1.0).unwrap(), false);
                assert_eq!(
                    session.action(Action::OpenKeyboard),
                    Some(Request::OpenKeyboard)
                );
                session.technique.execution_succeeded();
                session.technique.set_key_repeat_settings(true, 100, 0);
                assert!(matches!(
                    session.technique.choose_key(Key::Named("ArrowLeft")),
                    Some(Request::Keyboard(_))
                ));
                session.technique.execution_succeeded();
                assert!(session.technique.mouse_repeating());

                let mut stop = RepeatStop::default();
                assert_eq!(
                    stop.press(id, Some(&mut session.technique)),
                    Some(edge == Press)
                );
                assert_eq!(session.technique.mouse_repeating(), edge == Release);
                assert_eq!(
                    stop.release(id, Some(&mut session.technique)),
                    Some(edge == Release)
                );
                assert!(!session.technique.mouse_repeating());
                session.tick(250, false);
                assert!(session.take_selection().is_none());
                // The next press is an ordinary one again.
                assert_eq!(stop.press(id, Some(&mut session.technique)), None);
            }
        }
    }

    #[test]
    fn repeat_off_leaves_switch_gestures_available_for_both_choices() {
        use crate::{
            point_scan::MouseRepeatStopEdge::{Press, Release},
            scanning::Technique,
        };
        for edge in [Press, Release] {
            let mut session = repeating(edge, false);
            session
                .technique
                .set_mouse_settings(100, 1000, 250, 250, false);
            assert!(!session.technique.mouse_repeating());
            // Select the first movement key again: this time it is a single step.
            session.action(Action::Next);
            session.action(Action::Select);
            assert!(matches!(
                session.action(Action::Select),
                Some(crate::point_workflow::Request::MouseMove { .. })
            ));
            assert!(!session.technique.mouse_repeating());
            let mut stop = RepeatStop::default();
            assert_eq!(stop.press("one", Some(&mut session.technique)), None);
            assert_eq!(stop.release("one", Some(&mut session.technique)), None);
        }
    }

    #[test]
    fn captured_edges_remain_consumed_after_repeat_cleanup() {
        use crate::{
            point_scan::MouseRepeatStopEdge::{Press, Release},
            scanning::{Rect, Technique},
        };
        for edge in [Press, Release] {
            for scroll in [false, true] {
                for reason in ["settings", "failure", "display", "emergency", "disconnect"] {
                    let mut session = repeating(edge, scroll);
                    let mut stop = RepeatStop::default();
                    stop.press("one", Some(&mut session.technique));
                    match reason {
                        "failure" => session
                            .technique
                            .execution_failed("fake input failure".into()),
                        "display" => {
                            let screen = Rect {
                                x: 1280.0,
                                y: 0.0,
                                width: 1280.0,
                                height: 720.0,
                            };
                            session.technique.set_mouse_area(screen, screen, 1.0, 2);
                        }
                        _ => {
                            session.technique.reset();
                            stop.clear();
                        }
                    }
                    assert!(!session.technique.mouse_repeating());
                    assert_ne!(
                        stop.release("one", Some(&mut session.technique)),
                        Some(true)
                    );
                    assert!(session.take_selection().is_none());
                }
            }
        }
    }

    #[test]
    fn first_press_owns_stop_and_overlapping_releases_are_consumed() {
        let mut stop = RepeatStop::default();
        assert_eq!(stop.down("one", true, Default::default()), Some(false));
        assert_eq!(stop.down("one", true, Default::default()), Some(false));
        assert_eq!(stop.down("two", true, Default::default()), Some(false));
        assert_eq!(stop.up("one"), Some(true));
        assert!(stop.held());
        assert_eq!(stop.down("three", false, Default::default()), Some(false));
        assert_eq!(stop.up("two"), Some(false));
        assert_eq!(stop.up("three"), Some(false));
        assert!(!stop.held());
    }

    #[test]
    fn a_switch_click_yields_to_an_auto_select_countdown() {
        use super::during_countdown;
        assert_eq!(
            during_countdown(Action::ClickAtPointer, true, true),
            Action::Select
        );
        assert_eq!(
            during_countdown(Action::ClickAtPointer, true, false),
            Action::ClickAtPointer
        );
        assert_eq!(
            during_countdown(Action::OpenKeyboard, false, true),
            Action::OpenKeyboard
        );
        assert_eq!(during_countdown(Action::Next, false, true), Action::Next);
    }
    #[test]
    fn ending_repeat_while_held_still_consumes_pending_releases() {
        // Settings, a failure or a display change can end the technique's
        // repeat independently before either Up.
        let mut stop = RepeatStop::default();
        assert_eq!(stop.down("one", true, Default::default()), Some(false));
        assert_eq!(stop.down("two", true, Default::default()), Some(false));
        assert_eq!(stop.up("one"), Some(true));
        assert_eq!(stop.up("two"), Some(false));
        assert!(!stop.held());
        assert_eq!(stop.down("one", false, Default::default()), None);
        let mut stop = RepeatStop::default();
        assert_eq!(stop.down("one", true, Default::default()), Some(false));
        stop.clear(); // Escape, emergency hold, disconnect, or a new session.
        assert_eq!(stop.up("one"), None);
    }
}

#[cfg(test)]
mod ownership_tests {
    #[test]
    fn repeat_scroll_feedback_stays_persistent_after_each_step() {
        use crate::input::PointerFeedback;
        let step = Some(PointerFeedback::Scroll { dx: 0, dy: 5 });
        let repeating = Some(PointerFeedback::RepeatScroll { dx: 0, dy: 5 });
        assert_eq!(super::mouse_action_feedback(step, repeating), repeating);
        assert_eq!(
            super::mouse_action_feedback(step, Some(PointerFeedback::Move)),
            step
        );
        assert_eq!(super::mouse_action_feedback(step, None), step);
    }

    #[test]
    fn keyboard_updates_preserve_unchanged_tiles_and_restore_background_order() {
        let keyboard = crate::scan_keyboard::Keyboard::new(false);
        let frame = keyboard.frame(
            crate::scanning::Rect {
                x: 0.0,
                y: 0.0,
                width: 1280.0,
                height: 720.0,
            },
            1.0,
        );
        let previous = frame.tiles;
        let mut current = previous.clone();
        current[1].text = "updated".into();
        let mut updates = Vec::new();
        super::update_tiles(&previous, &current, current.len(), |index, tile| {
            updates.push((index, tile.is_some()));
            Ok(())
        })
        .unwrap();
        assert_eq!(updates, vec![(1, true)]);
        updates.clear();
        super::update_tiles(&current, &current, current.len(), |index, _| {
            updates.push((index, true));
            Ok(())
        })
        .unwrap();
        assert!(updates.is_empty());
        current[0].rect.x += 10.0;
        super::update_tiles(&previous, &current, current.len(), |index, _| {
            updates.push((index, true));
            Ok(())
        })
        .unwrap();
        assert_eq!(updates.len(), current.len());
        assert_eq!(updates[0], (0, true));
        updates.clear();
        super::update_tiles(&current, &[], current.len(), |index, tile| {
            updates.push((index, tile.is_some()));
            Ok(())
        })
        .unwrap();
        assert_eq!(updates.len(), current.len());
        assert!(updates.iter().all(|(_, visible)| !visible));
        assert!(
            super::update_tiles(&[], &current, current.len(), |_, _| Err("failed".into())).is_err()
        );
    }

    #[cfg(not(target_os = "macos"))]
    #[test]
    fn only_a_new_opacity_or_fewer_tiles_with_other_clicks_hides_a_panel_to_redraw_it() {
        use super::{redraw, Redraw, TileCache};
        use crate::{
            scan_tile::test_tile,
            scanning::{ClickArea, TileRole},
        };
        let shown = TileCache {
            tiles: vec![test_tile(TileRole::Utility, "Key"); 3],
            opacity: 80,
            clicks: ClickArea::Absorb,
            ..Default::default()
        };
        for tiles in [1, 3, 9] {
            assert_eq!(
                redraw(&shown, tiles, 80, ClickArea::Absorb),
                Redraw::Changed
            );
            assert_eq!(redraw(&shown, tiles, 90, ClickArea::Absorb), Redraw::Afresh);
        }
        assert_eq!(redraw(&shown, 1, 80, ClickArea::Panel), Redraw::Afresh);
        assert_eq!(redraw(&shown, 3, 80, ClickArea::Panel), Redraw::Every);
        assert_eq!(redraw(&shown, 9, 80, ClickArea::MenuBar), Redraw::Every);
    }

    #[test]
    fn failed_partial_presentations_are_hidden_even_with_empty_caches() {
        let mut tiles = (vec![true, true, false], Vec::<u8>::new());
        super::clear_cached_visual(&mut tiles, |hosts| hosts.fill(false));
        assert!(tiles.0.iter().all(|visible| !visible));
        assert!(tiles.1.is_empty());
        let mut countdown = (Some(true), None::<u8>);
        super::clear_cached_visual(&mut countdown, |host| {
            if let Some(visible) = host {
                *visible = false;
            }
        });
        assert_eq!(countdown, (Some(false), None));
    }

    #[test]
    fn prediction_ignores_only_keys_captured_by_the_current_source() {
        use super::{prediction_captured_keys, Action, Settings};
        let settings = Settings {
            bindings: vec![crate::switches::Binding {
                id: "custom".into(),
                name: "Select".into(),
                key: "F9".into(),
                use_with_android: false,
                press_action: Action::Select,
                hold_actions: vec![],
            }],
            ..Settings::default()
        };
        assert_eq!(prediction_captured_keys(false, &settings), ["Escape", "F9"]);
        assert_eq!(prediction_captured_keys(true, &settings), ["Escape"]);
    }
    #[test]
    fn only_user_stops_end_remote_scanning() {
        use crate::switch_input::StopReason;
        assert!(super::local_stop_ends_remote(StopReason::Escape));
        assert!(super::local_stop_ends_remote(StopReason::HoldEscape));
        assert!(super::local_stop_ends_remote(StopReason::Disabled));
        assert!(super::local_stop_ends_remote(StopReason::Suspended));
        assert!(!super::local_stop_ends_remote(StopReason::CaptureLost));
        assert!(!super::local_stop_ends_remote(StopReason::HeartbeatTimeout));
        assert!(!super::local_stop_ends_remote(StopReason::QueueOverflow));
    }
    #[test]
    fn stopped_remote_input_cannot_fall_back_to_a_matching_local_generation() {
        assert!(!super::source_is_current(true, false, true));
        assert!(super::source_is_current(false, false, true));
        assert!(super::source_is_current(true, true, false));
    }
}
