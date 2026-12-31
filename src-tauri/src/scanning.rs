//! Reusable scanning behavior. No Tauri, display discovery, persistence or input injection.
use serde::{Deserialize, Serialize};

pub const TICK_MS: u64 = 33;
pub const MAX_ELAPSED_MS: u64 = 250;

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum Action {
    Select,
    Next,
    Back,
    Pause,
    HidePanel,
    Reverse,
    Stop,
    Cancel,
    OpenKeyboard,
    OpenPoint,
    OpenMouse,
    OpenMenu(crate::scan_menu::Kind),
    OpenCustomPanel(String),
    /// Flips the mouse panel's Move in blocks setting. Techniques never see it.
    ToggleMouseBlocks,
    /// Flips point scanning's Auto select. Techniques never see it.
    ToggleAutoSelect,
    /// Left clicks wherever the pointer is. Techniques never see it.
    ClickAtPointer,
}
impl Action {
    pub fn opens_panel(&self) -> bool {
        matches!(
            self,
            Self::OpenKeyboard
                | Self::OpenPoint
                | Self::OpenMouse
                | Self::OpenMenu(_)
                | Self::OpenCustomPanel(_)
        )
    }
    pub fn valid_assignment(&self) -> bool {
        match self {
            Self::Cancel => false,
            Self::OpenMenu(kind) => crate::builtin_panels::editable(kind.resolved()),
            Self::OpenCustomPanel(id) => crate::panel_actions::validate_panel_id(id).is_ok(),
            _ => true,
        }
    }
    pub fn label(&self) -> &'static str {
        match self {
            Self::OpenMenu(kind) => kind.label(),
            Self::OpenCustomPanel(_) => "Open custom panel",
            Self::OpenKeyboard => "Open keyboard",
            Self::OpenPoint => "Open point",
            Self::OpenMouse => "Open mouse",
            Self::Select => "Select",
            Self::Next => "Next",
            Self::Back => "Previous",
            Self::Pause => "Pause / resume",
            Self::HidePanel => "Hide / show panel",
            Self::Reverse => "Reverse direction",
            Self::Stop => "Stop scanning",
            Self::Cancel => "Disable scanning",
            Self::ToggleMouseBlocks => "Move in blocks on / off",
            Self::ToggleAutoSelect => "Auto select on / off",
            Self::ClickAtPointer => "Left click at the pointer",
        }
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct SwitchSettings {
    pub automatic: bool,
    pub select_key: String,
    pub next_key: String,
    pub back_key: String,
    pub pause_key: String,
}
impl Default for SwitchSettings {
    fn default() -> Self {
        Self {
            automatic: true,
            select_key: "Space".into(),
            next_key: "Enter".into(),
            back_key: "Backspace".into(),
            pause_key: "F8".into(),
        }
    }
}
impl SwitchSettings {
    pub fn keys(&self) -> [&str; 5] {
        [
            &self.select_key,
            &self.next_key,
            &self.back_key,
            &self.pause_key,
            "Escape",
        ]
    }
    pub fn validate(&self) -> Result<(), String> {
        let keys = self.keys();
        for (index, key) in keys.iter().enumerate() {
            let function = key
                .strip_prefix('F')
                .and_then(|n| n.parse::<u8>().ok())
                .is_some_and(|n| (1..=24).contains(&n));
            if !function
                && ![
                    "Space",
                    "Enter",
                    "Backspace",
                    "Escape",
                    "ArrowUp",
                    "ArrowDown",
                    "ArrowLeft",
                    "ArrowRight",
                ]
                .contains(key)
            {
                return Err("Choose a supported switch key.".into());
            }
            if keys[..index].contains(key) {
                return Err(
                    "Each switch action must use a different key. Escape is reserved for cancel."
                        .into(),
                );
            }
        }
        Ok(())
    }
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Rect {
    pub x: f64,
    pub y: f64,
    pub width: f64,
    pub height: f64,
}
impl Rect {
    /// The smallest rectangle holding both.
    pub fn union(a: Rect, b: Rect) -> Rect {
        let (x, y) = (a.x.min(b.x), a.y.min(b.y));
        Rect {
            x,
            y,
            width: (a.x + a.width).max(b.x + b.width) - x,
            height: (a.y + a.height).max(b.y + b.height) - y,
        }
    }

    /// The pixels the native hosts give a window drawn for this rectangle.
    pub fn pixels(self) -> Self {
        Self {
            x: self.x.round(),
            y: self.y.round(),
            width: self.width.round().max(1.0),
            height: self.height.round().max(1.0),
        }
    }

    /// The pixels a native window drawn for this rectangle may cover. The
    /// hosts round each edge to a whole pixel, so a window can reach up to
    /// a pixel beyond the rectangle on any side.
    pub fn native_bounds(self) -> Self {
        Self {
            x: self.x.floor() - 1.0,
            y: self.y.floor() - 1.0,
            width: (self.x + self.width).ceil() - self.x.floor() + 2.0,
            height: (self.y + self.height).ceil() - self.y.floor() + 2.0,
        }
    }

    /// Whether the point is inside, counting the left and top edges but not
    /// the right and bottom ones, so neighbours that share an edge never
    /// both hold a point.
    pub fn contains(self, (x, y): (f64, f64)) -> bool {
        x >= self.x && x < self.x + self.width && y >= self.y && y < self.y + self.height
    }

    pub fn valid(self) -> bool {
        [self.x, self.y, self.width, self.height]
            .iter()
            .all(|n| n.is_finite())
            && self.width >= 2.0
            && self.height >= 2.0
    }
}
/// Native hosts draw filled strips; techniques can compose lines, outlines and highlights.
#[derive(Debug, Default, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum ScannerColor {
    Red,
    Green,
    #[default]
    Blue,
    Yellow,
    White,
}
impl ScannerColor {
    /// The cursor overlay's saved colour name, which falls back to red as the overlay does.
    pub fn from_cursor_overlay(name: &str) -> Self {
        match name {
            "green" => Self::Green,
            "blue" => Self::Blue,
            "yellow" => Self::Yellow,
            "white" => Self::White,
            _ => Self::Red,
        }
    }
    pub fn rgb(self) -> [u8; 3] {
        match self {
            Self::Red => [211, 47, 47],
            Self::Green => [132, 255, 145],
            Self::Blue => [100, 166, 255],
            Self::Yellow => [255, 209, 102],
            Self::White => [255, 255, 255],
        }
    }
}
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum VisualRole {
    Fill,
    Grid,
    Accent,
}
#[derive(Debug, Clone, PartialEq)]
pub struct PaintedRect {
    pub rect: Rect,
    pub color: [u8; 3],
    pub opacity: u8,
    pub role: VisualRole,
}
/// The part of a panel that takes mouse clicks and touches. The rest of it,
/// like every other scan overlay, passes them to the window behind.
#[derive(Debug, Default, Clone, Copy, PartialEq, Eq)]
pub enum ClickArea {
    /// Only the Settings item on the panel's bar.
    #[default]
    MenuBar,
    /// The whole panel, so that a touch on a tile chooses it and one that
    /// misses a tile does not land on the window behind.
    Panel,
    /// The whole panel, but nothing on it can be chosen, Settings included:
    /// a touch has only just brought it back under the pointer.
    Absorb,
}
impl ClickArea {
    /// The rectangle of `tiles`, one panel's tiles, that takes clicks.
    pub fn rect(self, tiles: &[FrameTile]) -> Option<Rect> {
        tiles
            .iter()
            .find(|tile| match self {
                Self::MenuBar => tile.is_menu_bar(),
                Self::Panel | Self::Absorb => tile.is_panel_background(),
            })
            .map(|tile| tile.rect)
    }
}
#[derive(Debug, Default, Clone, PartialEq)]
pub struct Frame {
    /// Which part of the panel in `tiles` takes clicks and touches.
    pub clicks: ClickArea,
    pub color: ScannerColor,
    pub fills: Vec<Rect>,
    pub grid: Vec<Rect>,
    pub strips: Vec<Rect>,
    pub tiles: Vec<FrameTile>,
    pub label: Option<FrameLabel>,
    pub countdown: Option<Countdown>,
    /// Smooth lines and outlines drawn over everything but the label.
    pub sketch: Option<crate::scan_sketch::Sketch>,
    pub foreground: Option<crate::scan_sketch::Sketch>,
}
pub enum ScanAxis {
    Horizontal,
    Vertical,
}

pub struct ScanProgress {
    pub remaining: f64,
    pub axis: ScanAxis,
    pub forward: bool,
}

impl Frame {
    /// The countdown line and Radar's moving beam never appear in the same phase.
    pub fn show_remaining(&mut self, progress: ScanProgress, units: f64) {
        use crate::scan_sketch::{Shape, Sketch};
        let Some(rect) = self
            .tiles
            .iter()
            .filter(|tile| tile.selected)
            .map(FrameTile::paint_rect)
            .chain(self.fills.iter().copied())
            .reduce(Rect::union)
        else {
            return;
        };
        let thickness = (8.0 * units).min(rect.height.min(rect.width) / 5.0);
        let centre = (rect.x + rect.width / 2.0, rect.y + rect.height / 2.0);
        let (dx, dy) = match progress.axis {
            ScanAxis::Horizontal => (rect.width / 2.0 - thickness, 0.0),
            ScanAxis::Vertical => (0.0, rect.height / 2.0 - thickness),
        };
        let bounds = Rect {
            x: centre.0 - dx - thickness / 2.0,
            y: centre.1 - dy - thickness / 2.0,
            width: 2.0 * dx + thickness,
            height: 2.0 * dy + thickness,
        };
        let sign = if progress.forward { 1.0 } else { -1.0 };
        let point = |offset: f64| (centre.0 + sign * dx * offset, centre.1 + sign * dy * offset);
        self.foreground = Some(Sketch {
            bounds,
            cell: bounds.width.max(bounds.height),
            width: thickness * 0.25,
            color: self.color.rgb(),
            shapes: vec![Shape::TimeRemaining {
                from: point(1.0 - 2.0 * progress.remaining),
                to: point(1.0),
            }],
        });
    }

    pub fn rectangles(&self) -> Vec<PaintedRect> {
        let mut result = Vec::new();
        for rect in &self.fills {
            result.push(PaintedRect {
                rect: *rect,
                color: self.color.rgb(),
                opacity: 64,
                role: VisualRole::Fill,
            });
        }
        for rect in &self.grid {
            result.push(PaintedRect {
                rect: *rect,
                color: [20, 24, 32],
                opacity: 230,
                role: VisualRole::Grid,
            });
            let mut inner = *rect;
            if rect.width < rect.height {
                inner.x += rect.width / 4.0;
                inner.width /= 2.0;
            } else {
                inner.y += rect.height / 4.0;
                inner.height /= 2.0;
            }
            result.push(PaintedRect {
                rect: inner,
                color: [235, 238, 244],
                opacity: 230,
                role: VisualRole::Grid,
            });
        }
        for rect in &self.strips {
            result.push(PaintedRect {
                rect: *rect,
                color: self.color.rgb(),
                opacity: 255,
                role: VisualRole::Accent,
            });
        }
        result
    }
    pub fn label_for_prompt(&self, prompt_visible: bool) -> Option<&FrameLabel> {
        self.label.as_ref().filter(|_| !prompt_visible)
    }
}
#[derive(Debug, Clone, PartialEq)]
pub struct Countdown {
    pub point: (i32, i32),
    pub scale: f64,
    pub permille: u16,
    pub color: ScannerColor,
}

impl Countdown {
    pub fn rect(&self) -> Rect {
        let size = 64.0 * self.scale;
        Rect {
            x: f64::from(self.point.0) - size / 2.0,
            y: f64::from(self.point.1) - size / 2.0,
            width: size,
            height: size,
        }
    }
    pub fn bitmap(&self, pixel_ratio: f64) -> Result<tiny_skia::Pixmap, String> {
        let size = (64.0 * self.scale * pixel_ratio).ceil().clamp(1.0, 1024.0) as u32;
        let mut bitmap =
            tiny_skia::Pixmap::new(size, size).ok_or("Cannot draw the auto-select countdown.")?;
        crate::overlay::draw_dwell_progress(
            &mut bitmap,
            size as f32 / 2.0,
            size as f32,
            self.color.rgb(),
            self.permille,
        );
        Ok(bitmap)
    }
}

#[derive(Clone, Copy)]
pub struct UpdateContext {
    pub movement_enabled: bool,
    pub paused: bool,
    pub switch_held: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TileRole {
    Panel,
    /// A panel shrunk to its icon, which is all that is drawn of it.
    ShrunkPanel,
    Character,
    Utility,
    Toolbar,
    /// A page the panel can turn to. Neighbouring page keys join into a strip.
    Page,
    /// The page the panel is showing, filled with the panel's colour. It takes
    /// its place in the strip but is never highlighted or scanned, since
    /// choosing it would change nothing.
    CurrentPage,
    /// A tile the user gave a colour, which replaces the face its action
    /// would have had.
    Tinted(crate::panel_theme::TileColor),
    /// The Settings item on the bar along the top of a panel. It is clicked
    /// with the mouse, never scanned.
    MenuBar,
    /// The name on that bar. Passive: neither scanned nor clicked.
    Title,
    /// A reserved cell with nothing in it, such as a suggestion slot with no
    /// word. Drawn as a faint outline so the row reads as a row of slots, but
    /// never highlighted, scanned or clicked.
    Placeholder,
}
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct TileStyle {
    pub icon: Option<&'static str>,
    pub role: TileRole,
    pub active: bool,
    pub row_scan: Option<RowJoin>,
    /// The edges a page key shares with the page keys beside it.
    pub strip: RowJoin,
}
/// Where a tile is drawn out to meet the tile beside it; None at an edge that
/// stands alone.
#[derive(Debug, Default, Clone, Copy, PartialEq)]
pub struct RowJoin {
    pub left: Option<f64>,
    pub right: Option<f64>,
}
#[derive(Debug, Clone, PartialEq)]
pub struct FrameTile {
    pub thickness: crate::scan_preferences::Thickness,
    pub color: ScannerColor,
    /// Light or dark, already resolved from the panel theme and the system
    /// setting, so a change redraws every tile.
    pub appearance: crate::panel_theme::Appearance,
    /// The colour of the panel this tile belongs to, which tints the band
    /// along the panel's top and fills the current page's key. Set on the
    /// background, the two tiles on the band and that key; None for other
    /// keys and for panels without one.
    pub band: Option<crate::panel_theme::TileColor>,
    pub text: String,
    pub rect: Rect,
    pub scale: f64,
    pub style: Option<TileStyle>,
    pub selected: bool,
}
impl FrameTile {
    pub fn paint_rect(&self) -> Rect {
        let Some(style) = self
            .style
            .filter(|style| style.row_scan.is_some() || style.strip != RowJoin::default())
        else {
            return self.rect;
        };
        let join = style.row_scan.unwrap_or_default();
        let left = join.left.or(style.strip.left).unwrap_or(self.rect.x);
        let right = join
            .right
            .or(style.strip.right)
            .unwrap_or(self.rect.x + self.rect.width);
        Rect {
            x: left.round(),
            width: (right.round() - left.round()).max(1.0),
            ..self.rect
        }
    }

    /// Rounded panel behind a panel's keys.
    pub fn panel_background(
        rect: Rect,
        scale: f64,
        color: ScannerColor,
        appearance: crate::panel_theme::Appearance,
    ) -> Self {
        Self {
            thickness: Default::default(),
            color,
            appearance,
            band: None,
            text: String::new(),
            style: Some(TileStyle {
                icon: None,
                role: TileRole::Panel,
                active: false,
                row_scan: None,
                strip: Default::default(),
            }),
            rect,
            scale,
            selected: false,
        }
    }
    pub fn is_panel_background(&self) -> bool {
        self.style
            .is_some_and(|style| matches!(style.role, TileRole::Panel | TileRole::ShrunkPanel))
    }
    /// A panel's menu bar, which takes mouse clicks instead of passing them through.
    pub fn is_menu_bar(&self) -> bool {
        self.style
            .is_some_and(|style| style.role == TileRole::MenuBar)
    }
}
#[derive(Debug, Clone, PartialEq)]
pub struct HudPresentation {
    pub screen: Rect,
    pub scale: f64,
}

#[derive(Debug, Clone, PartialEq)]
pub struct FrameLabel {
    pub text: String,
    pub rect: Rect,
    pub scale: f64,
    pub hud: Option<HudPresentation>,
}

pub trait Technique {
    type Selection;
    type Phase: Clone + Default + PartialEq + Serialize;
    fn automatic(&self, fallback: bool) -> bool {
        fallback
    }
    fn auto_selecting(&self) -> bool {
        false
    }
    /// True while a scanned Mouse action repeats and waits for a stop gesture.
    fn mouse_repeating(&self) -> bool {
        false
    }
    /// Which switch edge stops a repeating scanned Mouse action.
    fn mouse_repeat_stop_edge(&self) -> crate::point_scan::MouseRepeatStopEdge {
        Default::default()
    }
    /// Ends a repeating scanned Mouse action.
    fn stop_mouse_repeat(&mut self) -> bool {
        false
    }
    fn execution_failed(&mut self, _message: String) {}
    fn execution_succeeded(&mut self) {}
    /// Whether the next scan starts in the mode used last, whatever it is
    /// set to start with, because the scan before it ended with an action.
    fn resumes_last_mode(&self) -> bool {
        false
    }
    /// Takes a change of mode as a step back within the current scan, which
    /// is kept instead of starting afresh.
    fn steps_back(&self, _action: Action) -> bool {
        false
    }
    /// A mouse click or touch landed at `point`, in the frame's coordinates,
    /// on a panel that takes touches. Returns whether it counts as a press of
    /// Select, having moved the highlight to the tile there if Select would
    /// then choose it.
    fn touch(&mut self, _point: (f64, f64)) -> bool {
        false
    }
    /// The Select that `touch` asked for has been handled.
    fn touch_ended(&mut self) {}
    /// Which panel is open, as a number that changes when another one opens,
    /// even one that looks the same. A press held across such a change is
    /// not a touch on the new panel.
    fn open_panel(&self) -> u64 {
        0
    }
    /// Starts a scan when Select is pressed, with anything the runtime must do
    /// to show it.
    fn start(&mut self) -> Option<Self::Selection>;
    /// Shows what the technique keeps on screen between scans, waiting for
    /// a switch. Returns whether it keeps anything there.
    fn rest(&mut self) -> bool {
        false
    }
    fn advance(&mut self, elapsed_ms: u64);
    fn handle(&mut self, action: Action) -> Option<Self::Selection>;
    fn reset(&mut self);
    fn frame(&self) -> Frame;
    fn add_progress(&self, _frame: &mut Frame) {}
    fn phase(&self) -> Self::Phase;
    /// A panel that is hidden, or shrunk to its icon, keeps its navigation
    /// state but must not advance or accept selections.
    fn panel_hidden(&self) -> bool {
        false
    }
    /// How long, in milliseconds, the panel now showing may go without a
    /// switch before it hides. `None` when nothing hides, or nothing that
    /// can hide is showing.
    fn hides_unused_after_ms(&self) -> Option<u64> {
        None
    }
    /// Hides or shrinks the panel that went unused for that long, so
    /// `panel_hidden` holds.
    fn hide_unused_panel(&mut self) {}
    fn pausable(&self) -> bool {
        true
    }
    fn complete_on_selection(&self) -> bool {
        true
    }
    /// Called once when an active session ends, even without a selection.
    fn session_ended(&mut self) {}
    fn finished(&self) -> bool {
        false
    }
    fn update(&mut self, elapsed_ms: u64, context: UpdateContext) {
        if context.movement_enabled {
            self.advance(elapsed_ms);
        }
    }
    fn take_selection(&mut self) -> Option<Self::Selection> {
        None
    }
    /// True once automatic movement has completed the configured number of passes
    /// without a selection; the session then resets and waits for Select.
    fn exhausted(&self) -> bool {
        false
    }
}

pub struct Session<T: Technique> {
    pub technique: T,
    automatic: bool,
    active: bool,
    paused: bool,
    /// How long a panel that can hide has shown since a switch was last used.
    unused_ms: u64,
    /// The panel hid because it went unused. One the user hid stays hidden
    /// for switches that act outside the scan; this one comes back on any.
    hid_unused: bool,
}
impl<T: Technique> Session<T> {
    pub fn new(technique: T, automatic: bool) -> Self {
        Self {
            technique,
            automatic,
            active: false,
            paused: false,
            unused_ms: 0,
            hid_unused: false,
        }
    }
    /// What a switch's action does now. A panel that hid because it went
    /// unused comes back on any switch, and that press does nothing else:
    /// the user cannot see what it would act on. A switch that opens a panel
    /// or ends the scan still does. The action returned for a press that
    /// only shows the panel is the one named for that, so a hold message
    /// can say what releasing will do.
    pub fn waking(&self, action: Action) -> Action {
        if self.only_wakes(&action) {
            Action::HidePanel
        } else {
            action
        }
    }
    /// Whether `action` now does no more than bring back the panel that hid
    /// unused. True of the action `waking` returns for such a press too.
    pub fn only_wakes(&self, action: &Action) -> bool {
        self.wakes_panel()
            && !action.opens_panel()
            && !matches!(action, Action::Cancel | Action::Stop)
    }
    /// A switch was used. `action` counts as use by itself; this is for a
    /// switch whose action runs outside the scan, such as a click at the pointer.
    pub fn switch_used(&mut self) {
        self.unused_ms = 0;
    }
    pub fn execution_failed(&mut self, message: String) {
        self.active = true;
        self.paused = false;
        self.technique.execution_failed(message);
    }
    pub fn active(&self) -> bool {
        self.active
    }
    pub fn paused(&self) -> bool {
        self.paused || self.technique.panel_hidden()
    }
    /// Begins the session on a page the technique opens itself, as trying a
    /// panel from its editor does, rather than on the page Select would open.
    pub fn begin_with<R>(&mut self, open: impl FnOnce(&mut T) -> R) -> R {
        self.active = true;
        self.paused = false;
        self.switch_used();
        open(&mut self.technique)
    }
    /// Begins the session on what the technique keeps on screen between
    /// scans. Nothing was chosen to get there, so nothing is returned to run.
    /// Returns whether the technique keeps anything on screen; if it does
    /// not, the session is left as it was.
    pub fn rest(&mut self) -> bool {
        if !self.technique.rest() {
            return false;
        }
        self.begin_with(|_| ());
        true
    }
    /// A mouse click or touch at `point` on a panel that takes touches. On a
    /// tile it acts as Select does there, and it counts as using a switch.
    /// Anywhere else it does nothing, and `None` says so: the scan is as it
    /// was. `Some` holds what the Select chose, if it chose anything.
    pub fn touched(&mut self, point: (f64, f64)) -> Option<Option<T::Selection>> {
        if !self.active || !self.technique.touch(point) {
            return None;
        }
        let selection = self.action(Action::Select);
        self.technique.touch_ended();
        Some(selection)
    }
    /// What a touch at `point` chose, for tests that do not ask whether it
    /// was taken.
    #[cfg(test)]
    pub fn touch(&mut self, point: (f64, f64)) -> Option<T::Selection> {
        self.touched(point).flatten()
    }
    pub fn action(&mut self, action: Action) -> Option<T::Selection> {
        let action = self.waking(action);
        // The user hides a panel with an action, so that hide starts from here.
        self.hid_unused = false;
        self.switch_used();
        if matches!(action, Action::Cancel | Action::Stop) {
            self.reset();
            return None;
        }
        if action.opens_panel() {
            // A step back kept in place resumes, as starting afresh would.
            let steps_back = self.technique.steps_back(action.clone());
            let selection = self.technique.handle(action.clone());
            if selection.is_some()
                || steps_back
                || matches!(action, Action::OpenMenu(_) | Action::OpenCustomPanel(_))
            {
                self.active = true;
                self.paused = false;
            }
            return selection;
        }
        if !self.active {
            if action == Action::Select {
                self.active = true;
                return self.technique.start();
            }
            return None;
        }
        // Consume navigation while the highlight is invisible. A separate
        // Pause set before hiding still applies when the panel returns.
        if self.technique.panel_hidden() {
            if matches!(action, Action::Select | Action::HidePanel) {
                return self.technique.handle(action);
            }
            return None;
        }
        if action == Action::Pause {
            if self.technique.pausable() {
                self.paused = !self.paused;
            }
            return None;
        }
        if self.technique.auto_selecting() {
            self.paused = false;
        }
        let selection = self.technique.handle(action);
        if !self.technique.pausable() {
            self.paused = false;
        }
        if selection.is_some() && self.technique.complete_on_selection() {
            self.reset();
        } else if self.technique.finished() {
            self.deactivate();
        }
        selection
    }
    /// Whether the panel that hid for going unused is still hidden, so that
    /// the next switch only brings it back.
    pub fn wakes_panel(&self) -> bool {
        self.hid_unused && self.technique.panel_hidden()
    }
    /// Time passes with scanning off and the panel left on screen, as when a
    /// phone that is the only switch source disconnects. Nothing moves, but
    /// the panel is still in the way, so its time to hide counts. Returns
    /// whether it hid.
    pub fn wait_unused(&mut self, elapsed_ms: u64) -> bool {
        self.showing_for(elapsed_ms)
            .is_some_and(|elapsed_ms| self.hide_if_unused(elapsed_ms, false))
    }
    /// The scan time `elapsed_ms` counts as while a panel is showing.
    fn showing_for(&self, elapsed_ms: u64) -> Option<u64> {
        (self.active && !self.technique.panel_hidden() && elapsed_ms > 0)
            .then_some(elapsed_ms.min(MAX_ELAPSED_MS))
    }
    pub fn tick(&mut self, elapsed_ms: u64, select_held: bool) {
        if let Some(elapsed_ms) = self.showing_for(elapsed_ms) {
            // Before the scan moves: a highlight that would move on this tick
            // is never seen, so the panel must come back as it was last drawn.
            // The time also belongs to the panel that showed during the tick,
            // not to one this update opens.
            if self.hide_if_unused(elapsed_ms, select_held) {
                return;
            }
            self.technique.update(
                elapsed_ms,
                UpdateContext {
                    movement_enabled: self.technique.automatic(self.automatic)
                        && !self.paused
                        && !select_held,
                    paused: self.paused,
                    switch_held: select_held,
                },
            );
            if self.technique.exhausted() {
                self.reset();
            }
        }
    }
    /// Counts the time a panel that can hide shows without a switch, and
    /// hides it at the technique's limit. The count starts again whenever a
    /// switch is used or held, and whenever no such panel is showing, so a
    /// panel always gets the whole time from the moment it could hide.
    /// Returns whether the panel hid.
    fn hide_if_unused(&mut self, elapsed_ms: u64, switch_held: bool) -> bool {
        let Some(limit) = self
            .technique
            .hides_unused_after_ms()
            .filter(|_| !switch_held)
        else {
            self.unused_ms = 0;
            return false;
        };
        self.unused_ms = self.unused_ms.saturating_add(elapsed_ms);
        if self.unused_ms < limit {
            return false;
        }
        self.unused_ms = 0;
        self.technique.hide_unused_panel();
        self.hid_unused = self.technique.panel_hidden();
        self.hid_unused
    }
    pub fn take_selection(&mut self) -> Option<T::Selection> {
        let selection = self.technique.take_selection();
        if self.technique.finished() {
            self.deactivate();
        }
        selection
    }
    fn deactivate(&mut self) {
        if self.active {
            self.active = false;
            self.paused = false;
            // Whatever shows next, such as a failure, gets its whole time.
            self.switch_used();
            self.technique.session_ended();
        }
    }
    pub fn reset(&mut self) {
        self.deactivate();
        self.technique.reset();
    }
    pub fn frame(&self) -> Frame {
        if self.active {
            let mut frame = self.technique.frame();
            if !self.paused() {
                self.technique.add_progress(&mut frame);
            }
            frame
        } else {
            Frame::default()
        }
    }
}

#[derive(Default)]
pub struct Interval {
    elapsed_ms: u64,
}
impl Interval {
    pub fn remaining(&self, period_ms: u64) -> f64 {
        period_ms.saturating_sub(self.elapsed_ms) as f64 / period_ms.max(1) as f64
    }

    pub fn elapsed(&mut self, delta_ms: u64, period_ms: u64) -> bool {
        self.elapsed_ms = self.elapsed_ms.saturating_add(delta_ms);
        if self.elapsed_ms < period_ms.max(1) {
            return false;
        }
        self.elapsed_ms %= period_ms.max(1);
        true
    }
    pub fn reset(&mut self) {
        self.elapsed_ms = 0;
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    // A second, non-pointer technique proves the session is not tied to point scan.
    struct Items {
        cursor: crate::scan_tree::Navigator<&'static str>,
        interval: Interval,
        elapsed: u64,
        hides_after: Option<u64>,
        hidden: bool,
        /// Touches end before the next begins: one more begun than ended
        /// means Select is being handled for a touch.
        touches: (u32, u32),
        /// Whether each Select was handled for a touch.
        selects: Vec<bool>,
        /// Whether the items stay on screen between scans.
        rests: bool,
    }
    const ITEMS: [&str; 3] = ["one", "two", "three"];
    impl Default for Items {
        fn default() -> Self {
            Self {
                cursor: crate::scan_tree::Navigator::new(
                    ITEMS
                        .into_iter()
                        .map(crate::scan_tree::Node::Leaf)
                        .collect(),
                ),
                interval: Interval::default(),
                elapsed: 0,
                hides_after: None,
                hidden: false,
                touches: (0, 0),
                selects: vec![],
                rests: false,
            }
        }
    }
    /// A started session whose items hide after `ms` without a switch.
    fn hiding_after(ms: u64, automatic: bool) -> Session<Items> {
        let mut s = Session::new(
            Items {
                hides_after: Some(ms),
                ..Items::default()
            },
            automatic,
        );
        s.action(Action::Select);
        s
    }
    fn tick_for(s: &mut Session<Items>, ms: u64) {
        for _ in 0..ms / 50 {
            s.tick(50, false);
        }
    }
    impl Technique for Items {
        type Selection = &'static str;
        type Phase = usize;
        fn start(&mut self) -> Option<Self::Selection> {
            self.reset();
            None
        }
        fn rest(&mut self) -> bool {
            if self.rests {
                self.reset();
            }
            self.rests
        }
        fn advance(&mut self, ms: u64) {
            self.elapsed += ms;
            if self.interval.elapsed(ms, 100) {
                self.cursor.step(true);
            }
        }
        fn panel_hidden(&self) -> bool {
            self.hidden
        }
        fn hides_unused_after_ms(&self) -> Option<u64> {
            self.hides_after
        }
        fn hide_unused_panel(&mut self) {
            self.hidden = true;
        }
        /// Items are ten units wide, side by side, as `frame` draws them.
        fn touch(&mut self, (x, _): (f64, f64)) -> bool {
            let index = (x / 10.0).floor();
            if self.hidden || index < 0.0 {
                return false;
            }
            let index = index as usize;
            let found = ITEMS
                .get(index)
                .is_some_and(|item| self.cursor.go_to(&[], index, item));
            if found {
                self.touches.0 += 1;
            }
            found
        }
        fn touch_ended(&mut self) {
            self.touches.1 += 1;
        }
        fn handle(&mut self, action: Action) -> Option<Self::Selection> {
            if std::mem::take(&mut self.hidden) {
                return None;
            }
            if action == Action::Select {
                self.selects.push(self.touches.0 > self.touches.1);
            }
            match action {
                Action::Select => {
                    if let crate::scan_tree::Selection::Leaf(value) = self.cursor.select() {
                        return Some(value);
                    }
                }
                Action::Next => {
                    self.cursor.step(true);
                }
                Action::Back => {
                    self.cursor.step(false);
                }
                _ => {}
            }
            None
        }
        fn reset(&mut self) {
            self.cursor.reset();
            self.interval.reset();
        }
        fn frame(&self) -> Frame {
            Frame {
                tiles: vec![],
                label: None,
                strips: vec![Rect {
                    x: self.cursor.index() as f64 * 10.0,
                    y: 0.0,
                    width: 10.0,
                    height: 10.0,
                }],
                ..Frame::default()
            }
        }
        fn phase(&self) -> usize {
            self.cursor.index()
        }
    }
    #[test]
    fn a_touch_selects_the_item_under_it_and_counts_as_using_a_switch() {
        let mut s = hiding_after(1000, true);
        tick_for(&mut s, 950);
        s.technique.interval.reset();
        let before = s.technique.phase();
        // A miss is not use, chooses nothing and leaves the scan alone.
        for miss in [(30.0, 0.0), (-1.0, 0.0), (1000.0, 0.0)] {
            assert_eq!(s.touched(miss), None, "the miss took nothing");
        }
        assert_eq!(s.technique.phase(), before);
        assert_eq!(s.technique.touches, (0, 0));
        assert!(s.technique.selects.is_empty());
        // A hit selects, as a touch, and the touch is over afterwards.
        assert_eq!(s.touched((25.0, 3.0)), Some(Some("three")));
        assert_eq!(s.technique.touches, (1, 1));
        assert_eq!(s.technique.selects, [true]);
        // The selection ended the session, so the next touch finds nothing
        // to choose and does not start one.
        assert!(!s.active());
        assert_eq!(s.touch((5.0, 0.0)), None);
        assert!(!s.active());
        assert_eq!(s.technique.touches, (1, 1));
        // A switch Select after a touch is not handled as one.
        s.action(Action::Select);
        assert_eq!(s.action(Action::Select), Some("one"));
        assert_eq!(s.technique.selects, [true, false]);
    }
    #[test]
    fn a_touch_starts_the_time_to_hide_again_and_cannot_reach_a_hidden_panel() {
        struct Sticky(Items);
        impl Technique for Sticky {
            type Selection = &'static str;
            type Phase = usize;
            fn start(&mut self) -> Option<Self::Selection> {
                self.0.start()
            }
            fn advance(&mut self, _: u64) {}
            fn touch(&mut self, at: (f64, f64)) -> bool {
                self.0.touch(at)
            }
            fn touch_ended(&mut self) {
                self.0.touch_ended()
            }
            // Choosing an item keeps the panel open, as a keyboard does.
            fn handle(&mut self, action: Action) -> Option<Self::Selection> {
                self.0.handle(action)
            }
            fn complete_on_selection(&self) -> bool {
                false
            }
            fn reset(&mut self) {
                self.0.reset()
            }
            fn frame(&self) -> Frame {
                self.0.frame()
            }
            fn phase(&self) -> usize {
                self.0.phase()
            }
            fn panel_hidden(&self) -> bool {
                self.0.panel_hidden()
            }
            fn hides_unused_after_ms(&self) -> Option<u64> {
                self.0.hides_unused_after_ms()
            }
            fn hide_unused_panel(&mut self) {
                self.0.hide_unused_panel()
            }
        }
        let mut s = Session::new(
            Sticky(Items {
                hides_after: Some(1000),
                ..Items::default()
            }),
            false,
        );
        s.action(Action::Select);
        let wait = |s: &mut Session<Sticky>, ms: u64| {
            for _ in 0..ms / 50 {
                s.tick(50, false);
            }
        };
        wait(&mut s, 950);
        assert_eq!(s.touch((15.0, 0.0)), Some("two"));
        assert!(s.active());
        // The whole time again from the touch.
        wait(&mut s, 950);
        assert!(!s.technique.panel_hidden());
        // A miss does not start it again.
        assert_eq!(s.touch((35.0, 0.0)), None);
        wait(&mut s, 50);
        assert!(s.technique.panel_hidden());
        // Nothing is drawn, so nothing can be touched, and the panel stays hidden.
        assert_eq!(s.touch((15.0, 0.0)), None);
        assert!(s.technique.panel_hidden());
        assert_eq!(s.technique.0.touches, (1, 1));
    }
    #[test]
    fn item_technique_uses_shared_timing_pause_and_selection() {
        let mut s = Session::new(Items::default(), true);
        s.action(Action::Select);
        s.tick(100, false);
        s.action(Action::Pause);
        s.tick(100, false);
        assert_eq!(s.technique.phase(), 1);
        s.action(Action::Pause);
        s.tick(100, true);
        assert_eq!(s.technique.phase(), 1);
        assert_eq!(s.action(Action::Select), Some("two"));
        assert!(!s.active());
        assert!(s.frame().strips.is_empty());
        s.action(Action::Select);
        assert_eq!(s.technique.phase(), 0);
    }
    #[test]
    fn manual_items_wrap_and_cancel() {
        let mut s = Session::new(Items::default(), false);
        s.action(Action::Select);
        s.tick(1000, false);
        assert_eq!(s.technique.phase(), 0);
        s.action(Action::Back);
        assert_eq!(s.technique.phase(), 2);
        s.action(Action::Next);
        assert_eq!(s.technique.phase(), 0);
        s.action(Action::Cancel);
        assert!(!s.active());
        assert!(s.frame().strips.is_empty());
    }
    #[test]
    fn delayed_and_zero_ticks_are_bounded() {
        let mut s = Session::new(Items::default(), true);
        s.action(Action::Select);
        s.tick(0, false);
        s.tick(10000, false);
        assert_eq!(s.technique.elapsed, MAX_ELAPSED_MS);
    }
    #[test]
    fn an_unused_panel_hides_at_its_time_and_a_switch_brings_it_back() {
        for automatic in [false, true] {
            let mut s = hiding_after(1000, automatic);
            tick_for(&mut s, 950);
            assert!(!s.technique.hidden);
            assert!(!s.paused());
            s.tick(50, false);
            assert!(s.technique.hidden);
            assert!(s.paused());
            // Nothing moves while it is hidden.
            let place = s.technique.phase();
            tick_for(&mut s, 5000);
            assert_eq!(s.technique.phase(), place);
            assert!(s.technique.hidden);
            // The press that brings it back neither moves nor chooses, and
            // the panel gets its whole time again.
            assert_eq!(s.action(Action::Next), None);
            assert!(s.active());
            assert!(!s.technique.hidden);
            assert_eq!(s.technique.phase(), place);
            tick_for(&mut s, 950);
            assert!(!s.technique.hidden);
            s.tick(50, false);
            assert!(s.technique.hidden);
        }
    }
    #[test]
    fn a_session_rests_only_on_what_its_technique_keeps_on_screen() {
        // Nothing is kept on screen, so an ended session stays ended.
        let mut ended = Session::new(Items::default(), true);
        assert!(!ended.rest());
        assert!(!ended.active());
        // Kept on screen, the items come back when the selection ends the
        // scan, from the first one, unpaused and with their whole time to hide.
        let mut s = hiding_after(1000, true);
        s.technique.rests = true;
        tick_for(&mut s, 800);
        assert_eq!(s.technique.phase(), 2);
        assert_eq!(s.action(Action::Select), Some("three"));
        assert!(!s.active());
        assert!(s.rest());
        assert!(s.active());
        assert!(!s.paused());
        assert_eq!(s.technique.phase(), 0);
        tick_for(&mut s, 950);
        assert!(!s.technique.hidden);
        s.tick(50, false);
        assert!(s.technique.hidden);
    }
    #[test]
    fn a_highlight_due_to_move_as_its_panel_hides_stays_where_it_was_seen() {
        let mut s = hiding_after(1000, true);
        tick_for(&mut s, 950);
        let seen = s.technique.phase();
        // The tenth step and the time to hide both fall on this tick.
        s.tick(50, false);
        assert!(s.technique.hidden);
        assert_eq!(s.technique.phase(), seen);
        s.action(Action::Select);
        assert_eq!(s.technique.phase(), seen);
        // Without a time to hide, the same tick moves the highlight.
        let mut scanning = Session::new(Items::default(), true);
        scanning.action(Action::Select);
        tick_for(&mut scanning, 950);
        assert_eq!(scanning.technique.phase(), seen);
        scanning.tick(50, false);
        assert_ne!(scanning.technique.phase(), seen);
    }
    #[test]
    fn a_panel_that_hid_unused_comes_back_on_any_switch_which_does_nothing_else() {
        for switch in [
            Action::Select,
            Action::Next,
            Action::Back,
            Action::Pause,
            Action::HidePanel,
            Action::Reverse,
            Action::ToggleMouseBlocks,
            Action::ToggleAutoSelect,
            Action::ClickAtPointer,
        ] {
            let mut s = hiding_after(1000, false);
            s.action(Action::Next);
            let seen = s.technique.phase();
            // Showing, each switch does what it always does.
            assert_eq!(s.waking(switch.clone()), switch);
            tick_for(&mut s, 1000);
            assert!(s.technique.hidden);
            // Hidden, the runtime sends the same press as the one that wakes.
            assert_eq!(s.waking(switch.clone()), Action::HidePanel, "{switch:?}");
            assert_eq!(s.action(switch.clone()), None);
            assert!(!s.technique.hidden, "{switch:?}");
            assert!(!s.paused());
            assert_eq!(s.technique.phase(), seen, "{switch:?}");
            assert_eq!(s.waking(switch.clone()), switch);
        }
    }
    #[test]
    fn a_switch_that_opens_a_panel_or_ends_the_scan_still_does_when_the_panel_hid_unused() {
        for switch in [
            Action::OpenKeyboard,
            Action::OpenPoint,
            Action::OpenMouse,
            Action::OpenCustomPanel("greetings".into()),
            Action::Stop,
            Action::Cancel,
        ] {
            let mut s = hiding_after(1000, false);
            tick_for(&mut s, 1000);
            assert!(s.technique.hidden);
            assert_eq!(s.waking(switch.clone()), switch);
        }
        let mut s = hiding_after(1000, false);
        tick_for(&mut s, 1000);
        s.action(Action::Stop);
        assert!(!s.active());
    }
    #[test]
    fn a_panel_the_user_hid_waits_for_select_even_after_one_that_hid_unused() {
        let mut s = hiding_after(1000, false);
        let hidden_by_user = |s: &mut Session<Items>| {
            s.technique.hidden = true;
            for switch in [Action::Next, Action::Pause, Action::ClickAtPointer] {
                assert_eq!(s.waking(switch.clone()), switch);
                assert_eq!(s.action(switch), None);
                assert!(s.technique.hidden);
            }
            s.action(Action::Select);
            assert!(!s.technique.hidden);
        };
        hidden_by_user(&mut s);
        tick_for(&mut s, 1000);
        assert!(s.technique.hidden);
        s.action(Action::Next);
        assert!(!s.technique.hidden);
        hidden_by_user(&mut s);
        // A panel shown again without a switch, as trying one from its
        // editor does, leaves every switch its own action.
        tick_for(&mut s, 1000);
        assert!(s.wakes_panel());
        s.begin_with(|items| items.hidden = false);
        assert!(!s.wakes_panel());
        assert_eq!(s.waking(Action::Next), Action::Next);
    }
    #[test]
    fn a_panel_left_on_screen_with_scanning_off_hides_at_its_time_without_moving() {
        let mut s = hiding_after(1000, true);
        tick_for(&mut s, 400);
        let seen = s.technique.phase();
        // A stall counts no more here than it does while scanning.
        assert!(!s.wait_unused(10_000));
        assert!(!s.wait_unused(0));
        for _ in 0..6 {
            assert!(!s.wait_unused(50));
        }
        assert!(s.wait_unused(50));
        assert!(s.technique.hidden);
        assert_eq!(s.technique.phase(), seen);
        assert!(s.wakes_panel());
        // Hidden already, or with no scan started, there is nothing to hide.
        assert!(!s.wait_unused(10_000));
        s.action(Action::Next);
        assert!(!s.wakes_panel());
        let mut idle = Session::new(
            Items {
                hides_after: Some(1000),
                ..Items::default()
            },
            true,
        );
        for _ in 0..40 {
            assert!(!idle.wait_unused(250));
        }
    }
    #[test]
    fn using_or_holding_a_switch_starts_the_time_to_hide_again() {
        type Use = fn(&mut Session<Items>);
        let uses: [Use; 5] = [
            |s| {
                s.action(Action::Next);
            },
            |s| {
                s.action(Action::Reverse);
            },
            // Pause and its resume are handled by the session alone.
            |s| {
                s.action(Action::Pause);
            },
            // A switch whose action runs outside the scan.
            Session::switch_used,
            |s| s.tick(50, true),
        ];
        for used in uses {
            let mut s = hiding_after(1000, false);
            for _ in 0..5 {
                tick_for(&mut s, 950);
                used(&mut s);
            }
            assert!(!s.technique.hidden);
            tick_for(&mut s, 950);
            assert!(!s.technique.hidden);
            s.tick(50, false);
            assert!(s.technique.hidden);
        }
    }
    #[test]
    fn a_held_switch_keeps_the_panel_however_long_it_is_held() {
        let mut s = hiding_after(1000, true);
        for _ in 0..200 {
            s.tick(50, true);
        }
        assert!(!s.technique.hidden);
        tick_for(&mut s, 950);
        assert!(!s.technique.hidden);
        s.tick(50, false);
        assert!(s.technique.hidden);
    }
    #[test]
    fn a_paused_panel_hides_and_comes_back_paused() {
        let mut s = hiding_after(1000, true);
        s.action(Action::Pause);
        tick_for(&mut s, 1000);
        assert!(s.technique.hidden);
        s.action(Action::Select);
        assert!(!s.technique.hidden);
        assert!(s.paused());
        let place = s.technique.phase();
        tick_for(&mut s, 500);
        assert_eq!(s.technique.phase(), place);
    }
    #[test]
    fn time_counts_only_while_a_panel_that_can_hide_is_showing() {
        // Nothing hides without a time.
        let mut s = Session::new(Items::default(), false);
        s.action(Action::Select);
        tick_for(&mut s, 60_000);
        assert!(!s.technique.hidden);
        // Time before the panel could hide is not held against it.
        s.technique.hides_after = Some(1000);
        tick_for(&mut s, 950);
        assert!(!s.technique.hidden);
        s.technique.hides_after = None;
        s.tick(50, false);
        s.technique.hides_after = Some(1000);
        tick_for(&mut s, 950);
        assert!(!s.technique.hidden);
        s.tick(50, false);
        assert!(s.technique.hidden);
        // A scan that has not started has no panel to hide.
        let mut idle = Session::new(
            Items {
                hides_after: Some(1000),
                ..Items::default()
            },
            false,
        );
        tick_for(&mut idle, 5000);
        assert!(!idle.technique.hidden);
        idle.action(Action::Select);
        tick_for(&mut idle, 950);
        assert!(!idle.technique.hidden);
    }
    #[test]
    fn a_stalled_tick_counts_no_more_than_the_scan_does() {
        let mut s = hiding_after(1000, false);
        // Three ticks after a stall are 750 ms of scan time, not 30 seconds.
        for _ in 0..3 {
            s.tick(10_000, false);
        }
        assert!(!s.technique.hidden);
        s.tick(10_000, false);
        assert!(s.technique.hidden);
    }
    #[test]
    fn a_scan_that_ends_or_starts_from_its_editor_gets_the_whole_time() {
        let mut s = hiding_after(1000, false);
        tick_for(&mut s, 950);
        s.action(Action::Stop);
        assert!(!s.active());
        tick_for(&mut s, 5000);
        assert!(!s.technique.hidden);
        s.begin_with(|_| ());
        tick_for(&mut s, 950);
        assert!(!s.technique.hidden);
        // Opened again without a switch, as trying a panel does.
        s.begin_with(|_| ());
        tick_for(&mut s, 950);
        assert!(!s.technique.hidden);
        s.tick(50, false);
        assert!(s.technique.hidden);
        // A failure shown after the scan ended, with no switch in between.
        let mut failed = hiding_after(1000, false);
        tick_for(&mut failed, 950);
        failed.reset();
        failed.execution_failed("Input failed.".into());
        tick_for(&mut failed, 950);
        assert!(!failed.technique.hidden);
        failed.tick(50, false);
        assert!(failed.technique.hidden);
    }
    #[test]
    fn interval_reset_discards_previous_progress() {
        let mut timer = Interval::default();
        assert!(!timer.elapsed(70, 100));
        timer.reset();
        assert!(!timer.elapsed(40, 100));
        assert!(timer.elapsed(60, 100));
    }
}
