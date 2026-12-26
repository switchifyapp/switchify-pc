use std::sync::mpsc::{self, Receiver, Sender};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use tauri::AppHandle;
use tiny_skia::{Color, LineCap, Paint, PathBuilder, Pixmap, Stroke, StrokeDash, Transform};

use crate::input::PointerFeedback;
use crate::mouse_repeat::RepeatCommand;
use crate::state::{emit_state, set_activity, ActivityKind, AppSettings, SharedModel};

#[cfg(target_os = "macos")]
#[path = "overlay_macos.rs"]
pub(crate) mod platform;
#[cfg(target_os = "windows")]
#[path = "overlay_windows.rs"]
pub(crate) mod platform;

const FOLLOW_INTERVAL: Duration = Duration::from_millis(75);
const DEFAULT_DURATION: Duration = Duration::from_millis(900);
const LANDING_DURATION: Duration = Duration::from_millis(300);
const SECOND_RING_DELAY: Duration = Duration::from_millis(150);
const DOUBLE_CLICK_DURATION: Duration = Duration::from_millis(550);

#[derive(Debug, Clone, Copy, PartialEq)]
pub(crate) struct CursorOverlayVisualTokens {
    pub window_size: u32,
    pub unit: f32,
    pub ring_diameter: f32,
    pub ring_stroke: f32,
    pub glow_stroke: f32,
    pub drag_dot_diameter: f32,
    pub ring_alpha: u8,
    pub glow_alpha: u8,
    pub drag_glow_alpha: u8,
    pub drag_dot_alpha: u8,
    pub drag_ring_extra_stroke: f32,
    pub drag_glow_scale: f32,
}

impl CursorOverlayVisualTokens {
    fn create(logical_size: u32, scale: f64) -> Self {
        let logical_size = if logical_size > 0 { logical_size } else { 128 };
        let scale = normalized_scale(scale);
        let logical = logical_size as f32;
        let physical_window_size = (logical_size as f64 * scale).round();
        let scale = scale as f32;
        let ring_diameter = logical * 0.5625 * scale;
        Self {
            window_size: (physical_window_size as u32).max(1),
            unit: logical * scale,
            ring_diameter,
            ring_stroke: (4.0 * scale).max(logical * 0.039 * scale),
            glow_stroke: (18.0 * scale).max(logical * 0.1875 * scale),
            drag_dot_diameter: ring_diameter * 0.22,
            ring_alpha: 250,
            glow_alpha: 62,
            drag_glow_alpha: 66,
            drag_dot_alpha: 240,
            drag_ring_extra_stroke: 1.0,
            drag_glow_scale: 1.08,
        }
    }
}

#[derive(Clone)]
pub struct CursorOverlay {
    sender: Sender<Command>,
    gate: VisibilityGate,
}

/// Shared with the native hosts: checks happen at presentation time, not just
/// when work is queued. Never hold this lock while dispatching to AppKit.
#[derive(Clone, Default)]
pub(crate) struct VisibilityGate(Arc<Mutex<Visibility>>);
#[derive(Default)]
struct Visibility {
    epoch: u64,
    suppressed: bool,
    hidden: bool,
    mouse: bool,
}
impl VisibilityGate {
    pub(crate) fn present(
        &self,
        epoch: u64,
        render: impl FnOnce() -> Result<(), String>,
    ) -> Result<(), String> {
        let state = self.0.lock().unwrap_or_else(|p| p.into_inner());
        if state.epoch == epoch && (!state.suppressed || state.mouse) {
            render()
        } else {
            Ok(())
        }
    }
    pub(crate) fn hide(&self, epoch: Option<u64>, hide: impl FnOnce()) {
        let mut state = self.0.lock().unwrap_or_else(|p| p.into_inner());
        hide();
        if epoch == Some(state.epoch) && state.suppressed {
            state.hidden = true;
        }
    }
}

impl CursorOverlay {
    pub fn install(app: AppHandle, shared: SharedModel) -> Self {
        let (sender, receiver) = mpsc::channel();
        let gate = VisibilityGate::default();
        platform::spawn(app, shared, receiver, gate.clone());
        Self { sender, gate }
    }

    fn send(&self, command: Command) {
        let state = self.gate.0.lock().unwrap_or_else(|p| p.into_inner());
        let _ = self
            .sender
            .send(Command::Scoped(state.epoch, Box::new(command)));
    }

    pub(crate) fn suppress_for_scan(&self) -> Result<u64, String> {
        let mut state = self.gate.0.lock().unwrap_or_else(|p| p.into_inner());
        state.epoch += 1;
        state.suppressed = true;
        state.hidden = false;
        state.mouse = false;
        self.sender
            .send(Command::Suppress(state.epoch))
            .map_err(|_| "Cursor overlay is unavailable.".to_string())?;
        Ok(state.epoch)
    }

    pub(crate) fn scan_ready(&self, epoch: u64) -> bool {
        let state = self.gate.0.lock().unwrap_or_else(|p| p.into_inner());
        state.epoch == epoch && state.suppressed && state.hidden
    }

    /// Feedback from the current scanning mouse is the only feedback allowed
    /// to render while the scan owns the overlay.
    pub(crate) fn show_scan_mouse(
        &self,
        epoch: u64,
        feedback: PointerFeedback,
        settings: AppSettings,
    ) -> Result<(), String> {
        let mut state = self.gate.0.lock().unwrap_or_else(|p| p.into_inner());
        if state.epoch != epoch || !state.suppressed || !state.hidden {
            return Err("Mouse overlay scan token is no longer active.".into());
        }
        state.mouse = true;
        self.sender
            .send(Command::ScanMouse(epoch, feedback, settings))
            .map_err(|_| "Cursor overlay is unavailable.".to_string())
    }

    pub(crate) fn end_scan_mouse(&self, epoch: u64) {
        let mut state = self.gate.0.lock().unwrap_or_else(|p| p.into_inner());
        if state.epoch == epoch && state.suppressed && state.mouse {
            state.mouse = false;
            let _ = self.sender.send(Command::EndScanMouse(epoch));
        }
    }

    /// Called only after all scanner windows have been hidden.
    pub(crate) fn release_scan(&self, epoch: u64) {
        let mut state = self.gate.0.lock().unwrap_or_else(|p| p.into_inner());
        if state.epoch != epoch || !state.suppressed {
            return;
        }
        state.epoch += 1;
        state.suppressed = false;
        state.hidden = false;
        state.mouse = false;
        let _ = self.sender.send(Command::Resume(state.epoch));
    }

    pub fn show(&self, feedback: PointerFeedback, settings: AppSettings) {
        self.send(Command::Show(feedback, settings));
    }

    pub fn mark_control_active(&self, settings: AppSettings) {
        self.send(Command::MarkControlActive(settings));
    }

    pub fn apply_settings(&self, settings: AppSettings) {
        self.send(Command::ApplySettings(settings));
    }

    pub fn hide_for_typing(&self) {
        self.send(Command::HideForTyping);
    }

    pub fn show_dwell(&self, permille: u16, settings: AppSettings) {
        self.send(Command::ShowDwell(permille.min(1000), settings));
    }

    pub fn end_dwell(&self) {
        self.send(Command::EndDwell);
    }

    pub fn begin_repeat(
        &self,
        generation: u64,
        command: RepeatCommand,
        accelerated: bool,
        dragging: bool,
        settings: AppSettings,
    ) {
        self.send(Command::BeginRepeat(
            generation,
            command,
            accelerated,
            dragging,
            settings,
        ));
    }

    pub fn end_repeat(&self, generation: u64) {
        self.send(Command::EndRepeat(generation));
    }

    pub fn end_session(&self) {
        self.send(Command::EndSession);
    }
}

pub(crate) enum Command {
    Scoped(u64, Box<Command>),
    Suppress(u64),
    Resume(u64),
    ScanMouse(u64, PointerFeedback, AppSettings),
    EndScanMouse(u64),
    Show(PointerFeedback, AppSettings),
    MarkControlActive(AppSettings),
    ApplySettings(AppSettings),
    HideForTyping,
    ShowDwell(u16, AppSettings),
    EndDwell,
    BeginRepeat(u64, RepeatCommand, bool, bool, AppSettings),
    EndRepeat(u64),
    EndSession,
}

#[derive(Debug, Clone, PartialEq)]
pub(crate) struct Frame {
    pub feedback: PointerFeedback,
    pub logical_size: u32,
    pub color: [u8; 3],
    pub crosshairs: bool,
    click_elapsed: Duration,
}

pub(crate) enum Update {
    Render(Frame),
    Hide,
    None,
    Shutdown,
}

pub(crate) struct OverlayEngine {
    settings: AppSettings,
    feedback: Option<PointerFeedback>,
    control_active: bool,
    drag_active: bool,
    repeat_generation: Option<u64>,
    dwell_active: bool,
    deadline: Option<Instant>,
    next_follow: Instant,
    visible: bool,
    typing_suppressed: bool,
    scan_mouse: bool,
}

impl OverlayEngine {
    fn clear_scan_feedback(&mut self) {
        self.feedback = None;
        self.drag_active = false;
        self.repeat_generation = None;
        self.dwell_active = false;
        self.deadline = None;
        self.visible = false;
    }

    fn resume_after_scan(&mut self, now: Instant) -> Update {
        self.clear_scan_feedback();
        if self.control_active {
            self.handle(Command::MarkControlActive(self.settings.clone()), now)
        } else {
            Update::None
        }
    }
    pub(crate) fn new(now: Instant) -> Self {
        Self {
            settings: AppSettings::default(),
            feedback: None,
            control_active: false,
            drag_active: false,
            repeat_generation: None,
            dwell_active: false,
            deadline: None,
            next_follow: now,
            visible: false,
            typing_suppressed: false,
            scan_mouse: false,
        }
    }

    fn show_scan_mouse(
        &mut self,
        feedback: PointerFeedback,
        mut settings: AppSettings,
        now: Instant,
    ) -> Update {
        let dragging = self.scan_mouse && self.drag_active;
        self.scan_mouse = true;
        settings.cursor_overlay_enabled = true;
        settings.cursor_overlay_visibility = "whileControlling".into();
        let update = self.handle(Command::Show(feedback, settings), now);
        if dragging
            && matches!(
                feedback,
                PointerFeedback::Scroll { .. } | PointerFeedback::RepeatScroll { .. }
            )
        {
            self.drag_active = true;
        }
        if matches!(
            feedback,
            PointerFeedback::RepeatMove { .. } | PointerFeedback::RepeatScroll { .. }
        ) {
            self.deadline = None;
        }
        update
    }

    fn end_scan_mouse(&mut self, now: Instant) -> Update {
        self.scan_mouse = false;
        self.handle(Command::EndSession, now)
    }

    pub(crate) fn handle(&mut self, command: Command, now: Instant) -> Update {
        match command {
            Command::Scoped(_, _)
            | Command::Suppress(_)
            | Command::Resume(_)
            | Command::ScanMouse(..)
            | Command::EndScanMouse(_) => {
                unreachable!("handled by overlay worker")
            }
            Command::Show(feedback, settings) => {
                self.typing_suppressed = false;
                self.settings = settings;
                if !self.settings.cursor_overlay_enabled {
                    return self.hide();
                }
                self.control_active = true;
                self.drag_active = matches!(
                    feedback,
                    PointerFeedback::Drag | PointerFeedback::RepeatMove { dragging: true, .. }
                );
                self.deadline = deadline_for(feedback, self.persistent(), now);
                self.feedback = Some(feedback);
                self.next_follow = now + FOLLOW_INTERVAL;
                self.visible = true;
                Update::Render(self.frame(feedback, now))
            }
            Command::MarkControlActive(settings) => {
                self.settings = settings;
                self.control_active = true;
                if self.typing_suppressed {
                    return self.hide();
                }
                if !self.settings.cursor_overlay_enabled {
                    return self.hide();
                }
                if self.settings.cursor_overlay_visibility == "whileControlling"
                    && self.feedback.is_none()
                {
                    self.feedback = Some(PointerFeedback::Move);
                    self.next_follow = now + FOLLOW_INTERVAL;
                    self.visible = true;
                    return Update::Render(self.frame(PointerFeedback::Move, now));
                }
                Update::None
            }
            Command::ApplySettings(settings) => {
                self.settings = settings;
                if self.typing_suppressed {
                    return self.hide();
                }
                if !self.settings.cursor_overlay_enabled && !self.dwell_active {
                    return self.hide();
                }
                if self.visible || self.repeat_generation.is_some() {
                    let feedback = self.feedback.unwrap_or(PointerFeedback::Move);
                    if !matches!(feedback, PointerFeedback::Click { .. }) {
                        self.deadline = deadline_for(feedback, self.persistent(), now);
                    }
                    self.visible = true;
                    return Update::Render(self.frame(feedback, now));
                }
                Update::None
            }
            Command::HideForTyping => {
                self.typing_suppressed = true;
                self.deadline = None;
                self.hide()
            }
            Command::ShowDwell(permille, settings) => {
                self.settings = settings;
                if self.typing_suppressed {
                    return self.hide();
                }
                self.control_active = true;
                self.dwell_active = true;
                let feedback = PointerFeedback::DwellProgress { permille };
                self.feedback = Some(feedback);
                self.deadline = None;
                self.next_follow = now + FOLLOW_INTERVAL;
                self.visible = true;
                Update::Render(self.frame(feedback, now))
            }
            Command::EndDwell => {
                if !self.dwell_active {
                    return Update::None;
                }
                self.dwell_active = false;
                if self.typing_suppressed {
                    self.feedback = None;
                    return self.hide();
                }
                if self.control_active
                    && self.settings.cursor_overlay_enabled
                    && (self.drag_active
                        || self.repeat_generation.is_some()
                        || self.settings.cursor_overlay_visibility == "whileControlling")
                {
                    let feedback = if self.drag_active {
                        PointerFeedback::Drag
                    } else {
                        self.feedback
                            .filter(|feedback| {
                                !matches!(feedback, PointerFeedback::DwellProgress { .. })
                            })
                            .unwrap_or(PointerFeedback::Move)
                    };
                    self.feedback = Some(feedback);
                    self.next_follow = now + FOLLOW_INTERVAL;
                    self.visible = true;
                    Update::Render(self.frame(feedback, now))
                } else {
                    self.feedback = None;
                    self.hide()
                }
            }
            Command::BeginRepeat(generation, command, accelerated, dragging, settings) => {
                self.typing_suppressed = false;
                self.settings = settings;
                // Key repeats carry no pointer feedback: the runtimes hide the
                // overlay rather than beginning one. Checked before any state is
                // touched so this safety net cannot leave stale feedback behind
                // for a later re-render.
                if !self.settings.cursor_overlay_enabled || command.repeat_key().is_some() {
                    self.feedback = None;
                    return self.hide();
                }
                self.control_active = true;
                self.drag_active = dragging;
                self.repeat_generation = Some(generation);
                let feedback = match command {
                    RepeatCommand::Move { .. } => PointerFeedback::RepeatMove {
                        accelerated,
                        dragging,
                    },
                    RepeatCommand::Scroll { dx, dy } => PointerFeedback::RepeatScroll { dx, dy },
                    RepeatCommand::Key { .. } => return self.hide(),
                };
                self.feedback = Some(feedback);
                self.deadline = None;
                self.next_follow = now + FOLLOW_INTERVAL;
                self.visible = true;
                Update::Render(self.frame(feedback, now))
            }
            Command::EndRepeat(generation) => {
                if self.repeat_generation != Some(generation) {
                    return Update::None;
                }
                self.repeat_generation = None;
                if self.typing_suppressed {
                    self.feedback = None;
                    return self.hide();
                }
                if self.control_active
                    && self.settings.cursor_overlay_enabled
                    && (self.drag_active
                        || self.settings.cursor_overlay_visibility == "whileControlling")
                {
                    let feedback = if self.drag_active {
                        PointerFeedback::Drag
                    } else {
                        PointerFeedback::Move
                    };
                    self.feedback = Some(feedback);
                    self.next_follow = now + FOLLOW_INTERVAL;
                    self.visible = true;
                    Update::Render(self.frame(feedback, now))
                } else {
                    self.feedback = None;
                    self.hide()
                }
            }
            Command::EndSession => {
                self.control_active = false;
                self.drag_active = false;
                self.repeat_generation = None;
                self.dwell_active = false;
                self.feedback = None;
                self.deadline = None;
                self.typing_suppressed = false;
                self.hide()
            }
        }
    }

    pub(crate) fn tick(&mut self, now: Instant) -> Update {
        if let Some(deadline) = self.deadline {
            if now >= deadline {
                self.deadline = None;
                if self.persistent() {
                    self.feedback = Some(PointerFeedback::Move);
                } else {
                    self.feedback = None;
                    return self.hide();
                }
            }
        }
        // Clicks animate on each worker tick, including in on-input mode.
        let clicking = matches!(self.feedback, Some(PointerFeedback::Click { .. }));
        if self.visible && (clicking || (self.persistent() && now >= self.next_follow)) {
            if !clicking {
                self.next_follow = now + FOLLOW_INTERVAL;
            }
            let feedback = if self.drag_active && self.repeat_generation.is_none() {
                PointerFeedback::Drag
            } else {
                self.feedback.unwrap_or(PointerFeedback::Move)
            };
            return Update::Render(self.frame(feedback, now));
        }
        Update::None
    }

    fn persistent(&self) -> bool {
        self.drag_active
            || self.dwell_active
            || self.repeat_generation.is_some()
            || (self.control_active
                && self.settings.cursor_overlay_visibility == "whileControlling")
    }

    fn frame(&self, feedback: PointerFeedback, now: Instant) -> Frame {
        Frame {
            feedback,
            logical_size: match self.settings.cursor_overlay_size.as_str() {
                "small" => 96,
                "large" => 176,
                _ => 128,
            },
            color: color_for(&self.settings.cursor_overlay_color),
            crosshairs: self.settings.cursor_crosshairs,
            click_elapsed: self.deadline.map_or(Duration::ZERO, |deadline| {
                duration_for(feedback).saturating_sub(deadline.saturating_duration_since(now))
            }),
        }
    }

    fn hide(&mut self) -> Update {
        let was_visible = self.visible;
        self.visible = false;
        if was_visible {
            Update::Hide
        } else {
            Update::None
        }
    }
}

fn duration_for(feedback: PointerFeedback) -> Duration {
    match feedback {
        PointerFeedback::Click { count: 2, .. } => DOUBLE_CLICK_DURATION,
        PointerFeedback::Click { .. } | PointerFeedback::Scroll { .. } => LANDING_DURATION,
        PointerFeedback::Move
        | PointerFeedback::Drag
        | PointerFeedback::DwellProgress { .. }
        | PointerFeedback::RepeatMove { .. }
        | PointerFeedback::RepeatScroll { .. } => DEFAULT_DURATION,
    }
}

fn deadline_for(feedback: PointerFeedback, persistent: bool, now: Instant) -> Option<Instant> {
    if persistent && matches!(feedback, PointerFeedback::Move | PointerFeedback::Drag) {
        None
    } else {
        Some(now + duration_for(feedback))
    }
}

fn color_for(value: &str) -> [u8; 3] {
    match value {
        "green" => [132, 255, 145],
        "blue" => [100, 166, 255],
        "yellow" => [255, 209, 102],
        "white" => [255, 255, 255],
        _ => [211, 47, 47],
    }
}

pub(crate) fn render_marker(frame: &Frame, scale: f64) -> Pixmap {
    let scale = normalized_scale(scale);
    let tokens = CursorOverlayVisualTokens::create(frame.logical_size, scale);
    let mut pixmap =
        Pixmap::new(tokens.window_size, tokens.window_size).expect("valid overlay pixmap size");
    let unit = tokens.unit;
    let center = tokens.window_size as f32 / 2.0;
    match frame.feedback {
        PointerFeedback::DwellProgress { permille } => {
            draw_dwell_progress(&mut pixmap, center, unit, frame.color, permille)
        }
        PointerFeedback::Click { .. } => draw_landing(&mut pixmap, center, unit, frame),
        PointerFeedback::Scroll { dx, dy } => {
            draw_ring(&mut pixmap, center, tokens, frame.color, false);
            draw_scroll(&mut pixmap, center, unit, frame.color, dx, dy);
        }
        PointerFeedback::RepeatScroll { dx, dy } => {
            draw_ring(&mut pixmap, center, tokens, frame.color, false);
            draw_scroll(&mut pixmap, center, unit, frame.color, dx, dy);
        }
        PointerFeedback::RepeatMove {
            accelerated,
            dragging,
        } => {
            draw_ring(&mut pixmap, center, tokens, frame.color, dragging);
            if accelerated {
                draw_repeat_progress(&mut pixmap, center, unit, frame.color);
            }
        }
        PointerFeedback::Drag => draw_ring(&mut pixmap, center, tokens, frame.color, true),
        PointerFeedback::Move => draw_ring(&mut pixmap, center, tokens, frame.color, false),
    }
    pixmap
}

pub(crate) fn draw_dwell_progress(
    pixmap: &mut Pixmap,
    center: f32,
    unit: f32,
    color: [u8; 3],
    permille: u16,
) {
    let radius = unit * 0.29;
    let width = (unit * 0.045).max(3.0);
    let segments = 64usize;
    let mut background = PathBuilder::new();
    let mut progress = PathBuilder::new();
    for index in 0..=segments {
        let angle =
            -std::f32::consts::FRAC_PI_2 + std::f32::consts::TAU * index as f32 / segments as f32;
        let x = center + radius * angle.cos();
        let y = center + radius * angle.sin();
        if index == 0 {
            background.move_to(x, y);
        } else {
            background.line_to(x, y);
        }
    }
    let visible = ((usize::from(permille.min(1000)) * segments) / 1000).max(1);
    for index in 0..=visible {
        let angle =
            -std::f32::consts::FRAC_PI_2 + std::f32::consts::TAU * index as f32 / segments as f32;
        let x = center + radius * angle.cos();
        let y = center + radius * angle.sin();
        if index == 0 {
            progress.move_to(x, y);
        } else {
            progress.line_to(x, y);
        }
    }
    let stroke = |width| Stroke {
        width,
        line_cap: LineCap::Round,
        ..Stroke::default()
    };
    let mut paint = Paint::default();
    paint.set_color_rgba8(color[0], color[1], color[2], 55);
    if let Some(path) = background.finish() {
        pixmap.stroke_path(&path, &paint, &stroke(width), Transform::identity(), None);
    }
    paint.set_color_rgba8(color[0], color[1], color[2], 245);
    if let Some(path) = progress.finish() {
        pixmap.stroke_path(&path, &paint, &stroke(width), Transform::identity(), None);
    }
}

fn normalized_scale(scale: f64) -> f64 {
    if scale.is_finite() && scale > 0.0 {
        scale
    } else {
        1.0
    }
}

fn draw_repeat_progress(pixmap: &mut Pixmap, center: f32, unit: f32, color: [u8; 3]) {
    let radius = unit * 0.390625;
    let width = unit * 0.03125;
    let Some(path) = PathBuilder::from_circle(center, center, radius) else {
        return;
    };
    let track = Stroke {
        width,
        ..Stroke::default()
    };
    pixmap.stroke_path(
        &path,
        &paint(color, 70),
        &track,
        Transform::identity(),
        None,
    );
    let notches = Stroke {
        width,
        dash: StrokeDash::new(vec![width, width], 0.0),
        ..Stroke::default()
    };
    pixmap.stroke_path(
        &path,
        &paint(color, 210),
        &notches,
        Transform::identity(),
        None,
    );
}

fn paint(color: [u8; 3], alpha: u8) -> Paint<'static> {
    let mut paint = Paint::default();
    paint.set_color(Color::from_rgba8(color[0], color[1], color[2], alpha));
    paint.anti_alias = true;
    paint
}

fn circle(
    pixmap: &mut Pixmap,
    cx: f32,
    cy: f32,
    radius: f32,
    color: [u8; 3],
    alpha: u8,
    width: Option<f32>,
) {
    let Some(path) = PathBuilder::from_circle(cx, cy, radius) else {
        return;
    };
    if let Some(width) = width {
        pixmap.stroke_path(
            &path,
            &paint(color, alpha),
            &Stroke {
                width,
                ..Stroke::default()
            },
            Transform::identity(),
            None,
        );
    } else {
        pixmap.fill_path(
            &path,
            &paint(color, alpha),
            tiny_skia::FillRule::Winding,
            Transform::identity(),
            None,
        );
    }
}

fn draw_ring(
    pixmap: &mut Pixmap,
    center: f32,
    tokens: CursorOverlayVisualTokens,
    color: [u8; 3],
    drag: bool,
) {
    circle(
        pixmap,
        center,
        center,
        tokens.ring_diameter / 2.0,
        color,
        if drag {
            tokens.drag_glow_alpha
        } else {
            tokens.glow_alpha
        },
        Some(if drag {
            tokens.glow_stroke * tokens.drag_glow_scale
        } else {
            tokens.glow_stroke
        }),
    );
    circle(
        pixmap,
        center,
        center,
        tokens.ring_diameter / 2.0,
        color,
        tokens.ring_alpha,
        Some(if drag {
            tokens.ring_stroke + tokens.drag_ring_extra_stroke
        } else {
            tokens.ring_stroke
        }),
    );
    if drag {
        circle(
            pixmap,
            center,
            center,
            tokens.drag_dot_diameter / 2.0,
            color,
            tokens.drag_dot_alpha,
            None,
        );
    }
}

fn draw_landing(pixmap: &mut Pixmap, center: f32, unit: f32, frame: &Frame) {
    let color = frame.color;
    let core = unit * 0.2625;
    let start = unit * 0.375 / 2.0;
    let stroke = (unit * 0.0234375).max(2.0);
    let max = (unit * 0.875 - stroke) / 2.0;
    // Both rings travel at the same speed so they stay distinct until dismissal.
    let expansion = duration_for(frame.feedback);
    let mut draw_ripple = |age: Duration| {
        let progress = age.div_duration_f32(expansion).min(1.0);
        let radius = start + (max - start) * progress;
        circle(pixmap, center, center, radius, color, 230, Some(stroke));
    };
    draw_ripple(frame.click_elapsed);
    if matches!(frame.feedback, PointerFeedback::Click { count: 2, .. }) {
        if let Some(age) = frame.click_elapsed.checked_sub(SECOND_RING_DELAY) {
            draw_ripple(age);
        }
    }
    circle(
        pixmap,
        center + (2.0_f32).max(unit / 64.0),
        center + (2.0_f32).max(unit / 64.0),
        core / 2.0,
        [0, 0, 0],
        65,
        None,
    );
    circle(pixmap, center, center, core / 2.0, color, 255, None);
}

fn draw_scroll(pixmap: &mut Pixmap, center: f32, unit: f32, color: [u8; 3], dx: i32, dy: i32) {
    let magnitude = ((dx as f64).powi(2) + (dy as f64).powi(2)).sqrt();
    let (x, y) = if magnitude > 0.0 {
        (-(dx as f64) / magnitude, -(dy as f64) / magnitude)
    } else {
        (0.0, -1.0)
    };
    let (x, y) = (x as f32, y as f32);
    let (px, py) = (-y, x);
    let half = unit * 0.4375 / 2.0;
    let head = unit * 0.09375;
    let wing = head * 0.55;
    let start = (center - x * half, center - y * half);
    let end = (center + x * half, center + y * half);
    let back = (end.0 - x * head, end.1 - y * head);
    let mut path = PathBuilder::new();
    path.move_to(start.0, start.1);
    path.line_to(end.0, end.1);
    path.move_to(end.0, end.1);
    path.line_to(back.0 + px * wing, back.1 + py * wing);
    path.move_to(end.0, end.1);
    path.line_to(back.0 - px * wing, back.1 - py * wing);
    let Some(path) = path.finish() else {
        return;
    };
    let width = (unit * 0.046875).max(3.0);
    let stroke = |width| Stroke {
        width,
        line_cap: LineCap::Round,
        ..Stroke::default()
    };
    pixmap.stroke_path(
        &path,
        &paint([0, 0, 0], 80),
        &stroke(width + (2.0_f32).max(unit / 64.0)),
        Transform::identity(),
        None,
    );
    pixmap.stroke_path(
        &path,
        &paint(color, 230),
        &stroke(width),
        Transform::identity(),
        None,
    );
}

fn report(app: &AppHandle, shared: &SharedModel, message: String) {
    set_activity(shared, ActivityKind::Error, message);
    emit_state(app, shared);
}

/// Records, for the diagnostics log and error telemetry, that the overlay
/// could not be set up and so never runs.
fn report_unavailable(app: &AppHandle, shared: &SharedModel, error: &str) {
    report(app, shared, format!("Cursor overlay was disabled: {error}"));
}

/// Records, for the diagnostics log and error telemetry, that a frame could
/// not be drawn. The overlay keeps running.
fn report_failed_frame(app: &AppHandle, shared: &SharedModel, error: &str) {
    report(
        app,
        shared,
        format!("Cursor overlay could not be drawn: {error}"),
    );
}

/// Runs the overlay until its last sender is dropped or the platform asks it
/// to stop.
///
/// A frame that cannot be drawn does not end the loop. Scanning reserves the
/// overlay through this loop, so ending it would stop scanning until a restart
/// (#1991). The overlay is hidden instead and the next frame tries again.
/// `report` hears about the first failure only, not every retry, until a
/// frame draws again.
pub(crate) fn run_loop(
    mut render: impl FnMut(&Frame, u64) -> Result<(), String>,
    mut hide: impl FnMut(Option<u64>),
    mut report: impl FnMut(&str),
    mut service_platform_events: impl FnMut() -> bool,
    receiver: Receiver<Command>,
    gate: VisibilityGate,
) {
    let mut engine = OverlayEngine::new(Instant::now());
    let mut last_frame_failed = false;
    loop {
        if !service_platform_events() {
            hide(None);
            break;
        }
        let command = receiver.recv_timeout(Duration::from_millis(25));
        let (epoch, suppressed, mouse) = {
            let state = gate.0.lock().unwrap_or_else(|p| p.into_inner());
            (state.epoch, state.suppressed, state.mouse)
        };
        let update = match command {
            Ok(Command::Suppress(token)) => {
                engine.clear_scan_feedback();
                engine.scan_mouse = false;
                hide(Some(token));
                continue;
            }
            Ok(Command::Resume(token)) => {
                if token != epoch || suppressed {
                    continue;
                }
                if engine.scan_mouse {
                    engine.end_scan_mouse(Instant::now())
                } else {
                    engine.resume_after_scan(Instant::now())
                }
            }
            Ok(Command::Scoped(token, command)) => {
                if suppressed && mouse {
                    Update::None
                } else if suppressed || token != epoch {
                    let _ = engine.handle(*command, Instant::now());
                    engine.clear_scan_feedback();
                    Update::None
                } else {
                    engine.handle(*command, Instant::now())
                }
            }
            Ok(Command::ScanMouse(token, feedback, settings)) => {
                if token == epoch && suppressed && mouse {
                    engine.show_scan_mouse(feedback, settings, Instant::now())
                } else {
                    Update::None
                }
            }
            Ok(Command::EndScanMouse(token)) => {
                if (token == epoch && suppressed)
                    || (token.checked_add(1) == Some(epoch) && !suppressed)
                {
                    engine.end_scan_mouse(Instant::now())
                } else {
                    Update::None
                }
            }
            Ok(command) => engine.handle(command, Instant::now()),
            Err(mpsc::RecvTimeoutError::Timeout) => engine.tick(Instant::now()),
            Err(mpsc::RecvTimeoutError::Disconnected) => Update::Shutdown,
        };
        let update = if suppressed && !mouse && matches!(update, Update::Render(_)) {
            engine.clear_scan_feedback();
            Update::None
        } else {
            update
        };
        match update {
            Update::Render(frame) => match render(&frame, epoch) {
                Ok(()) => last_frame_failed = false,
                Err(error) => {
                    hide(None);
                    if !std::mem::replace(&mut last_frame_failed, true) {
                        report(&error);
                    }
                }
            },
            Update::Hide => hide(None),
            Update::None => {}
            Update::Shutdown => {
                hide(None);
                break;
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    pub(super) fn test_overlay() -> (CursorOverlay, Receiver<Command>) {
        let (sender, receiver) = mpsc::channel();
        (
            CursorOverlay {
                sender,
                gate: VisibilityGate::default(),
            },
            receiver,
        )
    }

    #[test]
    fn native_hide_is_acknowledged_before_scanning_and_stale_frames_cannot_return() {
        let (overlay, _receiver) = test_overlay();
        let visible = std::cell::Cell::new(false);
        overlay
            .gate
            .present(0, || {
                visible.set(true);
                Ok(())
            })
            .unwrap();
        let first = overlay.suppress_for_scan().unwrap();
        assert!(!overlay.scan_ready(first));
        overlay.gate.hide(Some(first), || visible.set(false));
        assert!(overlay.scan_ready(first));
        assert!(!visible.get());
        // A native callback queued before acquisition cannot render afterward.
        overlay
            .gate
            .present(0, || {
                visible.set(true);
                Ok(())
            })
            .unwrap();
        assert!(!visible.get());
        overlay.release_scan(first);
        let second = overlay.suppress_for_scan().unwrap();
        overlay.release_scan(first);
        overlay.gate.hide(Some(first), || {});
        assert!(!overlay.scan_ready(second));
        overlay.gate.hide(Some(second), || {});
        assert!(overlay.scan_ready(second));
        overlay
            .gate
            .present(first, || {
                visible.set(true);
                Ok(())
            })
            .unwrap();
        assert!(!visible.get());
    }

    #[test]
    fn only_the_current_mouse_scan_can_render_through_suppression() {
        let (overlay, _receiver) = test_overlay();
        let first = overlay.suppress_for_scan().unwrap();
        overlay.gate.hide(Some(first), || {});
        assert!(overlay
            .show_scan_mouse(first, PointerFeedback::Move, AppSettings::default())
            .is_ok());
        let visible = std::cell::Cell::new(false);
        overlay
            .gate
            .present(first, || {
                visible.set(true);
                Ok(())
            })
            .unwrap();
        assert!(visible.get());
        overlay.end_scan_mouse(first);
        visible.set(false);
        overlay
            .gate
            .present(first, || {
                visible.set(true);
                Ok(())
            })
            .unwrap();
        assert!(!visible.get());
        overlay.release_scan(first);
        let second = overlay.suppress_for_scan().unwrap();
        overlay.gate.hide(Some(second), || {});
        assert!(overlay
            .show_scan_mouse(first, PointerFeedback::Move, AppSettings::default())
            .is_err());
        assert!(overlay
            .show_scan_mouse(second, PointerFeedback::Move, AppSettings::default())
            .is_ok());
    }

    #[test]
    fn mouse_scan_forces_persistent_remote_ring_and_cleans_up() {
        let now = Instant::now();
        let mut engine = OverlayEngine::new(now);
        let settings = AppSettings {
            cursor_overlay_enabled: false,
            cursor_overlay_visibility: "onInput".into(),
            cursor_overlay_size: "large".into(),
            cursor_overlay_color: "blue".into(),
            cursor_crosshairs: true,
            ..Default::default()
        };
        let Update::Render(frame) =
            engine.show_scan_mouse(PointerFeedback::Move, settings.clone(), now)
        else {
            panic!("mouse ring did not appear");
        };
        assert_eq!(frame.logical_size, 176);
        assert_eq!(frame.color, color_for("blue"));
        assert!(frame.crosshairs);
        assert!(matches!(
            engine.tick(now + DEFAULT_DURATION),
            Update::Render(_)
        ));
        engine.show_scan_mouse(
            PointerFeedback::RepeatMove {
                accelerated: true,
                dragging: true,
            },
            settings.clone(),
            now,
        );
        assert_eq!(engine.deadline, None);
        engine.show_scan_mouse(
            PointerFeedback::RepeatScroll { dx: 0, dy: 5 },
            settings.clone(),
            now,
        );
        assert_eq!(engine.deadline, None);
        assert!(engine.drag_active);
        engine.show_scan_mouse(PointerFeedback::Drag, settings, now);
        assert!(matches!(engine.end_scan_mouse(now), Update::Hide));
        assert!(!engine.visible);
        assert!(!engine.control_active);
    }

    #[test]
    fn queued_mouse_close_cannot_restore_ring_after_scan_release() {
        let (overlay, receiver) = test_overlay();
        overlay.mark_control_active(AppSettings::default());
        let token = overlay.suppress_for_scan().unwrap();
        overlay.gate.hide(Some(token), || {});
        overlay
            .show_scan_mouse(token, PointerFeedback::Move, AppSettings::default())
            .unwrap();
        overlay.end_scan_mouse(token);
        overlay.release_scan(token);
        let gate = overlay.gate.clone();
        let hide_gate = gate.clone();
        drop(overlay);
        run_loop(
            |_, _| panic!("mouse ring was restored after closing"),
            |epoch| hide_gate.hide(epoch, || {}),
            |_| {},
            || true,
            receiver,
            gate,
        );
    }

    #[test]
    fn queued_feedback_is_discarded_and_only_persistent_cursor_is_restored() {
        for visibility in ["onInput", "whileControlling"] {
            let (overlay, receiver) = test_overlay();
            let settings = AppSettings {
                cursor_overlay_visibility: visibility.into(),
                ..Default::default()
            };
            overlay.mark_control_active(settings.clone());
            let token = overlay.suppress_for_scan().unwrap();
            overlay.show(
                PointerFeedback::Click {
                    button: crate::protocol::MouseButton::Left,
                    count: 1,
                },
                settings.clone(),
            );
            overlay.show_dwell(800, settings.clone());
            overlay.begin_repeat(
                1,
                RepeatCommand::Scroll { dx: 0, dy: 1 },
                false,
                false,
                settings,
            );
            let gate = overlay.gate.clone();
            gate.hide(Some(token), || {});
            overlay.release_scan(token);
            drop(overlay);
            let mut frames = Vec::new();
            run_loop(
                |frame, epoch| {
                    gate.present(epoch, || {
                        frames.push(frame.feedback);
                        Ok(())
                    })
                },
                |epoch| gate.hide(epoch, || {}),
                |_| {},
                || true,
                receiver,
                gate.clone(),
            );
            if visibility == "whileControlling" {
                assert_eq!(frames, [PointerFeedback::Move]);
            } else {
                assert!(frames.is_empty());
            }
        }
    }

    #[test]
    fn disconnect_typing_and_disabled_preferences_prevent_restoration() {
        for command in [
            Command::EndSession,
            Command::HideForTyping,
            Command::ApplySettings(AppSettings {
                cursor_overlay_enabled: false,
                ..Default::default()
            }),
        ] {
            let (overlay, receiver) = test_overlay();
            overlay.mark_control_active(AppSettings::default());
            let token = overlay.suppress_for_scan().unwrap();
            overlay.send(command);
            let gate = overlay.gate.clone();
            gate.hide(Some(token), || {});
            overlay.release_scan(token);
            drop(overlay);
            run_loop(
                |_, _| panic!("ineligible cursor was restored"),
                |epoch| gate.hide(epoch, || {}),
                |_| {},
                || true,
                receiver,
                gate.clone(),
            );
        }
    }

    #[test]
    fn fake_native_hosts_never_overlap_during_handoff_and_restore_fresh_input() {
        use std::cell::Cell;
        let (overlay, receiver) = test_overlay();
        let gate = overlay.gate.clone();
        let cursor_visible = Cell::new(false);
        let scan_visible = Cell::new(false);
        let token = Cell::new(0);
        let step = Cell::new(0);
        let mut frames = Vec::new();
        run_loop(
            |frame, epoch| {
                gate.present(epoch, || {
                    assert!(!scan_visible.get(), "cursor rendered over scanning");
                    cursor_visible.set(true);
                    frames.push(frame.feedback);
                    Ok(())
                })
            },
            |epoch| gate.hide(epoch, || cursor_visible.set(false)),
            |_| {},
            || {
                let current = step.get();
                step.set(current + 1);
                match current {
                    0 => overlay.show(PointerFeedback::Move, AppSettings::default()),
                    1 => {
                        assert!(cursor_visible.get());
                        token.set(overlay.suppress_for_scan().unwrap());
                    }
                    2 => {
                        assert!(overlay.scan_ready(token.get()));
                        assert!(!cursor_visible.get());
                        scan_visible.set(true);
                        overlay.show(PointerFeedback::Drag, AppSettings::default());
                    }
                    3 => overlay.show_dwell(500, AppSettings::default()),
                    4 => overlay.apply_settings(AppSettings::default()),
                    5 => {
                        assert!(!cursor_visible.get());
                        scan_visible.set(false);
                        overlay.release_scan(token.get());
                    }
                    6 => overlay.show(
                        PointerFeedback::Scroll { dx: 0, dy: 1 },
                        AppSettings::default(),
                    ),
                    _ => return false,
                }
                true
            },
            receiver,
            gate.clone(),
        );
        assert_eq!(
            frames,
            [
                PointerFeedback::Move,
                PointerFeedback::Move,
                PointerFeedback::Scroll { dx: 0, dy: 1 }
            ]
        );
    }

    /// The failure in #1991: one frame that could not be drawn ended the loop,
    /// and scanning could not reserve the overlay again until a restart.
    #[test]
    fn scanning_can_reserve_the_overlay_after_a_failed_frame() {
        use std::cell::Cell;
        let (overlay, receiver) = test_overlay();
        let gate = overlay.gate.clone();
        let visible = Cell::new(true);
        let token = Cell::new(0);
        let step = Cell::new(0);
        let reserved = Cell::new(false);
        run_loop(
            |_, epoch| gate.present(epoch, || Err("the frame could not be drawn".into())),
            |epoch| gate.hide(epoch, || visible.set(false)),
            |_| {},
            || {
                let current = step.get();
                step.set(current + 1);
                match current {
                    0 => overlay.show(PointerFeedback::Move, AppSettings::default()),
                    1 => {
                        assert!(!visible.get(), "the failed frame was left on screen");
                        token.set(overlay.suppress_for_scan().unwrap());
                    }
                    _ => {
                        reserved.set(overlay.scan_ready(token.get()));
                        return false;
                    }
                }
                true
            },
            receiver,
            gate.clone(),
        );
        assert!(reserved.get());
    }

    #[test]
    fn the_overlay_draws_again_by_itself_after_a_failed_frame() {
        use std::cell::Cell;
        let (overlay, receiver) = test_overlay();
        let gate = overlay.gate.clone();
        let attempts = Cell::new(0);
        let drawn = Cell::new(0);
        let step = Cell::new(0);
        run_loop(
            |_, epoch| {
                gate.present(epoch, || {
                    attempts.set(attempts.get() + 1);
                    if attempts.get() == 1 {
                        return Err("the first frame could not be drawn".into());
                    }
                    drawn.set(drawn.get() + 1);
                    Ok(())
                })
            },
            |epoch| gate.hide(epoch, || {}),
            |_| {},
            || {
                let current = step.get();
                step.set(current + 1);
                if current == 0 {
                    // The marker stays up for as long as control lasts, so a
                    // frame is due again without any new input.
                    overlay.mark_control_active(AppSettings {
                        cursor_overlay_visibility: "whileControlling".into(),
                        ..Default::default()
                    });
                }
                // A pass waits up to 25 ms for a command, so this gives the
                // second frame 10 seconds to arrive.
                drawn.get() == 0 && current < 400
            },
            receiver,
            gate.clone(),
        );
        assert_eq!((attempts.get(), drawn.get()), (2, 1));
    }

    #[test]
    fn failed_frames_in_a_row_are_reported_once_until_a_frame_draws() {
        use std::cell::Cell;
        let (overlay, receiver) = test_overlay();
        let gate = overlay.gate.clone();
        // One frame for each pass of the loop.
        let draws = [false, false, false, true, false, false];
        let frame = Cell::new(0);
        let hides = Cell::new(0);
        let step = Cell::new(0);
        let mut reports = Vec::new();
        run_loop(
            |_, epoch| {
                gate.present(epoch, || {
                    let index = frame.get();
                    frame.set(index + 1);
                    if draws[index] {
                        Ok(())
                    } else {
                        Err(format!("frame {index} failed"))
                    }
                })
            },
            |epoch| gate.hide(epoch, || hides.set(hides.get() + 1)),
            |error| reports.push(error.to_string()),
            || {
                let current = step.get();
                step.set(current + 1);
                if current == draws.len() {
                    return false;
                }
                overlay.show(PointerFeedback::Move, AppSettings::default());
                true
            },
            receiver,
            gate.clone(),
        );
        assert_eq!(reports, ["frame 0 failed", "frame 4 failed"]);
        // Each of the five failed frames hid the overlay, and so did the loop ending.
        assert_eq!(hides.get(), 6);
    }

    #[test]
    fn a_failed_frame_does_not_keep_the_loop_running_once_the_overlay_is_dropped() {
        let (overlay, receiver) = test_overlay();
        overlay.show(PointerFeedback::Move, AppSettings::default());
        let gate = overlay.gate.clone();
        drop(overlay);
        let mut reports = 0;
        run_loop(
            |_, _| Err("the frame could not be drawn".into()),
            |_| {},
            |_| reports += 1,
            || true,
            receiver,
            gate,
        );
        assert_eq!(reports, 1);
    }

    fn ring_frame(feedback: PointerFeedback) -> Frame {
        Frame {
            feedback,
            logical_size: 128,
            color: [211, 47, 47],
            crosshairs: false,
            click_elapsed: Duration::ZERO,
        }
    }

    fn alpha_at(pixmap: &Pixmap, x: u32, y: u32) -> u8 {
        pixmap.pixel(x, y).unwrap().alpha()
    }

    fn repeat_ring_samples(pixmap: &Pixmap, logical_size: u32, scale: f64) -> Vec<u8> {
        let tokens = CursorOverlayVisualTokens::create(logical_size, scale);
        let center = tokens.window_size as f32 / 2.0;
        let radius = tokens.unit * 0.390625;
        (0..1440)
            .map(|index| {
                let angle = std::f32::consts::TAU * index as f32 / 1440.0;
                alpha_at(
                    pixmap,
                    (center + radius * angle.cos()).round() as u32,
                    (center + radius * angle.sin()).round() as u32,
                )
            })
            .collect()
    }

    fn high_alpha_runs(samples: &[u8]) -> usize {
        samples
            .iter()
            .zip(samples.iter().cycle().skip(1))
            .filter(|(current, next)| **current <= 140 && **next > 140)
            .count()
    }

    #[test]
    fn visual_tokens_match_csharp_geometry_across_sizes_and_scales() {
        for (logical_size, expected) in [
            (96, [(96, 54.0), (144, 81.0), (192, 108.0)]),
            (128, [(128, 72.0), (192, 108.0), (256, 144.0)]),
            (176, [(176, 99.0), (264, 148.5), (352, 198.0)]),
        ] {
            for (index, scale) in [1.0, 1.5, 2.0].into_iter().enumerate() {
                let tokens = CursorOverlayVisualTokens::create(logical_size, scale);
                let (expected_window, expected_diameter) = expected[index];
                assert_eq!(tokens.window_size, expected_window);
                assert_eq!(tokens.ring_diameter, expected_diameter);
                assert_eq!(tokens.drag_dot_diameter, expected_diameter * 0.22);
                assert_eq!(tokens.ring_alpha, 250);
                assert_eq!(tokens.glow_alpha, 62);
                assert_eq!(tokens.drag_glow_alpha, 66);
                assert_eq!(tokens.drag_dot_alpha, 240);
                assert_eq!(tokens.drag_ring_extra_stroke, 1.0);
                assert_eq!(tokens.drag_glow_scale, 1.08);
            }
        }

        let small_retina = CursorOverlayVisualTokens::create(96, 2.0);
        assert_eq!(small_retina.ring_stroke, 8.0);
        assert_eq!(small_retina.glow_stroke, 36.0);
    }

    #[test]
    fn invalid_visual_scale_falls_back_to_one() {
        for scale in [0.0, -1.0, f64::NAN, f64::INFINITY] {
            assert_eq!(
                CursorOverlayVisualTokens::create(128, scale),
                CursorOverlayVisualTokens::create(128, 1.0)
            );
        }
    }

    #[test]
    fn movement_ring_has_csharp_solid_and_glow_alpha_falloff() {
        let pixmap = render_marker(&ring_frame(PointerFeedback::Move), 1.0);
        let center = pixmap.width() / 2;
        let solid = alpha_at(&pixmap, center + 36, center);
        let glow = alpha_at(&pixmap, center + 43, center);

        assert!(solid > 240);
        assert!((1..=80).contains(&glow));
        assert_eq!(alpha_at(&pixmap, center, center), 0);
    }

    #[test]
    fn drag_ring_uses_the_csharp_center_dot() {
        for feedback in [
            PointerFeedback::Drag,
            PointerFeedback::RepeatMove {
                accelerated: true,
                dragging: true,
            },
        ] {
            let pixmap = render_marker(&ring_frame(feedback), 1.0);
            let center = pixmap.width() / 2;
            assert!(alpha_at(&pixmap, center, center) >= 240);
            assert_eq!(alpha_at(&pixmap, center + 10, center), 0);
        }
    }

    #[test]
    fn every_ring_feedback_state_renders_the_shared_base_ring() {
        for feedback in [
            PointerFeedback::Move,
            PointerFeedback::RepeatMove {
                accelerated: false,
                dragging: false,
            },
            PointerFeedback::RepeatMove {
                accelerated: true,
                dragging: false,
            },
            PointerFeedback::Drag,
            PointerFeedback::Scroll { dx: 0, dy: 4 },
            PointerFeedback::RepeatScroll { dx: 4, dy: 0 },
        ] {
            let pixmap = render_marker(&ring_frame(feedback), 1.0);
            let center = pixmap.width() / 2;
            assert!(alpha_at(&pixmap, center + 36, center) > 200);
        }
    }

    #[test]
    fn accelerated_repeat_restores_the_dense_legacy_notches_and_track() {
        let mut notch_counts = Vec::new();
        for logical_size in [96, 128, 176] {
            for scale in [1.0, 1.5, 2.0] {
                let frame = Frame {
                    feedback: PointerFeedback::RepeatMove {
                        accelerated: true,
                        dragging: false,
                    },
                    logical_size,
                    color: [211, 47, 47],
                    crosshairs: false,
                    click_elapsed: Duration::ZERO,
                };
                let pixmap = render_marker(&frame, scale);
                let samples = repeat_ring_samples(&pixmap, logical_size, scale);
                let notches = high_alpha_runs(&samples);
                assert!(
                    (35..=42).contains(&notches),
                    "expected legacy notch density at {logical_size}px/{scale}x, got {notches}"
                );
                assert!(
                    samples.iter().all(|alpha| *alpha > 0),
                    "the faint repeat track must remain visible between notches"
                );
                notch_counts.push(notches);
            }
        }
        assert!(notch_counts.iter().max().unwrap() - notch_counts.iter().min().unwrap() <= 3);
    }

    #[test]
    fn ordinary_movement_and_unaccelerated_repeat_have_no_outer_notches() {
        for feedback in [
            PointerFeedback::Move,
            PointerFeedback::RepeatMove {
                accelerated: false,
                dragging: false,
            },
        ] {
            let pixmap = render_marker(&ring_frame(feedback), 1.0);
            let samples = repeat_ring_samples(&pixmap, 128, 1.0);
            assert_eq!(high_alpha_runs(&samples), 0);
            assert!(samples.iter().all(|alpha| *alpha <= 80));
        }
    }

    #[test]
    fn raster_output_is_premultiplied_rgba() {
        for color in [
            [211, 47, 47],
            [132, 255, 145],
            [100, 166, 255],
            [255, 209, 102],
            [255, 255, 255],
        ] {
            let mut frame = ring_frame(PointerFeedback::Move);
            frame.color = color;
            let pixmap = render_marker(&frame, 1.0);
            for pixel in pixmap.data().as_chunks::<4>().0 {
                assert!(pixel[0] <= pixel[3]);
                assert!(pixel[1] <= pixel[3]);
                assert!(pixel[2] <= pixel[3]);
            }
        }
    }

    #[test]
    fn scanner_colours_match_the_cursor_overlay_colours() {
        for name in ["red", "green", "blue", "yellow", "white", "purple"] {
            assert_eq!(
                crate::scanning::ScannerColor::from_cursor_overlay(name).rgb(),
                color_for(name),
                "{name}"
            );
        }
    }

    #[test]
    fn dwell_progress_fills_the_native_countdown_ring() {
        let early = render_marker(
            &ring_frame(PointerFeedback::DwellProgress { permille: 250 }),
            1.0,
        );
        let late = render_marker(
            &ring_frame(PointerFeedback::DwellProgress { permille: 750 }),
            1.0,
        );
        let strong_pixels = |pixmap: &Pixmap| {
            pixmap
                .data()
                .as_chunks::<4>()
                .0
                .iter()
                .filter(|pixel| pixel[3] > 150)
                .count()
        };
        assert!(strong_pixels(&late) > strong_pixels(&early));
    }

    #[test]
    fn dwell_is_visible_when_the_normal_overlay_is_disabled_and_restores_it() {
        let now = Instant::now();
        let mut engine = OverlayEngine::new(now);
        let disabled = AppSettings {
            cursor_overlay_enabled: false,
            ..AppSettings::default()
        };
        let Update::Render(frame) = engine.handle(Command::ShowDwell(400, disabled), now) else {
            panic!("expected forced dwell progress");
        };
        assert_eq!(
            frame.feedback,
            PointerFeedback::DwellProgress { permille: 400 }
        );
        assert!(matches!(
            engine.handle(Command::EndDwell, now),
            Update::Hide
        ));

        let mut engine = OverlayEngine::new(now);
        engine.handle(
            Command::ShowDwell(
                500,
                AppSettings {
                    cursor_overlay_enabled: false,
                    ..AppSettings::default()
                },
            ),
            now,
        );
        assert!(matches!(
            engine.handle(Command::EndSession, now),
            Update::Hide
        ));
        assert!(matches!(
            engine.handle(Command::EndDwell, now),
            Update::None
        ));

        let mut engine = OverlayEngine::new(now);
        let persistent = AppSettings::default();
        engine.handle(Command::MarkControlActive(persistent.clone()), now);
        engine.handle(Command::ShowDwell(800, persistent), now);
        let Update::Render(restored) = engine.handle(Command::EndDwell, now) else {
            panic!("expected the persistent pointer overlay to return");
        };
        assert_eq!(restored.feedback, PointerFeedback::Move);
    }

    #[test]
    fn click_rings_expand_and_overlap_in_both_visibility_modes() {
        for visibility in ["onInput", "whileControlling"] {
            for count in [1, 2] {
                let now = Instant::now();
                let mut engine = OverlayEngine::new(now);
                let settings = AppSettings {
                    cursor_overlay_visibility: visibility.into(),
                    ..AppSettings::default()
                };
                let click = PointerFeedback::Click {
                    button: crate::protocol::MouseButton::Left,
                    count,
                };
                let samples = |update| {
                    let Update::Render(frame) = update else {
                        panic!("expected click frame")
                    };
                    let pixmap = render_marker(&frame, 1.0);
                    let center = pixmap.width() / 2;
                    (center + center / 3..pixmap.width())
                        .map(|x| alpha_at(&pixmap, x, center))
                        .collect::<Vec<_>>()
                };
                let first = samples(engine.handle(Command::Show(click, settings), now));
                let later = samples(engine.tick(now + Duration::from_millis(225)));
                assert_eq!(high_alpha_runs(&first), 1);
                assert_eq!(high_alpha_runs(&later), usize::from(count));
                let last =
                    samples(engine.tick(now + duration_for(click) - Duration::from_millis(1)));
                assert_eq!(high_alpha_runs(&last), usize::from(count));
                assert!(
                    later.iter().rposition(|a| *a > 140) > first.iter().rposition(|a| *a > 140)
                );
                if visibility == "onInput" {
                    assert!(matches!(
                        engine.tick(now + duration_for(click)),
                        Update::Hide
                    ));
                }
            }
        }
    }

    #[test]
    fn transient_feedback_hides_after_its_deadline() {
        let now = Instant::now();
        let mut engine = OverlayEngine::new(now);
        let settings = AppSettings {
            cursor_overlay_visibility: "onInput".into(),
            ..AppSettings::default()
        };
        assert!(matches!(
            engine.handle(Command::Show(PointerFeedback::Move, settings), now),
            Update::Render(_)
        ));
        assert!(matches!(engine.tick(now + DEFAULT_DURATION), Update::Hide));
    }

    #[test]
    fn default_feedback_stays_visible_while_controlling() {
        let now = Instant::now();
        let mut engine = OverlayEngine::new(now);
        engine.handle(
            Command::Show(PointerFeedback::Move, AppSettings::default()),
            now,
        );
        let Update::Render(frame) = engine.tick(now + DEFAULT_DURATION) else {
            panic!("expected persistent frame");
        };
        assert_eq!(frame.feedback, PointerFeedback::Move);
    }

    #[test]
    fn typing_hides_the_overlay_until_the_next_pointer_action() {
        let now = Instant::now();
        let settings = AppSettings::default();
        let mut engine = OverlayEngine::new(now);
        engine.handle(Command::Show(PointerFeedback::Move, settings.clone()), now);

        assert!(matches!(
            engine.handle(Command::HideForTyping, now),
            Update::Hide
        ));
        assert!(matches!(
            engine.handle(Command::MarkControlActive(settings.clone()), now),
            Update::None
        ));
        assert!(matches!(
            engine.handle(Command::ApplySettings(settings.clone()), now),
            Update::None
        ));
        assert!(matches!(engine.tick(now + DEFAULT_DURATION), Update::None));

        for feedback in [
            PointerFeedback::Move,
            PointerFeedback::Drag,
            PointerFeedback::Click {
                button: crate::protocol::MouseButton::Left,
                count: 1,
            },
            PointerFeedback::Scroll { dx: 0, dy: 5 },
        ] {
            assert!(matches!(
                engine.handle(Command::Show(feedback, settings.clone()), now),
                Update::Render(_)
            ));
            assert!(matches!(
                engine.handle(Command::HideForTyping, now),
                Update::Hide
            ));
        }

        engine.handle(Command::Show(PointerFeedback::Move, settings.clone()), now);
        assert!(matches!(
            engine.handle(Command::ShowDwell(500, settings.clone()), now),
            Update::Render(_)
        ));
        engine.handle(Command::HideForTyping, now);
        assert!(matches!(
            engine.handle(
                Command::BeginRepeat(
                    9,
                    RepeatCommand::Move { dx: 10, dy: 0 },
                    true,
                    false,
                    settings,
                ),
                now,
            ),
            Update::Render(_)
        ));
    }

    #[test]
    fn dwell_and_repeat_cleanup_do_not_restore_a_typing_suppressed_overlay() {
        let now = Instant::now();
        let settings = AppSettings::default();
        let mut engine = OverlayEngine::new(now);
        engine.handle(Command::ShowDwell(500, settings.clone()), now);
        engine.handle(Command::HideForTyping, now);
        assert!(matches!(
            engine.handle(Command::EndDwell, now),
            Update::None
        ));

        engine.handle(
            Command::BeginRepeat(
                4,
                RepeatCommand::Scroll { dx: 0, dy: 5 },
                false,
                false,
                settings,
            ),
            now,
        );
        engine.handle(Command::HideForTyping, now);
        assert!(matches!(
            engine.handle(Command::EndRepeat(4), now),
            Update::None
        ));
    }

    #[test]
    fn stale_dwell_publication_cannot_clear_typing_suppression() {
        let now = Instant::now();
        let settings = AppSettings::default();
        let mut engine = OverlayEngine::new(now);
        engine.handle(Command::Show(PointerFeedback::Move, settings.clone()), now);
        engine.handle(Command::HideForTyping, now);

        assert!(matches!(
            engine.handle(Command::ShowDwell(0, settings.clone()), now),
            Update::None
        ));
        assert!(matches!(engine.tick(now + FOLLOW_INTERVAL), Update::None));

        assert!(matches!(
            engine.handle(Command::Show(PointerFeedback::Move, settings.clone()), now),
            Update::Render(_)
        ));
        assert!(matches!(
            engine.handle(Command::ShowDwell(0, settings), now),
            Update::Render(_)
        ));
    }

    #[test]
    fn a_repeat_overlay_that_arrives_after_the_session_end_is_ended_with_the_session() {
        let now = Instant::now();
        let settings = AppSettings {
            cursor_overlay_enabled: true,
            cursor_overlay_visibility: "whileControlling".into(),
            ..AppSettings::default()
        };
        let late_repeat = |engine: &mut OverlayEngine| {
            // The session end goes out first; the ended phone's repeat
            // overlay lands after it.
            engine.handle(Command::EndSession, now);
            engine.handle(
                Command::BeginRepeat(
                    9,
                    RepeatCommand::Move { dx: 4, dy: 0 },
                    false,
                    false,
                    settings.clone(),
                ),
                now,
            );
        };

        // Ending only the repeat redraws the pointer and keeps it drawn.
        let mut engine = OverlayEngine::new(now);
        late_repeat(&mut engine);
        assert!(matches!(
            engine.handle(Command::EndRepeat(9), now),
            Update::Render(_)
        ));
        assert!(engine.persistent());

        // What `keep_started_repeat` sends: the repeat end, then the
        // overlay session end. Nothing stays drawn.
        let mut engine = OverlayEngine::new(now);
        late_repeat(&mut engine);
        engine.handle(Command::EndRepeat(9), now);
        assert!(matches!(
            engine.handle(Command::EndSession, now),
            Update::Hide
        ));
        assert!(!engine.persistent());
        assert!(!engine.control_active);
        assert!(matches!(engine.tick(now + FOLLOW_INTERVAL), Update::None));
    }

    #[test]
    fn session_cleanup_clears_typing_suppression() {
        let now = Instant::now();
        let settings = AppSettings::default();
        let mut engine = OverlayEngine::new(now);
        engine.handle(Command::HideForTyping, now);
        engine.handle(Command::EndSession, now);
        assert!(matches!(
            engine.handle(Command::MarkControlActive(settings), now),
            Update::Render(_)
        ));
    }

    #[test]
    fn while_controlling_restores_the_pointer_after_timed_feedback() {
        let now = Instant::now();
        for (feedback, duration) in [
            (
                PointerFeedback::Click {
                    button: crate::protocol::MouseButton::Left,
                    count: 1,
                },
                LANDING_DURATION,
            ),
            (
                PointerFeedback::Click {
                    button: crate::protocol::MouseButton::Left,
                    count: 2,
                },
                DOUBLE_CLICK_DURATION,
            ),
            (PointerFeedback::Scroll { dx: 0, dy: 10 }, LANDING_DURATION),
        ] {
            let settings = AppSettings::default();
            let mut engine = OverlayEngine::new(now);
            engine.handle(Command::MarkControlActive(settings.clone()), now);
            engine.handle(Command::Show(feedback, settings), now);
            let Update::Render(frame) = engine.tick(now + duration) else {
                panic!("expected persistent frame");
            };
            assert_eq!(frame.feedback, PointerFeedback::Move);
        }
    }

    #[test]
    fn drag_feedback_stays_visible_in_transient_mode() {
        let now = Instant::now();
        let settings = AppSettings {
            cursor_overlay_visibility: "onInput".into(),
            ..AppSettings::default()
        };
        let mut engine = OverlayEngine::new(now);
        engine.handle(Command::Show(PointerFeedback::Drag, settings), now);
        let Update::Render(frame) = engine.tick(now + DEFAULT_DURATION) else {
            panic!("expected persistent drag frame");
        };
        assert_eq!(frame.feedback, PointerFeedback::Drag);
    }

    #[test]
    fn ending_a_session_hides_the_overlay() {
        let now = Instant::now();
        let mut engine = OverlayEngine::new(now);
        engine.handle(
            Command::Show(PointerFeedback::Move, AppSettings::default()),
            now,
        );
        assert!(matches!(
            engine.handle(Command::EndSession, now),
            Update::Hide
        ));
    }

    #[test]
    fn crosshairs_are_included_in_persistent_frames() {
        let now = Instant::now();
        let settings = AppSettings {
            cursor_crosshairs: true,
            ..AppSettings::default()
        };
        let mut engine = OverlayEngine::new(now);
        let Update::Render(frame) =
            engine.handle(Command::Show(PointerFeedback::Move, settings), now)
        else {
            panic!("expected overlay frame");
        };
        assert!(frame.crosshairs);
    }

    #[test]
    fn disabling_settings_hides_a_visible_overlay() {
        let now = Instant::now();
        let mut engine = OverlayEngine::new(now);
        engine.handle(
            Command::Show(PointerFeedback::Move, AppSettings::default()),
            now,
        );
        let settings = AppSettings {
            cursor_overlay_enabled: false,
            ..AppSettings::default()
        };
        assert!(matches!(
            engine.handle(Command::ApplySettings(settings), now),
            Update::Hide
        ));
    }

    #[test]
    fn renderer_uses_size_and_direction_without_panicking() {
        let frame = Frame {
            feedback: PointerFeedback::Scroll { dx: 0, dy: 10 },
            logical_size: 128,
            color: [211, 47, 47],
            crosshairs: true,
            click_elapsed: Duration::ZERO,
        };
        let pixmap = render_marker(&frame, 1.5);
        assert_eq!((pixmap.width(), pixmap.height()), (192, 192));
        assert!(pixmap.data().iter().any(|channel| *channel != 0));
    }

    #[test]
    fn repeat_end_requires_generation_ownership_and_restores_default_marker() {
        let now = Instant::now();
        let mut engine = OverlayEngine::new(now);
        engine.handle(
            Command::BeginRepeat(
                4,
                RepeatCommand::Move { dx: 10, dy: 0 },
                true,
                false,
                AppSettings::default(),
            ),
            now,
        );
        assert!(matches!(
            engine.handle(Command::EndRepeat(3), now),
            Update::None
        ));
        let Update::Render(frame) = engine.handle(Command::EndRepeat(4), now) else {
            panic!("expected restored marker");
        };
        assert_eq!(frame.feedback, PointerFeedback::Move);
    }

    #[test]
    fn repeat_is_persistent_but_hides_when_transient_mode_ends() {
        let now = Instant::now();
        let settings = AppSettings {
            cursor_overlay_visibility: "onInput".into(),
            ..AppSettings::default()
        };
        let mut engine = OverlayEngine::new(now);
        engine.handle(
            Command::BeginRepeat(
                7,
                RepeatCommand::Scroll { dx: 0, dy: 5 },
                false,
                false,
                settings,
            ),
            now,
        );
        assert!(matches!(
            engine.tick(now + DEFAULT_DURATION),
            Update::Render(_)
        ));
        assert!(matches!(
            engine.handle(Command::EndRepeat(7), now + DEFAULT_DURATION),
            Update::Hide
        ));
    }

    #[test]
    fn repeat_movement_preserves_drag_until_drag_end() {
        let now = Instant::now();
        let mut engine = OverlayEngine::new(now);
        let settings = AppSettings {
            cursor_overlay_visibility: "onInput".into(),
            ..AppSettings::default()
        };

        engine.handle(Command::Show(PointerFeedback::Drag, settings.clone()), now);
        let Update::Render(started) = engine.handle(
            Command::BeginRepeat(
                8,
                RepeatCommand::Move { dx: 10, dy: 0 },
                true,
                true,
                settings.clone(),
            ),
            now,
        ) else {
            panic!("expected drag repeat frame");
        };
        assert_eq!(
            started.feedback,
            PointerFeedback::RepeatMove {
                accelerated: true,
                dragging: true,
            }
        );

        let Update::Render(followed) = engine.tick(now + FOLLOW_INTERVAL) else {
            panic!("expected followed drag repeat frame");
        };
        assert_eq!(followed.feedback, started.feedback);

        let Update::Render(stopped) = engine.handle(Command::EndRepeat(8), now) else {
            panic!("expected restored drag frame");
        };
        assert_eq!(stopped.feedback, PointerFeedback::Drag);

        let Update::Render(released) =
            engine.handle(Command::Show(PointerFeedback::Move, settings), now)
        else {
            panic!("expected released movement frame");
        };
        assert_eq!(released.feedback, PointerFeedback::Move);
    }

    #[test]
    fn run_loop_services_platform_events_before_waiting_for_commands() {
        let (sender, receiver) = mpsc::channel();
        drop(sender);
        let mut service_count = 0;

        run_loop(
            |_, _| Ok(()),
            |_| {},
            |_| {},
            || {
                service_count += 1;
                true
            },
            receiver,
            VisibilityGate::default(),
        );

        assert_eq!(service_count, 1);
    }

    #[test]
    fn platform_shutdown_hides_the_overlay_without_waiting_for_commands() {
        let (_sender, receiver) = mpsc::channel();
        let hidden = std::cell::Cell::new(false);

        run_loop(
            |_, _| Ok(()),
            |_| hidden.set(true),
            |_| {},
            || false,
            receiver,
            VisibilityGate::default(),
        );

        assert!(hidden.get());
    }
}
