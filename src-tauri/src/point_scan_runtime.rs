//! Compatibility commands and desktop adapters for the point technique.
use crate::{
    display_navigation::{self, Display},
    point_scan::Config,
    point_workflow::{Phase, Request, Workflow},
    scanning::Rect,
    scanning_runtime::{self, Adapter, Settled, Unlocked},
};
use std::{
    sync::{
        atomic::{AtomicU64, Ordering},
        Mutex,
    },
    time::{Duration, Instant},
};
use tauri::{AppHandle, Manager};
#[derive(Clone)]
pub struct Environment {
    display: Display,
    /// The window in front, if there is one.
    foreground: Option<usize>,
    /// The keyboard or mouse panel is open. No window matters to a panel.
    panel: bool,
    /// Nothing is chosen yet in the point scan, which takes up any window.
    following: bool,
    keyboard_area: Rect,
    /// The Space `keyboard_area` was read on, counted by `space_changed`.
    space: u64,
    /// The open keyboard has been placed on `display`. Until then it goes to
    /// the display under the pointer, wherever the session began.
    keyboard_placed: bool,
    /// The keyboard was open on the last tick.
    keyboard_open: bool,
}
/// A display `width` wide with its left edge at `x`, for tests.
#[cfg(test)]
fn display(name: &str, x: i32, width: u32) -> Display {
    Display {
        name: name.into(),
        scale_factor: 1.0,
        x,
        y: 0,
        width,
        height: 1080,
    }
}
impl Environment {
    /// An environment on one display, for tests of the runtime that holds it.
    #[cfg(test)]
    pub(crate) fn for_test() -> Self {
        let display = display("one", 0, 1920);
        Self {
            keyboard_area: bounds(&display),
            display,
            foreground: None,
            panel: false,
            following: false,
            space: 0,
            keyboard_placed: false,
            keyboard_open: false,
        }
    }
    /// Whether the keyboard opened since the last tick, which it then counts
    /// as open.
    fn keyboard_opening(&mut self) -> bool {
        !std::mem::replace(&mut self.keyboard_open, true)
    }
    /// What an open keyboard does about `foreground`, the window in front.
    fn keyboard_focus(&mut self, foreground: Option<usize>, input_released: bool) -> Focus {
        let moved = self.foreground != foreground;
        if moved && !input_released {
            return Focus::ReleaseInput;
        }
        let opening = self.keyboard_opening();
        if !moved {
            return Focus::Kept;
        }
        self.foreground = foreground;
        Focus::Moved { opening }
    }
}
/// What `Environment::keyboard_focus` found.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Focus {
    /// The window typed into is still in front.
    Kept,
    /// Another window is in front, and what is held down for the one before
    /// has not been let go. Nothing is changed, so that asking again once it
    /// has gone finds what would have been found now.
    ReleaseInput,
    /// Another window is in front and is now the one typed into. `opening`
    /// says the keyboard opened since the last tick.
    Moved { opening: bool },
}
/// A point is chosen over one window and must not be used on another.
fn window_changed(environment: &Environment, foreground: Option<usize>) -> bool {
    !environment.panel && !environment.following && environment.foreground != foreground
}
/// Where the keyboard belongs. It opens on the display under the pointer.
/// Once placed it stays on its own display while that exists, however it has
/// changed, and otherwise goes to the display under the pointer.
fn keyboard_display<'a>(
    current: &Display,
    placed: bool,
    displays: &'a [Display],
    cursor: (f64, f64),
) -> Option<&'a Display> {
    if !placed {
        return display_navigation::current_display(cursor, displays);
    }
    displays
        .iter()
        .find(|display| *display == current)
        .or_else(|| displays.iter().find(|display| display.name == current.name))
        .or_else(|| display_navigation::current_display(cursor, displays))
}
/// On macOS the work area leaves out the menu bar and Dock only while they
/// show, so it changes whenever an auto-hidden one comes and goes, as in a
/// full-screen app. Windows keeps its work area when the taskbar hides.
const WORK_AREA_FOLLOWS_AUTO_HIDE: bool = cfg!(target_os = "macos");
/// How long the work area may still be moving after the Space changes.
const SPACE_SETTLING: Duration = Duration::from_millis(1000);
static SPACE_CHANGES: AtomicU64 = AtomicU64::new(0);
static SPACE_CHANGED_AT: Mutex<Option<Instant>> = Mutex::new(None);
/// The active macOS Space changed: a full-screen app was entered or left, or
/// another desktop was chosen. Its menu bar and Dock may differ.
#[cfg_attr(
    not(target_os = "macos"),
    allow(dead_code, reason = "only macOS reports Space changes")
)]
pub fn space_changed() {
    *SPACE_CHANGED_AT.lock().unwrap_or_else(|p| p.into_inner()) = Some(Instant::now());
    SPACE_CHANGES.fetch_add(1, Ordering::SeqCst);
}
#[derive(Debug, Clone, Copy, PartialEq)]
struct Space {
    changes: u64,
    /// Just changed, so the work area is still read as it moves.
    settling: bool,
}
fn space() -> Space {
    let changed_at = *SPACE_CHANGED_AT.lock().unwrap_or_else(|p| p.into_inner());
    Space {
        changes: SPACE_CHANGES.load(Ordering::SeqCst),
        settling: changed_at.is_some_and(|at| at.elapsed() < SPACE_SETTLING),
    }
}
/// The area for panels on `display`. Where the work area follows auto-hidden
/// bars, the area this scan already has is kept on the same display and
/// Space, so panels never jump as the bars show and hide. A new Space is read
/// afresh, since entering or leaving full screen changes what the bars take.
fn steady_area(
    follows_auto_hide: bool,
    environment: &Environment,
    display: &Display,
    area: Rect,
    space: Space,
) -> Rect {
    if follows_auto_hide
        && environment.display == *display
        && environment.space == space.changes
        && !space.settling
    {
        environment.keyboard_area
    } else {
        area
    }
}
fn bounds(display: &Display) -> Rect {
    Rect {
        x: display.x.into(),
        y: display.y.into(),
        width: display.width.into(),
        height: display.height.into(),
    }
}
pub struct PointScan;
pub type Controller = scanning_runtime::Controller<PointScan>;
pub type View = scanning_runtime::View<Config, Phase>;
pub fn configure(app: &AppHandle, config: Config) -> Result<View, String> {
    let previous = app.state::<Controller>().view().config;
    if config.switches().keys() != previous.switches().keys() {
        return Err("Edit key assignments in Settings → Switches.".into());
    }
    let view = scanning_runtime::configure::<PointScan>(app, config)?;
    // A mode change alters which remote assignments a live session needs.
    crate::remote_scan::apply(app);
    Ok(view)
}
pub fn pause(app: &AppHandle) {
    scanning_runtime::pause::<PointScan>(app);
}
pub fn phone_session_changed(app: &AppHandle, message: &str) {
    scanning_runtime::phone_session_changed::<PointScan>(app, message);
}
pub fn interrupt(app: &AppHandle) {
    scanning_runtime::interrupt::<PointScan>(app);
}
/// Whether the panels stay on screen while `request` runs. The panels are
/// click-through, so a mouse panel click reaches the window under them. The
/// parts that take clicks are the exception: the menu bar, and with tiles
/// chosen by touch all of a panel that takes them or a shrunk panel's icon. A click over one of those hides the
/// panels first and reaches the window underneath, so Switchify's own click
/// never chooses a tile.
fn keeps_visuals(request: &Request, over_click_area: bool) -> bool {
    match request {
        Request::MouseClick { .. } | Request::PointerClick => !over_click_area,
        // Volume steps again and again while it repeats; nothing needs the
        // panels out of the way for it.
        Request::Command { command, .. } if command.repeats() => true,
        request => matches!(
            request,
            Request::Disconnect
                | Request::Keyboard(_)
                | Request::Press(_)
                | Request::Hold(_)
                | Request::Prediction { .. }
                | Request::PredictionRetry
                | Request::MouseMove { .. }
                | Request::MouseMoveAbsolute { .. }
                | Request::MouseScroll { .. }
                | Request::KeyboardPunctuation(_)
                | Request::Setting(
                    crate::scan_menu::Setting::KeyboardLayout(_)
                        | crate::scan_menu::Setting::KeyboardNumberLine(_)
                )
        ),
    }
}
pub fn install(app: &AppHandle) {
    scanning_runtime::install::<PointScan>(app);
}
impl Adapter for PointScan {
    type Config = Config;
    type Technique = Workflow;
    type Environment = Environment;
    const EVENT: &'static str = "point-scan-changed";
    const FILE: &'static str = "point-scan.json";
    fn hud_style(
        config: &Config,
        active_color: Option<crate::scanning::ScannerColor>,
    ) -> crate::scan_tile::HudStyle {
        crate::scan_tile::HudStyle {
            appearance: config.scan_preferences.panel_theme.appearance(),
            color: active_color.unwrap_or(config.scanner_color),
            progress: None,
        }
    }
    fn panel_opacity(config: &Config) -> u8 {
        config.scan_preferences.panel_opacity
    }
    fn scan_sound(config: &Config) -> bool {
        config.scan_preferences.scan_sound
    }
    fn sync_mode(config: &mut Config, technique: &Workflow) -> bool {
        // Every scan starts from the panel kept on screen, so the mode used
        // last is left as it was for when the panel is no longer kept there.
        if config.keeps_panel_on_screen() {
            return false;
        }
        let next = technique.control_mode();
        if config.control_mode == next {
            return false;
        }
        config.control_mode = next;
        true
    }
    fn remember(app: &AppHandle, technique: &mut Workflow) {
        // A failed save is retried after the next switch action.
        if let Some(dock) = technique.unsaved_dock() {
            let saved = crate::panel_position::path(app)
                .ok_or_else(|| "No settings directory.".to_string())
                .and_then(|path| crate::panel_position::save(&path, dock));
            match saved {
                Ok(()) => technique.dock_saved(dock),
                Err(_) => eprintln!("Switchify could not save the panel position."),
            }
        }
    }
    fn apply_setting_action(
        action: &crate::scanning::Action,
        config: &mut Config,
        technique: Option<&mut Workflow>,
    ) -> bool {
        if *action != crate::scanning::Action::ToggleAutoSelect {
            return false;
        }
        config.auto_select_enabled = !config.auto_select_enabled;
        if let Some(technique) = technique {
            technique.set_auto_select(config.auto_select_enabled);
        }
        true
    }
    fn immediate_selection(action: &crate::scanning::Action) -> Option<Request> {
        (*action == crate::scanning::Action::ClickAtPointer).then_some(Request::PointerClick)
    }
    fn immediate_refused(technique: &mut Workflow) {
        technique.switch_click_refused();
    }
    fn retain_panel(technique: &mut Workflow) -> bool {
        technique.retain_panel()
    }
    fn rests(config: &Config) -> bool {
        config.keeps_panel_on_screen()
    }
    fn set_remote_scanning(app: &AppHandle, technique: &mut Workflow) {
        if let Some(device_id) = crate::remote_scan::active_device_id(app) {
            let state = app.state::<crate::state::AppModel>().snapshot();
            technique.set_remote_scanning(&device_id, &state.paired_devices);
        }
    }
    fn carry_over(previous: &Workflow, next: &mut Workflow) {
        next.resume_from(previous);
    }
    fn keep_runtime_config(next: &mut Config, current: &Config) {
        next.control_mode = current.control_mode;
        // Layout and number line changes can come from the scanned keyboard.
        // They are saved on their own so stale forms cannot undo one.
        next.keyboard_layout = current.keyboard_layout;
        next.keyboard_number_line = current.keyboard_number_line;
    }
    fn cursor_feedback(technique: &Workflow) -> Option<crate::input::PointerFeedback> {
        technique.mouse_feedback()
    }
    fn cursor_action_feedback(request: &Request) -> Option<crate::input::PointerFeedback> {
        use crate::input::PointerFeedback;
        use crate::protocol::MouseButton;
        match *request {
            Request::MouseClick { right, count } => Some(PointerFeedback::Click {
                button: if right {
                    MouseButton::Right
                } else {
                    MouseButton::Left
                },
                count,
            }),
            Request::PointerClick => Some(PointerFeedback::Click {
                button: MouseButton::Left,
                count: 1,
            }),
            Request::MouseScroll { dy } => Some(PointerFeedback::Scroll { dx: 0, dy }),
            _ => None,
        }
    }
    fn validate(config: &Config) -> Result<(), String> {
        config.validate()
    }
    fn switches(config: &Config) -> crate::scanning::SwitchSettings {
        config.switches()
    }
    fn manual_scanning_blocked(config: &Config) -> Option<String> {
        config.manual_scanning_blocked()
    }
    fn create(app: &AppHandle, config: Config) -> Result<(Workflow, Environment), String> {
        new_engine(app, config)
    }
    fn validate_environment(app: &AppHandle, display: Option<&Environment>) -> Result<(), String> {
        validate_display(app, display)
    }
    fn ready(app: &AppHandle) -> Result<(), String> {
        crate::point_scan_ready(app)
    }
    fn prepare(app: &AppHandle) -> Result<(), String> {
        crate::scan_executor::cleanup()?;
        crate::point_scan_prepare(app)
    }
    fn activate(app: &AppHandle, request: Request) -> Result<Option<Environment>, String> {
        crate::point_scan_ready(app)?;
        if let Some(edit) = crate::prediction::panel_edit(&request) {
            let scope = crate::prediction::InputScope::capture();
            let result = crate::scan_executor::activate(request);
            crate::prediction::record_panel(edit, result.is_ok(), scope);
            return result.map(|()| None);
        }
        // The activity observer ignores our own input. Panel actions can
        // move the caret even in the same window while the keyboard is away.
        if matches!(
            request,
            Request::MouseClick { .. }
                | Request::PointerClick
                | Request::MouseDrag
                | Request::Click { .. }
                | Request::DragStart(_)
                | Request::DragEnd(_)
                | Request::Text(_)
                | Request::Sequence(_)
                | Request::Press(_)
                | Request::Hold(_)
                | Request::Command { .. }
        ) {
            crate::prediction::reset();
        }
        match request {
            Request::Prediction { token, index } => {
                return crate::prediction::select(token, index).map(|()| None)
            }
            Request::PredictionRetry => {
                crate::prediction::retry();
                return Ok(None);
            }
            // From a menu, a tile or the keyboard key alike. Prediction
            // forgets even when it fails: it may have stopped listening.
            Request::Command {
                command: crate::scan_menu::Command::Dictation,
                ..
            } => {
                let result = crate::scan_executor::activate(request);
                crate::prediction::dictation_toggled();
                return result.map(|()| None);
            }
            Request::Keyboard(stroke) => {
                let scope = crate::prediction::InputScope::capture();
                let result = crate::scan_executor::activate(request);
                crate::prediction::record(stroke, result.is_ok(), scope);
                return result.map(|()| None);
            }
            Request::KeyboardPunctuation(mut punctuation) => {
                let scope = crate::prediction::InputScope::capture();
                if punctuation.owned_space != crate::prediction::keyboard_input_context() {
                    punctuation.owned_space = None;
                }
                let removed_space = punctuation.owned_space.is_some();
                let result =
                    crate::scan_executor::activate(Request::KeyboardPunctuation(punctuation));
                crate::prediction::record_punctuation(
                    punctuation.mark,
                    removed_space,
                    result.is_ok(),
                    scope,
                );
                return result.map(|()| None);
            }
            Request::OpenKeyboard | Request::OpenMouse | Request::OpenPoint => {
                crate::prediction::close();
                crate::scan_executor::activate(request)
            }
            Request::Disconnect => {
                crate::disconnect_all_inner(app)?;
                return Ok(None);
            }
            Request::OpenSwitchify => {
                crate::scan_executor::activate(request)?;
                crate::show_main_window(app, None);
                return Ok(None);
            }
            Request::MouseDrag => {
                let (position, _) = display_navigation::displays(app).map_err(|e| e.message)?;
                return crate::scan_executor::toggle_mouse_drag((
                    position.0.round() as i32,
                    position.1.round() as i32,
                ))
                .map(|()| None);
            }
            Request::MouseMove { dx, dy } if cfg!(target_os = "macos") => {
                let (cursor, displays) =
                    display_navigation::displays(app).map_err(|e| e.message)?;
                let target = display_navigation::clamped_pointer_target(cursor, dx, dy, &displays)
                    .ok_or("No active display could be resolved.")?;
                return crate::scan_executor::activate(Request::MouseMoveAbsolute {
                    x: target.0,
                    y: target.1,
                })
                .map(|()| None);
            }
            Request::MouseSpeed(direction) => {
                let model = app.state::<crate::state::AppModel>();
                let old = model.snapshot().settings.pointer_scale_percent;
                let next = crate::pointer_speed::step(old, direction);
                model.apply_pointer_scale_percent(next)?;
                crate::state::emit_state(app, &model.shared);
                return Ok(None);
            }
            Request::MouseMovementToggle => {
                let model = app.state::<crate::state::AppModel>();
                model.toggle_mouse_movement()?;
                crate::state::emit_state(app, &model.shared);
                return Ok(None);
            }
            Request::MouseMonitor(dx, dy) => {
                let (cursor, displays) =
                    display_navigation::displays(app).map_err(|e| e.message)?;
                let source = display_navigation::current_display(cursor, &displays)
                    .ok_or("No scanning display is available.")?;
                let direction = match (dx, dy) {
                    (-1, 0) => "left",
                    (1, 0) => "right",
                    (0, -1) => "up",
                    (0, 1) => "down",
                    _ => return Err("Invalid monitor direction.".into()),
                };
                let target = display_navigation::target_center(source, &displays, direction)
                    .map_err(|e| e.message)?;
                crate::scan_executor::move_to(target)?;
                let (_, environment) = new_engine(app, app.state::<Controller>().view().config)?;
                return Ok(Some(environment));
            }
            Request::MouseCycleDisplay(next) => {
                let (cursor, displays) =
                    display_navigation::displays(app).map_err(|e| e.message)?;
                let target = display_navigation::cycle_center(cursor, &displays, next)?;
                crate::scan_executor::move_to(target)?;
                return Ok(None);
            }
            Request::Setting(setting) => scanning_runtime::update_point_setting(app, setting),
            Request::Display(next) => scanning_runtime::restart_point_on_display(app, next),
            Request::PointerClick => crate::scan_executor::click_pointer_keeping_drag(),
            request => crate::scan_executor::activate(request),
        }
        .map(|()| None)
    }
    fn settle_environment(
        app: &AppHandle,
        environment: Option<&mut Environment>,
        technique: Option<&mut Workflow>,
        input_released: bool,
    ) -> Result<Settled, String> {
        if let (Some(environment), Some(technique)) = (environment, technique) {
            let space = space();
            // Whether this update read the work area, so a new Space is only
            // settled once its area is known.
            let mut read = false;
            environment.following = false;
            // Read only while the panel showing uses it. An unreadable
            // pointer stops the panel moving out of its way and its tiles
            // acting there; it never stops scanning.
            let pointer = |technique: &Workflow| {
                technique
                    .wants_pointer()
                    .then(|| display_navigation::pointer(app).ok())
                    .flatten()
            };
            // Panels can follow focus, but a held key belongs to the original window.
            if technique.mouse_open() || technique.follows_foreground() {
                let foreground = crate::scan_host::foreground().ok();
                if technique.holding_key() && environment.foreground != foreground {
                    crate::scanning::Technique::stop_mouse_repeat(technique);
                }
                environment.foreground = foreground;
            }
            if technique.mouse_open() {
                environment.panel = true;
                environment.keyboard_placed = false;
                environment.keyboard_open = false;
                // While the displays cannot be read the panel stays where it is.
                let placed =
                    display_navigation::displays(app)
                        .ok()
                        .and_then(|(cursor, displays)| {
                            let current =
                                display_navigation::current_display(cursor, &displays)?.clone();
                            let area = crate::scan_host::work_area(bounds(&current)).ok()?;
                            Some((cursor, displays.len(), current, area))
                        });
                if let Some((cursor, displays, current, area)) = placed {
                    read = true;
                    let area = steady_area(
                        WORK_AREA_FOLLOWS_AUTO_HIDE,
                        environment,
                        &current,
                        area,
                        space,
                    );
                    technique.set_mouse_area(
                        area,
                        bounds(&current),
                        if cfg!(target_os = "windows") {
                            current.scale_factor
                        } else {
                            1.0
                        },
                        displays,
                    );
                    technique.set_pointer(Some(cursor));
                    environment.display = current;
                    environment.keyboard_area = area;
                } else {
                    technique.set_pointer(None);
                }
                let settings = app.state::<crate::state::AppModel>().snapshot().settings;
                technique.set_mouse_settings(
                    settings.pointer_scale_percent,
                    settings.mouse_repeat_acceleration_duration_ms,
                    settings.move_repeat_interval_ms,
                    settings.scroll_repeat_interval_ms,
                    settings.mouse_repeat_enabled,
                );
                technique.set_mouse_movement(
                    settings.mouse_movement,
                    settings.mouse_block_size,
                    settings.mouse_block_interval_ms,
                );
                technique.set_cursor_color(crate::scanning::ScannerColor::from_cursor_overlay(
                    &settings.cursor_overlay_color,
                ));
            } else if technique.follows_foreground() {
                environment.panel = false;
                environment.following = true;
                environment.keyboard_placed = false;
                environment.keyboard_open = false;
                // The Home menu follows the pointer from display to display, as
                // the mouse panel does, so whatever it opens is on the display
                // the pointer is on. A point scan under way keeps its display.
                // While the displays cannot be read the menu stays where it is.
                let moved = technique
                    .home_open()
                    .then(|| display_navigation::displays(app).ok())
                    .flatten()
                    .and_then(|(cursor, displays)| {
                        let current = display_navigation::current_display(cursor, &displays)?;
                        let area = crate::scan_host::work_area(bounds(current)).ok()?;
                        Some((current.clone(), area))
                    })
                    .map(|(current, area)| {
                        let area = steady_area(
                            WORK_AREA_FOLLOWS_AUTO_HIDE,
                            environment,
                            &current,
                            area,
                            space,
                        );
                        (current, area)
                    });
                read = moved.is_some();
                if let Some((current, area)) = moved.filter(|(display, area)| {
                    environment.display != *display || environment.keyboard_area != *area
                }) {
                    technique.set_keyboard_display(
                        area,
                        bounds(&current),
                        if cfg!(target_os = "windows") {
                            current.scale_factor
                        } else {
                            1.0
                        },
                    );
                    environment.display = current;
                    environment.keyboard_area = area;
                }
                technique.set_pointer(pointer(technique));
            } else if technique.keyboard_open() {
                crate::point_scan_ready(app)?;
                // The keyboard stays as it is whatever is in front. Only what
                // was typed, suggested or held down belongs to one window.
                let foreground = crate::scan_host::foreground().ok();
                match environment.keyboard_focus(foreground, input_released) {
                    Focus::Kept => {}
                    // What is held down was meant for the window that had
                    // focus. Nothing above has changed anything that asking
                    // again would not change the same way.
                    Focus::ReleaseInput => return Ok(Settled::ReleaseInput),
                    Focus::Moved { opening } => {
                        // Nothing has been typed for a keyboard that has just
                        // opened, wherever focus was while a menu or panel
                        // was open, so its first words stay.
                        if !opening {
                            crate::prediction::reset();
                        }
                        technique.typing_moved();
                    }
                }
                environment.panel = true;
                // The keyboard opens on the display under the pointer, then
                // moves to fit its display rather than closing. While the
                // displays cannot be read it stays where it is.
                let fitted = display_navigation::displays(app)
                    .ok()
                    .and_then(|(cursor, displays)| {
                        keyboard_display(
                            &environment.display,
                            environment.keyboard_placed,
                            &displays,
                            cursor,
                        )
                        .cloned()
                    })
                    .and_then(|display| {
                        let area = crate::scan_host::work_area(bounds(&display)).ok()?;
                        let area = steady_area(
                            WORK_AREA_FOLLOWS_AUTO_HIDE,
                            environment,
                            &display,
                            area,
                            space,
                        );
                        Some((display, area))
                    });
                read = fitted.is_some();
                environment.keyboard_placed |= read;
                if let Some((current, area)) = fitted.filter(|(display, area)| {
                    environment.display != *display || environment.keyboard_area != *area
                }) {
                    let rect = bounds(&current);
                    technique.set_keyboard_display(
                        area,
                        rect,
                        if cfg!(target_os = "windows") {
                            current.scale_factor
                        } else {
                            1.0
                        },
                    );
                    environment.display = current;
                    environment.keyboard_area = area;
                }
                technique.set_pointer(pointer(technique));
            } else {
                if environment.panel {
                    // Point scanning begins again over whatever is in front now.
                    environment.panel = false;
                    environment.foreground = crate::scan_host::foreground().ok();
                }
                environment.keyboard_placed = false;
                environment.keyboard_open = false;
                technique.set_pointer(pointer(technique));
            }
            // Keys repeat from menus and panels as well as the keyboard, so
            // their timing follows the settings wherever scanning is.
            let settings = app.state::<crate::state::AppModel>().snapshot().settings;
            technique.set_key_repeat_settings(
                settings.scan_key_repeat_enabled,
                settings.key_repeat_interval_ms,
                settings.key_repeat_initial_delay_ms,
            );
            // Point scanning ignores the work area, but a keyboard or menu it
            // opens fits the one for the Space it is on now.
            if !environment.panel
                && WORK_AREA_FOLLOWS_AUTO_HIDE
                && (environment.space != space.changes || space.settling)
            {
                if let Ok(area) = crate::scan_host::work_area(bounds(&environment.display)) {
                    read = true;
                    environment.keyboard_area = area;
                    technique.set_keyboard_area(area);
                }
            }
            if read && !space.settling {
                environment.space = space.changes;
            }
        }
        Ok(Settled::Ready)
    }
    fn preserve_visuals(app: &AppHandle, technique: &Workflow, request: &Request) -> bool {
        // A click lands wherever the pointer is. An unreadable pointer counts
        // as over a part that takes clicks, so the panel hides as it always has.
        let over_click_area = matches!(request, Request::MouseClick { .. } | Request::PointerClick)
            && display_navigation::pointer(app)
                .map_or(true, |pointer| technique.takes_clicks_at(pointer));
        keeps_visuals(request, over_click_area)
    }
    fn deferred(request: &Request) -> bool {
        matches!(request, Request::Prediction { .. })
    }
    fn poll(app: &AppHandle, technique: &mut Workflow) -> Option<Unlocked<Workflow>> {
        if technique.keyboard_open()
            || (technique.prediction_panel_open() && technique.prediction_enabled())
        {
            crate::prediction::start_keyboard_activity();
        }
        let enabled = technique.prediction_enabled();
        let panel = technique.prediction_panel_open();
        let insertion =
            crate::prediction::poll(app, technique.prediction_keyboard(), enabled, panel);
        technique.sync_panel_predictions();
        // A suggestion ready to type is typed with the scanner unlocked,
        // then the keyboard that chose it is told what became of it.
        let insertion = insertion?;
        let app = app.clone();
        Some(Box::new(move || {
            let inserted = insertion.type_out(&app);
            Box::new(move |technique: Option<&mut Workflow>| {
                if let Some(technique) = technique {
                    inserted.apply(technique.prediction_keyboard());
                    technique.sync_panel_predictions();
                }
            })
        }))
    }
    fn holding_key(technique: &Workflow) -> bool {
        technique.holding_key()
    }
    fn release_scan_keys() -> Result<(), String> {
        crate::scan_executor::release_scan_keys()
    }
    fn cleanup_input() -> Result<(), String> {
        crate::scan_executor::cleanup()
    }
}
fn new_engine(app: &AppHandle, config: Config) -> Result<(Workflow, Environment), String> {
    let (cursor, displays) = display_navigation::displays(app).map_err(|e| e.message)?;
    let display = display_navigation::current_display(cursor, &displays)
        .ok_or("No scanning display is available.")?
        .clone();
    let units = if cfg!(target_os = "windows") {
        display.scale_factor
    } else {
        1.0
    };
    let mut e = Workflow::new(config.point(), bounds(&display), units)?.with_dock(
        crate::panel_position::path(app)
            .map_or_else(Default::default, |path| crate::panel_position::load(&path)),
    );
    PointScan::set_remote_scanning(app, &mut e);
    e.set_panels(crate::custom_panels::list(app));
    e.set_menu_overrides(crate::builtin_panels::by_kind(
        &crate::custom_panels::overrides(app),
    ));
    e.set_panel_extras(crate::panel_extras::by_target(
        &crate::custom_panels::extras(app),
    ));
    let keyboard_area = crate::scan_host::work_area(bounds(&display))?;
    e.set_keyboard_area(keyboard_area);
    Ok((
        e,
        Environment {
            display,
            foreground: crate::scan_host::foreground().ok(),
            panel: false,
            following: false,
            keyboard_area,
            space: space().changes,
            keyboard_placed: false,
            keyboard_open: false,
        },
    ))
}
fn validate_display(app: &AppHandle, display: Option<&Environment>) -> Result<(), String> {
    crate::point_scan_ready(app)?;
    // An open panel fits itself to its display and needs no window.
    if let Some(expected) = display.filter(|environment| !environment.panel) {
        if window_changed(expected, crate::scan_host::foreground().ok()) {
            return Err("Foreground application changed. Select a new point.".into());
        }
        let (_, displays) = display_navigation::displays(app).map_err(|e| e.message)?;
        if !displays.contains(&expected.display) {
            return Err("Display geometry changed. Scanning restarts.".into());
        }
        // On macOS the work area changes as the menu bar and Dock show, and
        // the environment reads it again for each Space instead.
        if !WORK_AREA_FOLLOWS_AUTO_HIDE
            && crate::scan_host::work_area(bounds(&expected.display))? != expected.keyboard_area
        {
            return Err("Display work area changed. Scanning restarts.".into());
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::scanning::Technique;

    #[test]
    fn saving_mode_change_keeps_other_settings_and_reloads() {
        let mut config = Config {
            speed: 4,
            ..Config::default()
        };
        let screen = Rect {
            x: 0.0,
            y: 0.0,
            width: 1280.0,
            height: 720.0,
        };
        let mut workflow = Workflow::new(config.point(), screen, 1.0).unwrap();
        workflow.handle(crate::scanning::Action::OpenMouse);
        assert!(PointScan::sync_mode(&mut config, &workflow));
        assert!(!PointScan::sync_mode(&mut config, &workflow));
        let restored: Config =
            serde_json::from_slice(&serde_json::to_vec(&config).unwrap()).unwrap();
        assert_eq!(restored.control_mode, crate::point_scan::ControlMode::Mouse);
        assert_eq!(restored.speed, 4);
    }

    #[test]
    fn a_kept_panel_leaves_the_saved_mode_as_it_was() {
        use crate::point_scan::ControlMode;
        let mut config = Config::default();
        config.scan_preferences.keep_panel_on_screen = true;
        assert!(PointScan::rests(&config));
        let screen = Rect {
            x: 0.0,
            y: 0.0,
            width: 1280.0,
            height: 720.0,
        };
        let mut workflow = Workflow::new(config.point(), screen, 1.0).unwrap();
        workflow.handle(crate::scanning::Action::OpenMouse);
        assert_eq!(workflow.control_mode(), ControlMode::Mouse);
        assert!(!PointScan::sync_mode(&mut config, &workflow));
        assert_eq!(config.control_mode, ControlMode::Point);

        config.scan_preferences.keep_panel_on_screen = false;
        assert!(!PointScan::rests(&config));
        assert!(PointScan::sync_mode(&mut config, &workflow));
        assert_eq!(config.control_mode, ControlMode::Mouse);
    }

    #[test]
    fn the_auto_select_action_flips_only_that_setting() {
        use crate::scanning::Action;
        let before = Config {
            speed: 3,
            ..Config::default()
        };
        let mut config = before.clone();
        assert!(!PointScan::apply_setting_action(
            &Action::Next,
            &mut config,
            None
        ));
        assert!(!PointScan::apply_setting_action(
            &Action::ToggleMouseBlocks,
            &mut config,
            None
        ));
        assert!(PointScan::apply_setting_action(
            &Action::ToggleAutoSelect,
            &mut config,
            None
        ));
        assert!(config.auto_select_enabled);
        let restored: Config =
            serde_json::from_slice(&serde_json::to_vec(&config).unwrap()).unwrap();
        assert_eq!(
            restored,
            Config {
                auto_select_enabled: true,
                ..before.clone()
            }
        );
        assert!(PointScan::apply_setting_action(
            &Action::ToggleAutoSelect,
            &mut config,
            None
        ));
        assert_eq!(config, before);
    }
    #[test]
    fn only_the_pointer_click_action_runs_outside_the_scan() {
        use crate::scanning::Action;
        assert_eq!(
            PointScan::immediate_selection(&Action::ClickAtPointer),
            Some(Request::PointerClick)
        );
        for action in [
            Action::Select,
            Action::Next,
            Action::Pause,
            Action::OpenMouse,
            Action::ToggleMouseBlocks,
            Action::ToggleAutoSelect,
        ] {
            assert_eq!(PointScan::immediate_selection(&action), None, "{action:?}");
        }
        // Panels stay up for it, as they do for a mouse panel click, except
        // over the menu bar.
        let click = PointScan::immediate_selection(&Action::ClickAtPointer).unwrap();
        assert!(keeps_visuals(&click, false));
        assert!(!keeps_visuals(&click, true));
        assert_eq!(
            PointScan::cursor_action_feedback(&click),
            Some(crate::input::PointerFeedback::Click {
                button: crate::protocol::MouseButton::Left,
                count: 1
            })
        );
    }
    #[test]
    fn hold_hud_follows_the_panel_theme_even_before_scanning_starts() {
        use crate::panel_theme::{Appearance, PanelTheme};
        use crate::scanning::ScannerColor;
        let mut config = Config {
            scanner_color: ScannerColor::Yellow,
            ..Default::default()
        };
        config.scan_preferences.panel_theme = PanelTheme::Light;
        let idle = PointScan::hud_style(&config, None);
        assert_eq!(idle.appearance, Appearance::Light);
        assert_eq!(idle.color, ScannerColor::Yellow);
        config.scan_preferences.panel_theme = PanelTheme::Dark;
        let active = PointScan::hud_style(&config, Some(ScannerColor::Green));
        assert_eq!(active.appearance, Appearance::Dark);
        assert_eq!(active.color, ScannerColor::Green);
    }

    #[test]
    fn settings_saves_keep_the_runtime_mode() {
        let current = Config {
            control_mode: crate::point_scan::ControlMode::Mouse,
            keyboard_layout: crate::point_scan::KeyboardLayout::CommonLetters,
            keyboard_number_line: true,
            ..Config::default()
        };
        let mut next = Config {
            speed: 5,
            ..Config::default()
        };
        PointScan::keep_runtime_config(&mut next, &current);
        assert_eq!(next.control_mode, crate::point_scan::ControlMode::Mouse);
        assert_eq!(
            next.keyboard_layout,
            crate::point_scan::KeyboardLayout::CommonLetters
        );
        assert!(next.keyboard_number_line);
        assert_eq!(next.speed, 5);
    }
    #[test]
    fn scanned_layout_setting_changes_only_the_saved_keyboard_choice() {
        let mut config = Config::default();
        crate::scan_menu::Setting::KeyboardLayout(crate::point_scan::KeyboardLayout::CommonLetters)
            .apply(&mut config);
        assert_eq!(
            config.keyboard_layout,
            crate::point_scan::KeyboardLayout::CommonLetters
        );
        assert_eq!(config.control_mode, crate::point_scan::ControlMode::Point);
        assert!(config.word_prediction);
    }

    #[test]
    fn typing_and_mouse_panel_clicks_keep_visuals_but_point_clicks_hide_them() {
        let keeps = |request: Request| keeps_visuals(&request, false);
        assert!(keeps(Request::Keyboard(crate::scan_keyboard::Stroke {
            key: crate::scan_keyboard::Key::Character('a', 'A'),
            modifiers: [false; 4],
            caps: false,
        })));
        assert!(keeps(Request::Prediction { token: 1, index: 0 }));
        assert!(keeps(Request::PredictionRetry));
        // Keys from menus and panels too, so a repeating key does not
        // make the panels flicker.
        assert!(keeps(Request::Press(
            crate::key_press::KeyPress::parse(&["Tab"]).unwrap()
        )));
        // Volume steps keep them too; other commands still hide them.
        let command = |command| Request::Command {
            command,
            point: (0, 0),
        };
        assert!(keeps(command(crate::scan_menu::Command::VolumeUp)));
        assert!(keeps(command(crate::scan_menu::Command::VolumeDown)));
        assert!(!keeps(command(crate::scan_menu::Command::Mute)));
        assert!(keeps(Request::Setting(
            crate::scan_menu::Setting::KeyboardLayout(
                crate::point_scan::KeyboardLayout::CommonLetters,
            ),
        )));
        assert!(keeps(Request::Setting(
            crate::scan_menu::Setting::KeyboardNumberLine(true)
        )));
        assert!(keeps(Request::MouseScroll { dy: 5 }));
        // Mouse panel clicks keep the panel, unless the pointer is over the
        // menu bar, which takes clicks itself.
        for (right, count) in [(false, 1), (true, 1), (false, 2)] {
            let click = Request::MouseClick { right, count };
            assert!(keeps_visuals(&click, false));
            assert!(!keeps_visuals(&click, true));
        }
        assert!(!keeps(crate::point_workflow::default_click((10, 20))));
        assert!(!keeps(Request::OpenKeyboard));
        assert!(!keeps(Request::DragStart((10, 20))));
    }
    #[test]
    fn only_a_chosen_point_is_held_to_its_window() {
        let environment = |panel, following, foreground| Environment {
            foreground,
            panel,
            following,
            ..Environment::for_test()
        };
        for now in [None, Some(1), Some(2)] {
            for held in [None, Some(1)] {
                assert!(!window_changed(&environment(true, false, held), now));
                assert!(!window_changed(&environment(false, true, held), now));
                assert_eq!(
                    window_changed(&environment(false, false, held), now),
                    held != now
                );
            }
        }
    }
    #[test]
    fn only_the_first_keyboard_tick_counts_as_opening() {
        let mut environment = Environment::for_test();
        assert!(environment.keyboard_opening());
        assert!(!environment.keyboard_opening());
        environment.keyboard_open = false;
        assert!(environment.keyboard_opening());
    }
    #[test]
    fn a_keyboard_that_opens_as_focus_moves_still_counts_as_opening_once_input_is_released() {
        // The keyboard opens over window 7 when window 3 was in front last.
        let mut environment = Environment::for_test();
        environment.foreground = Some(3);
        // Asked first with input still held: nothing is changed, so the
        // keyboard has not yet counted as open and the window is not taken.
        assert_eq!(
            environment.keyboard_focus(Some(7), false),
            Focus::ReleaseInput
        );
        assert_eq!(environment.foreground, Some(3));
        assert!(!environment.keyboard_open);
        // Asked again as often as it takes, the answer is the same.
        assert_eq!(
            environment.keyboard_focus(Some(7), false),
            Focus::ReleaseInput
        );
        // With input released the window is taken, by a keyboard that is
        // still opening: its first words stay.
        assert_eq!(
            environment.keyboard_focus(Some(7), true),
            Focus::Moved { opening: true }
        );
        assert_eq!(environment.foreground, Some(7));
        // The same window on later ticks, whatever is said of input.
        assert_eq!(environment.keyboard_focus(Some(7), false), Focus::Kept);
        assert_eq!(environment.keyboard_focus(Some(7), true), Focus::Kept);
        // Focus moves under the open keyboard: no longer opening.
        assert_eq!(environment.keyboard_focus(None, false), Focus::ReleaseInput);
        assert_eq!(environment.foreground, Some(7));
        assert_eq!(
            environment.keyboard_focus(None, true),
            Focus::Moved { opening: false }
        );
        assert_eq!(environment.foreground, None);
        // A keyboard that opens over the window already typed into counts
        // as open from then on.
        let mut environment = Environment::for_test();
        environment.foreground = Some(3);
        assert_eq!(environment.keyboard_focus(Some(3), false), Focus::Kept);
        assert_eq!(
            environment.keyboard_focus(Some(7), true),
            Focus::Moved { opening: false }
        );
    }
    #[test]
    fn panels_keep_their_area_while_auto_hidden_bars_show_and_hide() {
        let one = display("one", 0, 1920);
        // Opened in a full-screen app, with the menu bar and Dock hidden.
        let environment = Environment {
            display: one.clone(),
            foreground: None,
            panel: true,
            following: false,
            keyboard_area: bounds(&one),
            space: 4,
            keyboard_placed: true,
            keyboard_open: true,
        };
        let menu_bar_showing = Rect {
            y: 24.0,
            height: 1056.0,
            ..bounds(&one)
        };
        let same_space = Space {
            changes: 4,
            settling: false,
        };
        assert_eq!(
            steady_area(true, &environment, &one, menu_bar_showing, same_space),
            bounds(&one)
        );
        // Windows keeps its work area when the taskbar hides, so a change is real.
        assert_eq!(
            steady_area(false, &environment, &one, menu_bar_showing, same_space),
            menu_bar_showing
        );
        // Leaving full screen, or another desktop, is read afresh, including
        // while its bars are still moving into place.
        for space in [
            Space {
                changes: 5,
                settling: false,
            },
            Space {
                changes: 4,
                settling: true,
            },
        ] {
            assert_eq!(
                steady_area(true, &environment, &one, menu_bar_showing, space),
                menu_bar_showing
            );
        }
        // Another display, or this one at a new size, is fitted straight away.
        for moved in [display("two", 1920, 1280), display("one", 0, 2560)] {
            let area = Rect {
                y: 24.0,
                height: 1056.0,
                ..bounds(&moved)
            };
            for follows in [true, false] {
                assert_eq!(
                    steady_area(follows, &environment, &moved, area, same_space),
                    area
                );
            }
        }
        assert_eq!(WORK_AREA_FOLLOWS_AUTO_HIDE, cfg!(target_os = "macos"));
    }
    #[test]
    fn a_space_change_is_counted_and_settles() {
        let before = space();
        space_changed();
        let changed = space();
        assert!(changed.changes > before.changes);
        assert!(changed.settling);
        let Some(settled) = Instant::now().checked_sub(SPACE_SETTLING) else {
            return;
        };
        *SPACE_CHANGED_AT.lock().unwrap() = Some(settled);
        assert!(!space().settling);
    }
    #[test]
    fn the_keyboard_opens_on_the_display_under_the_pointer() {
        let one = display("one", 0, 1920);
        let two = display("two", 1920, 1280);
        let both = [one.clone(), two.clone()];
        // The session began on one, but the pointer has moved to two.
        assert_eq!(
            keyboard_display(&one, false, &both, (2000.0, 10.0)),
            Some(&two)
        );
        assert_eq!(
            keyboard_display(&one, false, &both, (10.0, 10.0)),
            Some(&one)
        );
        // A pointer off every display still opens the keyboard on the nearest one.
        assert_eq!(
            keyboard_display(&one, false, &both, (3300.0, 10.0)),
            Some(&two)
        );
        assert_eq!(keyboard_display(&one, false, &[], (10.0, 10.0)), None);
    }
    #[test]
    fn the_keyboard_stays_on_its_display_while_that_exists() {
        let one = display("one", 0, 1920);
        let two = display("two", 1920, 1280);
        let over_two = (2000.0, 10.0);
        let both = [one.clone(), two.clone()];
        assert_eq!(keyboard_display(&one, true, &both, over_two), Some(&one));
        // A display that changed size is still the keyboard's.
        let resized = [display("one", 0, 1280), two.clone()];
        assert_eq!(
            keyboard_display(&one, true, &resized, over_two),
            Some(&resized[0])
        );
        // One that was removed gives way to the display under the pointer.
        let left = [two.clone()];
        assert_eq!(
            keyboard_display(&one, true, &left, (10.0, 10.0)),
            Some(&two)
        );
        assert_eq!(keyboard_display(&one, true, &[], over_two), None);
    }
}
