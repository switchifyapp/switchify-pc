//! Point selection policy, menu navigation and execution requests. No OS input.
use crate::{
    custom_panels::CustomPanel,
    panel_actions::{BuiltInPanel, MouseButton, PanelAction, ScrollDirection},
    panel_extras::Target as ExtraTarget,
    point_scan::{Engine, PointSettings},
    scan_menu::{Item, Kind, Menu, PageRef},
    scanning::{Action, Frame, FrameLabel, Rect, Technique, UpdateContext},
};
use serde::Serialize;
pub type Point = (i32, i32);

/// A page the editor asks to try: one of the user's panels, a built-in
/// menu, or a native panel.
#[derive(Debug, Clone, PartialEq, Eq, serde::Deserialize)]
#[serde(tag = "kind", rename_all = "camelCase")]
pub enum TrialTarget {
    Panel { id: String },
    Menu { menu: Kind },
    Native { panel: ExtraTarget },
}
#[derive(Debug, Clone, PartialEq)]
pub enum Request {
    Prediction {
        token: u64,
        index: usize,
    },
    PredictionRetry,
    OpenKeyboard,
    /// Shows the Switchify window. Scanning has ended.
    OpenSwitchify,
    Disconnect,
    /// Scanning has ended from a panel that may hold input, such as a drag.
    Close,
    OpenMouse,
    OpenPoint,
    Keyboard(crate::scan_keyboard::Stroke),
    KeyboardPunctuation(crate::scan_keyboard::Punctuation),
    MouseMove {
        dx: i32,
        dy: i32,
    },
    MouseMoveAbsolute {
        x: i32,
        y: i32,
    },
    MouseClick {
        right: bool,
        count: u8,
    },
    /// A left click from the Left click at the pointer switch. A held drag
    /// refuses it instead of being dropped.
    PointerClick,
    MouseScroll {
        dy: i32,
    },
    MouseDrag,
    MouseSpeed(i8),
    /// The Blocks tile flips the saved mouse movement.
    MouseMovementToggle,
    MouseMonitor(i8, i8),
    MouseCycleDisplay(bool),
    Click {
        point: Point,
        right: bool,
        count: u8,
    },
    Scroll {
        point: Point,
        dx: i32,
        dy: i32,
    },
    Command {
        command: crate::scan_menu::Command,
        point: Point,
    },
    Setting(crate::scan_menu::Setting),
    Display(bool),
    /// Keys pressed from a panel tile or a built-in menu.
    Press(crate::key_press::KeyPress),
    Hold(crate::key_press::Key),
    /// Text chosen on one of the user's panels. Never logged.
    Text(String),
    Sequence(Vec<Request>),
    DragStart(Point),
    DragMove(Point),
    DragEnd(Point),
}
/// Where a chosen tile sits. `Workflow::panel_action` lists what this changes.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum TileOrigin {
    /// A built-in menu built from its document.
    BuiltInMenu,
    /// One of the user's panels.
    Panel,
    /// A tile the user added to the mouse panel or the keyboard.
    Added(ExtraTarget),
}
pub fn default_click(point: Point) -> Request {
    Request::Click {
        point,
        right: false,
        count: 1,
    }
}
/// Whether a key chosen on the scanned keyboard can repeat, by the rule
/// [`crate::key_press::KeyPress::repeat_key`] gives every key press.
fn repeatable(stroke: crate::scan_keyboard::Stroke) -> bool {
    stroke
        .key_press()
        .is_some_and(|press| press.repeat_key().is_some())
}
fn selection_policy(
    point: Point,
    options: crate::scan_preferences::Resolved,
    has_panels: bool,
) -> (Point, Menu) {
    (
        point,
        Menu::configured_for(Kind::Actions, options, has_panels),
    )
}
#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(untagged)]
pub enum Phase {
    Point(crate::point_scan::Phase),
    Workflow(WorkflowPhase),
}
impl Default for Phase {
    fn default() -> Self {
        Self::Point(crate::point_scan::Phase::Idle)
    }
}
#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum WorkflowPhase {
    PanelHidden,
    PanelShrunk,
    Keyboard,
    KeyboardSuspended,
    KeyboardOpening,
    KeyboardRepeating,
    Mouse,
    MouseSuspended,
    MouseMoving,
    MouseScrolling,
    MouseRadar,
    Menu,
    MenuSuspended,
    AutoSelecting,
    DragDestination,
    DragConfirmation,
    Executing,
}
/// Shown when a touched tile would have acted where the pointer is.
const TOUCH_AT_POINTER: &str = "This tile acts at the pointer, so it cannot be chosen by touch.";
/// Why a tile that acts at the pointer did nothing, on a menu or the keyboard.
const POINTER_UNAVAILABLE: &str = "Pointer unavailable. Try again.";
/// The same, in the mouse panel's own notice.
const POINTER_UNAVAILABLE_NOTICE: &str = "Pointer unavailable · Try again";
/// Why a tile, a list entry or a switch for a deleted panel opened nothing.
const PANEL_GONE: &str = "That panel no longer exists.";
/// Why a switch or the editor's Try it could not open a menu from Home.
const MENU_NOT_OPENED_ALONE: &str = "That menu cannot be tried on its own.";
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Stage {
    Keyboard,
    KeyboardOpening,
    Mouse,
    MouseMoving,
    MouseScrolling,
    MouseRadar,
    Idle,
    Countdown,
    Point,
    Menu,
    Destination,
    Executing,
}
/// Which of the saved documents changed, so only the page built from it is rebuilt.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Saved {
    Panels,
    Menus,
    Extras,
}
/// A repeat or hold starts after successful input and ends on a switch or page change.
struct KeyRepeat {
    request: Request,
    stage: Stage,
    mark: RepeatMark,
    timer: crate::mouse_repeat::ScanKeyRepeat,
    running: bool,
}
/// The key drawn as repeating.
#[derive(Clone, Copy)]
enum RepeatMark {
    Keyboard(crate::scan_keyboard::Key),
    /// A menu or panel tile by its row and place in the row.
    Menu(usize, usize),
    None,
}
impl KeyRepeat {
    fn new(request: Request, stage: Stage, mark: RepeatMark) -> Self {
        Self {
            request,
            stage,
            mark,
            timer: crate::mouse_repeat::ScanKeyRepeat::new(),
            running: false,
        }
    }
}
/// A panel that a keyboard or page opened from it returns to.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum ReturnTo {
    Home,
    MousePanel,
    /// The menu or panel of the user's that Panel scanning started on, above Home.
    /// While it or a page opened from it shows, actions and failures return
    /// to it.
    StartPage,
}
/// How an open panel is out of the way. Its stage and navigation stack are
/// kept, and nothing scans until it is back.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum OutOfTheWay {
    /// The user hid it, so nothing is drawn.
    Hidden,
    /// It went unused, so only its icon is drawn.
    Shrunk,
}
pub struct Workflow {
    panel_away: Option<OutOfTheWay>,
    keyboard: crate::scan_keyboard::Keyboard,
    /// A layout or number line chosen on the keyboard is being saved.
    keyboard_layout_pending: bool,
    keyboard_area: Rect,
    mouse: crate::scan_mouse::MousePanel,
    mouse_area: Rect,
    /// Shared by the keyboard and mouse panels and the menus, and kept when any is rebuilt.
    dock: crate::scan_panel::Dock,
    /// The dock last loaded or saved, so only a newly chosen dock is saved.
    saved_dock: crate::scan_panel::Dock,
    /// Latest pointer position, used to move an open panel out of the pointer's way.
    pointer: Option<(f64, f64)>,
    /// Where the open panel is drawn while it avoids the pointer.
    moved: Option<crate::scan_panel::Dock>,
    /// The panel the open keyboard or page was opened from, which Close
    /// keyboard, Back with nothing left and a page's actions return to.
    /// `None` goes to the mode used last.
    returns_to: Option<ReturnTo>,
    /// The request just chosen in Home left it, and returns there if it fails.
    leaving_home: bool,
    /// The last scan ended by performing an action, so Select continues in
    /// the same mode instead of opening Home.
    resume: bool,
    move_repeat: Option<crate::mouse_repeat::ScanMoveRepeat>,
    /// A direction hopping a block at a time until a switch stops it.
    block_hop: Option<crate::mouse_repeat::ScanBlockHop>,
    mouse_block_size: crate::mouse_repeat::BlockSize,
    /// Milliseconds between repeating block hops, or 0 for the scan speed.
    mouse_block_interval_ms: u32,
    scroll_repeat: Option<crate::mouse_repeat::ScanScrollRepeat>,
    /// Chooses a pointer target for the mouse panel, which it hides meanwhile.
    radar: Option<crate::scan_radar::Radar>,
    /// The radar is drawn in the cursor overlay's colour once it is known.
    cursor_color: Option<crate::scanning::ScannerColor>,
    mouse_repeat_enabled: bool,
    mouse_move_interval_ms: u32,
    mouse_scroll_interval_ms: u32,
    mouse_acceleration_ms: u32,
    key_repeat: Option<KeyRepeat>,
    scan_key_repeat_enabled: bool,
    key_repeat_interval_ms: u32,
    key_repeat_initial_delay_ms: u32,
    point: Engine,
    stage: Stage,
    menu: Menu,
    disconnect_label: Option<String>,
    /// The menus Back leads through, outermost first. Only their identity is
    /// kept: Back rebuilds the parent so it scans from the top like any other
    /// freshly opened menu.
    parent_menu: Vec<PageRef>,
    /// The user's own panels, as last loaded. Home lists them when there are any.
    panels: Vec<CustomPanel>,
    /// Built-in menus the user rearranged, by menu.
    menu_overrides: std::collections::BTreeMap<Kind, CustomPanel>,
    /// Extra tiles around the mouse panel's and the keyboard's keys.
    panel_extras: std::collections::BTreeMap<ExtraTarget, crate::panel_extras::PanelExtras>,
    source: Point,
    destination: Point,
    elapsed: u64,
    pending: Option<Request>,
    error: Option<String>,
    /// A point scan in which no switch has moved or chosen anything yet.
    following: bool,
    /// The start panel is on screen between scans and no switch has acted
    /// on it yet.
    resting: bool,
    /// The Select being handled is a touch on the highlighted tile.
    touched: bool,
    /// How long the panel still absorbs clicks after a touch brought it back.
    touch_waits_ms: u64,
}
/// The second press of a double click on a shrunk panel's icon comes within
/// this time. It must not choose what is now under it, nor reach the window
/// behind a panel that passes clicks through.
const TOUCH_WAITS_MS: u64 = 500;
impl Workflow {
    pub fn new(config: PointSettings, screen: Rect, scale: f64) -> Result<Self, String> {
        let menu_options = config.menu_scan;
        let keyboard_options = config.keyboard_scan;
        let mouse_options = config.mouse_scan;
        Ok(Self {
            panel_away: None,
            keyboard: crate::scan_keyboard::Keyboard::configured(
                cfg!(target_os = "macos"),
                keyboard_options,
            )
            .with_layout(config.keyboard_layout)
            .with_number_line(config.keyboard_number_line),
            keyboard_layout_pending: false,
            keyboard_area: screen,
            mouse: crate::scan_mouse::MousePanel::new(mouse_options, 1, 100)
                .with_radar_start(config.radar_start),
            mouse_area: screen,
            dock: Default::default(),
            saved_dock: Default::default(),
            pointer: None,
            moved: None,
            returns_to: None,
            leaving_home: false,
            resume: false,
            move_repeat: None,
            block_hop: None,
            mouse_block_size: Default::default(),
            mouse_block_interval_ms: 0,
            scroll_repeat: None,
            radar: None,
            cursor_color: None,
            mouse_repeat_enabled: true,
            mouse_move_interval_ms: 250,
            mouse_scroll_interval_ms: 250,
            mouse_acceleration_ms: 1000,
            key_repeat: None,
            scan_key_repeat_enabled: false,
            key_repeat_interval_ms: 250,
            key_repeat_initial_delay_ms: 500,
            point: Engine::new(config, screen, scale)?,
            stage: Stage::Idle,
            menu: Menu::configured_for(Kind::Actions, menu_options, false),
            parent_menu: vec![],
            panels: vec![],
            menu_overrides: Default::default(),
            disconnect_label: None,
            panel_extras: Default::default(),
            source: (0, 0),
            destination: (0, 0),
            elapsed: 0,
            pending: None,
            error: None,
            following: false,
            resting: false,
            touched: false,
            touch_waits_ms: 0,
        })
    }
    /// Replaces the user's panels. An open page keeps its tiles until it is
    /// reopened.
    pub fn set_panels(&mut self, panels: Vec<CustomPanel>) {
        if self.panels == panels {
            return;
        }
        self.panels = panels;
        self.refresh_page(Saved::Panels);
        self.refresh_close_to();
    }
    /// Replaces the rearranged menus. An open menu follows the change.
    pub fn set_menu_overrides(&mut self, overrides: std::collections::BTreeMap<Kind, CustomPanel>) {
        if self.menu_overrides == overrides {
            return;
        }
        self.menu_overrides = overrides;
        self.refresh_page(Saved::Menus);
        self.refresh_close_to();
    }
    /// An open keyboard's Close key names where it goes now, which an edit
    /// to the start page can change.
    fn refresh_close_to(&mut self) {
        if self.stage == Stage::Keyboard {
            let close_to = self.keyboard_close_to();
            self.keyboard.set_close_to(close_to);
        }
    }
    /// Replaces the extra tiles on the mouse panel and the keyboard. An open
    /// panel follows the change.
    pub fn set_panel_extras(
        &mut self,
        extras: std::collections::BTreeMap<ExtraTarget, crate::panel_extras::PanelExtras>,
    ) {
        if self.panel_extras == extras {
            return;
        }
        self.panel_extras = extras;
        self.refresh_page(Saved::Extras);
    }
    /// Rebuilds the open page from the documents it was built from, so an
    /// edit saved in the Panels page shows straight away. Scanning starts
    /// again from the top of the page, keeping a pause or a wait for a
    /// switch; a panel that is gone gives way to the page under it. A page
    /// in the middle of a move or a scroll is left alone until it is next
    /// opened. Saving something else leaves the open page alone, so the
    /// scan keeps its place.
    fn refresh_page(&mut self, saved: Saved) {
        if self.resting && self.stage == Stage::Menu && saved != Saved::Extras {
            // The panel kept on screen is the start panel as it now stands.
            // An edit can take away its way back to Home, which puts Home
            // in its place, or give it back.
            let away = self.panel_away;
            self.rest_on_start_panel();
            self.panel_away = away;
            return;
        }
        match self.stage {
            Stage::Menu if saved != Saved::Extras => {
                let (suspended, waiting) = (self.menu.suspended(), self.menu.waiting());
                let repeating = self.key_repeating();
                match self.menu.page_ref() {
                    PageRef::Custom(_) if saved == Saved::Menus => return,
                    PageRef::Custom(id) => {
                        if !self.open_custom(&id) {
                            // Whatever the panel was saying goes with it.
                            self.error = None;
                            self.restore_actions();
                        }
                    }
                    // The list is built from the panels alone.
                    PageRef::Kind(Kind::Panels) if saved == Saved::Menus => return,
                    // The menus and the action pages list the panels, so they follow both.
                    PageRef::Kind(kind)
                        if kind == Kind::Panels
                            || (kind == Kind::Actions && saved == Saved::Panels)
                            || crate::builtin_panels::editable(kind) =>
                    {
                        self.menu = self.build(kind);
                    }
                    PageRef::Kind(_) => return,
                }
                self.keep_a_way_home();
                // The page was rebuilt or replaced, so the tile a key was
                // repeating from may have moved or gone. The repeat ends.
                self.key_repeat = None;
                if repeating {
                    self.pending = None;
                }
                // An edit is not a selection, so it starts no wait of its own.
                self.menu.restart_interval();
                if suspended {
                    self.menu.suspend();
                }
                if waiting {
                    self.menu.wait();
                }
            }
            Stage::Keyboard if saved == Saved::Extras => {
                self.end_key_repeat();
                let extras = self.extras_for(ExtraTarget::Keyboard);
                self.keyboard.set_extras(extras);
            }
            Stage::Mouse if saved == Saved::Extras => {
                self.end_key_repeat();
                let extras = self.extras_for(ExtraTarget::Mouse);
                self.mouse.set_extras(extras);
            }
            _ => {}
        }
    }
    /// Starts on the page the editor asked to try, as if it had just been
    /// chosen from Home, so Back and Close go where they always do.
    pub fn open_for_trial(&mut self, target: &TrialTarget) -> Result<Option<Request>, String> {
        self.reset();
        self.open_home();
        let page = match target {
            TrialTarget::Menu {
                menu: Kind::Home | Kind::More,
            } => return Ok(None),
            TrialTarget::Menu { menu } if !crate::builtin_panels::editable(*menu) => {
                return Err(MENU_NOT_OPENED_ALONE.into());
            }
            TrialTarget::Menu { menu } => PageRef::Kind(*menu),
            TrialTarget::Panel { id } => PageRef::Custom(id.clone()),
            TrialTarget::Native {
                panel: ExtraTarget::Mouse,
            } => return Ok(self.open_mouse(true)),
            TrialTarget::Native {
                panel: ExtraTarget::Keyboard,
            } => return Ok(self.selected(Item::Keyboard)),
        };
        let next = self.page_menu(&page).ok_or(PANEL_GONE)?;
        self.push_menu(next);
        Ok(None)
    }
    /// Opens the page a switch names, as if chosen from Home. A switch that
    /// opens the start page in Panel scanning reaches the same start page Select
    /// does; the editor's Try it, which also opens pages from Home, does not.
    fn open_for_switch(&mut self, target: &TrialTarget) -> Result<Option<Request>, String> {
        let request = self.open_for_trial(target)?;
        let page = match target {
            TrialTarget::Menu { menu } => PageRef::Kind(*menu),
            TrialTarget::Panel { id } => PageRef::Custom(id.clone()),
            TrialTarget::Native { .. } => return Ok(request),
        };
        if self.point.config.control_mode == crate::point_scan::ControlMode::Mouse
            && self.parent_menu.len() == 1
            && self.start_page() == Some(page)
            && self.start_page_ready()
        {
            self.returns_to = Some(ReturnTo::StartPage);
        }
        Ok(request)
    }
    /// A menu or one of the user's panels, built to open. `None` for a
    /// panel that no longer exists.
    fn page_menu(&self, page: &PageRef) -> Option<Menu> {
        match page {
            PageRef::Kind(kind) => Some(self.build(*kind)),
            PageRef::Custom(id) => {
                let panel = self.panels.iter().find(|panel| panel.id == *id)?;
                Some(Menu::custom(panel, self.point.config.menu_scan))
            }
        }
    }
    fn extras_for(&self, target: ExtraTarget) -> crate::panel_extras::PanelExtras {
        self.panel_extras.get(&target).cloned().unwrap_or_default()
    }
    fn new_keyboard(&self) -> crate::scan_keyboard::Keyboard {
        let mut keyboard = crate::scan_keyboard::Keyboard::configured(
            cfg!(target_os = "macos"),
            self.point.config.keyboard_scan,
        )
        .with_layout(self.point.config.keyboard_layout)
        .with_number_line(self.point.config.keyboard_number_line)
        .with_extras(self.extras_for(ExtraTarget::Keyboard));
        keyboard.dock = self.dock;
        keyboard
    }
    fn new_mouse(&self) -> crate::scan_mouse::MousePanel {
        let mut mouse = crate::scan_mouse::MousePanel::new(
            self.point.config.mouse_scan,
            1,
            self.mouse.speed_percent,
        )
        .with_radar_start(self.point.config.radar_start)
        .with_extras(self.extras_for(ExtraTarget::Mouse));
        mouse.dock = self.dock;
        mouse.blocks = self.mouse.blocks;
        mouse
    }
    /// Starts with the panels at a previously saved dock.
    pub fn with_dock(mut self, dock: crate::scan_panel::Dock) -> Self {
        self.set_dock(dock);
        self.saved_dock = dock;
        self
    }
    /// The dock chosen since it was last loaded or saved, until it is saved.
    /// A panel moved out of the pointer's way keeps its chosen dock.
    pub fn unsaved_dock(&self) -> Option<crate::scan_panel::Dock> {
        (self.dock != self.saved_dock).then_some(self.dock)
    }
    pub fn dock_saved(&mut self, dock: crate::scan_panel::Dock) {
        self.saved_dock = dock;
    }
    fn set_dock(&mut self, dock: crate::scan_panel::Dock) {
        self.dock = dock;
        self.keyboard.dock = dock;
        self.mouse.dock = dock;
    }
    fn remaining(&self, period: u64) -> Option<crate::scanning::ScanProgress> {
        if self.key_repeating() {
            return None;
        }
        match self.stage {
            Stage::Keyboard => self.keyboard.remaining(period),
            Stage::Mouse => self.mouse.remaining(period),
            Stage::Menu => self.menu.remaining(),
            Stage::Point | Stage::Destination => self.point.block_remaining(),
            Stage::MouseRadar => self.radar.as_ref()?.area_remaining(),
            _ => None,
        }
    }

    fn active_preferences(&self) -> crate::scan_preferences::Resolved {
        match self.stage {
            Stage::Keyboard | Stage::KeyboardOpening => self.point.config.keyboard_scan,
            Stage::Mouse | Stage::MouseMoving | Stage::MouseScrolling | Stage::MouseRadar => {
                self.point.config.mouse_scan
            }
            Stage::Menu => self.point.config.menu_scan,
            _ => self.point.config.scan,
        }
    }
    pub fn apply_config(&mut self, config: PointSettings, restart: bool) {
        if self.stage == Stage::Countdown {
            self.pending = None;
            self.elapsed = 0;
            self.open(Kind::Actions);
        }
        let colors_changed =
            self.point.config.menu_scan.panel_colors != config.menu_scan.panel_colors;
        // With a panel kept on screen the settings name the mode every scan
        // starts in, not the one this scan is in, which only it knows.
        let control_mode = if config.keeps_panel {
            self.point.config.control_mode
        } else {
            config.control_mode
        };
        self.point.config = PointSettings {
            control_mode,
            ..config
        };
        self.keyboard
            .set_panel_size(self.point.config.keyboard_scan.panel_size);
        self.mouse
            .set_panel_size(self.point.config.mouse_scan.panel_size);
        self.menu
            .set_panel_size(self.point.config.menu_scan.panel_size);
        self.keyboard
            .set_panel_theme(self.point.config.keyboard_scan.panel_theme);
        self.mouse
            .set_panel_theme(self.point.config.mouse_scan.panel_theme);
        self.menu
            .set_panel_theme(self.point.config.menu_scan.panel_theme);
        self.keyboard
            .set_panel_colors(self.point.config.keyboard_scan.panel_colors);
        self.mouse
            .set_panel_colors(self.point.config.mouse_scan.panel_colors);
        self.menu
            .set_panel_colors(self.point.config.menu_scan.panel_colors);
        // Home as shipped takes its tile colours from the setting, so an open
        // built-in menu is rebuilt to follow it. It scans again from the top,
        // as after a save; a pause or wait carries over.
        if colors_changed {
            self.refresh_page(Saved::Menus);
        }

        self.keyboard.set_layout(self.point.config.keyboard_layout);
        self.keyboard
            .set_number_line(self.point.config.keyboard_number_line);
        // A new start panel can change where an open keyboard's Close goes.
        self.refresh_close_to();
        self.menu
            .set_period(self.point.config.menu_scan.interval_ms);
        if restart && self.restarts_point_scan() {
            self.keyboard = self.new_keyboard();
            self.keyboard_layout_pending = false;
            self.mouse = self.new_mouse();
            self.returns_to = None;
            self.move_repeat = None;
            self.block_hop = None;
            self.scroll_repeat = None;
            self.radar = None;
            self.key_repeat = None;
            self.parent_menu.clear();
            // The scan is in Point scanning from here, as one started with
            // the Point scanning tile is: a keyboard closes back to it, and
            // it is the mode used last.
            self.point.config.control_mode = crate::point_scan::ControlMode::Point;
            self.begin_point();
        }
    }
    pub fn prediction_panel_open(&self) -> bool {
        self.menu_open() && self.menu.has_predictions()
    }
    pub fn sync_panel_predictions(&mut self) {
        if self.prediction_panel_open() {
            if self.keyboard.error {
                self.panel_prediction_failed("Could not insert that suggestion.".into());
            } else {
                self.menu.update_predictions(&self.keyboard);
            }
        }
    }
    fn panel_prediction_failed(&mut self, message: String) {
        self.keyboard
            .prepare_panel_predictions(self.prediction_enabled());
        self.menu.update_predictions(&self.keyboard);
        self.show_error(message);
    }
    /// Says beside the open menu why a tile did nothing or an action failed.
    /// The menu waits there for Select, which only dismisses the message.
    /// Call it once the menu the message belongs to is open: one opened
    /// afterwards would scan behind it.
    fn show_error(&mut self, message: impl Into<String>) {
        self.menu.suspend();
        self.error = Some(message.into());
    }
    pub fn prediction_keyboard(&mut self) -> Option<&mut crate::scan_keyboard::Keyboard> {
        if self.stage == Stage::Keyboard {
            self.keyboard
                .fit_predictions(self.keyboard_area.width / self.point.units_per_logical_pixel);
            self.keyboard.configure_predictions(
                self.point.config.word_prediction,
                self.point.config.prediction_position,
            );
            Some(&mut self.keyboard)
        } else if self.prediction_panel_open() {
            self.keyboard.configure_predictions(
                self.prediction_enabled(),
                crate::point_scan::PredictionPosition::Tile,
            );
            Some(&mut self.keyboard)
        } else {
            None
        }
    }
    /// Home or an action menu is showing.
    pub fn menu_open(&self) -> bool {
        self.stage == Stage::Menu
    }
    /// A page whose tiles can act where the pointer is: one of the user's
    /// panels, More clicks, a menu the user can add tiles to, or the keyboard
    /// with tiles of the user's own. Their pointer actions land at the
    /// pointer, or at the chosen point when opened from the point's page.
    fn pointer_page_open(&self) -> bool {
        match self.stage {
            Stage::Menu => {
                self.menu.custom_id.is_some()
                    || self.menu.kind == Kind::Mouse
                    || crate::builtin_panels::editable(self.menu.kind)
            }
            Stage::Keyboard => self
                .panel_extras
                .get(&ExtraTarget::Keyboard)
                .is_some_and(|extras| !extras.is_empty()),
            _ => false,
        }
    }
    /// Whether the runtime keeps the pointer position current for the panel
    /// showing: its tiles can act where the pointer is, or it moves out of
    /// the pointer's way. The mouse panel always has it.
    pub fn wants_pointer(&self) -> bool {
        self.pointer_page_open()
            || ((self.menu_open() || self.keyboard_open()) && self.panel_avoids_pointer())
    }
    pub fn keyboard_open(&self) -> bool {
        matches!(self.stage, Stage::Keyboard | Stage::KeyboardOpening)
    }
    pub fn mouse_open(&self) -> bool {
        matches!(
            self.stage,
            Stage::Mouse | Stage::MouseMoving | Stage::MouseScrolling | Stage::MouseRadar
        ) || self.mouse_page_open()
    }
    /// A page opened from the mouse panel, such as More clicks, is showing.
    fn mouse_page_open(&self) -> bool {
        self.stage == Stage::Menu && self.returns_to == Some(ReturnTo::MousePanel)
    }
    pub fn control_mode(&self) -> crate::point_scan::ControlMode {
        self.point.config.control_mode
    }
    /// Carries over whether the scan that came before ended with an action,
    /// and the dock it chose.
    pub fn resume_from(&mut self, previous: &Self) {
        self.resume = previous.resume;
        // The chosen dock stays even when it could not be saved.
        self.set_dock(previous.dock);
        self.saved_dock = previous.saved_dock;
    }
    /// Whether choosing Line only or Grid then line starts a point scan at
    /// once. From Home, or a page opened from it, the choice is saved for
    /// the next point scan and Home stays open.
    pub fn restarts_point_scan(&self) -> bool {
        !self.home_open()
    }
    /// Home, or a menu opened from it, is showing. Nothing in it acts at a point.
    pub fn home_open(&self) -> bool {
        self.stage == Stage::Menu
            && (self.menu.kind == Kind::Home
                || self
                    .parent_menu
                    .first()
                    .is_some_and(|page| *page == PageRef::Kind(Kind::Home)))
    }
    fn open_home(&mut self) {
        self.returns_to = None;
        self.parent_menu.clear();
        self.pending = None;
        self.error = None;
        self.elapsed = 0;
        // Home acts on whatever window is in front, never on a chosen point.
        self.source = (0, 0);
        self.destination = (0, 0);
        self.open(Kind::Home);
    }
    pub fn set_mouse_area(&mut self, area: Rect, screen: Rect, scale: f64, displays: usize) {
        if self.point.screen != screen
            && matches!(
                self.stage,
                Stage::MouseMoving | Stage::MouseScrolling | Stage::MouseRadar
            )
        {
            self.stage = Stage::Mouse;
            self.move_repeat = None;
            self.block_hop = None;
            self.scroll_repeat = None;
            self.radar = None;
            self.pending = None;
            self.mouse.opened();
        }
        self.mouse_area = area;
        self.point.screen = screen;
        self.point.units_per_logical_pixel = scale;
        self.mouse.set_displays(displays);
    }
    pub fn set_mouse_settings(
        &mut self,
        speed: u16,
        acceleration_ms: u32,
        move_interval_ms: u32,
        scroll_interval_ms: u32,
        repeat_enabled: bool,
    ) {
        let changed = self.mouse.speed_percent != speed
            || self.mouse_acceleration_ms != acceleration_ms
            || self.mouse_move_interval_ms != move_interval_ms
            || self.mouse_scroll_interval_ms != scroll_interval_ms
            || self.mouse_repeat_enabled != repeat_enabled;
        self.mouse.speed_percent = speed;
        self.mouse_acceleration_ms = acceleration_ms;
        self.mouse_move_interval_ms = move_interval_ms;
        self.mouse_scroll_interval_ms = scroll_interval_ms;
        self.mouse_repeat_enabled = repeat_enabled;
        if changed && matches!(self.stage, Stage::MouseMoving | Stage::MouseScrolling) {
            self.stage = Stage::Mouse;
            self.move_repeat = None;
            self.block_hop = None;
            self.scroll_repeat = None;
            self.pending = None;
            self.mouse.opened();
        }
    }
    /// A switch click was refused, for example during a drag. The mouse panel
    /// writes out the failure as it does for its own actions; the drag and
    /// everything else stay as they were.
    pub fn switch_click_refused(&mut self) {
        if self.stage == Stage::Mouse {
            self.mouse.failed();
        }
    }
    /// Takes a new Auto select setting without moving the scan. A countdown
    /// already under way gives way to the action menu when it is turned off.
    pub fn set_auto_select(&mut self, enabled: bool) {
        self.point.config.auto_select_enabled = enabled;
        if !enabled && self.stage == Stage::Countdown {
            self.elapsed = 0;
            self.open(Kind::Actions);
        }
    }
    /// Whether the arrows glide or jump a block, how big a block is and how
    /// often repeating blocks hop (0 for the scan speed). A change ends a
    /// move in flight, as other mouse settings do; a scroll carries on.
    pub fn set_mouse_movement(
        &mut self,
        movement: crate::mouse_repeat::MouseMovement,
        block_size: crate::mouse_repeat::BlockSize,
        block_interval_ms: u32,
    ) {
        let blocks = movement == crate::mouse_repeat::MouseMovement::Blocks;
        let changed = self.mouse.blocks != blocks
            || self.mouse_block_size != block_size
            || self.mouse_block_interval_ms != block_interval_ms;
        self.mouse.blocks = blocks;
        self.mouse_block_size = block_size;
        self.mouse_block_interval_ms = block_interval_ms;
        if changed {
            self.block_hop = None;
        }
        if changed && self.stage == Stage::MouseMoving {
            self.stage = Stage::Mouse;
            self.move_repeat = None;
            self.block_hop = None;
            self.pending = None;
            self.mouse.opened();
        }
    }
    /// One block in a direction on the display under the pointer.
    fn block_delta(&self, dx: i8, dy: i8) -> (i32, i32) {
        let step = crate::mouse_repeat::block_distance(
            self.point.screen.width,
            self.point.screen.height,
            self.mouse_block_size,
        );
        (i32::from(dx) * step, i32::from(dy) * step)
    }
    pub fn set_cursor_color(&mut self, color: crate::scanning::ScannerColor) {
        self.cursor_color = Some(color);
    }
    pub fn set_key_repeat_settings(
        &mut self,
        enabled: bool,
        interval_ms: u32,
        initial_delay_ms: u32,
    ) {
        let changed = self.scan_key_repeat_enabled != enabled
            || self.key_repeat_interval_ms != interval_ms
            || self.key_repeat_initial_delay_ms != initial_delay_ms;
        self.scan_key_repeat_enabled = enabled;
        self.key_repeat_interval_ms = interval_ms;
        self.key_repeat_initial_delay_ms = initial_delay_ms;
        if changed {
            self.end_key_repeat();
        }
    }
    pub(crate) fn holding_key(&self) -> bool {
        self.key_repeating()
            && self
                .key_repeat
                .as_ref()
                .is_some_and(|repeat| matches!(repeat.request, Request::Hold(_)))
    }
    fn key_repeating(&self) -> bool {
        self.key_repeat
            .as_ref()
            .is_some_and(|repeat| repeat.running && repeat.stage == self.stage)
    }
    /// The key drawn as repeating, while one is.
    fn repeat_mark(&self) -> RepeatMark {
        match &self.key_repeat {
            Some(repeat) if self.key_repeating() => repeat.mark,
            _ => RepeatMark::None,
        }
    }
    /// The controller releases a held key once the workflow stops holding it.
    fn end_key_repeat(&mut self) -> bool {
        let running = self.key_repeating();
        self.key_repeat = None;
        if running {
            self.pending = None;
            match self.stage {
                Stage::Keyboard => self.keyboard.repeat_stopped(),
                Stage::Mouse => self.mouse.repeat_stopped(),
                _ => self.menu.continue_after_selection(),
            }
        }
        running
    }
    pub fn mouse_feedback(&self) -> Option<crate::input::PointerFeedback> {
        use crate::input::PointerFeedback;
        if self.panel_away.is_some() {
            return None;
        }
        if self.mouse.error {
            // A refused switch click is the one failure that keeps a drag
            // held, so the pointer still shows it.
            return (self.stage == Stage::Mouse && self.mouse.dragging)
                .then_some(PointerFeedback::Drag);
        }
        match self.stage {
            Stage::MouseMoving => Some(PointerFeedback::RepeatMove {
                // Block hops keep one size and pace.
                accelerated: self.block_hop.is_none() && self.mouse_acceleration_ms > 0,
                dragging: self.mouse.dragging,
            }),
            Stage::MouseScrolling => Some(PointerFeedback::RepeatScroll {
                dx: 0,
                dy: self.scroll_repeat.as_ref()?.dy(),
            }),
            Stage::Mouse => Some(if self.mouse.dragging {
                PointerFeedback::Drag
            } else {
                PointerFeedback::Move
            }),
            Stage::Menu if self.mouse_page_open() => Some(PointerFeedback::Move),
            // A drag stays held while the radar chooses where to drop it.
            Stage::MouseRadar if self.mouse.dragging => Some(PointerFeedback::Drag),
            _ => None,
        }
    }
    pub fn typing_moved(&mut self) {
        self.end_key_repeat();
        self.keyboard.typing_moved();
    }
    pub fn prediction_enabled(&self) -> bool {
        self.point.config.word_prediction
    }

    pub fn set_keyboard_area(&mut self, area: Rect) {
        self.keyboard_area = area;
    }
    /// The display the keyboard or Home menu is on changed, or was replaced.
    pub fn set_keyboard_display(&mut self, area: Rect, screen: Rect, scale: f64) {
        self.keyboard_area = area;
        self.point.screen = screen;
        self.point.units_per_logical_pixel = scale;
    }
    pub fn panel_avoids_pointer(&self) -> bool {
        self.point.config.panel_avoids_pointer
    }
    /// Whether `pointer` is over a part of the panel showing now that takes
    /// mouse clicks: its menu bar, or all of it while tiles are chosen by
    /// touch, or its icon if it has shrunk. The rest passes clicks through.
    pub fn takes_clicks_at(&self, pointer: (f64, f64)) -> bool {
        // The native window can reach a pixel past the area it was drawn for.
        crate::scan_panel::click_area(&self.frame())
            .is_some_and(|area| area.native_bounds().contains(pointer))
    }
    /// Whether a click or touch on a tile of the panel showing now chooses
    /// it. The mouse panel is left out: what its keys do happens at the
    /// pointer, which a touch would have put on the panel. A touch on its
    /// icon only brings it back, so once shrunk it is touched like the rest.
    fn touchable(&self) -> bool {
        self.point.config.touch_panels
            && match self.panel_away {
                Some(OutOfTheWay::Hidden) => false,
                Some(OutOfTheWay::Shrunk) => true,
                None => matches!(self.stage, Stage::Menu | Stage::Keyboard),
            }
    }
    pub fn set_pointer(&mut self, pointer: Option<(f64, f64)>) {
        self.pointer = pointer;
        if self.mouse_page_open() {
            if let Some((x, y)) = pointer {
                self.source = (x.round() as i32, y.round() as i32);
            }
        }
        self.moved = self.avoiding();
    }
    /// Menus dock in the work area of the display they act on. Each area is kept
    /// current only while its own panel is in use, so one left on another display
    /// is passed over.
    fn menu_area(&self) -> Rect {
        let screen = self.point.screen;
        let areas = if self.mouse_page_open() {
            [self.mouse_area, self.keyboard_area]
        } else {
            [self.keyboard_area, self.mouse_area]
        };
        areas
            .into_iter()
            .find(|area| {
                area.x >= screen.x
                    && area.y >= screen.y
                    && area.x + area.width <= screen.x + screen.width
                    && area.y + area.height <= screen.y + screen.height
            })
            .unwrap_or(screen)
    }
    fn menu_frame(&self) -> Frame {
        self.menu.frame_repeating(
            self.menu_area(),
            self.point.units_per_logical_pixel,
            self.dock,
            self.error.is_some(),
            match self.repeat_mark() {
                RepeatMark::Menu(row, column) => Some((row, column)),
                _ => None,
            },
        )
    }
    /// Why the open menu's action failed, in a prompt in the space the menu panel
    /// leaves in its work area: above or below it, or else beside it. Windows
    /// always draws a two-line prompt 154 units tall, so that is the height kept
    /// clear. Only when no space fits does the prompt overlap the panel.
    fn error_label(&self, error: &str, panel: Option<Rect>) -> FrameLabel {
        let s = self.point.units_per_logical_pixel;
        let area = self.menu_area();
        let full_width = (640.0 * s).min(area.width);
        let narrowest = 240.0 * s;
        let height = (154.0 * s).min(area.height);
        let margin = 20.0 * s;
        let (right, bottom) = (area.x + area.width, area.y + area.height);
        let centred = area.x + (area.width - full_width) / 2.0;
        let rect = match panel {
            None => Rect {
                x: centred,
                y: area.y + margin,
                width: full_width,
                height,
            },
            Some(panel) => {
                let above = panel.y - area.y;
                let below = bottom - (panel.y + panel.height);
                let left = panel.x - area.x;
                let beside = right - (panel.x + panel.width);
                let vertical = |above_panel: bool| Rect {
                    x: centred,
                    // At the edge of the area, or against the panel when the space is short.
                    y: if above_panel {
                        (area.y + margin).min(panel.y - height)
                    } else {
                        (bottom - margin - height).max(panel.y + panel.height)
                    },
                    width: full_width,
                    height,
                };
                if above.max(below) >= height || left.max(beside) < narrowest {
                    vertical(above > below)
                } else {
                    let space = left.max(beside);
                    let width = (space - 2.0 * margin).max(narrowest).min(full_width);
                    let start = if left > beside {
                        area.x
                    } else {
                        panel.x + panel.width
                    };
                    Rect {
                        x: start + (space - width) / 2.0,
                        y: panel.y + (panel.height - height) / 2.0,
                        width,
                        height,
                    }
                }
            }
        };
        let error = error.trim();
        FrameLabel {
            text: format!(
                "{}\nSelect to return",
                if error.is_empty() {
                    "Action failed."
                } else {
                    error
                }
            ),
            rect: Rect {
                x: rect.x.clamp(area.x, right - rect.width),
                y: rect.y.clamp(area.y, bottom - rect.height),
                ..rect
            },
            scale: s,
            hud: Some(crate::scanning::HudPresentation {
                screen: self.point.screen,
                scale: s,
            }),
        }
    }
    /// The open panel drawn at `dock`, or its icon once it has shrunk, and
    /// the area it is docked in.
    fn docked_panel(&self) -> Option<(Rect, Frame)> {
        let scale = self.point.units_per_logical_pixel;
        let (area, frame) = match self.stage {
            Stage::Keyboard => (
                self.keyboard_area,
                self.keyboard.frame(self.keyboard_area, scale),
            ),
            Stage::Mouse | Stage::MouseMoving | Stage::MouseScrolling => (
                self.mouse_area,
                self.mouse.frame(self.mouse_area, scale, false),
            ),
            Stage::Menu => (self.menu_area(), self.menu_frame()),
            _ => return None,
        };
        if self.panel_away != Some(OutOfTheWay::Shrunk) {
            return Some((area, frame));
        }
        let icon = match self.stage {
            Stage::Keyboard => BuiltInPanel::Keyboard,
            Stage::Menu => BuiltInPanel::Menu(self.menu.kind),
            _ => BuiltInPanel::Mouse,
        }
        .icon();
        Some((
            area,
            crate::scan_panel::shrunk(&frame, icon, self.dock, area)?,
        ))
    }
    /// The icon left on screen by a panel that went unused.
    fn shrunk_frame(&self) -> Frame {
        let Some((area, mut frame)) = self.docked_panel() else {
            return Frame::default();
        };
        if let Some(moved) = self.avoiding() {
            crate::scan_panel::move_frame(&mut frame, moved, area);
        }
        if self.touchable() {
            frame.clicks = crate::scanning::ClickArea::Panel;
        }
        frame
    }
    /// Dock to draw the open panel at instead of `dock`, while the pointer is over it.
    fn avoiding(&self) -> Option<crate::scan_panel::Dock> {
        // A panel that moved away from the pointer could never be touched.
        if !self.point.config.panel_avoids_pointer || self.touchable() || self.touch_waits_ms > 0 {
            return None;
        }
        // Use the same measured frame as rendering, never a keyboard-sized proxy.
        let (area, frame) = self.docked_panel()?;
        let bounds = frame
            .tiles
            .iter()
            .find(|tile| tile.is_panel_background())?
            .rect;
        self.dock.avoiding(
            self.pointer?,
            area,
            (bounds.width, bounds.height),
            self.moved,
            crate::scan_panel::menu_bar(&frame),
        )
    }
    pub fn set_remote_scanning(
        &mut self,
        device_id: &str,
        devices: &[crate::state::PairedDeviceView],
    ) {
        let device_name = devices
            .iter()
            .find(|device| device.device_id == device_id)
            .map(|device| device.device_name.as_str());
        let action = Item::Disconnect.label();
        self.disconnect_label = Some(match device_name.map(str::trim) {
            None | Some("" | crate::phone_messages::CONNECTED_DEVICE_PLACEHOLDER) => action.into(),
            Some(name) => crate::scan_panel::shortened(
                &format!("{action} {name}"),
                crate::custom_panels::MAX_LABEL_CHARS as f64,
            ),
        });
        if self.menu_open() && self.menu.kind == Kind::Home {
            // Home is rebuilt for its Disconnect tile. Kept on screen and
            // waiting for Select, it goes on waiting.
            let waits = self.kept_panel_waits();
            self.open_home();
            if waits {
                self.wait_for_select();
            }
        }
    }

    /// Keep navigation and typing context. Held input, suggestion tokens and
    /// pending actions belong to the previous switch source. A panel that is
    /// hidden or shrunk stays so: it can shrink by itself, so a phone joining
    /// or leaving must not cost the user their place or put the panel back.
    pub fn retain_panel(&mut self) -> bool {
        let away = self.panel_away;
        let retained = self.retain_open_panel();
        self.panel_away = away.filter(|_| retained);
        retained
    }

    fn retain_open_panel(&mut self) -> bool {
        self.disconnect_label = None;
        if self.resting {
            // No scan was under way, so none starts for the next source:
            // the start panel goes on waiting for a switch.
            self.rest_on_start_panel();
            return true;
        }
        // A kept panel that has been used can be waiting again, at its pass
        // limit or after a selection. A new source starts no scan on it
        // either.
        let waits = self.kept_panel_waits();
        let retained = self.reopen_panel();
        if retained && waits {
            self.wait_for_select();
        }
        retained
    }
    /// Opens the open panel again for the next switch source, scanning from
    /// the beginning. False if it belongs to the source that left.
    fn reopen_panel(&mut self) -> bool {
        let stage = self.stage;
        let parents = std::mem::take(&mut self.parent_menu);
        let returns_to = self.returns_to;
        let mut keyboard = self.new_keyboard();
        if self.keyboard_open() {
            keyboard.resume_typing_from(&self.keyboard);
        }
        self.reset_with_keyboard(keyboard);
        self.returns_to = returns_to;
        match stage {
            Stage::Keyboard | Stage::KeyboardOpening => {
                self.stage = Stage::KeyboardOpening;
                self.execution_succeeded();
            }
            Stage::Mouse | Stage::MouseMoving | Stage::MouseScrolling | Stage::MouseRadar => {
                self.open_mouse(false);
            }
            Stage::Menu => {
                // A chosen point belongs to the old session.
                if matches!(
                    self.menu.kind,
                    Kind::Actions | Kind::ConfirmDrag | Kind::Scroll
                ) || parents.first() == Some(&PageRef::Kind(Kind::Actions))
                {
                    return false;
                }
                let Some(menu) = self.page_menu(&self.menu.page_ref()) else {
                    return false;
                };
                self.parent_menu = parents;
                self.show_menu(menu);
            }
            _ => return false,
        }
        true
    }

    /// A page as it should open now: the editable menus from their document
    /// (as shipped or rearranged), the panel list from the user's panels,
    /// every other page from its fixed rows.
    fn build(&self, kind: Kind) -> Menu {
        let options = self.point.config.menu_scan;
        if crate::builtin_panels::editable(kind) {
            let mut document =
                crate::builtin_panels::document(kind, &self.menu_overrides, options.panel_colors);
            if self.panels.is_empty() {
                // Nothing to list yet, so the tile that would list it is left out.
                for row in &mut document.rows {
                    row.retain(|cell| cell.action != PanelAction::MyPanels);
                }
                document.rows.retain(|row| !row.is_empty());
            }
            // Session actions stay out of saved layouts, even on a rearranged Home.
            let extra = self
                .disconnect_label
                .as_deref()
                .filter(|_| kind == Kind::Home);
            return Menu::builtin(kind, &document, options, extra);
        }
        match kind {
            Kind::Panels => Menu::panel_list(&self.panels, options),
            kind => Menu::configured_for(kind, options, !self.panels.is_empty()),
        }
    }
    fn open(&mut self, kind: Kind) {
        // Home is beneath the start page, so going back to it leaves the start page.
        if kind == Kind::Home && self.returns_to == Some(ReturnTo::StartPage) {
            self.returns_to = None;
        }
        let menu = self.build(kind);
        self.show_menu(menu);
    }
    /// Shows a menu that a selection has just opened. One opened any other
    /// way then calls `scan_menu_at_once`.
    fn show_menu(&mut self, menu: Menu) {
        if menu.has_predictions() {
            // The menu owns scanning and waits. Only the prediction session
            // and its checked insertion are shared with the keyboard.
            self.keyboard
                .prepare_panel_predictions(self.prediction_enabled());
        }
        self.menu = menu;
        self.menu.opened();
        self.stage = Stage::Menu;
    }
    /// The point a panel opened from the point's page acts at, as that page's
    /// own clicks do. Opened from anywhere else, no point was chosen.
    fn chosen_point(&self) -> Option<Point> {
        (self.parent_menu.first() == Some(&PageRef::Kind(Kind::Actions))).then_some(self.source)
    }
    /// Where a pointer action on a custom panel or More clicks lands: at the
    /// chosen point when there is one, otherwise at the pointer, which is not
    /// always known. Without it, the panel the tile is on says so.
    fn pointer_point(&mut self) -> Option<Point> {
        if let Some(point) = self.chosen_point() {
            return Some(point);
        }
        if self.refuses_touch_at_pointer() {
            return None;
        }
        match self.pointer {
            Some((x, y)) => Some((x.round() as i32, y.round() as i32)),
            None => {
                match self.stage {
                    Stage::Mouse => self.mouse.block_actions(POINTER_UNAVAILABLE_NOTICE),
                    Stage::Keyboard => self.keyboard.refused(POINTER_UNAVAILABLE),
                    _ => self.show_error(POINTER_UNAVAILABLE),
                }
                None
            }
        }
    }
    /// A touch put the pointer on the tile it chose, so that tile cannot act
    /// at the pointer: it would act on the panel, or on whatever is behind
    /// it. Says so and returns true when the tile being chosen was touched.
    fn refuses_touch_at_pointer(&mut self) -> bool {
        if !self.touched {
            return false;
        }
        match self.stage {
            Stage::Keyboard => self.keyboard.refused(TOUCH_AT_POINTER),
            _ => self.show_error(TOUCH_AT_POINTER),
        }
        true
    }
    /// Where a command acts. Modifier clicks act at the chosen point or the
    /// pointer, wherever they were chosen from; the rest act on the window in
    /// front and need no point.
    fn command_point(&mut self, command: crate::scan_menu::Command) -> Option<Point> {
        if command.at_point() {
            self.pointer_point()
        } else {
            Some(self.source)
        }
    }
    /// Opens one of the user's panels. False when it is gone, which leaves
    /// the caller to open another page in its place.
    fn open_custom(&mut self, id: &str) -> bool {
        match self.panels.iter().find(|panel| panel.id == id) {
            Some(panel) => {
                let menu = Menu::custom(panel, self.point.config.menu_scan);
                self.show_menu(menu);
                true
            }
            None => false,
        }
    }
    /// Opens `next` with the current page on the Back stack.
    fn push_menu(&mut self, next: Menu) {
        self.parent_menu.push(self.menu.page_ref());
        self.show_menu(next);
    }
    /// The open menu was not opened by a selection to wait after: the Select
    /// that starts scanning opened it, or a drag ran out of passes.
    fn scan_menu_at_once(&mut self) {
        if self.stage == Stage::Menu {
            self.menu.restart_interval();
        }
    }
    /// The point has been used. The next scan waits for Select unless the
    /// user chose to have it start by itself.
    fn used(&mut self) {
        if self.point.config.scan.next_scan == crate::scan_preferences::NextScan::Automatic {
            self.new_point();
        } else {
            self.stage = Stage::Idle;
            self.resume = true;
        }
    }
    fn new_point(&mut self) {
        self.parent_menu.clear();
        self.begin_point();
    }
    fn begin_point(&mut self) {
        // A message on the menu this leaves is not carried to the next one.
        self.error = None;
        self.stage = Stage::Point;
        self.point.start();
        self.following = true;
    }
    /// A window may come forward or go as a point scan begins. Until a
    /// switch is used in the scan, no point depends on which is in front.
    /// Home brings windows forward itself and acts only on the one in front.
    pub fn follows_foreground(&self) -> bool {
        (self.following && self.stage == Stage::Point) || self.home_open()
    }
    fn restore_actions(&mut self) {
        // A page opened from the mouse panel goes back to it.
        if self.mouse_page_open() && self.parent_menu.is_empty() {
            return self.return_to_mouse_panel();
        }
        match self.parent_menu.pop() {
            Some(PageRef::Kind(kind)) => self.open(kind),
            Some(PageRef::Custom(id)) => {
                if !self.open_custom(&id) {
                    self.open_home();
                }
            }
            // The user's pages are reached from Home; the point menus from a point.
            None if self.menu.custom_id.is_some() || self.menu.kind == Kind::Panels => {
                self.open_home()
            }
            None => self.open(Kind::Actions),
        }
        self.keep_a_way_home();
    }
    /// An edit can take the last Back or Home tile off the open start page,
    /// which would leave a switch user no way to Pause or Open Switchify.
    /// Home opens instead, as it does when scanning starts.
    fn keep_a_way_home(&mut self) {
        if self.start_page_open() && self.parent_menu.len() == 1 && !self.start_page_ready() {
            self.open_home();
        }
    }
    /// Prepares `press` to repeat once it has been pressed, when it can.
    fn repeat_press(&mut self, press: &crate::key_press::KeyPress) {
        if press.repeat_key().is_some() {
            self.repeat_request(Request::Press(press.clone()));
        }
    }
    /// Prepares `request` to repeat once it has succeeded. A menu or panel
    /// marks the tile the scan is on, which is the one chosen.
    fn repeat_request(&mut self, request: Request) {
        let mark = match self.stage {
            Stage::Menu => self
                .menu
                .chosen()
                .map_or(RepeatMark::None, |(row, column)| {
                    RepeatMark::Menu(row, column)
                }),
            _ => RepeatMark::None,
        };
        self.key_repeat = Some(KeyRepeat::new(request, self.stage, mark));
    }
    /// After a tile on a page of tiles acts, the page stays open and scans
    /// on as the user chose. The mouse panel and the keyboard carry on by
    /// themselves.
    fn tile_acted(&mut self, origin: TileOrigin) {
        if !matches!(origin, TileOrigin::Added(_)) {
            self.menu.continue_after_selection();
        }
    }
    fn tile_input(&mut self, action: PanelAction, origin: TileOrigin) -> Option<Request> {
        match action {
            PanelAction::Key { keys, repeat, hold } => {
                // Saved tiles were checked when they loaded.
                if hold {
                    let request = Request::Hold(crate::key_press::Key::parse(keys.first()?)?);
                    self.repeat_request(request.clone());
                    return Some(request);
                }
                let press = crate::key_press::KeyPress::parse(&keys).ok()?;
                if repeat {
                    self.repeat_press(&press);
                }
                Some(Request::Press(press))
            }
            PanelAction::Text { text } => Some(Request::Text(text)),
            PanelAction::Command { command } => {
                let point = self.command_point(command)?;
                if command.repeats() {
                    self.repeat_request(Request::Command { command, point });
                }
                Some(Request::Command { command, point })
            }
            PanelAction::Click {
                button: MouseButton::Middle,
                ..
            } => {
                let point = self.pointer_point()?;
                Some(Request::Command {
                    command: crate::scan_menu::Command::MiddleClick,
                    point,
                })
            }
            PanelAction::Click { button, count } => {
                let right = button == MouseButton::Right;
                // The mouse panel and the keyboard have no chosen point.
                let chosen = match origin {
                    TileOrigin::Added(_) => None,
                    TileOrigin::BuiltInMenu | TileOrigin::Panel => self.chosen_point(),
                };
                Some(match chosen {
                    Some(point) => Request::Click {
                        point,
                        right,
                        count,
                    },
                    None if self.refuses_touch_at_pointer() => return None,
                    None => Request::MouseClick { right, count },
                })
            }
            PanelAction::Scroll { direction } => {
                let point = self.pointer_point()?;
                let (dx, dy) = direction.delta();
                Some(Request::Scroll { point, dx, dy })
            }
            _ => None,
        }
    }

    /// A menu, the keyboard or the mouse panel is open and holds no drag, so
    /// it can leave the screen and come back as it was.
    fn panel_can_hide(&self) -> bool {
        match self.stage {
            Stage::Mouse => !self.mouse.dragging,
            Stage::Menu | Stage::Keyboard => true,
            _ => false,
        }
    }

    fn hide_panel(&mut self) {
        if self.panel_can_hide() {
            self.panel_away = Some(OutOfTheWay::Hidden);
        } else if self.stage == Stage::Mouse {
            self.mouse.block_actions("End drag before hiding the panel");
        }
    }

    /// A tile was chosen: on one of the user's panels, on a built-in menu
    /// built from its document, or added to the mouse panel or the keyboard.
    /// A tile does the same thing wherever it sits. Only these differences
    /// follow from where it sits (#1612):
    /// - Built-in menus run Command, Setting and Display as the menu's own
    ///   items, as they always have.
    /// - A page of tiles stays open after an action; the mouse panel and the
    ///   keyboard carry on by themselves.
    /// - Opening a page from a page of tiles puts it on the Back stack. The
    ///   mouse panel and the keyboard are not pages, so the tile leaves them
    ///   and Back returns to the mouse panel, or from the keyboard goes Home.
    /// - Pause and Reverse act on the scan the tile is on. The keyboard
    ///   pauses and reverses itself before the tile reaches here.
    /// - A missing panel is reported where the tile is.
    /// - Back and Close on the mouse panel or the keyboard leave it as its
    ///   own Close key does.
    /// - A Keyboard tile on the keyboard does nothing: reopening it would
    ///   forget where it returns to.
    ///
    /// Everything else is shared. Clicks land at the chosen point when there
    /// is one and otherwise at the pointer; the mouse panel and the keyboard
    /// never have a chosen point, so their tiles click at the pointer.
    /// Opening Point from any tile returns to Home
    /// if it fails, never to an action menu at a point nobody chose.
    fn panel_action(&mut self, action: PanelAction, origin: TileOrigin) -> Option<Request> {
        let builtin = origin == TileOrigin::BuiltInMenu;
        match action {
            PanelAction::Command { command } if builtin => self.selected(Item::Command(command)),
            PanelAction::Setting { setting } if builtin => self.selected(Item::Setting(setting)),
            PanelAction::Setting { setting } => {
                self.tile_acted(origin);
                Some(Request::Setting(setting))
            }
            PanelAction::Sequence { steps } => {
                let requests = steps
                    .into_iter()
                    .map(|step| self.tile_input(step, origin))
                    .collect::<Option<Vec<_>>>()?;
                self.tile_acted(origin);
                Some(Request::Sequence(requests))
            }
            PanelAction::Key { .. }
            | PanelAction::Text { .. }
            | PanelAction::Click { .. }
            | PanelAction::Scroll { .. }
            | PanelAction::Command { .. } => {
                let request = self.tile_input(action, origin)?;
                self.tile_acted(origin);
                Some(request)
            }
            PanelAction::Display { next } if builtin => self.selected(Item::Display(next)),
            PanelAction::Display { next } => {
                self.tile_acted(origin);
                Some(Request::Display(next))
            }
            PanelAction::OpenPanel { panel } => match panel {
                BuiltInPanel::Keyboard if origin == TileOrigin::Added(ExtraTarget::Keyboard) => {
                    self.keyboard.cancel_activation();
                    None
                }
                BuiltInPanel::Keyboard => self.selected(Item::Keyboard),
                BuiltInPanel::Mouse => self.selected(Item::MousePanel),
                BuiltInPanel::Point => self.selected(Item::PointScan),
                BuiltInPanel::Switchify => self.selected(Item::Switchify),
                BuiltInPanel::Menu(Kind::Home | Kind::More) => {
                    self.open_home();
                    None
                }
                BuiltInPanel::Menu(kind) => {
                    let next = self.build(kind);
                    self.open_page(next, origin);
                    None
                }
            },
            PanelAction::OpenCustomPanel { id } => {
                let Some(panel) = self.panels.iter().find(|panel| panel.id == id) else {
                    match origin {
                        TileOrigin::Added(ExtraTarget::Mouse) => {
                            self.mouse.block_actions("That panel no longer exists")
                        }
                        TileOrigin::Added(ExtraTarget::Keyboard) => {
                            self.keyboard.cancel_activation()
                        }
                        TileOrigin::BuiltInMenu | TileOrigin::Panel => self.show_error(PANEL_GONE),
                    }
                    return None;
                };
                let next = Menu::custom(panel, self.point.config.menu_scan);
                self.open_page(next, origin);
                None
            }
            // Individual words need the selected cell index.
            PanelAction::Prediction => None,
            PanelAction::Predictions => {
                if origin == TileOrigin::Added(ExtraTarget::Keyboard) {
                    self.keyboard.open_predictions();
                }
                None
            }
            PanelAction::MyPanels => {
                let next = Menu::panel_list(&self.panels, self.point.config.menu_scan);
                self.open_page(next, origin);
                None
            }
            PanelAction::HidePanel => {
                self.hide_panel();
                None
            }
            PanelAction::Pause => {
                match origin {
                    TileOrigin::BuiltInMenu | TileOrigin::Panel => self.menu.suspend(),
                    TileOrigin::Added(ExtraTarget::Mouse) => self.mouse.pause(),
                    TileOrigin::Added(ExtraTarget::Keyboard) => {}
                }
                None
            }
            PanelAction::Reverse => {
                match origin {
                    TileOrigin::BuiltInMenu | TileOrigin::Panel => self.menu.reverse(),
                    TileOrigin::Added(ExtraTarget::Mouse) => self.mouse.reverse(),
                    TileOrigin::Added(ExtraTarget::Keyboard) => {}
                }
                None
            }
            PanelAction::Back => match origin {
                TileOrigin::BuiltInMenu | TileOrigin::Panel => {
                    self.restore_actions();
                    None
                }
                TileOrigin::Added(target) => self.leave_panel(target),
            },
            PanelAction::Close => match origin {
                TileOrigin::BuiltInMenu | TileOrigin::Panel => {
                    self.reset();
                    None
                }
                TileOrigin::Added(target) => self.leave_panel(target),
            },
        }
    }
    /// Back or Close added to the mouse panel or the keyboard leaves it as
    /// its own Close key does.
    fn leave_panel(&mut self, target: ExtraTarget) -> Option<Request> {
        match target {
            ExtraTarget::Mouse => {
                self.reset();
                Some(Request::Close)
            }
            ExtraTarget::Keyboard => {
                self.keyboard_closed();
                None
            }
        }
    }
    /// Opens a page a tile links to. From a page of tiles, Back returns to
    /// it. The mouse panel and the keyboard are left for the page instead.
    fn open_page(&mut self, next: Menu, origin: TileOrigin) {
        match origin {
            TileOrigin::BuiltInMenu | TileOrigin::Panel => self.push_menu(next),
            TileOrigin::Added(target) => {
                self.leave_for_page(target);
                self.show_menu(next);
            }
        }
    }
    /// Opens the mouse panel. Opened by a selection, it follows the user's
    /// choice to wait after a selection.
    fn open_mouse(&mut self, selected: bool) -> Option<Request> {
        self.point.config.control_mode = crate::point_scan::ControlMode::Mouse;
        self.stage = Stage::Mouse;
        self.returns_to = None;
        self.move_repeat = None;
        self.block_hop = None;
        self.scroll_repeat = None;
        self.radar = None;
        self.mouse = self.new_mouse();
        if selected {
            self.mouse.opened();
        }
        self.pending = None;
        self.parent_menu.clear();
        self.elapsed = 0;
        self.error = None;
        // A point chosen earlier is not kept for a window that may change.
        self.source = (0, 0);
        self.destination = (0, 0);
        Some(Request::OpenMouse)
    }
    fn open_point(&mut self) -> Option<Request> {
        self.point.config.control_mode = crate::point_scan::ControlMode::Point;
        self.reset();
        self.begin_point();
        Some(Request::OpenPoint)
    }
    fn mouse_key(&mut self, key: crate::scan_mouse::Key) -> Option<Request> {
        use crate::scan_mouse::Key;
        if matches!(key, Key::Extra(..) | Key::Column(..)) {
            let action = self.mouse.cell(key)?.action.clone();
            // A page opened over a held drag could never end it. Nor could a
            // point scan, which a scanning method or another display starts
            // without letting go of the button.
            let leaves_panel = match action {
                PanelAction::OpenPanel {
                    panel: BuiltInPanel::Menu(_),
                }
                | PanelAction::OpenCustomPanel { .. }
                | PanelAction::MyPanels
                | PanelAction::Display { .. } => true,
                PanelAction::Setting { setting } => setting.chooses_method(),
                _ => false,
            };
            if leaves_panel && self.mouse.dragging {
                self.mouse
                    .block_actions("End drag before leaving the panel");
                return None;
            }
            if action != PanelAction::HidePanel {
                self.mouse.choose(key);
            }
            return self.panel_action(action, TileOrigin::Added(ExtraTarget::Mouse));
        }
        if key == Key::Home && self.mouse.dragging {
            self.mouse.block_actions("End drag before opening Home");
            return None;
        }
        if key == Key::MoreClicks {
            if self.mouse.dragging {
                self.mouse
                    .block_actions("End drag before opening More clicks");
                return None;
            }
            if self.pointer.is_none() {
                self.mouse.block_actions(POINTER_UNAVAILABLE_NOTICE);
                return None;
            }
        }
        if key == Key::Radar {
            use crate::point_scan::RadarStart;
            let start = self.point.config.radar_start;
            if start == RadarStart::Off {
                return None;
            }
            // Without the pointer, the display it is on may not be known.
            let Some(pointer) = self.pointer else {
                self.mouse.block_actions(POINTER_UNAVAILABLE_NOTICE);
                return None;
            };
            self.mouse.choose(key);
            let mut radar = crate::scan_radar::Radar::new(
                self.point.config.mouse_scan,
                self.point.config.radar_speed,
                self.point.screen,
                self.point.units_per_logical_pixel,
            );
            if start == RadarStart::Pointer {
                radar.start_at_pointer(pointer);
            }
            self.radar = Some(radar);
            self.stage = Stage::MouseRadar;
            return None;
        }
        self.mouse.choose(key);
        self.set_dock(self.mouse.dock);
        match key {
            Key::Move(dx, dy) if self.mouse.blocks => {
                let (dx, dy) = self.block_delta(dx, dy);
                if self.mouse_repeat_enabled {
                    self.block_hop = Some(crate::mouse_repeat::ScanBlockHop::new(dx, dy));
                    self.stage = Stage::MouseMoving;
                }
                Some(Request::MouseMove { dx, dy })
            }
            Key::Move(dx, dy) => {
                // A hop left behind by a page opened mid-repeat never resumes.
                self.block_hop = None;
                let step = crate::mouse_repeat::DIRECTION_MOVE_DELTA;
                let delta = (i32::from(dx) * step, i32::from(dy) * step);
                if self.mouse_repeat_enabled {
                    let mut repeat = crate::mouse_repeat::ScanMoveRepeat::new(
                        delta.0,
                        delta.1,
                        std::time::Instant::now(),
                    );
                    let initial = repeat.initial_move();
                    self.move_repeat = Some(repeat);
                    self.stage = Stage::MouseMoving;
                    Some(Request::MouseMove {
                        dx: initial.0,
                        dy: initial.1,
                    })
                } else {
                    let scale = f64::from(self.mouse.speed_percent) / 100.0;
                    Some(Request::MouseMove {
                        dx: (f64::from(delta.0) * scale).round() as i32,
                        dy: (f64::from(delta.1) * scale).round() as i32,
                    })
                }
            }
            Key::Click => Some(Request::MouseClick {
                right: false,
                count: 1,
            }),
            Key::RightClick => Some(Request::MouseClick {
                right: true,
                count: 1,
            }),
            Key::DoubleClick => Some(Request::MouseClick {
                right: false,
                count: 2,
            }),
            Key::Drag => {
                self.mouse.dragging = !self.mouse.dragging;
                Some(Request::MouseDrag)
            }
            Key::Scroll(direction) => {
                if self.mouse_repeat_enabled {
                    let repeat = crate::mouse_repeat::ScanScrollRepeat::new(direction);
                    let dy = repeat.dy();
                    self.scroll_repeat = Some(repeat);
                    self.stage = Stage::MouseScrolling;
                    Some(Request::MouseScroll { dy })
                } else {
                    Some(Request::MouseScroll {
                        dy: i32::from(direction) * 5,
                    })
                }
            }
            Key::Speed(direction) => Some(Request::MouseSpeed(direction)),
            Key::Blocks => Some(Request::MouseMovementToggle),
            Key::Monitor(dx, dy) => Some(Request::MouseMonitor(dx, dy)),
            Key::Keyboard => {
                self.returns_to = Some(ReturnTo::MousePanel);
                self.mouse.dragging = false;
                self.stage = Stage::KeyboardOpening;
                self.keyboard = self.new_keyboard();
                Some(Request::OpenKeyboard)
            }
            Key::Close => {
                self.reset();
                Some(Request::Close)
            }
            Key::Home => {
                self.open_home();
                None
            }
            // Back and each click return to the panel; the clicks land at the pointer.
            Key::MoreClicks => {
                self.returns_to = Some(ReturnTo::MousePanel);
                self.parent_menu.clear();
                self.source = self
                    .pointer
                    .map_or((0, 0), |(x, y)| (x.round() as i32, y.round() as i32));
                self.open(Kind::Mouse);
                None
            }
            Key::Radar
            | Key::Page(_)
            | Key::Dock
            | Key::Position(_)
            | Key::Back
            | Key::Extra(..)
            | Key::Column(..) => None,
        }
    }
    /// Leaves the mouse panel or the keyboard for a page of tiles. From the
    /// mouse panel, Back on that page returns to it; from the keyboard, Back
    /// goes Home.
    fn leave_for_page(&mut self, origin: ExtraTarget) {
        self.parent_menu.clear();
        self.pending = None;
        self.error = None;
        self.elapsed = 0;
        self.move_repeat = None;
        self.block_hop = None;
        self.scroll_repeat = None;
        self.radar = None;
        match origin {
            ExtraTarget::Mouse => {
                self.returns_to = Some(ReturnTo::MousePanel);
                self.mouse.dragging = false;
                self.source = self
                    .pointer
                    .map_or((0, 0), |(x, y)| (x.round() as i32, y.round() as i32));
            }
            ExtraTarget::Keyboard => {
                // From a keyboard opened on the start page, the page leads
                // back to the start page; from any other keyboard, to Home.
                let from_start =
                    self.returns_to == Some(ReturnTo::StartPage) && self.start_page_ready();
                self.returns_to = None;
                self.parent_menu.push(PageRef::Kind(Kind::Home));
                if let Some(start) = self.start_page().filter(|_| from_start) {
                    self.parent_menu.push(start);
                    self.returns_to = Some(ReturnTo::StartPage);
                }
                self.source = (0, 0);
            }
        }
    }
    /// Leaves the radar for the mouse panel. A chosen target is an action.
    fn end_radar(&mut self, chosen: bool) {
        self.radar = None;
        self.stage = Stage::Mouse;
        if chosen {
            self.mouse.repeat_stopped();
        } else {
            self.mouse.opened();
        }
    }
    fn radar_back(&mut self) {
        if !self.radar.as_mut().is_some_and(|radar| radar.back()) {
            self.end_radar(false);
        }
    }
    /// Takes the pointer to the radar's chosen centre, then along with its
    /// marker, only when that has moved. A held drag drags along with it.
    fn radar_follow(&mut self) -> Option<Request> {
        let (x, y) = self.radar.as_mut()?.follow()?;
        Some(Request::MouseMoveAbsolute { x, y })
    }
    /// What the scanned keyboard's choice asks for. A navigation key also
    /// prepares a repeat when that is turned on.
    fn keyboard_output(&mut self, output: Option<crate::scan_keyboard::Output>) -> Option<Request> {
        match output {
            Some(crate::scan_keyboard::Output::Stroke(stroke)) => {
                if self.scan_key_repeat_enabled && repeatable(stroke) {
                    self.key_repeat = Some(KeyRepeat::new(
                        Request::Keyboard(stroke),
                        Stage::Keyboard,
                        RepeatMark::Keyboard(stroke.key),
                    ));
                }
                Some(Request::Keyboard(stroke))
            }
            Some(crate::scan_keyboard::Output::Punctuation(punctuation)) => {
                Some(Request::KeyboardPunctuation(punctuation))
            }
            Some(crate::scan_keyboard::Output::Prediction { token, index }) => {
                Some(Request::Prediction { token, index })
            }
            Some(crate::scan_keyboard::Output::RetryPrediction) => Some(Request::PredictionRetry),
            // The same as a Dictation tile added to the keyboard.
            Some(crate::scan_keyboard::Output::Dictation) => self.panel_action(
                PanelAction::Command {
                    command: crate::scan_menu::Command::Dictation,
                },
                TileOrigin::Added(ExtraTarget::Keyboard),
            ),
            Some(crate::scan_keyboard::Output::Layout(layout)) => {
                self.keyboard_layout_pending = true;
                Some(Request::Setting(crate::scan_menu::Setting::KeyboardLayout(
                    layout,
                )))
            }
            Some(crate::scan_keyboard::Output::NumberLine(shown)) => {
                self.keyboard_layout_pending = true;
                Some(Request::Setting(
                    crate::scan_menu::Setting::KeyboardNumberLine(shown),
                ))
            }
            Some(crate::scan_keyboard::Output::Close) => {
                self.keyboard_closed();
                None
            }
            Some(crate::scan_keyboard::Output::Tile(key)) => {
                let action = self.keyboard.cell(key)?.action.clone();
                // Opening predictions handles activation and positions the scan itself.
                let predictions = action == PanelAction::Predictions;
                let request = self.panel_action(action, TileOrigin::Added(ExtraTarget::Keyboard));
                if let Some(repeat) = self.key_repeat.as_mut() {
                    repeat.mark = RepeatMark::Keyboard(key);
                }
                // Nothing to wait for: the keyboard scans on.
                if request.is_none() && self.stage == Stage::Keyboard {
                    // A key that was refused waits for Select with its reason.
                    if !predictions && self.panel_away.is_none() && !self.keyboard.error {
                        self.keyboard.cancel_activation();
                    }
                }
                request
            }
            None => None,
        }
    }
    /// A point has been used, as after a click there.
    #[cfg(test)]
    pub(crate) fn use_point(&mut self) {
        self.used();
    }
    /// Chooses a key on the open mouse panel without scanning to it.
    #[cfg(test)]
    pub(crate) fn choose_mouse_key(&mut self, key: crate::scan_mouse::Key) -> Option<Request> {
        self.mouse_key(key)
    }
    /// Chooses a key on the open keyboard without scanning to it.
    #[cfg(test)]
    pub(crate) fn choose_key(&mut self, key: crate::scan_keyboard::Key) -> Option<Request> {
        let output = self.keyboard.choose(key);
        self.keyboard_output(output)
    }
    fn return_to_mouse_panel(&mut self) {
        self.radar = None;
        self.mouse.show_movement();
        self.parent_menu.clear();
        self.returns_to = None;
        self.stage = Stage::Mouse;
        self.mouse.opened();
    }
    /// Where the open keyboard returns: the panel it was opened from, or
    /// else Home when Panel scanning starts on anything but the mouse panel, so
    /// closing a keyboard never opens it again. `None` is the mode used last.
    fn keyboard_returns_to(&self) -> Option<ReturnTo> {
        // A start page edited or deleted since the keyboard opened gives way to Home.
        if self.returns_to == Some(ReturnTo::StartPage) && !self.start_page_ready() {
            return Some(ReturnTo::Home);
        }
        self.returns_to.or_else(|| {
            (self.point.config.control_mode == crate::point_scan::ControlMode::Mouse
                && self.point.config.start_panel != crate::point_scan::StartPanel::Mouse)
                .then_some(ReturnTo::Home)
        })
    }
    /// Where Close keyboard goes. The keyboard shows it on the key, and
    /// `keyboard_closed` goes there.
    fn keyboard_close_to(&self) -> crate::scan_keyboard::CloseTo {
        use crate::scan_keyboard::CloseTo;
        match self.keyboard_returns_to() {
            Some(ReturnTo::MousePanel) => CloseTo::MousePanel,
            Some(ReturnTo::Home) => CloseTo::Home,
            Some(ReturnTo::StartPage) => CloseTo::StartPage(self.start_page_name()),
            None if self.point.config.control_mode == crate::point_scan::ControlMode::Mouse => {
                CloseTo::MousePanel
            }
            None => CloseTo::PointScanning,
        }
    }
    fn keyboard_closed(&mut self) {
        match self.keyboard_returns_to() {
            Some(ReturnTo::MousePanel) => self.return_to_mouse_panel(),
            Some(ReturnTo::Home) => self.open_home(),
            Some(ReturnTo::StartPage) => self.back_to_start_page(),
            None => {
                let _ = self.resume_mode(true);
            }
        }
    }
    /// Starts the mode used last. Only a keyboard start panel asks the
    /// runtime for anything: to open the keyboard.
    fn resume_mode(&mut self, selected: bool) -> Option<Request> {
        let mode = self.point.config.control_mode;
        self.reset();
        if mode == crate::point_scan::ControlMode::Mouse {
            self.open_start_panel(selected)
        } else {
            self.begin_point();
            None
        }
    }
    /// Opens the panel Panel scanning starts on. Any but the mouse panel opens as if
    /// chosen from Home, so Back and Close keyboard lead to Home, which always
    /// has Pause and Open Switchify. A deleted panel of the user's opens Home.
    fn open_start_panel(&mut self, selected: bool) -> Option<Request> {
        use crate::point_scan::StartPanel;
        match self.point.config.start_panel {
            StartPanel::Mouse => {
                let _ = self.open_mouse(selected);
                None
            }
            StartPanel::Keyboard => {
                self.open_home();
                self.selected(Item::Keyboard)
            }
            StartPanel::Menu(_) | StartPanel::Custom(_) => {
                self.back_to_start_page();
                None
            }
        }
    }
    /// Shows the panel Panel scanning starts on with nothing highlighted, to
    /// stay on screen between scans. Select then scans it from the beginning.
    /// A panel scanned by hand opens as it always does: its highlight only
    /// moves on Next or Previous, and waiting would ignore them.
    fn rest_on_start_panel(&mut self) {
        self.reset();
        // Only a keyboard asks the runtime for anything, to release input,
        // and a scan that has ended holds none.
        if self.open_start_panel(false).is_some() {
            self.execution_succeeded();
        }
        self.resting = true;
        self.wait_for_select();
    }
    /// Makes the open panel wait for Select before it scans, unless it is
    /// scanned by hand.
    fn wait_for_select(&mut self) {
        if !self.active_preferences().automatic {
            return;
        }
        match self.stage {
            Stage::Mouse => self.mouse.wait(),
            Stage::Keyboard => self.keyboard.wait(),
            Stage::Menu => self.menu.wait(),
            _ => {}
        }
    }
    /// The panel kept on screen is open and waits for Select: no switch has
    /// used it yet, or its scan has stopped again, at its pass limit or
    /// after a selection.
    fn kept_panel_waits(&self) -> bool {
        self.point.config.keeps_panel && self.on_start_panel() && self.waits_for_select()
    }
    /// The panel on screen is the one Panel scanning starts on, however it
    /// was reached: the mouse panel, the keyboard, or the start page, with
    /// Home in its place when it cannot open.
    fn on_start_panel(&self) -> bool {
        use crate::point_scan::StartPanel;
        match self.point.config.start_panel {
            StartPanel::Mouse => self.stage == Stage::Mouse,
            StartPanel::Keyboard => self.stage == Stage::Keyboard,
            StartPanel::Menu(_) | StartPanel::Custom(_) => {
                let page = self
                    .start_page_menu()
                    .map_or(PageRef::Kind(Kind::Home), |menu| menu.page_ref());
                self.stage == Stage::Menu && self.menu.page_ref() == page
            }
        }
    }
    /// The open panel scans only once Select is pressed.
    fn waits_for_select(&self) -> bool {
        match self.stage {
            Stage::Mouse => self.mouse.suspended(),
            Stage::Keyboard => self.keyboard.suspended(),
            Stage::Menu => self.menu.suspended(),
            _ => false,
        }
    }
    /// The menu or panel of the user's that Panel scanning starts on, when it is not
    /// Home, the mouse panel or the keyboard.
    fn start_page(&self) -> Option<PageRef> {
        use crate::point_scan::StartPanel;
        match &self.point.config.start_panel {
            StartPanel::Mouse | StartPanel::Keyboard | StartPanel::Menu(Kind::Home) => None,
            StartPanel::Menu(kind) => Some(PageRef::Kind(*kind)),
            StartPanel::Custom(id) => Some(PageRef::Custom(id.clone())),
        }
    }
    /// Opens the start page above Home, or Home when there is none, it was
    /// deleted, or nothing on it leads back to Home, which would leave a
    /// switch user no way to Pause or Open Switchify. Only the pages change,
    /// so a return after an action keeps the rest of the scan as it was.
    fn back_to_start_page(&mut self) {
        let next = self.start_page_menu();
        self.open_home();
        if let Some(next) = next {
            self.push_menu(next);
            self.returns_to = Some(ReturnTo::StartPage);
        }
    }
    /// The start page as it would open now: `None` when there is none, it
    /// was deleted, or nothing on it leads back to Home.
    fn start_page_menu(&self) -> Option<Menu> {
        if !self.start_page_ready() {
            return None;
        }
        self.page_menu(&self.start_page()?)
    }
    /// The start page exists and a tile on it leads back to Home, checked
    /// on its document without building the page.
    fn start_page_ready(&self) -> bool {
        match self.start_page() {
            Some(PageRef::Kind(kind)) => {
                crate::builtin_panels::document(kind, &self.menu_overrides, false).leads_home()
            }
            Some(PageRef::Custom(id)) => self
                .panels
                .iter()
                .any(|panel| panel.id == id && panel.leads_home()),
            None => false,
        }
    }
    /// The start page's name, as its tile or the Panels page shows it.
    fn start_page_name(&self) -> String {
        match self.start_page() {
            Some(PageRef::Kind(kind)) => kind.label().into(),
            Some(PageRef::Custom(id)) => self
                .panels
                .iter()
                .find(|panel| panel.id == id)
                .map_or_else(|| "Panel".into(), |panel| panel.name.clone()),
            None => "Home".into(),
        }
    }
    /// The start page, or a page opened from it, is showing.
    fn start_page_open(&self) -> bool {
        self.stage == Stage::Menu && self.returns_to == Some(ReturnTo::StartPage)
    }
    fn selected(&mut self, item: Item) -> Option<Request> {
        match item {
            Item::Home => self.open_home(),
            // No point exists yet, so a failure goes back to Home, never to an action menu.
            Item::PointScan => {
                let request = self.open_point();
                self.leaving_home = true;
                return request;
            }
            Item::Disconnect => return Some(Request::Disconnect),
            Item::Switchify => {
                self.reset();
                self.leaving_home = true;
                return Some(Request::OpenSwitchify);
            }
            Item::Keyboard => {
                self.returns_to = if self.mouse_open() {
                    self.mouse.dragging = false;
                    Some(ReturnTo::MousePanel)
                } else if self.start_page_open() {
                    Some(ReturnTo::StartPage)
                } else if self.home_open() {
                    Some(ReturnTo::Home)
                } else {
                    None
                };
                self.radar = None;
                self.stage = Stage::KeyboardOpening;
                self.keyboard = self.new_keyboard();
                self.pending = None;
                self.parent_menu.clear();
                self.elapsed = 0;
                self.error = None;
                return Some(Request::OpenKeyboard);
            }
            Item::MousePanel => return self.open_mouse(true),
            // Switches and tiles saved before More actions was retired open Home.
            Item::Group(Kind::More) => self.open_home(),
            Item::Group(kind) => {
                let next = self.build(kind);
                self.push_menu(next);
            }
            Item::Command(command) => {
                // Taken before the page changes below.
                let point = self.command_point(command)?;
                if command.repeats() {
                    self.repeat_request(Request::Command { command, point });
                }
                if command.stays_open() {
                    self.menu.continue_after_selection();
                } else if self.mouse_page_open() {
                    self.return_to_mouse_panel();
                } else if self.start_page_open() {
                    // Panel scanning keeps its start page open between actions, as
                    // it keeps the mouse panel, and carries on there as the
                    // user chose: from the selection or the top, or waiting.
                    if self.parent_menu.len() > 1 {
                        self.back_to_start_page();
                    }
                    self.menu.continue_after_selection();
                } else if self.home_open() {
                    // Stay in Home so the user can go on, for example to
                    // bring another app forward and then choose a mode.
                    self.open_home();
                } else {
                    self.used();
                }
                return Some(Request::Command { command, point });
            }
            Item::Setting(setting) => {
                self.menu.continue_after_selection();
                return Some(Request::Setting(setting));
            }
            Item::Key { keys, repeat, .. } => {
                // Every built-in key item parses; a test checks them all.
                let press = crate::key_press::KeyPress::parse(keys).ok()?;
                if repeat {
                    self.repeat_press(&press);
                }
                self.menu.continue_after_selection();
                return Some(Request::Press(press));
            }
            Item::Display(next) if self.mouse_page_open() => {
                self.return_to_mouse_panel();
                return Some(Request::MouseCycleDisplay(next));
            }
            Item::Display(next) => return Some(Request::Display(next)),
            Item::Pause => self.menu.suspend(),
            Item::Reverse => self.menu.reverse(),
            Item::LeftClick | Item::RightClick | Item::DoubleClick => {
                self.used();
                return Some(if item == Item::LeftClick {
                    default_click(self.source)
                } else {
                    Request::Click {
                        point: self.source,
                        right: item == Item::RightClick,
                        count: if item == Item::DoubleClick { 2 } else { 1 },
                    }
                });
            }
            Item::Scroll | Item::Drag => {
                let next = Menu::configured(Kind::Scroll, self.point.config.menu_scan);
                self.push_menu(next);
                if item == Item::Drag {
                    self.stage = Stage::Destination;
                    self.point.start();
                }
            }
            Item::NewPoint => self.new_point(),
            Item::Cancel => self.reset(),
            Item::Up | Item::Down | Item::Left | Item::Right => {
                self.menu.continue_after_selection();
                let (dx, dy) = match item {
                    Item::Up => ScrollDirection::Up,
                    Item::Down => ScrollDirection::Down,
                    Item::Left => ScrollDirection::Left,
                    _ => ScrollDirection::Right,
                }
                .delta();
                return Some(Request::Scroll {
                    point: self.source,
                    dx,
                    dy,
                });
            }
            Item::Back | Item::CancelDrag
                if self.mouse_page_open() && self.parent_menu.is_empty() =>
            {
                self.return_to_mouse_panel();
            }
            Item::Back | Item::CancelDrag => self.restore_actions(),
            Item::DestinationAgain => {
                self.stage = Stage::Destination;
                self.point.start();
            }
            Item::Panels => {
                let next = Menu::panel_list(&self.panels, self.point.config.menu_scan);
                self.push_menu(next);
            }
            Item::OpenCustom(index) => {
                // By id, not position: the list may have changed since it opened.
                let found = self
                    .menu
                    .listed_panel_id(index)
                    .and_then(|id| self.panels.iter().find(|panel| panel.id == id));
                match found {
                    Some(panel) => {
                        let next = Menu::custom(panel, self.point.config.menu_scan);
                        self.push_menu(next);
                    }
                    None => self.show_error(PANEL_GONE),
                }
            }
            Item::Custom(index) => {
                if let Some(slot) = self.menu.prediction_index(index) {
                    let output = self.keyboard.choose_prediction(slot)?;
                    self.menu.prediction_selected();
                    return self.keyboard_output(Some(output));
                }
                let action = self.menu.cell(index)?.action.clone();
                let origin = if self.menu.custom_id.is_some() {
                    TileOrigin::Panel
                } else {
                    TileOrigin::BuiltInMenu
                };
                return self.panel_action(action, origin);
            }
            Item::DragHere => {
                self.stage = Stage::Executing;
                self.elapsed = 0;
                return Some(Request::DragStart(self.source));
            }
        }
        None
    }
    fn reset_with_keyboard(&mut self, keyboard: crate::scan_keyboard::Keyboard) {
        self.panel_away = None;
        self.touch_waits_ms = 0;
        self.keyboard = keyboard;
        self.keyboard_layout_pending = false;
        self.mouse = self.new_mouse();
        self.returns_to = None;
        self.leaving_home = false;
        self.resume = false;
        self.move_repeat = None;
        self.block_hop = None;
        self.scroll_repeat = None;
        self.radar = None;
        self.key_repeat = None;
        self.stage = Stage::Idle;
        self.parent_menu.clear();
        self.pending = None;
        self.error = None;
        self.following = false;
        self.resting = false;
        self.elapsed = 0;
        self.source = (0, 0);
        self.destination = (0, 0);
        self.point.reset();
    }
    /// What a switch does to the scan, and anything the runtime must run
    /// for it.
    fn act(&mut self, action: Action) -> Option<Request> {
        if self.panel_away.take().is_some() && !action.opens_panel() {
            // A switch can hide the highlight just before it moves. Give
            // it a full interval without clearing a wait or changing direction.
            match self.stage {
                Stage::Menu => self.menu.reset_scan_clock(),
                Stage::Keyboard => self.keyboard.reset_scan_clock(),
                Stage::Mouse => self.mouse.reset_scan_clock(),
                _ => {}
            }
            return None;
        }
        if self.prediction_panel_open() && crate::prediction::inserting() {
            return None;
        }
        self.following = false;
        self.leaving_home = false;
        // Anything that reaches a repeating key stops it, and only an
        // explicit change of mode goes on to act.
        if self.end_key_repeat() && !action.opens_panel() {
            return None;
        }
        // During Auto select a short press can still be Hide when a hold
        // opens a panel. Let the countdown consume it and cancel the click.
        if action == Action::HidePanel && self.stage != Stage::Countdown {
            self.hide_panel();
            return None;
        }
        self.key_repeat = None;
        let target = match &action {
            Action::OpenMenu(menu) => Some(TrialTarget::Menu { menu: *menu }),
            Action::OpenCustomPanel(id) => Some(TrialTarget::Panel { id: id.clone() }),
            _ => None,
        };
        if let Some(target) = target {
            return match self.open_for_switch(&target) {
                Ok(request) => request,
                Err(error) => {
                    self.show_error(error);
                    None
                }
            };
        }
        if action == Action::OpenPoint {
            return self.open_point();
        }
        if action == Action::OpenMouse {
            if self.stage == Stage::MouseRadar {
                self.radar_back();
                return None;
            }
            if self.mouse_open() {
                return None;
            }
            return self.open_mouse(true);
        }
        if action == Action::OpenKeyboard {
            if self.keyboard_open() {
                return None;
            }
            return self.selected(Item::Keyboard);
        }
        match self.stage {
            Stage::Keyboard => {
                let output = self
                    .keyboard
                    .handle_with_context(action, crate::prediction::keyboard_input_context());
                self.set_dock(self.keyboard.dock);
                return self.keyboard_output(output);
            }
            Stage::KeyboardOpening => {}
            Stage::Mouse => {
                if let Some(key) = self.mouse.handle(action) {
                    return self.mouse_key(key);
                }
            }
            Stage::MouseMoving | Stage::MouseScrolling => {}
            Stage::MouseRadar => {
                if let Some((x, y)) = self.radar.as_mut().and_then(|radar| radar.handle(action)) {
                    self.end_radar(true);
                    return Some(Request::MouseMoveAbsolute { x, y });
                }
                return self.radar_follow();
            }
            Stage::Point | Stage::Destination => {
                if let Some(point) = self.point.handle(action) {
                    if self.stage == Stage::Destination {
                        self.destination = point;
                        self.open(Kind::ConfirmDrag);
                    } else {
                        let (target, menu) = selection_policy(
                            point,
                            self.point.config.menu_scan,
                            !self.panels.is_empty(),
                        );
                        self.source = target;
                        self.show_menu(menu);
                        self.elapsed = 0;
                        if self.point.config.auto_select_enabled {
                            self.stage = Stage::Countdown;
                        }
                    }
                }
            }
            Stage::Menu => {
                if self.error.is_some() {
                    if action == Action::Select {
                        self.error = None;
                        self.menu.restart_interval();
                    }
                    return None;
                }
                if let Some(item) = self.menu.handle(action) {
                    return self.selected(item);
                }
            }
            Stage::Countdown => {
                self.elapsed = 0;
                self.open(Kind::Actions);
            }
            Stage::Idle | Stage::Executing => {}
        }
        None
    }
}
impl Technique for Workflow {
    type Selection = Request;
    type Phase = Phase;
    fn resumes_last_mode(&self) -> bool {
        self.stage == Stage::Idle && self.resume
    }
    fn execution_failed(&mut self, message: String) {
        self.key_repeat = None;
        if self.prediction_panel_open() && self.keyboard.prediction_pending() {
            self.panel_prediction_failed(message);
            return;
        }
        if self.stage == Stage::Keyboard {
            self.pending = None;
            if self.keyboard_layout_pending {
                self.keyboard_layout_pending = false;
                self.keyboard.layout_change_failed();
            } else {
                self.keyboard.failed_because(message);
            }
            return;
        }
        // The keyboard did not open from the mouse panel, which is still there.
        let returning =
            self.stage == Stage::KeyboardOpening && self.returns_to == Some(ReturnTo::MousePanel);
        if self.mouse_open() || returning {
            // A page opened from the panel, such as More clicks, gives way to
            // the Movement page; a failure on the panel's own pages stays put.
            if self.mouse_page_open() {
                self.mouse.show_movement();
            }
            self.stage = Stage::Mouse;
            self.returns_to = None;
            self.parent_menu.clear();
            self.move_repeat = None;
            self.block_hop = None;
            self.scroll_repeat = None;
            self.radar = None;
            self.mouse.dragging = false;
            self.mouse.failed();
            self.error = None;
            let _ = message;
            return;
        }
        // Move window stays open after each move, so a window that can't be
        // moved leaves the user there, Back included, to try another place.
        if self.menu.kind == Kind::MoveWindow && self.stage == Stage::Menu {
            self.pending = None;
            self.show_error(message);
            return;
        }
        // A failure on the start page, or in a keyboard opened from it,
        // returns to it. One in Home, or in a keyboard opened from it,
        // returns to Home.
        let start = self.returns_to == Some(ReturnTo::StartPage);
        let home = self.home_open() || self.returns_to == Some(ReturnTo::Home) || self.leaving_home;
        self.returns_to = None;
        self.leaving_home = false;
        self.pending = None;
        self.following = false;
        if start {
            self.back_to_start_page();
        } else {
            self.open(if home { Kind::Home } else { Kind::Actions });
            self.parent_menu.clear();
        }
        self.show_error(message);
    }
    fn steps_back(&self, action: Action) -> bool {
        action == Action::OpenMouse
            && self.stage == Stage::MouseRadar
            && self
                .radar
                .as_ref()
                .is_some_and(crate::scan_radar::Radar::can_go_back)
    }
    fn execution_succeeded(&mut self) {
        self.leaving_home = false;
        if self.stage == Stage::KeyboardOpening {
            self.stage = Stage::Keyboard;
            let close_to = self.keyboard_close_to();
            self.keyboard.set_close_to(close_to);
            self.keyboard.opened();
        } else if self.stage == Stage::Keyboard {
            self.keyboard_layout_pending = false;
            let typed = self
                .keyboard
                .succeeded_with_context(crate::prediction::keyboard_input_context());
            // The chosen key repeats only once it has been typed.
            if self
                .key_repeat
                .as_ref()
                .is_some_and(|repeat| !repeat.running)
            {
                match self.key_repeat.as_mut() {
                    Some(repeat) if typed => repeat.running = true,
                    _ => self.key_repeat = None,
                }
            }
        } else if let Some(repeat) = self.key_repeat.as_mut() {
            // A tile's key repeats once it has been pressed, while its page
            // is still open.
            if repeat.stage == self.stage {
                repeat.running = true;
            } else {
                self.key_repeat = None;
            }
        }
    }
    fn start(&mut self) -> Option<Request> {
        if self.resume || self.point.config.start_with == crate::point_scan::StartWith::LastMode {
            let request = self.resume_mode(false);
            self.scan_menu_at_once();
            request
        } else {
            self.reset();
            self.open_home();
            self.scan_menu_at_once();
            None
        }
    }
    fn rest(&mut self) -> bool {
        self.rest_on_start_panel();
        true
    }
    fn reset(&mut self) {
        self.reset_with_keyboard(self.new_keyboard());
    }
    fn session_ended(&mut self) {
        crate::prediction::stop();
    }
    fn finished(&self) -> bool {
        self.stage == Stage::Idle
    }
    fn complete_on_selection(&self) -> bool {
        false
    }
    fn automatic(&self, _fallback: bool) -> bool {
        self.active_preferences().automatic
    }
    fn mouse_repeating(&self) -> bool {
        matches!(self.stage, Stage::MouseMoving | Stage::MouseScrolling) || self.key_repeating()
    }
    fn mouse_repeat_stop_edge(&self) -> crate::point_scan::MouseRepeatStopEdge {
        self.point.config.mouse_repeat_stop_edge
    }
    fn stop_mouse_repeat(&mut self) -> bool {
        if self.end_key_repeat() {
            return true;
        }
        if !matches!(self.stage, Stage::MouseMoving | Stage::MouseScrolling) {
            return false;
        }
        self.stage = Stage::Mouse;
        self.move_repeat = None;
        self.block_hop = None;
        self.scroll_repeat = None;
        self.pending = None;
        self.mouse.repeat_stopped();
        true
    }
    fn auto_selecting(&self) -> bool {
        self.stage == Stage::Countdown
    }
    fn panel_hidden(&self) -> bool {
        self.panel_away.is_some()
    }
    fn hides_unused_after_ms(&self) -> Option<u64> {
        // A repeating key runs until a switch stops it, so its panel stays
        // to show what is repeating.
        self.point
            .config
            .hide_panel_after_ms
            .filter(|_| self.panel_can_hide() && !self.key_repeating())
    }
    fn hide_unused_panel(&mut self) {
        if self.panel_can_hide() {
            self.panel_away = Some(OutOfTheWay::Shrunk);
        }
    }
    fn pausable(&self) -> bool {
        self.stage != Stage::Executing
    }
    fn touch(&mut self, point: (f64, f64)) -> bool {
        if !self.touchable() {
            return false;
        }
        let frame = self.frame();
        if self.panel_away.is_some() {
            // The icon has no tiles: a touch on it is the switch that
            // brings the panel back.
            let taken =
                crate::scan_panel::click_area(&frame).is_some_and(|area| area.contains(point));
            if taken {
                self.touch_waits_ms = TOUCH_WAITS_MS;
            }
            return taken;
        }
        if self.touch_waits_ms > 0 {
            return false;
        }
        let cell = match self.stage {
            Stage::Menu => self.menu.cell_at(&frame, point),
            Stage::Keyboard => self.keyboard.cell_at(&frame, point),
            _ => None,
        };
        let Some((row, column)) = cell else {
            return false;
        };
        // A repeating key, or a failure that waits for Select, takes the
        // touch as that Select: it stops or dismisses, and chooses nothing.
        let failed = match self.stage {
            Stage::Menu => self.error.is_some(),
            _ => self.keyboard.error,
        };
        if failed || self.key_repeating() {
            return true;
        }
        // Select does nothing while a suggestion is typed, so the highlight
        // stays where it is.
        if self.prediction_panel_open() && crate::prediction::inserting() {
            return false;
        }
        self.touched = match self.stage {
            Stage::Menu => self.menu.go_to(row, column),
            _ => self.keyboard.go_to(row, column),
        };
        self.touched
    }
    fn touch_ended(&mut self) {
        self.touched = false;
    }
    fn open_panel(&self) -> u64 {
        use std::hash::{Hash, Hasher};
        let mut hasher = std::collections::hash_map::DefaultHasher::new();
        std::mem::discriminant(&self.stage).hash(&mut hasher);
        std::mem::discriminant(&self.menu.kind).hash(&mut hasher);
        self.menu.custom_id.hash(&mut hasher);
        hasher.finish()
    }
    fn handle(&mut self, action: Action) -> Option<Request> {
        let rested_on = self.resting.then(|| self.open_panel());
        // Hiding the panel, or bringing it back with a switch that opens
        // nothing, is not use of it. A switch that opens the hidden panel
        // again is: scanned automatically, it starts the scan.
        let only_hides_or_shows =
            action == Action::HidePanel || (self.panel_away.is_some() && !action.opens_panel());
        let request = self.act(action);
        // A switch the waiting panel took no notice of, such as Next, or one
        // that only hid it or brought it back, leaves it resting. A touch
        // never does: it chose a tile, even one that changed the panel in
        // place and left it waiting.
        self.resting = !self.touched
            && rested_on == Some(self.open_panel())
            && (self.waits_for_select() || only_hides_or_shows);
        request
    }
    fn advance(&mut self, ms: u64) {
        match self.stage {
            Stage::Keyboard => self
                .keyboard
                .advance(ms, self.point.config.keyboard_scan.interval_ms),
            Stage::Mouse => self
                .mouse
                .advance(ms, self.point.config.mouse_scan.interval_ms),
            Stage::MouseRadar => {
                if let Some(radar) = self.radar.as_mut() {
                    radar.advance(ms);
                    if radar.exhausted() && radar.phase == crate::scan_radar::Phase::Area {
                        // Left alone while choosing an area, even inside a
                        // row, the radar gives way to the panel.
                        self.end_radar(false);
                    } else if radar.exhausted() {
                        self.radar_back();
                    } else if let Some(request) = self.radar_follow() {
                        // At most one move each tick, as the marker moves.
                        self.pending = Some(request);
                    }
                }
            }
            Stage::Point | Stage::Destination => {
                self.point.advance(ms);
                if self.point.exhausted() {
                    self.point.start();
                    if self.stage == Stage::Point {
                        // Nothing was chosen, so Select starts afresh.
                        self.resume = false;
                        self.stage = Stage::Idle;
                    } else {
                        self.restore_actions();
                        self.scan_menu_at_once();
                    }
                }
            }
            Stage::Menu if self.prediction_panel_open() && crate::prediction::inserting() => {}
            Stage::Menu => self.menu.advance(ms),
            _ => {}
        }
    }
    fn update(&mut self, ms: u64, context: UpdateContext) {
        self.touch_waits_ms = self.touch_waits_ms.saturating_sub(ms);
        if self.key_repeating() {
            if context.paused {
                self.end_key_repeat();
                return;
            }
            let (delay, interval) = (
                self.key_repeat_initial_delay_ms,
                self.key_repeat_interval_ms,
            );
            if let Some(repeat) = self.key_repeat.as_mut() {
                if !matches!(repeat.request, Request::Hold(_))
                    && repeat.timer.advance(ms, delay, interval)
                {
                    self.pending = Some(repeat.request.clone());
                }
            }
            return;
        }
        if self.stage == Stage::MouseMoving && self.block_hop.is_some() {
            // Blocks hop at the chosen block speed, or by default at the
            // mouse panel's auto scan rate. That rate is kept while the panel
            // scans manually, so blocks still hop at it then.
            let interval = match self.mouse_block_interval_ms {
                0 => self.point.config.mouse_scan.interval_ms,
                ms => u64::from(ms),
            };
            if let Some(hop) = self.block_hop.as_mut() {
                if hop.advance(ms, interval) {
                    let (dx, dy) = hop.delta();
                    self.pending = Some(Request::MouseMove { dx, dy });
                }
            }
        } else if self.stage == Stage::MouseMoving {
            let (dx, dy) = self.move_repeat.as_mut().map_or((0, 0), |repeat| {
                repeat.advance(
                    ms,
                    self.mouse_move_interval_ms,
                    self.mouse.speed_percent,
                    self.mouse_acceleration_ms,
                )
            });
            if dx != 0 || dy != 0 {
                self.pending = Some(Request::MouseMove { dx, dy });
            }
        } else if self.stage == Stage::MouseScrolling {
            if let Some(repeat) = self.scroll_repeat.as_mut() {
                if repeat.advance(ms, self.mouse_scroll_interval_ms) {
                    self.pending = Some(Request::MouseScroll { dy: repeat.dy() });
                }
            }
        } else if self.stage == Stage::Countdown {
            if !context.paused && !context.switch_held {
                self.elapsed = self
                    .elapsed
                    .saturating_add(ms)
                    .min(self.point.config.auto_select_delay_ms);
                if self.elapsed == self.point.config.auto_select_delay_ms {
                    self.pending = Some(default_click(self.source));
                    self.used();
                }
            }
        } else if self.stage == Stage::Executing {
            self.elapsed = (self.elapsed + ms).min(300);
            let t = self.elapsed as f64 / 300.0;
            let p = (
                (self.source.0 as f64 + (self.destination.0 as f64 - self.source.0 as f64) * t)
                    .round() as i32,
                (self.source.1 as f64 + (self.destination.1 as f64 - self.source.1 as f64) * t)
                    .round() as i32,
            );
            self.pending = Some(if self.elapsed == 300 {
                self.used();
                Request::DragEnd(p)
            } else {
                Request::DragMove(p)
            });
        } else if context.movement_enabled {
            self.advance(ms);
        }
    }
    fn take_selection(&mut self) -> Option<Request> {
        self.pending.take()
    }
    fn phase(&self) -> Phase {
        match self.panel_away {
            Some(OutOfTheWay::Hidden) => return Phase::Workflow(WorkflowPhase::PanelHidden),
            Some(OutOfTheWay::Shrunk) => return Phase::Workflow(WorkflowPhase::PanelShrunk),
            None => {}
        }
        match self.stage {
            Stage::KeyboardOpening => Phase::Workflow(WorkflowPhase::KeyboardOpening),
            Stage::Mouse | Stage::Menu if self.key_repeating() => {
                Phase::Workflow(WorkflowPhase::KeyboardRepeating)
            }
            Stage::Mouse => Phase::Workflow(if self.mouse.suspended() {
                WorkflowPhase::MouseSuspended
            } else {
                WorkflowPhase::Mouse
            }),
            Stage::MouseMoving => Phase::Workflow(WorkflowPhase::MouseMoving),
            Stage::MouseScrolling => Phase::Workflow(WorkflowPhase::MouseScrolling),
            Stage::MouseRadar => Phase::Workflow(WorkflowPhase::MouseRadar),
            Stage::Keyboard => Phase::Workflow(if self.key_repeating() {
                WorkflowPhase::KeyboardRepeating
            } else if self.keyboard.suspended() {
                WorkflowPhase::KeyboardSuspended
            } else {
                WorkflowPhase::Keyboard
            }),
            Stage::Idle => Phase::default(),
            Stage::Countdown => Phase::Workflow(WorkflowPhase::AutoSelecting),
            Stage::Point => Phase::Point(self.point.phase()),
            Stage::Destination => Phase::Workflow(WorkflowPhase::DragDestination),
            Stage::Executing => Phase::Workflow(WorkflowPhase::Executing),
            Stage::Menu => Phase::Workflow(if self.menu.suspended() {
                WorkflowPhase::MenuSuspended
            } else if self.menu.kind == Kind::ConfirmDrag {
                WorkflowPhase::DragConfirmation
            } else {
                WorkflowPhase::Menu
            }),
        }
    }
    fn add_progress(&self, frame: &mut Frame) {
        let preferences = self.active_preferences();
        if preferences.scan_progress && preferences.automatic {
            if let Some(remaining) = self.remaining(preferences.interval_ms) {
                frame.show_remaining(remaining, self.point.units_per_logical_pixel);
            }
        }
    }

    fn frame(&self) -> Frame {
        match self.panel_away {
            Some(OutOfTheWay::Hidden) => return Frame::default(),
            Some(OutOfTheWay::Shrunk) => return self.shrunk_frame(),
            None => {}
        }
        let panel_area = match self.stage {
            Stage::Keyboard => self.keyboard_area,
            Stage::Menu => self.menu_area(),
            _ => self.mouse_area,
        };
        let mut frame = match self.stage {
            Stage::Keyboard => self.keyboard.frame_repeating(
                self.keyboard_area,
                self.point.units_per_logical_pixel,
                match self.repeat_mark() {
                    RepeatMark::Keyboard(key) => Some(key),
                    _ => None,
                },
            ),
            Stage::Mouse | Stage::MouseMoving | Stage::MouseScrolling => self.mouse.frame(
                self.mouse_area,
                self.point.units_per_logical_pixel,
                matches!(self.stage, Stage::MouseMoving | Stage::MouseScrolling)
                    || self.key_repeating(),
            ),
            Stage::Countdown => {
                let scale = self.point.units_per_logical_pixel;
                let screen = self.point.screen;
                let width = (480.0 * scale).min(screen.width);
                Frame {
                    countdown: Some(crate::scanning::Countdown {
                        point: self.source,
                        scale,
                        permille: (self.elapsed * 1000 / self.point.config.auto_select_delay_ms)
                            as u16,
                        color: self.point.config.scanner_color,
                    }),
                    label: Some(FrameLabel {
                        text: "Press a switch for the action menu.".into(),
                        rect: Rect {
                            x: screen.x + (screen.width - width) / 2.0,
                            y: screen.y + 20.0 * scale,
                            width,
                            height: (64.0 * scale).min(screen.height),
                        },
                        scale,
                        hud: Some(crate::scanning::HudPresentation { screen, scale }),
                    }),
                    ..Frame::default()
                }
            }
            Stage::MouseRadar => self
                .radar
                .as_ref()
                .map(crate::scan_radar::Radar::frame)
                .unwrap_or_default(),
            Stage::Point | Stage::Destination => self.point.frame(),
            Stage::Menu => self.menu_frame(),
            _ => Frame::default(),
        };
        if let Some(moved) = self.avoiding() {
            crate::scan_panel::move_frame(&mut frame, moved, panel_area);
        }
        if let (Stage::Menu, Some(error)) = (&self.stage, &self.error) {
            let panel = frame
                .tiles
                .iter()
                .find(|tile| tile.is_panel_background())
                .map(|tile| tile.rect);
            frame.label = Some(self.error_label(error, panel));
        }
        let point_menu = self.stage == Stage::Menu
            && (matches!(self.menu.kind, Kind::Actions | Kind::ConfirmDrag)
                || self.chosen_point().is_some());
        if self.stage == Stage::Destination || point_menu {
            let s = self.point.units_per_logical_pixel;
            frame
                .strips
                .extend(crosshair(self.source, self.point.screen, s));
            // A docked menu is not beside the destination, so it is marked too.
            if self.stage == Stage::Menu && self.menu.kind == Kind::ConfirmDrag {
                frame
                    .strips
                    .extend(crosshair(self.destination, self.point.screen, s));
            }
            if self.stage == Stage::Destination {
                frame.label = Some(FrameLabel {
                    text: "Choose drag destination".into(),
                    hud: Some(crate::scanning::HudPresentation {
                        screen: self.point.screen,
                        scale: s,
                    }),
                    rect: Rect {
                        x: self.point.screen.x,
                        y: self.point.screen.y,
                        width: (480.0 * s).min(self.point.screen.width),
                        height: 64.0 * s,
                    },
                    scale: s,
                });
            }
        }
        // A panel draws with the colour and thickness its scanner was made
        // with. Settings applied without a restart do not remake the open
        // panel, so the current settings for the stage are applied here, to
        // panels and to point scanning alike.
        if self.touch_waits_ms > 0 {
            frame.clicks = crate::scanning::ClickArea::Absorb;
        } else if self.touchable() {
            frame.clicks = crate::scanning::ClickArea::Panel;
        }
        let preferences = self.active_preferences();
        frame.color = match (&self.stage, self.cursor_color) {
            (Stage::MouseRadar, Some(color)) => color,
            _ => preferences.color,
        };
        for tile in &mut frame.tiles {
            tile.color = frame.color;
            tile.thickness = preferences.thickness;
        }
        for sketch in frame.sketch.iter_mut().chain(&mut frame.foreground) {
            sketch.color = frame.color.rgb();
        }
        frame
    }
}
/// Four arms around a chosen point, leaving its centre clear so the exact spot
/// stays visible. Arms keep their full thickness on screen, as scan lines do, and
/// are cut short at its edges; one too short to draw is left out.
fn crosshair(point: Point, screen: Rect, s: f64) -> Vec<Rect> {
    let (x, y) = (point.0 as f64, point.1 as f64);
    let (gap, reach, t) = (4.0 * s, 16.0 * s, 2.0 * s);
    let (right, bottom) = (screen.x + screen.width, screen.y + screen.height);
    let across_x = (x - t / 2.0).clamp(screen.x, (right - t).max(screen.x));
    let across_y = (y - t / 2.0).clamp(screen.y, (bottom - t).max(screen.y));
    let horizontal = |from: f64, to: f64| {
        let from = from.max(screen.x);
        Rect {
            x: from,
            y: across_y,
            width: to.min(right) - from,
            height: t,
        }
    };
    let vertical = |from: f64, to: f64| {
        let from = from.max(screen.y);
        Rect {
            x: across_x,
            y: from,
            width: t,
            height: to.min(bottom) - from,
        }
    };
    [
        horizontal(x - reach, x - gap),
        horizontal(x + gap, x + reach),
        vertical(y - reach, y - gap),
        vertical(y + gap, y + reach),
    ]
    .into_iter()
    .filter(|arm| arm.valid())
    .collect()
}

#[cfg(test)]
mod tests;
