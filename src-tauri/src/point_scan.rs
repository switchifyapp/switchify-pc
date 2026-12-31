//! Mobile point scanning, with desktop coordinates and no OS input in the engine.
use crate::scan_tree::{Navigator, Node, Selection};
use crate::scanning::{
    Action, Frame, FrameLabel, Interval, Rect, SwitchSettings, Technique, TICK_MS,
};
use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum Mode {
    Line,
    Grid,
}
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum ControlMode {
    #[default]
    Point,
    Mouse,
}
/// What Select opens when scanning starts afresh rather than continuing after an action.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum StartWith {
    #[default]
    Home,
    LastMode,
}
/// The panel scanning opens on when it starts in Panel scanning.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum StartPanel {
    #[default]
    Mouse,
    Keyboard,
    /// Home, or a built-in menu a switch can open, opened as if chosen from Home.
    Menu(crate::scan_menu::Kind),
    /// One of the user's panels, by id, opened as if chosen from Home. Home
    /// opens instead once it is deleted.
    Custom(String),
}
impl StartPanel {
    fn validate(&self) -> Result<(), String> {
        use crate::scan_menu::Kind;
        match self {
            Self::Mouse | Self::Keyboard => Ok(()),
            // More clicks acts at a pointer a start panel does not track,
            // and choosing a display starts point scanning on it.
            Self::Menu(kind)
                if crate::builtin_panels::editable(*kind)
                    && !matches!(kind, Kind::Mouse | Kind::Displays) =>
            {
                Ok(())
            }
            Self::Menu(_) => Err("That menu cannot be a start panel.".into()),
            Self::Custom(id) => crate::panel_actions::validate_panel_id(id),
        }
    }
}
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum PredictionPosition {
    #[default]
    Above,
    Left,
    Tile,
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum KeyboardLayout {
    #[default]
    Qwerty,
    SimpleQwerty,
    CommonLetters,
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum MouseRepeatStopEdge {
    Press,
    #[default]
    Release,
}
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum RadarStart {
    #[default]
    Area,
    Pointer,
    Off,
}
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct Config {
    pub control_mode: ControlMode,
    pub start_with: StartWith,
    /// The panel Panel scanning starts on. Saved before it existed, the mouse panel.
    pub start_panel: StartPanel,
    pub mouse_repeat_stop_edge: MouseRepeatStopEdge,
    #[serde(deserialize_with = "crate::scan_preferences::deserialize_preferences")]
    pub scan_preferences: crate::scan_preferences::Preferences,
    pub word_prediction: bool,
    pub prediction_position: PredictionPosition,
    pub keyboard_layout: KeyboardLayout,
    /// Shows a line of digits above the letters on the keyboard.
    pub keyboard_number_line: bool,
    pub keyboard_wait_after_typing: bool,
    /// Moves the keyboard or mouse panel away while the pointer is over it.
    pub panel_avoids_pointer: bool,
    #[serde(deserialize_with = "crate::scan_preferences::deserialize_scanner_color")]
    pub scanner_color: crate::scanning::ScannerColor,
    pub mode: Mode,
    pub automatic: bool,
    pub speed: usize,
    /// The radar's speed on the same scale. `None`, as saved before it
    /// existed, follows `speed`.
    pub radar_speed: Option<usize>,
    pub radar_start: RadarStart,
    pub grid_size: usize,
    pub block_interval_ms: u64,
    pub auto_select_enabled: bool,
    pub auto_select_delay_ms: u64,
    pub select_key: String,
    pub next_key: String,
    pub back_key: String,
    pub pause_key: String,
}
impl Default for Config {
    fn default() -> Self {
        Self {
            control_mode: ControlMode::Point,
            start_with: StartWith::Home,
            start_panel: StartPanel::Mouse,
            mouse_repeat_stop_edge: MouseRepeatStopEdge::Release,
            scan_preferences: Default::default(),
            word_prediction: true,
            prediction_position: PredictionPosition::default(),
            keyboard_layout: KeyboardLayout::Qwerty,
            keyboard_number_line: false,
            keyboard_wait_after_typing: false,
            panel_avoids_pointer: false,
            scanner_color: Default::default(),
            mode: Mode::Line,
            automatic: true,
            speed: 2,
            radar_speed: None,
            radar_start: RadarStart::default(),
            grid_size: 4,
            block_interval_ms: 1000,
            auto_select_enabled: false,
            auto_select_delay_ms: 1000,
            select_key: "Space".into(),
            next_key: "Enter".into(),
            back_key: "Backspace".into(),
            pause_key: "F8".into(),
        }
    }
}
/// Each scanner, as a sentence names it, in the order the Scanning page
/// shows their cards.
const SCANNERS: [(crate::scan_preferences::Area, &str); 4] = [
    (crate::scan_preferences::Area::Point, "point scanning"),
    (crate::scan_preferences::Area::Mouse, "the mouse panel"),
    (crate::scan_preferences::Area::Menu, "menus"),
    (crate::scan_preferences::Area::Keyboard, "the keyboard"),
];
impl Config {
    /// The scanners set to manual, by name.
    fn manual_scanners(&self) -> Vec<&'static str> {
        SCANNERS
            .into_iter()
            .filter(|(area, _)| !self.resolved(*area).automatic)
            .map(|(_, name)| name)
            .collect()
    }
    /// The manual scanners as one phrase. `None` when no scanner is manual.
    fn manual_scanners_named(&self) -> Option<String> {
        let manual = self.manual_scanners();
        let (last, rest) = manual.split_last()?;
        Some(if manual.len() == SCANNERS.len() {
            "every part".to_owned()
        } else if rest.is_empty() {
            (*last).to_owned()
        } else {
            format!("{} and {last}", rest.join(", "))
        })
    }
    /// Why scanning stays off while the switches lack Next or Previous. One
    /// manual scanner stops every scanner, so the message says which ones
    /// need those switches. `None` when no scanner is manual.
    pub fn manual_scanning_blocked(&self) -> Option<String> {
        let named = self.manual_scanners_named()?;
        Some(format!(
            "Manual scanning is on for {named}. Scanning starts once switches cover Select, Next and Previous."
        ))
    }
    /// The same for a session started from a phone, which uses the switches
    /// chosen on the phone and not all of this computer's. It states the
    /// need and promises no start: only the phone starts a session.
    pub fn phone_scanning_blocked(&self) -> Option<String> {
        let named = self.manual_scanners_named()?;
        Some(format!(
            "Manual scanning is on for {named}. PC Switches on Android needs the switches chosen there to cover Select, Next and Previous."
        ))
    }
    pub fn switches(&self) -> SwitchSettings {
        SwitchSettings {
            automatic: self.manual_scanners().is_empty(),
            select_key: self.select_key.clone(),
            next_key: self.next_key.clone(),
            back_key: self.back_key.clone(),
            pause_key: self.pause_key.clone(),
        }
    }
    pub fn resolved(
        &self,
        area: crate::scan_preferences::Area,
    ) -> crate::scan_preferences::Resolved {
        let mut resolved = self.scan_preferences.resolve(
            area,
            self.automatic,
            self.block_interval_ms,
            self.scanner_color,
        );
        if area == crate::scan_preferences::Area::Mouse
            && self.scan_preferences.mouse.automatic.is_none()
        {
            resolved.automatic = self
                .resolved(crate::scan_preferences::Area::Keyboard)
                .automatic;
        }
        // Saved before the choice existed for every scanner. It stands
        // until the keyboard is given a choice of its own, or every scanner
        // is given one other than standard.
        if area == crate::scan_preferences::Area::Keyboard
            && self.keyboard_wait_after_typing
            && self.scan_preferences.keyboard.next_scan.is_none()
            && resolved.next_scan == crate::scan_preferences::NextScan::Standard
        {
            resolved.next_scan = crate::scan_preferences::NextScan::Wait;
        }
        resolved
    }
    /// The panel Panel scanning starts on stays on screen between scans.
    pub fn keeps_panel_on_screen(&self) -> bool {
        self.scan_preferences.keep_panel_on_screen
    }
    pub fn point(&self) -> PointSettings {
        // A panel kept on screen is what every scan starts on, whichever
        // mode was used last and whatever Select would otherwise open.
        let (control_mode, start_with) = if self.keeps_panel_on_screen() {
            (ControlMode::Mouse, StartWith::LastMode)
        } else {
            (self.control_mode, self.start_with)
        };
        PointSettings {
            control_mode,
            start_with,
            keeps_panel: self.keeps_panel_on_screen(),
            start_panel: self.start_panel.clone(),
            mouse_repeat_stop_edge: self.mouse_repeat_stop_edge,
            scan: self.resolved(crate::scan_preferences::Area::Point),
            menu_scan: self.resolved(crate::scan_preferences::Area::Menu),
            keyboard_scan: self.resolved(crate::scan_preferences::Area::Keyboard),
            mouse_scan: self.resolved(crate::scan_preferences::Area::Mouse),
            word_prediction: self.word_prediction,
            prediction_position: self.prediction_position,
            keyboard_layout: self.keyboard_layout,
            keyboard_number_line: self.keyboard_number_line,
            panel_avoids_pointer: self.panel_avoids_pointer,
            hide_panel_after_ms: self.scan_preferences.unused_panel_hides_after_ms(),
            touch_panels: self.scan_preferences.touch_panels,
            scanner_color: self.resolved(crate::scan_preferences::Area::Point).color,
            mode: self.mode,
            speed: self.speed,
            radar_speed: self.radar_speed.unwrap_or(self.speed),
            radar_start: self.radar_start,
            grid_size: self.grid_size,
            block_interval_ms: self
                .resolved(crate::scan_preferences::Area::Point)
                .interval_ms,
            auto_select_enabled: self.auto_select_enabled,
            auto_select_delay_ms: self.auto_select_delay_ms,
        }
    }
    pub fn validate(&self) -> Result<(), String> {
        self.switches().validate()?;
        self.start_panel.validate()?;
        self.point().validate()
    }
}
#[derive(Clone)]
pub struct PointSettings {
    pub control_mode: ControlMode,
    pub start_with: StartWith,
    /// The start panel stays on screen between scans.
    pub keeps_panel: bool,
    pub start_panel: StartPanel,
    pub mouse_repeat_stop_edge: MouseRepeatStopEdge,
    pub scan: crate::scan_preferences::Resolved,
    pub menu_scan: crate::scan_preferences::Resolved,
    pub keyboard_scan: crate::scan_preferences::Resolved,
    pub mouse_scan: crate::scan_preferences::Resolved,
    pub word_prediction: bool,
    pub prediction_position: PredictionPosition,
    pub keyboard_layout: KeyboardLayout,
    /// Shows a line of digits above the letters on the keyboard.
    pub keyboard_number_line: bool,
    pub panel_avoids_pointer: bool,
    /// How long an open panel goes without a switch before it shrinks, if it does.
    pub hide_panel_after_ms: Option<u64>,
    /// A click or touch on a tile of a menu or the keyboard chooses it.
    pub touch_panels: bool,
    pub scanner_color: crate::scanning::ScannerColor,
    pub mode: Mode,
    pub speed: usize,
    pub radar_speed: usize,
    pub radar_start: RadarStart,
    pub grid_size: usize,
    pub block_interval_ms: u64,
    pub auto_select_enabled: bool,
    pub auto_select_delay_ms: u64,
}
impl PointSettings {
    fn validate(&self) -> Result<(), String> {
        if self.speed > 4
            || self.radar_speed > 4
            || !(2..=10).contains(&self.grid_size)
            || !crate::timing::SCAN_RATE.within(self.block_interval_ms)
            || !crate::timing::AUTO_SELECT_DELAY.contains_u64(self.auto_select_delay_ms)
        {
            return Err("Point scan speed, grid size, or interval is invalid.".into());
        }
        Ok(())
    }
}
#[derive(Debug, Clone, Copy, PartialEq, Default, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum Phase {
    #[default]
    Idle,
    Row,
    Cell,
    RowEscape,
    X,
    Y,
}
pub struct Engine {
    pub config: PointSettings,
    pub screen: Rect,
    pub region: Rect,
    pub phase: Phase,
    pub x: f64,
    pub y: f64,
    grid: Navigator<(usize, usize)>,
    pub units_per_logical_pixel: f64,
    direction: f64,
    block_elapsed: Interval,
    /// Full automatic passes of the current phase since it began.
    cycles: usize,
}
impl Engine {
    pub fn new(
        config: PointSettings,
        screen: Rect,
        units_per_logical_pixel: f64,
    ) -> Result<Self, String> {
        config.validate()?;
        if !screen.valid() || !units_per_logical_pixel.is_finite() || units_per_logical_pixel <= 0.0
        {
            return Err("The scanning display has invalid geometry.".into());
        }
        let grid = Navigator::new(
            (0..config.grid_size)
                .map(|row| {
                    Node::Branch(
                        (0..config.grid_size)
                            .map(|cell| Node::Leaf((row, cell)))
                            .collect(),
                    )
                })
                .collect(),
        );
        Ok(Self {
            config,
            screen,
            region: screen,
            phase: Phase::Idle,
            x: screen.x,
            y: screen.y,
            grid,
            direction: 1.0,
            block_elapsed: Interval::default(),
            cycles: 0,
            units_per_logical_pixel,
        })
    }
    fn initial_direction(&self) -> f64 {
        if self.config.scan.direction == crate::scan_preferences::Direction::Forward {
            1.0
        } else {
            -1.0
        }
    }
    fn reset_line_origin(&mut self) {
        self.x = self.region.x;
        self.y = self.region.y;
        if self.initial_direction() < 0.0 {
            self.x += self.region.width - 1.0;
            self.y += self.region.height - 1.0;
        }
    }
    pub fn reset(&mut self) {
        self.phase = Phase::Idle;
        self.region = self.screen;
        self.reset_line_origin();
        self.grid.reset();
        if self.initial_direction() < 0.0 {
            self.grid.start_at_end();
        }
        self.direction = self.initial_direction();
        self.block_elapsed.reset();
        self.cycles = 0;
    }
    fn select_action(&mut self, action: Action) -> Option<(i32, i32)> {
        match action {
            Action::Select => {
                self.block_elapsed.reset();
                self.cycles = 0;
                match self.phase {
                    Phase::Row | Phase::Cell | Phase::RowEscape => {
                        match self.grid.select() {
                            Selection::Leaf(_) => {
                                self.region = self.cell_rect();
                                self.reset_line_origin();
                                self.phase = Phase::X;
                            }
                            Selection::Entered => {
                                if self.initial_direction() < 0.0 {
                                    self.grid.start_at_end();
                                }
                                self.sync_grid_phase();
                            }
                            Selection::Escaped => self.sync_grid_phase(),
                            Selection::None => {}
                        }
                        self.direction = self.initial_direction();
                    }
                    Phase::X => {
                        self.phase = Phase::Y;
                        self.direction = self.initial_direction();
                    }
                    Phase::Y => {
                        let point = (
                            self.x
                                .round()
                                .clamp(self.region.x, self.region.x + self.region.width - 1.0)
                                as i32,
                            self.y
                                .round()
                                .clamp(self.region.y, self.region.y + self.region.height - 1.0)
                                as i32,
                        );
                        return Some(point);
                    }
                    Phase::Idle => {}
                }
            }
            Action::Next | Action::Back => {
                self.block_elapsed.reset();
                self.direction = if action == Action::Next { 1.0 } else { -1.0 };
                // A line scanned by hand moves only on these, so each press
                // takes a step of its own. In automatic scanning the line is
                // already sweeping, and a press turns it and nudges it on.
                let distance = if self.config.scan.automatic {
                    self.sweep_distance(TICK_MS)
                } else {
                    self.manual_step()
                };
                self.step(distance);
            }
            Action::Reverse => self.direction = -self.direction,
            Action::Pause
            | Action::HidePanel
            | Action::Stop
            | Action::Cancel
            | Action::OpenKeyboard
            | Action::OpenPoint
            | Action::OpenMouse
            | Action::OpenMenu(_)
            | Action::OpenCustomPanel(_)
            | Action::ToggleMouseBlocks
            | Action::ToggleAutoSelect
            | Action::ClickAtPointer => {}
        }
        None
    }
    pub fn block_remaining(&self) -> Option<crate::scanning::ScanProgress> {
        matches!(self.phase, Phase::Row | Phase::Cell | Phase::RowEscape).then(|| {
            crate::scanning::ScanProgress {
                remaining: self.block_elapsed.remaining(self.config.block_interval_ms),
                axis: if self.phase == Phase::Row {
                    crate::scanning::ScanAxis::Vertical
                } else {
                    crate::scanning::ScanAxis::Horizontal
                },
                forward: self.direction > 0.0,
            }
        })
    }
    fn advance_time(&mut self, elapsed_ms: u64) {
        if matches!(self.phase, Phase::Row | Phase::Cell | Phase::RowEscape)
            && !self
                .block_elapsed
                .elapsed(elapsed_ms, self.config.block_interval_ms)
        {
            return;
        }
        if self.step(self.sweep_distance(elapsed_ms)) {
            self.cycles += 1;
        }
    }
    /// How far Next or Previous moves the line being scanned by hand. A step
    /// longer than the span would wrap straight back to the edge it left and
    /// leave the line stuck there, so a step is at most a quarter of the span.
    /// That shortens the faster speeds in any small grid cell, which keeps
    /// three stops inside it. The floor keeps a step moving forward in a span
    /// too short to divide.
    fn manual_step(&self) -> f64 {
        let length = if self.phase == Phase::Y {
            self.region.height
        } else {
            self.region.width
        };
        (MANUAL_LINE_STEPS[self.config.speed] * self.units_per_logical_pixel)
            .min((length - 1.0) / MANUAL_STEPS_ACROSS)
            .max(1.0)
    }
    /// How far a line sweeps in `elapsed_ms` at the line speed.
    fn sweep_distance(&self, elapsed_ms: u64) -> f64 {
        (LINE_SPEEDS[self.config.speed] * self.units_per_logical_pixel * elapsed_ms as f64 / 1000.0)
            .max(1.0)
    }
    /// Moves the current phase, a line by `amount`, and reports whether it
    /// wrapped past an edge. Manual Next and Back call this too, but only
    /// automatic passes count towards the cycle limit: a user who is
    /// stepping is not unattended.
    fn step(&mut self, amount: f64) -> bool {
        let forward = self.direction > 0.0;
        match self.phase {
            Phase::Row | Phase::Cell | Phase::RowEscape => {
                let wrapped = self.grid.step(forward);
                self.sync_grid_phase();
                wrapped
            }
            Phase::X => {
                let (x, wrapped) = advance(
                    self.x,
                    self.region.x,
                    self.region.width,
                    self.direction * amount,
                );
                self.x = x;
                wrapped
            }
            Phase::Y => {
                let (y, wrapped) = advance(
                    self.y,
                    self.region.y,
                    self.region.height,
                    self.direction * amount,
                );
                self.y = y;
                wrapped
            }
            Phase::Idle => false,
        }
    }
    fn sync_grid_phase(&mut self) {
        self.phase = if self.grid.escaping() {
            Phase::RowEscape
        } else if self.grid.path().is_empty() {
            Phase::Row
        } else {
            Phase::Cell
        };
    }
    pub fn row_rect(&self) -> Rect {
        Rect {
            x: self.screen.x,
            y: self.screen.y
                + self.screen.height
                    * self
                        .grid
                        .path()
                        .first()
                        .copied()
                        .unwrap_or(self.grid.index()) as f64
                    / self.config.grid_size as f64,
            width: self.screen.width,
            height: self.screen.height / self.config.grid_size as f64,
        }
    }
    pub fn cell_rect(&self) -> Rect {
        let row = self.row_rect();
        Rect {
            x: row.x + row.width * self.grid.index() as f64 / self.config.grid_size as f64,
            width: row.width / self.config.grid_size as f64,
            ..row
        }
    }
    /// Thin rectangles let both native hosts render without a full-screen bitmap.
    pub fn lines(&self) -> Vec<Rect> {
        let t = 2.0 * self.units_per_logical_pixel * self.config.scan.thickness.scale();
        let mut result = vec![];
        match self.phase {
            Phase::Idle => return result,
            Phase::Row | Phase::Cell | Phase::RowEscape => {
                let n = self.config.grid_size as f64;
                for i in 0..=self.config.grid_size {
                    result.push(Rect {
                        x: (self.screen.x + self.screen.width * i as f64 / n)
                            .min(self.screen.x + self.screen.width - t),
                        y: self.screen.y,
                        width: t,
                        height: self.screen.height,
                    });
                    result.push(Rect {
                        x: self.screen.x,
                        y: (self.screen.y + self.screen.height * i as f64 / n)
                            .min(self.screen.y + self.screen.height - t),
                        width: self.screen.width,
                        height: t,
                    });
                }
                let r = if matches!(self.phase, Phase::Row | Phase::RowEscape) {
                    self.row_rect()
                } else {
                    self.cell_rect()
                };
                result.extend(outline(r, t * 2.0));
            }
            Phase::X | Phase::Y => {
                if self.config.mode == Mode::Grid {
                    result.extend(outline(self.region, t));
                }
                result.push(Rect {
                    x: self.x.min(self.region.x + self.region.width - t),
                    y: self.region.y,
                    width: t,
                    height: self.region.height,
                });
                if self.phase == Phase::Y {
                    result.push(Rect {
                        x: self.region.x,
                        y: self.y.min(self.region.y + self.region.height - t),
                        width: self.region.width,
                        height: t,
                    });
                }
            }
        }
        result
    }
}
pub(crate) fn outline(r: Rect, t: f64) -> [Rect; 4] {
    let t = t.min(r.width).min(r.height);
    [
        Rect { height: t, ..r },
        Rect {
            y: r.y + r.height - t,
            height: t,
            ..r
        },
        Rect { width: t, ..r },
        Rect {
            x: r.x + r.width - t,
            width: t,
            ..r
        },
    ]
}
/// How far a sweeping line travels in a second at each line speed, in logical
/// pixels. Radar's beam is timed on the same scale.
pub(crate) const LINE_SPEEDS: [f64; 5] = [45.0, 75.0, 120.0, 180.0, 270.0];
/// How far Next or Previous moves a line scanned by hand at each line speed,
/// in logical pixels. A line lands only on whole steps from the edge it left,
/// so the slowest step is short enough to stop on a small target, and the
/// fastest crosses a wide display in a few dozen presses.
const MANUAL_LINE_STEPS: [f64; 5] = [5.0, 10.0, 20.0, 30.0, 40.0];
/// A manual step is at most the span it crosses divided by this, which leaves
/// three stops inside a short span.
const MANUAL_STEPS_ACROSS: f64 = 4.0;
/// Moves along one axis and reports whether the move wrapped past an edge. The
/// flag comes from the overflow itself, so a step of exactly the region's
/// length still counts as a completed pass even though it lands where it began.
fn advance(value: f64, start: f64, length: f64, delta: f64) -> (f64, bool) {
    let next = value + delta;
    if next > start + length - 1.0 {
        (start, true)
    } else if next < start {
        (start + length - 1.0, true)
    } else {
        (next, false)
    }
}

impl Technique for Engine {
    type Selection = (i32, i32);
    type Phase = Phase;
    fn start(&mut self) -> Option<Self::Selection> {
        self.reset();
        self.phase = if self.config.mode == Mode::Grid {
            Phase::Row
        } else {
            Phase::X
        };
        None
    }
    fn advance(&mut self, ms: u64) {
        self.advance_time(ms);
    }
    fn handle(&mut self, action: Action) -> Option<Self::Selection> {
        self.select_action(action)
    }
    fn reset(&mut self) {
        Engine::reset(self);
    }
    fn frame(&self) -> Frame {
        let mut strips = self.lines();
        let mut grid = vec![];
        let mut fills = vec![];
        if matches!(self.phase, Phase::Row | Phase::Cell | Phase::RowEscape) {
            grid.extend(strips.drain(..2 * (self.config.grid_size + 1)));
            fills.push(if self.phase == Phase::Cell {
                self.cell_rect()
            } else {
                self.row_rect()
            });
        }
        Frame {
            clicks: Default::default(),
            color: self.config.scanner_color,
            fills,
            grid,
            strips,
            tiles: vec![],
            countdown: None,
            sketch: None,
            foreground: None,
            label: (self.phase == Phase::RowEscape).then(|| {
                let scale = self.units_per_logical_pixel;
                let width = (360.0 * scale).min(self.screen.width);
                let height = (64.0 * scale).min(self.screen.height);
                FrameLabel {
                    text: "Back to rows".into(),
                    hud: Some(crate::scanning::HudPresentation {
                        screen: self.screen,
                        scale,
                    }),
                    rect: Rect {
                        x: self.screen.x + (self.screen.width - width) / 2.0,
                        y: (self.row_rect().y + 8.0 * scale)
                            .min(self.screen.y + self.screen.height - height),
                        width,
                        height,
                    },
                    scale,
                }
            }),
        }
    }
    fn phase(&self) -> Phase {
        self.phase
    }
    fn exhausted(&self) -> bool {
        self.config.scan.exhausted(self.cycles)
    }
}

#[cfg(test)]
mod tests {

    #[test]
    fn prediction_positions_round_trip() {
        for (name, position) in [
            ("above", PredictionPosition::Above),
            ("left", PredictionPosition::Left),
            ("tile", PredictionPosition::Tile),
        ] {
            let config: Config =
                serde_json::from_value(serde_json::json!({"predictionPosition": name})).unwrap();
            assert_eq!(config.prediction_position, position);
            assert_eq!(
                serde_json::to_value(config).unwrap()["predictionPosition"],
                name
            );
        }
    }

    #[test]
    fn settings_saved_with_retired_prediction_options_still_load() {
        // Nearby-key and abbreviation suggestions, and the compatibility-only
        // enhanced setting, belonged to the built-in predictor TextSlinger
        // replaced, and the larger model's choice went with that model.
        // Settings saved with them load, keep everything else, and no longer
        // write them.
        let legacy: Config = serde_json::from_str(
            r#"{"wordPrediction":false,"nearbyKeyPredictions":true,"abbreviationPredictions":true,"enhancedWordPrediction":true,"largerPredictionModel":"ask","keyboardLayout":"commonLetters"}"#,
        )
        .unwrap();
        assert!(!legacy.word_prediction);
        assert_eq!(legacy.prediction_position, PredictionPosition::Above);
        assert_eq!(legacy.keyboard_layout, KeyboardLayout::CommonLetters);
        let saved = serde_json::to_value(&legacy).unwrap();
        for retired in [
            "nearbyKeyPredictions",
            "abbreviationPredictions",
            "enhancedWordPrediction",
            "largerPredictionModel",
        ] {
            assert!(saved.get(retired).is_none(), "{retired} is no longer saved");
        }
        assert_eq!(saved["wordPrediction"], false);
    }

    #[test]
    fn auto_scan_interval_bounds_and_legacy_values_roundtrip() {
        for interval in [100, 200, 250, 750, 1000, 10000] {
            let mut config = super::Config {
                block_interval_ms: interval,
                ..Default::default()
            };
            config.scan_preferences.point.interval_ms = Some(interval);
            config.scan_preferences.menu.interval_ms = Some(interval);
            config.scan_preferences.keyboard.interval_ms = Some(interval);
            config.validate().unwrap();
            let restored: super::Config =
                serde_json::from_str(&serde_json::to_string(&config).unwrap()).unwrap();
            for area in [
                crate::scan_preferences::Area::Point,
                crate::scan_preferences::Area::Menu,
                crate::scan_preferences::Area::Keyboard,
            ] {
                assert_eq!(restored.resolved(area).interval_ms, interval);
            }
        }
        for interval in [0, 99, 10001, u64::MAX] {
            assert!(super::Config {
                block_interval_ms: interval,
                ..Default::default()
            }
            .validate()
            .is_err());
        }
    }

    #[test]
    fn the_message_for_missing_switches_names_only_the_scanners_set_to_manual() {
        const STARTS: &str = "Scanning starts once switches cover Select, Next and Previous.";
        let mut config = Config::default();
        // Nothing is manual, so nothing needs Next or Previous.
        assert!(config.switches().automatic);
        assert_eq!(config.manual_scanning_blocked(), None);

        // The mouse panel scans as the keyboard does until it has a choice of
        // its own, so it is named with the keyboard.
        config.scan_preferences.keyboard.automatic = Some(false);
        assert!(!config.switches().automatic);
        assert_eq!(
            config.manual_scanning_blocked(),
            Some(format!(
                "Manual scanning is on for the mouse panel and the keyboard. {STARTS}"
            ))
        );

        config.scan_preferences.mouse.automatic = Some(true);
        assert!(!config.switches().automatic);
        assert_eq!(
            config.manual_scanning_blocked(),
            Some(format!("Manual scanning is on for the keyboard. {STARTS}"))
        );

        config.scan_preferences.point.automatic = Some(false);
        config.scan_preferences.mouse.automatic = Some(false);
        assert_eq!(
            config.manual_scanning_blocked(),
            Some(format!(
                "Manual scanning is on for point scanning, the mouse panel and the keyboard. {STARTS}"
            ))
        );

        // With every scanner manual there is no part to single out.
        let every_part = Some(format!("Manual scanning is on for every part. {STARTS}"));
        config.scan_preferences.menu.automatic = Some(false);
        assert!(!config.switches().automatic);
        assert_eq!(config.manual_scanning_blocked(), every_part);
        let mut shared = Config {
            automatic: false,
            ..Config::default()
        };
        assert!(!shared.switches().automatic);
        assert_eq!(shared.manual_scanning_blocked(), every_part);

        // A scanner set back to automatic is the one left out.
        shared.scan_preferences.menu.automatic = Some(true);
        assert_eq!(
            shared.manual_scanning_blocked(),
            Some(format!(
                "Manual scanning is on for point scanning, the mouse panel and the keyboard. {STARTS}"
            ))
        );
    }

    #[test]
    fn the_message_for_a_phone_names_the_same_scanners_and_the_switches_chosen_there() {
        const NEEDS: &str =
            "PC Switches on Android needs the switches chosen there to cover Select, Next and Previous.";
        let mut config = Config::default();
        assert_eq!(config.phone_scanning_blocked(), None);

        config.scan_preferences.menu.automatic = Some(false);
        assert_eq!(
            config.phone_scanning_blocked(),
            Some(format!("Manual scanning is on for menus. {NEEDS}"))
        );

        config.scan_preferences.keyboard.automatic = Some(false);
        assert_eq!(
            config.phone_scanning_blocked(),
            Some(format!(
                "Manual scanning is on for the mouse panel, menus and the keyboard. {NEEDS}"
            ))
        );

        config.scan_preferences.point.automatic = Some(false);
        assert_eq!(
            config.phone_scanning_blocked(),
            Some(format!("Manual scanning is on for every part. {NEEDS}"))
        );
    }

    use super::*;
    use crate::scanning::Session;
    fn engine(config: Config) -> Session<Engine> {
        Session::new(
            Engine::new(
                config.point(),
                Rect {
                    x: -1000.0,
                    y: 50.0,
                    width: 999.0,
                    height: 701.0,
                },
                1.0,
            )
            .unwrap(),
            config.automatic,
        )
    }
    fn grid() -> Session<Engine> {
        engine(Config {
            mode: Mode::Grid,
            grid_size: 2,
            block_interval_ms: 250,
            ..Config::default()
        })
    }
    #[test]
    fn saved_wait_after_typing_becomes_the_keyboard_choice() {
        use crate::scan_preferences::{Area, NextScan, StartFrom};
        let saved: Config = serde_json::from_str(r#"{"keyboardWaitAfterTyping":true}"#).unwrap();
        assert_eq!(saved.resolved(Area::Keyboard).next_scan, NextScan::Wait);
        assert_eq!(
            saved.resolved(Area::Keyboard).start_from,
            StartFrom::Standard
        );
        let standard: Config = serde_json::from_str(
            r#"{"keyboardWaitAfterTyping":true,"scanPreferences":{"keyboard":{"nextScan":"standard"}}}"#,
        )
        .unwrap();
        assert_eq!(
            standard.resolved(Area::Keyboard).next_scan,
            NextScan::Standard
        );
        for area in [Area::Point, Area::Menu, Area::Mouse] {
            assert_eq!(saved.resolved(area).next_scan, NextScan::Standard);
        }
        // A choice made since then is kept.
        let chosen: Config = serde_json::from_str(
            r#"{"keyboardWaitAfterTyping":true,"scanPreferences":{"keyboard":{"nextScan":"automatic"}}}"#,
        )
        .unwrap();
        assert_eq!(
            chosen.resolved(Area::Keyboard).next_scan,
            NextScan::Automatic
        );
        let shared: Config = serde_json::from_str(
            r#"{"keyboardWaitAfterTyping":true,"scanPreferences":{"nextScan":"automatic"}}"#,
        )
        .unwrap();
        assert_eq!(
            shared.resolved(Area::Keyboard).next_scan,
            NextScan::Automatic
        );
    }
    #[test]
    fn an_unknown_choice_keeps_every_other_scan_setting() {
        let saved: Config = serde_json::from_str(
            r#"{"gridSize":7,"scanPreferences":{"passLimit":5,"nextScan":"sometimes"}}"#,
        )
        .unwrap();
        saved.validate().unwrap();
        assert_eq!(saved.grid_size, 7);
        assert_eq!(saved.scan_preferences.pass_limit, 5);
    }
    #[test]
    fn radar_speed_follows_line_speed_until_chosen() {
        let legacy: Config = serde_json::from_str(r#"{"speed":4}"#).unwrap();
        assert_eq!(legacy.radar_speed, None);
        assert_eq!(legacy.point().radar_speed, 4);
        for radar_speed in [None, Some(0), Some(4)] {
            let config = Config {
                speed: 1,
                radar_speed,
                ..Default::default()
            };
            let restored: Config =
                serde_json::from_value(serde_json::to_value(&config).unwrap()).unwrap();
            assert_eq!(restored, config);
            assert_eq!(restored.point().radar_speed, radar_speed.unwrap_or(1));
            assert_eq!(restored.point().speed, 1);
            assert!(restored.validate().is_ok());
        }
        let too_fast = Config {
            radar_speed: Some(5),
            ..Default::default()
        };
        assert!(too_fast.validate().is_err());
    }
    #[test]
    fn auto_select_delays_are_bounded_and_round_trip() {
        for delay in [100, 500, 1000, 100_000] {
            let config = Config {
                auto_select_enabled: true,
                auto_select_delay_ms: delay,
                ..Config::default()
            };
            config.validate().unwrap();
            let restored: Config =
                serde_json::from_value(serde_json::to_value(&config).unwrap()).unwrap();
            assert_eq!(restored, config);
        }
        for delay in [0, 99, 101, 100_100, u64::MAX] {
            assert!(Config {
                auto_select_delay_ms: delay,
                ..Config::default()
            }
            .validate()
            .is_err());
        }
    }
    #[test]
    fn grid_highlights_fill_only_the_current_target_then_clear_for_lines() {
        for scale in [1.0, 2.0] {
            let config = Config {
                mode: Mode::Grid,
                scanner_color: crate::scanning::ScannerColor::Green,
                ..Config::default()
            };
            let mut e = Engine::new(
                config.point(),
                Rect {
                    x: -1200.0,
                    y: -300.0,
                    width: 1200.0,
                    height: 900.0,
                },
                scale,
            )
            .unwrap();
            e.start();
            let row = e.frame();
            assert_eq!(row.fills, vec![e.row_rect()]);
            assert_eq!(row.color, crate::scanning::ScannerColor::Green);
            assert_eq!(row.rectangles()[0].opacity, 64);
            assert_eq!(row.rectangles()[0].role, crate::scanning::VisualRole::Fill);
            assert!(!row.grid.is_empty());
            e.handle(Action::Select);
            assert_eq!(e.frame().fills, vec![e.cell_rect()]);
            e.handle(Action::Select);
            assert!(e.frame().fills.is_empty());
            assert!(e.frame().grid.is_empty());
            assert!(!e.frame().strips.is_empty());
            e.reset();
            assert!(e.frame().rectangles().is_empty());
        }
    }
    #[test]
    fn scanner_colours_round_trip_and_reject_unknown_values() {
        use crate::scanning::ScannerColor::*;
        for color in [Red, Green, Blue, Yellow] {
            let config = Config {
                scanner_color: color,
                ..Config::default()
            };
            let saved = serde_json::to_string(&config).unwrap();
            assert_eq!(serde_json::from_str::<Config>(&saved).unwrap(), config);
        }
        assert!(serde_json::from_str::<Config>(r#"{"scannerColor":"unknown"}"#).is_err());
    }
    #[test]
    fn legacy_white_scanning_settings_load_as_blue_without_affecting_cursor_white() {
        use crate::{scan_preferences::Area, scanning::ScannerColor};
        let config: Config = serde_json::from_value(serde_json::json!({
            "scannerColor": "white", "speed": 4,
            "scanPreferences": {
                "point": {"color": "white", "intervalMs": 1500},
                "menu": {"color": "white"},
                "keyboard": {"color": "white"},
                "mouse": {"color": "white"}
            }
        }))
        .unwrap();
        assert_eq!(config.scanner_color, ScannerColor::Blue);
        assert_eq!(config.speed, 4);
        assert_eq!(config.resolved(Area::Point).interval_ms, 1500);
        let saved = serde_json::to_value(&config).unwrap();
        assert_eq!(saved["scannerColor"], "blue");
        for (area, name) in [
            (Area::Point, "point"),
            (Area::Menu, "menu"),
            (Area::Keyboard, "keyboard"),
            (Area::Mouse, "mouse"),
        ] {
            assert_eq!(config.resolved(area).color, ScannerColor::Blue);
            assert_eq!(saved["scanPreferences"][name]["color"], "blue");
        }
        let inherited: Config = serde_json::from_value(serde_json::json!({
            "scannerColor": "white", "scanPreferences": {"keyboard": {"color": null}}
        }))
        .unwrap();
        assert_eq!(inherited.scan_preferences.keyboard.color, None);
        assert_eq!(inherited.resolved(Area::Keyboard).color, ScannerColor::Blue);
        assert_eq!(
            ScannerColor::from_cursor_overlay("white"),
            ScannerColor::White
        );
        assert_eq!(ScannerColor::from_cursor_overlay("white").rgb(), [255; 3]);
    }
    #[test]
    fn manual_entry_into_escape_discards_partial_interval() {
        for action in [Action::Next, Action::Back] {
            let mut e = grid();
            e.action(Action::Select);
            e.action(Action::Select);
            if action == Action::Next {
                e.action(Action::Next);
            }
            e.tick(249, false);
            e.action(action);
            assert_eq!(e.technique.phase, Phase::RowEscape);
            e.tick(1, false);
            assert_eq!(e.technique.phase, Phase::RowEscape);
            e.tick(248, false);
            assert_eq!(e.technique.phase, Phase::RowEscape);
            e.tick(1, false);
            assert_eq!(e.technique.phase, Phase::Cell);
        }
    }
    #[test]
    fn label_yields_only_to_an_actual_hold_prompt_and_returns_after_release() {
        let mut e = grid();
        e.action(Action::Select);
        e.action(Action::Select);
        e.action(Action::Back);
        let frame = e.frame();
        let original_label = frame.label.as_ref().unwrap().clone();
        assert!(original_label.hud.is_some());
        for hold_actions in [vec![], vec![Action::Pause]] {
            let settings = crate::switches::Settings {
                bindings: vec![crate::switches::Binding {
                    id: "test".into(),
                    name: "Switch".into(),
                    key: "Space".into(),
                    use_with_android: false,
                    press_action: Action::Select,
                    hold_actions: hold_actions.clone(),
                }],
                hold_interval_ms: 1000,
                ..crate::switches::Settings::default()
            };
            let mut gestures = crate::switch_gestures::Gestures::default();
            gestures.pressed("test", 0, &settings);
            assert!(frame
                .label_for_prompt(gestures.prompt(999).is_some())
                .is_some());
            assert_eq!(
                frame
                    .label_for_prompt(gestures.prompt(1000).is_some())
                    .is_some(),
                hold_actions.is_empty()
            );
            gestures.released("test", 1001);
            assert_eq!(
                frame.label_for_prompt(gestures.prompt(1001).is_some()),
                Some(&original_label)
            );
            gestures.cancel();
            e.action(Action::Cancel);
            assert!(e.frame().label_for_prompt(false).is_none());
        }
    }
    #[test]
    fn row_escape_returns_to_the_same_row_without_clicking() {
        let mut e = grid();
        e.action(Action::Select);
        e.action(Action::Next);
        let row = e.technique.row_rect();
        e.action(Action::Select);
        e.action(Action::Next);
        e.action(Action::Next);
        assert_eq!(e.technique.phase, Phase::RowEscape);
        let frame = e.frame();
        assert_eq!(frame.label.as_ref().unwrap().text, "Back to rows");
        assert_eq!(frame.fills, vec![row]);
        assert!(outline(row, 4.0)
            .iter()
            .all(|strip| frame.strips.contains(strip)));
        assert_eq!(e.action(Action::Select), None);
        assert_eq!(e.technique.phase, Phase::Row);
        assert_eq!(e.technique.row_rect(), row);
        assert!(e.frame().label.is_none());
        e.action(Action::Select);
        assert_eq!(e.technique.grid.index(), 0);
        assert_eq!(e.action(Action::Select), None);
        assert_eq!(e.technique.phase, Phase::X);
    }
    #[test]
    fn escape_has_a_full_interval_and_remains_selectable_on_the_final_cycle() {
        let mut e = grid();
        e.action(Action::Select);
        e.action(Action::Select);
        for _ in 0..8 {
            e.tick(250, false);
        }
        assert_eq!(e.technique.phase, Phase::RowEscape);
        assert_eq!(e.technique.cycles, 2);
        e.tick(249, false);
        assert_eq!(e.technique.phase, Phase::RowEscape);
        assert_eq!(e.action(Action::Select), None);
        assert_eq!(e.technique.phase, Phase::Row);
        assert_eq!(e.technique.cycles, 0);
        e.tick(1, false);
        assert_eq!(e.technique.grid.index(), 0);

        e.action(Action::Select);
        for _ in 0..9 {
            e.tick(250, false);
        }
        assert!(!e.active());
        assert!(e.frame().label.is_none());
    }
    #[test]
    fn reverse_escape_ignored_wraps_and_confirming_restores_forward_scan() {
        let mut e = grid();
        e.action(Action::Select);
        e.action(Action::Select);
        e.action(Action::Reverse);
        e.tick(250, false);
        assert_eq!(e.technique.phase, Phase::RowEscape);
        e.tick(250, false);
        assert_eq!(e.technique.phase, Phase::Cell);
        assert_eq!(e.technique.grid.index(), 1);
        e.tick(250, false);
        e.tick(250, false);
        e.action(Action::Select);
        e.tick(250, false);
        assert_eq!(e.technique.grid.index(), 1);
        assert_eq!(e.technique.phase, Phase::Row);
    }
    #[test]
    fn pause_hold_manual_steps_and_cancel_preserve_escape_safety() {
        let mut e = grid();
        e.action(Action::Select);
        e.action(Action::Select);
        e.action(Action::Back);
        e.tick(250, true);
        assert_eq!(e.technique.phase, Phase::RowEscape);
        e.action(Action::Pause);
        e.tick(250, false);
        assert_eq!(e.technique.phase, Phase::RowEscape);
        e.action(Action::Pause);
        for _ in 0..30 {
            e.action(Action::Next);
        }
        assert!(e.active());
        assert_eq!(e.technique.cycles, 0);
        e.action(Action::Cancel);
        assert!(e.frame().strips.is_empty());
        assert!(e.frame().label.is_none());
        e.action(Action::Select);
        assert_eq!(e.technique.phase, Phase::Row);
        assert_eq!(e.technique.grid.index(), 0);
    }
    #[test]
    fn escape_label_stays_inside_scaled_negative_origin_display() {
        let mut e = grid();
        e.technique.units_per_logical_pixel = 2.0;
        e.action(Action::Select);
        e.action(Action::Next);
        e.action(Action::Select);
        e.action(Action::Back);
        let label = e.frame().label.unwrap();
        let screen = e.technique.screen;
        assert_eq!(label.scale, 2.0);
        assert!(label.rect.x >= screen.x && label.rect.y >= screen.y);
        assert!(label.rect.x + label.rect.width <= screen.x + screen.width);
        assert!(label.rect.y + label.rect.height <= screen.y + screen.height);
    }
    #[test]
    fn line_selects_x_then_y_and_resets() {
        let mut e = engine(Config::default());
        assert_eq!(e.action(Action::Select), None);
        e.tick(100, false);
        let x = e.technique.x;
        e.action(Action::Select);
        e.tick(100, false);
        assert_eq!(e.technique.x, x);
        assert_eq!(e.action(Action::Select), Some((-988, 62)));
        assert_eq!(e.technique.phase, Phase::Idle);
        assert!(e.frame().strips.is_empty());
    }
    #[test]
    fn grid_uses_row_then_cell_and_covers_remainder() {
        let mut e = engine(Config {
            mode: Mode::Grid,
            grid_size: 3,
            ..Config::default()
        });
        e.action(Action::Select);
        e.action(Action::Back);
        assert_eq!(e.technique.grid.index(), 2);
        e.action(Action::Select);
        e.action(Action::Back);
        e.action(Action::Back);
        e.action(Action::Select);
        assert_eq!(e.technique.region.x + e.technique.region.width, -1.0);
        assert!((e.technique.region.y + e.technique.region.height - 751.0).abs() < 0.001);
        assert_eq!(e.technique.phase, Phase::X);
    }
    #[test]
    fn pause_resume_wrap_and_delayed_ticks() {
        let mut e = engine(Config::default());
        e.action(Action::Select);
        e.action(Action::Pause);
        e.tick(1000, false);
        assert_eq!(e.technique.x, -1000.0);
        e.action(Action::Pause);
        e.tick(10000, false);
        assert_eq!(e.technique.x, -970.0);
        e.technique.x = -1000.0;
        e.action(Action::Back);
        assert_eq!(e.technique.x, -2.0);
        e.action(Action::Cancel);
        assert_eq!(e.technique.phase, Phase::Idle);
    }
    // The 999 px line at speed 2 (120 px/s) wraps roughly every 8.3 s.
    fn run(e: &mut Session<Engine>, ms: u64) {
        for _ in 0..ms / 250 {
            e.tick(250, false);
        }
    }
    #[test]
    fn automatic_scan_stops_after_max_cycles_without_selection() {
        let mut e = engine(Config::default());
        e.action(Action::Select);
        run(&mut e, 20_000);
        assert!(e.active(), "two passes keep scanning");
        run(&mut e, 6_000);
        assert!(!e.active());
        assert_eq!(e.technique.phase, Phase::Idle);
        assert!(e.frame().strips.is_empty());
        e.action(Action::Select);
        assert_eq!(e.technique.phase, Phase::X);
    }
    #[test]
    fn each_selected_phase_starts_a_fresh_cycle_count() {
        let mut e = engine(Config::default());
        e.action(Action::Select);
        run(&mut e, 20_000);
        e.action(Action::Select);
        assert_eq!(e.technique.phase, Phase::Y);
        // The 701 px column wraps every 5.8 s, so 14 s is two passes; had the
        // X passes carried over, this would already have stopped.
        run(&mut e, 14_000);
        assert!(e.active(), "the Y phase counts its own passes");
        run(&mut e, 4_000);
        assert!(!e.active());
        let mut g = engine(Config {
            mode: Mode::Grid,
            grid_size: 2,
            block_interval_ms: 250,
            ..Config::default()
        });
        g.action(Action::Select);
        run(&mut g, 1_250);
        assert!(g.active(), "five row steps are two and a half passes");
        run(&mut g, 500);
        assert!(!g.active());
    }
    #[test]
    fn a_step_of_exactly_the_region_length_counts_as_a_pass() {
        // At speed 4 a 250 ms tick moves 67.5 units, so a 67.5-wide grid cell
        // lands back on its own left edge every tick and must still be counted.
        let mut e = Session::new(
            Engine::new(
                Config {
                    speed: 4,
                    ..Config::default()
                }
                .point(),
                Rect {
                    x: 0.0,
                    y: 0.0,
                    width: 67.5,
                    height: 67.5,
                },
                1.0,
            )
            .unwrap(),
            true,
        );
        e.action(Action::Select);
        e.tick(250, false);
        e.tick(250, false);
        assert!(e.active());
        e.tick(250, false);
        assert!(!e.active(), "three exact-length passes exhaust the scan");
    }
    #[test]
    fn manual_steps_never_exhaust_the_scan() {
        let mut e = engine(Config {
            automatic: false,
            ..Config::default()
        });
        e.action(Action::Select);
        for _ in 0..2000 {
            e.action(Action::Next);
        }
        assert!(e.active());
        assert_eq!(e.technique.phase, Phase::X);
    }
    #[test]
    fn manual_mode_only_moves_on_steps() {
        let mut e = engine(Config {
            automatic: false,
            ..Config::default()
        });
        e.action(Action::Select);
        e.tick(250, false);
        assert_eq!(e.technique.x, -1000.0);
        e.action(Action::Next);
        assert!(e.technique.x > -1000.0);
    }
    #[test]
    fn a_line_scanned_by_hand_steps_by_its_line_speed() {
        // Logical pixels a press, from Very slow to Very fast.
        for (speed, step) in [(0, 5.0), (1, 10.0), (2, 20.0), (3, 30.0), (4, 40.0)] {
            let mut e = engine(Config {
                automatic: false,
                speed,
                ..Config::default()
            });
            e.action(Action::Select);
            e.action(Action::Next);
            assert_eq!(e.technique.x, -1000.0 + step, "speed {speed}");
            e.action(Action::Next);
            assert_eq!(e.technique.x, -1000.0 + 2.0 * step, "speed {speed}");
            e.action(Action::Back);
            assert_eq!(e.technique.x, -1000.0 + step, "speed {speed}");
            // The line reaches the edge, then wraps to the far one and back.
            e.action(Action::Back);
            assert_eq!(e.technique.x, -1000.0, "speed {speed}");
            e.action(Action::Back);
            assert_eq!(e.technique.x, -2.0, "speed {speed}");
            // From the far edge the steps count back from that edge.
            e.action(Action::Back);
            assert_eq!(e.technique.x, -2.0 - step, "speed {speed}");
            e.action(Action::Next);
            e.action(Action::Next);
            assert_eq!(e.technique.x, -1000.0, "speed {speed}");
            e.action(Action::Select);
            assert_eq!(e.technique.phase, Phase::Y);
            e.action(Action::Next);
            assert_eq!(e.technique.y, 50.0 + step, "speed {speed}");
            e.action(Action::Back);
            e.action(Action::Back);
            assert_eq!(e.technique.y, 750.0, "speed {speed}");
            assert_eq!(e.technique.cycles, 0, "speed {speed}");
        }
    }
    #[test]
    fn the_slowest_manual_step_can_stop_on_a_small_target() {
        // A 16 pixel target that starts 22 pixels in, which no multiple of
        // the Medium step lands on.
        let inside = |x: f64| (-978.0..-962.0).contains(&x);
        let lands = |speed| {
            let mut e = engine(Config {
                automatic: false,
                speed,
                ..Config::default()
            });
            e.action(Action::Select);
            (0..10).any(|_| {
                e.action(Action::Next);
                inside(e.technique.x)
            })
        };
        assert!(lands(0));
        assert!(!lands(2));
    }
    #[test]
    fn a_manual_step_longer_than_a_small_cell_is_shortened_to_stop_inside_it() {
        // A tenth of the screen is 99.9 by 70.1 units. At 300% scaling Very
        // fast would step 120 units, past either side of the cell, and wrap
        // straight back to the edge it left.
        let mut e = engine(Config {
            automatic: false,
            mode: Mode::Grid,
            grid_size: 10,
            speed: 4,
            ..Config::default()
        });
        e.technique.units_per_logical_pixel = 3.0;
        e.action(Action::Select);
        e.action(Action::Select);
        e.action(Action::Select);
        assert_eq!(e.technique.phase, Phase::X);
        let cell = e.technique.region;
        assert!(cell.width < 120.0 && cell.height < 120.0);
        let mut last = cell.x;
        for stop in 1..=3 {
            e.action(Action::Next);
            let x = e.technique.x;
            assert!(x > last && x < cell.x + cell.width - 1.0, "stop {stop}");
            assert!((x - (cell.x + stop as f64 * (cell.width - 1.0) / 4.0)).abs() < 1e-9);
            last = x;
        }
        // Previous steps back the same way, and wraps to the far edge.
        for _ in 0..3 {
            e.action(Action::Back);
        }
        assert!((e.technique.x - cell.x).abs() < 1e-9);
        e.action(Action::Back);
        assert_eq!(e.technique.x, cell.x + cell.width - 1.0);
        e.action(Action::Back);
        assert!(e.technique.x > cell.x && e.technique.x < cell.x + cell.width - 1.0);
        e.action(Action::Select);
        assert_eq!(e.technique.phase, Phase::Y);
        e.action(Action::Next);
        assert!((e.technique.y - (cell.y + (cell.height - 1.0) / 4.0)).abs() < 1e-9);
        assert_eq!(e.technique.cycles, 0);
    }
    #[test]
    fn a_manual_step_is_shortened_only_on_the_side_of_a_cell_it_would_not_fit_four_times() {
        // At 100% scaling a tenth of the screen is 99.9 by 70.1 units. Medium's
        // 20 units fit four times across it and not four times down it.
        let mut e = engine(Config {
            automatic: false,
            mode: Mode::Grid,
            grid_size: 10,
            ..Config::default()
        });
        e.action(Action::Select);
        e.action(Action::Select);
        e.action(Action::Select);
        let cell = e.technique.region;
        e.action(Action::Next);
        assert_eq!(e.technique.x, cell.x + 20.0);
        e.action(Action::Select);
        e.action(Action::Next);
        assert!((e.technique.y - (cell.y + (cell.height - 1.0) / 4.0)).abs() < 1e-9);
        assert!(e.technique.y < cell.y + 20.0);
    }
    #[test]
    fn a_manual_step_in_a_span_too_short_to_divide_still_moves_a_whole_unit() {
        let mut e = engine(Config {
            automatic: false,
            ..Config::default()
        });
        e.action(Action::Select);
        e.technique.region = Rect {
            x: 10.0,
            y: 20.0,
            width: 3.0,
            height: 3.0,
        };
        e.technique.x = 10.0;
        e.action(Action::Next);
        assert_eq!(e.technique.x, 11.0);
        e.action(Action::Next);
        assert_eq!(e.technique.x, 12.0);
        e.action(Action::Next);
        assert_eq!(e.technique.x, 10.0);
    }
    #[test]
    fn a_manual_line_step_is_measured_in_logical_pixels() {
        let mut e = engine(Config {
            automatic: false,
            ..Config::default()
        });
        // A display at 200% scaling, where Medium's 20 pixels are 40 units.
        e.technique.units_per_logical_pixel = 2.0;
        e.action(Action::Select);
        e.action(Action::Next);
        assert_eq!(e.technique.x, -960.0);
    }
    #[test]
    fn a_sweeping_line_is_only_nudged_by_next_and_previous() {
        // One tick of travel at each line speed, as before manual steps, and
        // less than the manual step at that speed.
        for (speed, per_second, manual_step) in [(0, 45.0, 5.0), (2, 120.0, 20.0), (4, 270.0, 40.0)]
        {
            let mut e = engine(Config {
                speed,
                ..Config::default()
            });
            let nudge = per_second * TICK_MS as f64 / 1000.0;
            assert!(nudge < manual_step);
            e.action(Action::Select);
            e.action(Action::Next);
            assert!(
                (e.technique.x - (-1000.0 + nudge)).abs() < 1e-9,
                "speed {speed}"
            );
            e.action(Action::Back);
            assert!((e.technique.x - -1000.0).abs() < 1e-9, "speed {speed}");
        }
    }
    #[test]
    fn saved_settings_without_a_start_choice_open_home_and_the_choice_round_trips() {
        let config: Config =
            serde_json::from_value(serde_json::json!({"controlMode":"mouse"})).unwrap();
        assert_eq!(config.start_with, StartWith::Home);
        assert_eq!(config.control_mode, ControlMode::Mouse);
        let config: Config =
            serde_json::from_value(serde_json::json!({"startWith":"lastMode"})).unwrap();
        assert_eq!(config.start_with, StartWith::LastMode);
        assert_eq!(config.point().start_with, StartWith::LastMode);
        assert_eq!(
            serde_json::to_value(&config).unwrap()["startWith"],
            serde_json::json!("lastMode")
        );
        assert!(serde_json::from_value::<Config>(serde_json::json!({"startWith":"menu"})).is_err());
    }
    #[test]
    fn saved_settings_without_a_start_panel_start_panels_on_the_mouse_panel() {
        let config: Config =
            serde_json::from_value(serde_json::json!({"controlMode":"mouse"})).unwrap();
        assert_eq!(config.start_panel, StartPanel::Mouse);
        for (panel, json) in [
            (StartPanel::Mouse, serde_json::json!("mouse")),
            (StartPanel::Keyboard, serde_json::json!("keyboard")),
            (
                StartPanel::Menu(crate::scan_menu::Kind::Media),
                serde_json::json!({"menu":"media"}),
            ),
            (
                StartPanel::Custom("p1".into()),
                serde_json::json!({"custom":"p1"}),
            ),
        ] {
            let config: Config =
                serde_json::from_value(serde_json::json!({ "startPanel": json })).unwrap();
            assert_eq!(config.start_panel, panel);
            assert_eq!(config.point().start_panel, panel);
            assert_eq!(serde_json::to_value(&config).unwrap()["startPanel"], json);
            assert!(config.validate().is_ok());
        }
    }
    #[test]
    fn a_start_panel_must_open_on_its_own() {
        let with = |start_panel| Config {
            start_panel,
            ..Config::default()
        };
        assert!(with(StartPanel::Menu(crate::scan_menu::Kind::Home))
            .validate()
            .is_ok());
        assert!(with(StartPanel::Menu(crate::scan_menu::Kind::Actions))
            .validate()
            .is_err());
        assert!(with(StartPanel::Menu(crate::scan_menu::Kind::Mouse))
            .validate()
            .is_err());
        assert!(with(StartPanel::Menu(crate::scan_menu::Kind::Displays))
            .validate()
            .is_err());
        assert!(with(StartPanel::Custom(String::new())).validate().is_err());
    }
    #[test]
    fn existing_flat_settings_gain_safe_auto_select_defaults() {
        let mut json = serde_json::json!({"mode":"grid","automatic":false,"speed":4,"gridSize":7,"blockIntervalMs":1500,"selectKey":"F1","nextKey":"F2","backKey":"F3","pauseKey":"F4"});
        let config: Config = serde_json::from_value(json.clone()).unwrap();
        config.validate().unwrap();
        assert_eq!(config.keyboard_layout, KeyboardLayout::Qwerty);
        assert_eq!(config.scanner_color, crate::scanning::ScannerColor::Blue);
        assert!(!config.auto_select_enabled);
        assert_eq!(config.auto_select_delay_ms, 1000);
        json["autoSelectEnabled"] = serde_json::json!(false);
        json["autoSelectDelayMs"] = serde_json::json!(1000);
        json["scannerColor"] = serde_json::json!("blue");
        json["controlMode"] = serde_json::json!("point");
        json["startWith"] = serde_json::json!("home");
        json["startPanel"] = serde_json::json!("mouse");
        json["mouseRepeatStopEdge"] = serde_json::json!("release");
        json["wordPrediction"] = serde_json::json!(true);
        json["predictionPosition"] = serde_json::json!("above");
        json["keyboardLayout"] = serde_json::json!("qwerty");
        json["keyboardNumberLine"] = serde_json::json!(false);
        json["keyboardWaitAfterTyping"] = serde_json::json!(false);
        json["panelAvoidsPointer"] = serde_json::json!(false);
        json["radarSpeed"] = serde_json::Value::Null;
        json["radarStart"] = serde_json::json!("area");
        json["scanPreferences"] =
            serde_json::to_value(crate::scan_preferences::Preferences::default()).unwrap();
        assert_eq!(serde_json::to_value(&config).unwrap(), json);
        assert!(!config.switches().automatic);
        assert_eq!(config.point().grid_size, 7);
        let view = crate::scanning_runtime::View {
            remote: false,
            config,
            enabled: true,
            phase: Phase::Cell,
            paused: true,
            message: "Ready".to_string(),
            supported: true,
            resumes_last_mode: true,
            phone_refused: None,
        };
        assert_eq!(
            serde_json::to_value(view).unwrap(),
            serde_json::json!({"config":json,"enabled":true,"phase":"cell","paused":true,"message":"Ready","supported":true,"remote":false,"resumesLastMode":true,"phoneRefused":null})
        );
    }
    #[test]
    fn legacy_empty_config_and_validation() {
        let c: Config = serde_json::from_str("{}").unwrap();
        assert_eq!(c, Config::default());
        assert_eq!(c.control_mode, ControlMode::Point);
        assert!(Config {
            select_key: "Escape".into(),
            ..c.clone()
        }
        .validate()
        .is_err());
        assert!(Config { speed: 5, ..c }.validate().is_err());
        assert!(Engine::new(
            Config::default().point(),
            Rect {
                x: 0.0,
                y: 0.0,
                width: f64::NAN,
                height: 10.0
            },
            1.0
        )
        .is_err());
    }
    #[test]
    fn mouse_repeat_stop_edge_is_saved_and_older_settings_default_to_release() {
        let older: Config = serde_json::from_str(r#"{"controlMode":"mouse"}"#).unwrap();
        assert_eq!(older.mouse_repeat_stop_edge, MouseRepeatStopEdge::Release);
        for (value, edge) in [
            ("press", MouseRepeatStopEdge::Press),
            ("release", MouseRepeatStopEdge::Release),
        ] {
            let config: Config =
                serde_json::from_value(serde_json::json!({"mouseRepeatStopEdge":value})).unwrap();
            assert_eq!(config.point().mouse_repeat_stop_edge, edge);
            let saved = serde_json::to_value(&config).unwrap();
            assert_eq!(saved["mouseRepeatStopEdge"], value);
            assert_eq!(serde_json::from_value::<Config>(saved).unwrap(), config);
        }
        assert!(serde_json::from_str::<Config>(r#"{"mouseRepeatStopEdge":"unknown"}"#).is_err());
    }
    #[test]
    fn keyboard_layout_is_additive_and_uses_stable_saved_names() {
        let older: Config = serde_json::from_str(r#"{"wordPrediction":false}"#).unwrap();
        assert_eq!(older.keyboard_layout, KeyboardLayout::Qwerty);
        let chosen: Config = serde_json::from_str(r#"{"keyboardLayout":"commonLetters"}"#).unwrap();
        assert_eq!(chosen.keyboard_layout, KeyboardLayout::CommonLetters);
        assert_eq!(
            chosen.point().keyboard_layout,
            KeyboardLayout::CommonLetters
        );
        assert_eq!(
            serde_json::to_value(chosen).unwrap()["keyboardLayout"],
            "commonLetters"
        );
        let simple: Config = serde_json::from_str(r#"{"keyboardLayout":"simpleQwerty"}"#).unwrap();
        assert_eq!(simple.keyboard_layout, KeyboardLayout::SimpleQwerty);
        assert_eq!(
            serde_json::to_value(simple).unwrap()["keyboardLayout"],
            "simpleQwerty"
        );
        assert!(serde_json::from_str::<Config>(r#"{"keyboardLayout":"unknown"}"#).is_err());
    }
    #[test]
    fn legacy_settings_and_new_overrides_round_trip_without_changing_shared_values() {
        use crate::scan_preferences::{Area, Direction, Pattern, Thickness};
        let legacy = serde_json::json!({"automatic":false,"blockIntervalMs":1500,"scannerColor":"green","speed":4});
        let mut config: Config = serde_json::from_value(legacy).unwrap();
        for area in [Area::Point, Area::Menu, Area::Keyboard] {
            let resolved = config.resolved(area);
            assert!(!resolved.automatic);
            assert_eq!(resolved.interval_ms, 1500);
            assert_eq!(resolved.color, crate::scanning::ScannerColor::Green);
            assert_eq!(resolved.pass_limit, 3);
        }
        config.scan_preferences.keyboard.automatic = Some(true);
        config.scan_preferences.keyboard.direction = Some(Direction::Reverse);
        config.scan_preferences.keyboard.pattern = Some(Pattern::Linear);
        config.scan_preferences.keyboard.thickness = Some(Thickness::Thick);
        let stored = serde_json::to_vec(&config).unwrap();
        let restored: Config = serde_json::from_slice(&stored).unwrap();
        assert_eq!(restored, config);
        assert!(!restored.automatic);
        assert!(restored.resolved(Area::Keyboard).automatic);
        assert!(!restored.switches().automatic);
    }

    #[test]
    fn obsolete_app_override_does_not_require_manual_switches() {
        let config: Config = serde_json::from_value(serde_json::json!({
            "automatic": false,
            "scanPreferences": {
                "point": {"automatic": true},
                "menu": {"automatic": true},
                "keyboard": {"automatic": true},
                "app": {"automatic": false}
            }
        }))
        .unwrap();
        assert!(config.switches().automatic);
        let stored = serde_json::to_value(&config).unwrap();
        assert!(stored["scanPreferences"].get("app").is_none());
        let restored: Config = serde_json::from_value(stored).unwrap();
        assert_eq!(restored, config);
    }

    #[test]
    fn invalid_preferences_do_not_discard_existing_point_settings() {
        for prefs in [
            serde_json::json!({"direction":"invalid"}),
            serde_json::json!({"passLimit":999,"menu":{"intervalMs":0,"passLimit":9}}),
        ] {
            let config: Config = serde_json::from_value(serde_json::json!({"automatic":false,"speed":4,"blockIntervalMs":1500,"scanPreferences":prefs})).unwrap();
            assert_eq!(config.speed, 4);
            assert!(!config.automatic);
            let options = config.resolved(crate::scan_preferences::Area::Menu);
            assert_eq!(options.pass_limit, 3);
            assert_eq!(options.interval_ms, 1500);
        }
    }

    #[test]
    fn reverse_point_scan_starts_at_the_far_edge_and_uses_its_pass_limit() {
        let mut config = Config::default();
        config.scan_preferences.direction = crate::scan_preferences::Direction::Reverse;
        config.scan_preferences.pass_limit = 1;
        let mut session = engine(config);
        session.action(Action::Select);
        let before = session.technique.x;
        assert_eq!(
            before,
            session.technique.screen.x + session.technique.screen.width - 1.0
        );
        session.tick(100, false);
        assert!(session.technique.x < before);
        for _ in 0..1000 {
            session.tick(250, false);
        }
        assert!(!session.active());
    }
}
