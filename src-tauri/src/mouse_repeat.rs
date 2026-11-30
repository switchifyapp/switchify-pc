use std::collections::HashMap;
use std::time::Instant;

use serde_json::Value;

use crate::display_navigation::Display;
use crate::input::PointerFeedback;
use crate::state::AppSettings;

pub const INITIAL_SCALE: f64 = 0.25;
pub const MOVE_TICK_INTERVAL_MS: u64 = 8;
pub const DIRECTION_MOVE_DELTA: i32 = 12;
const MAX_MOVE_ELAPSED_MS: f64 = 16.0;
const PIXEL_EPSILON: f64 = 1e-9;

/// Keys that may be driven by a repeat.
///
/// Deliberately excludes printable characters and Space (a runaway repeat fills
/// documents), modifiers (latching already belongs to `keyboard.modifierDown`),
/// and Enter (repeat-submitting a form is destructive in a way arrow keys are
/// not). The desktop advertises this list so it can widen without a client
/// release.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum RepeatKey {
    ArrowUp,
    ArrowDown,
    ArrowLeft,
    ArrowRight,
    Tab,
    Backspace,
    Delete,
    PageUp,
    PageDown,
}

impl RepeatKey {
    pub const ALL: [Self; 9] = [
        Self::ArrowUp,
        Self::ArrowDown,
        Self::ArrowLeft,
        Self::ArrowRight,
        Self::Tab,
        Self::Backspace,
        Self::Delete,
        Self::PageUp,
        Self::PageDown,
    ];

    pub fn parse(name: &str) -> Option<Self> {
        Self::ALL
            .into_iter()
            .find(|key| key.protocol_name() == name)
    }

    pub fn protocol_name(self) -> &'static str {
        match self {
            Self::ArrowUp => "ArrowUp",
            Self::ArrowDown => "ArrowDown",
            Self::ArrowLeft => "ArrowLeft",
            Self::ArrowRight => "ArrowRight",
            Self::Tab => "Tab",
            Self::Backspace => "Backspace",
            Self::Delete => "Delete",
            Self::PageUp => "PageUp",
            Self::PageDown => "PageDown",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RepeatCommand {
    Move { dx: i32, dy: i32 },
    Scroll { dx: i32, dy: i32 },
    Key { key: RepeatKey },
}

impl RepeatCommand {
    pub fn parse(payload: &Value) -> Result<Self, String> {
        let command = payload
            .get("command")
            .and_then(Value::as_object)
            .ok_or_else(|| "Mouse repeat command is invalid.".to_string())?;
        let command_type = command
            .get("type")
            .and_then(Value::as_str)
            .ok_or_else(|| "Mouse repeat command is invalid.".to_string())?;
        let nested = command
            .get("payload")
            .ok_or_else(|| "Mouse repeat command is invalid.".to_string())?;
        let value = |name: &str, maximum: i32| {
            nested
                .get(name)
                .and_then(Value::as_f64)
                .filter(|value| value.is_finite() && value.abs() <= f64::from(maximum))
                .map(|value| value.round() as i32)
                .ok_or_else(|| "Mouse repeat command is invalid.".to_string())
        };
        match command_type {
            "mouse.move" => Ok(Self::Move {
                dx: value("dx", 500)?,
                dy: value("dy", 500)?,
            }),
            "mouse.scroll" => Ok(Self::Scroll {
                dx: value("dx", 50)?,
                dy: value("dy", 50)?,
            }),
            "keyboard.key" => {
                let key = nested
                    .get("key")
                    .and_then(Value::as_str)
                    .and_then(RepeatKey::parse)
                    .ok_or_else(|| "Key repeat command is invalid.".to_string())?;
                Ok(Self::Key { key })
            }
            _ => Err("Mouse repeat command is invalid.".into()),
        }
    }

    pub fn interval_ms(self, settings: &AppSettings) -> u32 {
        match self {
            Self::Move { .. } => settings.move_repeat_interval_ms,
            Self::Scroll { .. } => settings.scroll_repeat_interval_ms,
            Self::Key { .. } => settings.key_repeat_interval_ms,
        }
    }

    pub fn repeat_key(self) -> Option<RepeatKey> {
        match self {
            Self::Key { key } => Some(key),
            _ => None,
        }
    }

    /// Whether the settings let this kind of repeat run. Read on every tick so
    /// turning repeat off stops one already in flight.
    pub fn enabled(self, settings: &AppSettings) -> bool {
        match self {
            Self::Key { .. } => settings.key_repeat_enabled,
            Self::Move { .. } | Self::Scroll { .. } => settings.mouse_repeat_enabled,
        }
    }

    /// The activity message shown when a tick fails and the repeat ends.
    pub fn stopped_message(self, error: &str) -> String {
        let kind = if self.repeat_key().is_some() {
            "Key"
        } else {
            "Mouse"
        };
        format!("{kind} repeat stopped: {error}")
    }
}

/// What a repeat start request does before any input is injected. Both
/// desktop runtimes follow this plan so a phone sees the same result on each.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum StartPlan {
    /// A zero-distance move. The device's current repeat stops and nothing
    /// starts: a repeat that never moves would tick forever and show Moving.
    Stationary,
    /// This kind of repeat is turned off. The device's current repeat stops and
    /// the request fails with this message.
    Disabled(&'static str),
    /// Stop the device's current repeat, then start this one.
    Start,
}

pub fn start_plan(command: RepeatCommand, settings: &AppSettings) -> StartPlan {
    if matches!(command, RepeatCommand::Move { dx: 0, dy: 0 }) {
        return StartPlan::Stationary;
    }
    if command.enabled(settings) {
        return StartPlan::Start;
    }
    StartPlan::Disabled(if command.repeat_key().is_some() {
        "Key repeat is disabled in settings."
    } else {
        "Mouse repeat is disabled in settings."
    })
}

/// A key repeat injects keystrokes, which `DesktopInput::execute` refuses
/// during Switch Forwarding; the repeat path bypasses that guard, so it
/// enforces the same rule itself. Scoped to keys deliberately: pointer repeats
/// have always been allowed here, and changing that is a separate behaviour
/// decision.
pub fn check_switch_forwarding(
    command: RepeatCommand,
    switch_session_active: bool,
) -> Result<(), String> {
    if command.repeat_key().is_some() && switch_session_active {
        return Err("Stop Switch Forwarding before using other PC control commands.".into());
    }
    Ok(())
}

/// The input and screen access a repeat needs. Each desktop runtime adapts
/// its own injection to this; tests use a fake that never touches the real
/// pointer or keyboard.
pub trait RepeatInput {
    /// The pointer position, in the same coordinates as `displays`.
    fn cursor(&mut self) -> Result<(f64, f64), String>;
    fn displays(&mut self) -> Result<Vec<Display>, String>;
    /// Moves the pointer by one step and returns where it was before.
    fn move_pointer(&mut self, dx: i32, dy: i32) -> Result<((f64, f64), PointerFeedback), String>;
    /// The feedback for a move step that moved less than a pixel.
    fn move_feedback(&mut self) -> Result<PointerFeedback, String>;
    fn scroll(&mut self, dx: i32, dy: i32) -> Result<PointerFeedback, String>;
    fn tap_key(&mut self, key: RepeatKey) -> Result<(), String>;
    /// Releases any key a failed tap left down.
    fn release_keys(&mut self);
}

/// A repeat that has started and made its first move, scroll or tap.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct StartedRepeat {
    pub active: ActiveRepeat,
    /// Pointer feedback for the cursor overlay, or `None` for a key repeat.
    pub feedback: Option<PointerFeedback>,
    /// How long to wait before the first tick.
    pub delay_ms: Option<u64>,
}

/// Starts a repeat for a device and makes its first step immediately. If the
/// step fails the repeat is removed again and any key left down is released.
pub fn start_repeat(
    controller: &mut MouseRepeatController,
    device_id: &str,
    command: RepeatCommand,
    settings: &AppSettings,
    now: Instant,
    input: &mut impl RepeatInput,
) -> Result<StartedRepeat, String> {
    let active = controller.start(
        device_id.to_string(),
        command,
        settings.mouse_repeat_acceleration_duration_ms,
        now,
    );
    let generation = active.generation;
    let initial = match command {
        RepeatCommand::Move { .. } => {
            let (dx, dy) = controller
                .initial_move(device_id, generation)
                .unwrap_or((0, 0));
            move_step(controller, device_id, generation, dx, dy, input).map(Some)
        }
        RepeatCommand::Scroll { dx, dy } => input.scroll(dx, dy).map(Some),
        // The first tap fires immediately; the next tick waits the initial
        // delay. Key repeats produce no pointer feedback.
        RepeatCommand::Key { .. } => match controller.initial_key(device_id, generation) {
            Some(key) => input.tap_key(key).map(|()| None),
            None => Ok(None),
        },
    };
    match initial {
        Ok(feedback) => Ok(StartedRepeat {
            active,
            feedback,
            delay_ms: controller.next_delay_ms(device_id, generation, settings),
        }),
        Err(error) => {
            controller.stop_if_current(device_id, generation);
            // A failed initial key tap can still have left the key down.
            input.release_keys();
            Err(error)
        }
    }
}

/// Why a repeat ends on a tick.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum RepeatStop {
    /// Repeat was turned off in settings.
    Disabled,
    /// The move is pinned at a screen edge.
    AtEdge,
    /// Reading the screen or injecting input failed; the activity message.
    Failed(String),
}

impl RepeatStop {
    /// A move that reached the edge ends as if the phone had let go, so
    /// Click when I stop counts down. A failure or a settings change does not.
    pub fn arms_dwell(&self) -> bool {
        matches!(self, Self::AtEdge)
    }

    pub fn message(&self) -> Option<&str> {
        match self {
            Self::Failed(message) => Some(message),
            Self::Disabled | Self::AtEdge => None,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum TickOutcome {
    /// Tick again after this many milliseconds.
    Continue(u64),
    /// This generation is no longer the device's repeat; nothing to do.
    Ended,
    /// Stop the repeat for this reason.
    Stop(RepeatStop),
}

/// One tick of a running repeat: checks it is still wanted and still moving,
/// then makes the next step. The caller owns scheduling and stopping.
pub fn run_tick(
    controller: &mut MouseRepeatController,
    device_id: &str,
    generation: u64,
    settings: &AppSettings,
    now: Instant,
    input: &mut impl RepeatInput,
) -> TickOutcome {
    let Some(active) = controller.current(device_id, generation) else {
        return TickOutcome::Ended;
    };
    let command = active.command;
    if !command.enabled(settings) {
        return TickOutcome::Stop(RepeatStop::Disabled);
    }
    let origin = controller.take_move_origin(device_id, generation);
    match move_still_progressing(command, origin, input) {
        Ok(true) => {}
        Ok(false) => return TickOutcome::Stop(RepeatStop::AtEdge),
        Err(error) => {
            return TickOutcome::Stop(RepeatStop::Failed(command.stopped_message(&error)))
        }
    }
    let result = match command {
        RepeatCommand::Move { .. } => {
            let Some((dx, dy)) = controller.advance_move(
                device_id,
                generation,
                now,
                settings.move_repeat_interval_ms,
                settings.pointer_scale_percent,
            ) else {
                return TickOutcome::Ended;
            };
            if dx == 0 && dy == 0 {
                Ok(())
            } else {
                move_step(controller, device_id, generation, dx, dy, input).map(|_| ())
            }
        }
        RepeatCommand::Scroll { dx, dy } => input.scroll(dx, dy).map(|_| ()),
        RepeatCommand::Key { .. } => match controller.advance_key(device_id, generation) {
            Some(key) => input.tap_key(key),
            None => return TickOutcome::Ended,
        },
    };
    if let Err(error) = result {
        return TickOutcome::Stop(RepeatStop::Failed(command.stopped_message(&error)));
    }
    match controller.next_delay_ms(device_id, generation, settings) {
        Some(delay_ms) => TickOutcome::Continue(delay_ms),
        None => TickOutcome::Ended,
    }
}

/// Moves one step and remembers where the pointer started, so the next tick
/// can tell whether the move is pinned at a screen edge. A step of less than a
/// pixel injects nothing and records nothing.
fn move_step(
    controller: &mut MouseRepeatController,
    device_id: &str,
    generation: u64,
    dx: i32,
    dy: i32,
    input: &mut impl RepeatInput,
) -> Result<PointerFeedback, String> {
    if dx == 0 && dy == 0 {
        return input.move_feedback();
    }
    let (before, feedback) = input.move_pointer(dx, dy)?;
    controller.record_move_origin(device_id, generation, before);
    Ok(feedback)
}

/// Whether a repeating move should keep going after its last step.
///
/// `origin` is where the pointer was before the last step, or `None` when no
/// step was injected. The displays are read only when the pointer did not
/// move, which is when it may be pinned at a screen edge. A move that made no
/// progress and has no free space in its direction has reached the edge.
fn move_still_progressing(
    command: RepeatCommand,
    origin: Option<(f64, f64)>,
    input: &mut impl RepeatInput,
) -> Result<bool, String> {
    let (Some(origin), RepeatCommand::Move { dx, dy }) = (origin, command) else {
        return Ok(true);
    };
    let after = input.cursor()?;
    if move_made_progress(dx, dy, origin, after) {
        return Ok(true);
    }
    Ok(direction_has_available_space(
        dx,
        dy,
        after,
        &input.displays()?,
    ))
}

fn move_made_progress(dx: i32, dy: i32, before: (f64, f64), after: (f64, f64)) -> bool {
    const POSITION_EPSILON: f64 = 0.01;
    let axis_progress = |requested: i32, before: f64, after: f64| match requested.cmp(&0) {
        std::cmp::Ordering::Greater => after > before + POSITION_EPSILON,
        std::cmp::Ordering::Less => after < before - POSITION_EPSILON,
        std::cmp::Ordering::Equal => false,
    };
    axis_progress(dx, before.0, after.0) || axis_progress(dy, before.1, after.1)
}

fn direction_has_available_space(
    dx: i32,
    dy: i32,
    cursor: (f64, f64),
    displays: &[Display],
) -> bool {
    let contains = |point: (f64, f64)| displays.iter().any(|display| display.contains(point));
    let step = |value: i32| f64::from(value.signum());
    (dx != 0 && contains((cursor.0 + step(dx), cursor.1)))
        || (dy != 0 && contains((cursor.0, cursor.1 + step(dy))))
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct ActiveRepeat {
    pub generation: u64,
    pub command: RepeatCommand,
    pub acceleration_duration_ms: u32,
    movement: Option<MoveRepeatState>,
    key: Option<KeyRepeatState>,
    /// Where the pointer was before the last injected step, checked on the
    /// next tick to find a move pinned at a screen edge.
    move_origin: Option<(f64, f64)>,
}

#[derive(Debug, Clone, Copy, PartialEq)]
struct MoveRepeatState {
    started_at: Instant,
    last_tick_at: Instant,
    residual_x: f64,
    residual_y: f64,
    initial_emitted: bool,
}

/// Drives a scanned direction with the same movement integral as a remote
/// repeat. Scanner ticks are slower than remote ticks, so split their elapsed
/// time into remote-sized slices before asking the shared motion state.
pub struct ScanMoveRepeat {
    direction: (i32, i32),
    now: Instant,
    movement: MoveRepeatState,
}

/// How a direction chosen on the scanned mouse panel moves the pointer.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum MouseMovement {
    /// A glide with repeat on, or a small step per press with it off.
    #[default]
    Smooth,
    /// A jump of one block per press, or one block per hop while repeating.
    Blocks,
}

/// The size of one block, as a share of the display's shorter side.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum BlockSize {
    Small,
    #[default]
    Medium,
    Large,
}

impl BlockSize {
    fn parts(self) -> f64 {
        match self {
            Self::Small => 20.0,
            Self::Medium => 10.0,
            Self::Large => 5.0,
        }
    }
}

/// Whether `ms` is a time between repeating block hops: 0 to hop at the
/// mouse panel's scan speed, or 0.1 to 10 seconds in tenths of a second.
pub fn valid_block_interval(ms: u32) -> bool {
    ms == 0 || crate::timing::MOUSE_BLOCK_INTERVAL.contains(ms)
}

/// One block on a display of this size, in the display's own units, which
/// are the units a relative pointer move uses. Blocks are square, so a
/// diagonal moves as far along each axis.
pub fn block_distance(width: f64, height: f64, size: BlockSize) -> i32 {
    if !width.is_finite() || !height.is_finite() {
        return 1;
    }
    let side = width.min(height);
    if side <= 0.0 {
        return 1;
    }
    (side / size.parts()).round().max(1.0) as i32
}

/// Hops a block at a time while a scanned direction repeats: the first hop
/// is the choice itself, then one per interval. A delayed scanner tick never
/// bursts several hops into the foreground app.
pub struct ScanBlockHop {
    delta: (i32, i32),
    elapsed_ms: u64,
}

impl ScanBlockHop {
    pub fn new(dx: i32, dy: i32) -> Self {
        Self {
            delta: (dx, dy),
            elapsed_ms: 0,
        }
    }

    pub fn delta(&self) -> (i32, i32) {
        self.delta
    }

    pub fn advance(&mut self, elapsed_ms: u64, interval_ms: u64) -> bool {
        let interval = interval_ms.max(1);
        self.elapsed_ms = self.elapsed_ms.saturating_add(elapsed_ms);
        if self.elapsed_ms < interval {
            return false;
        }
        self.elapsed_ms %= interval;
        true
    }
}

/// The scanned scroll control uses Remote's immediate first step followed by
/// one step per configured interval. A delayed scanner tick never bursts
/// multiple scroll events into the foreground app.
pub struct ScanScrollRepeat {
    direction: i8,
    elapsed_ms: u64,
}

/// Repeats a key chosen on the scanned keyboard with Remote's key cadence.
/// Choosing the key was the first press; the second follows the initial delay
/// and every later one the interval. A delayed scanner tick never bursts
/// several presses into the foreground app.
pub struct ScanKeyRepeat {
    elapsed_ms: u64,
    taps: u32,
}

impl Default for ScanKeyRepeat {
    fn default() -> Self {
        Self::new()
    }
}

impl ScanKeyRepeat {
    pub fn new() -> Self {
        Self {
            elapsed_ms: 0,
            taps: 1,
        }
    }

    pub fn advance(&mut self, elapsed_ms: u64, initial_delay_ms: u32, interval_ms: u32) -> bool {
        let delay = u64::from(
            if self.taps <= 1 {
                initial_delay_ms
            } else {
                interval_ms
            }
            .max(1),
        );
        self.elapsed_ms = self.elapsed_ms.saturating_add(elapsed_ms);
        if self.elapsed_ms < delay {
            return false;
        }
        self.taps = self.taps.saturating_add(1);
        self.elapsed_ms = (self.elapsed_ms - delay) % u64::from(interval_ms.max(1));
        true
    }
}

impl ScanScrollRepeat {
    pub fn new(direction: i8) -> Self {
        Self {
            direction,
            elapsed_ms: 0,
        }
    }

    pub fn dy(&self) -> i32 {
        i32::from(self.direction) * 5
    }

    pub fn advance(&mut self, elapsed_ms: u64, interval_ms: u32) -> bool {
        let interval = u64::from(interval_ms.max(1));
        self.elapsed_ms = self.elapsed_ms.saturating_add(elapsed_ms);
        if self.elapsed_ms < interval {
            return false;
        }
        self.elapsed_ms %= interval;
        true
    }
}

impl ScanMoveRepeat {
    pub fn new(dx: i32, dy: i32, now: Instant) -> Self {
        Self {
            direction: (dx, dy),
            now,
            movement: MoveRepeatState::new(now),
        }
    }

    pub fn initial_move(&mut self) -> (i32, i32) {
        self.movement
            .initial_delta(self.direction.0, self.direction.1)
    }

    pub fn advance(
        &mut self,
        elapsed_ms: u64,
        move_interval_ms: u32,
        pointer_scale_percent: u16,
        acceleration_duration_ms: u32,
    ) -> (i32, i32) {
        let mut remaining = elapsed_ms.min(64);
        let mut result = (0, 0);
        while remaining > 0 {
            let step = remaining.min(MOVE_TICK_INTERVAL_MS);
            self.now += std::time::Duration::from_millis(step);
            let delta = self.movement.advance(
                self.now,
                self.direction.0,
                self.direction.1,
                move_interval_ms,
                pointer_scale_percent,
                acceleration_duration_ms,
            );
            result.0 += delta.0;
            result.1 += delta.1;
            remaining -= step;
        }
        result
    }
}

impl MoveRepeatState {
    fn new(now: Instant) -> Self {
        Self {
            started_at: now,
            last_tick_at: now,
            residual_x: 0.0,
            residual_y: 0.0,
            initial_emitted: false,
        }
    }

    fn initial_delta(&mut self, dx: i32, dy: i32) -> (i32, i32) {
        if self.initial_emitted {
            return (0, 0);
        }
        self.initial_emitted = true;
        let dominant = dx.abs().max(dy.abs());
        if dominant == 0 {
            return (0, 0);
        }
        let step_x = (f64::from(dx) / f64::from(dominant)).round() as i32;
        let step_y = (f64::from(dy) / f64::from(dominant)).round() as i32;
        self.residual_x -= f64::from(step_x);
        self.residual_y -= f64::from(step_y);
        (step_x, step_y)
    }

    fn advance(
        &mut self,
        now: Instant,
        dx: i32,
        dy: i32,
        move_interval_ms: u32,
        pointer_scale_percent: u16,
        acceleration_duration_ms: u32,
    ) -> (i32, i32) {
        let elapsed_ms = now
            .checked_duration_since(self.last_tick_at)
            .unwrap_or_default()
            .as_secs_f64()
            * 1000.0;
        self.last_tick_at = now;
        let credited_ms = elapsed_ms.min(MAX_MOVE_ELAPSED_MS);
        if credited_ms <= 0.0 {
            return (0, 0);
        }
        let total_elapsed_ms = now
            .checked_duration_since(self.started_at)
            .unwrap_or_default()
            .as_secs_f64()
            * 1000.0;
        let weighted_ms = acceleration_integral(
            total_elapsed_ms - credited_ms,
            total_elapsed_ms,
            acceleration_duration_ms,
        );
        let interval_ms = f64::from(move_interval_ms.max(1));
        let pointer_scale = f64::from(pointer_scale_percent) / 100.0;
        self.residual_x += f64::from(dx) * pointer_scale * weighted_ms / interval_ms;
        self.residual_y += f64::from(dy) * pointer_scale * weighted_ms / interval_ms;
        let whole_pixels = |value: f64| {
            if value >= 0.0 {
                (value + PIXEL_EPSILON).floor() as i32
            } else {
                (value - PIXEL_EPSILON).ceil() as i32
            }
        };
        let emitted_x = whole_pixels(self.residual_x);
        let emitted_y = whole_pixels(self.residual_y);
        self.residual_x -= f64::from(emitted_x);
        self.residual_y -= f64::from(emitted_y);
        (emitted_x, emitted_y)
    }
}

/// Cadence for a repeating key.
///
/// The first tap fires immediately when the repeat starts, the second after
/// `key_repeat_initial_delay_ms`, and every later tap after
/// `key_repeat_interval_ms`. This mirrors how a keyboard's own auto-repeat
/// behaves and is the discrete analogue of the pointer acceleration ramp, which
/// has no meaning for whole key presses.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct KeyRepeatState {
    taps: u32,
}

impl KeyRepeatState {
    fn new() -> Self {
        Self { taps: 0 }
    }

    fn initial_tap(&mut self) -> bool {
        if self.taps > 0 {
            return false;
        }
        self.taps = 1;
        true
    }

    fn repeat_tap(&mut self) {
        self.taps = self.taps.saturating_add(1);
    }

    fn next_delay_ms(self, settings: &AppSettings) -> u32 {
        let delay = if self.taps <= 1 {
            settings.key_repeat_initial_delay_ms
        } else {
            settings.key_repeat_interval_ms
        };
        delay.max(1)
    }
}

#[derive(Debug, Default)]
pub struct MouseRepeatController {
    next_generation: u64,
    active: HashMap<String, ActiveRepeat>,
}

impl MouseRepeatController {
    pub fn start(
        &mut self,
        device_id: String,
        command: RepeatCommand,
        acceleration_duration_ms: u32,
        now: Instant,
    ) -> ActiveRepeat {
        self.next_generation = self.next_generation.wrapping_add(1).max(1);
        let active = ActiveRepeat {
            generation: self.next_generation,
            command,
            acceleration_duration_ms,
            movement: matches!(command, RepeatCommand::Move { .. })
                .then(|| MoveRepeatState::new(now)),
            key: matches!(command, RepeatCommand::Key { .. }).then(KeyRepeatState::new),
            move_origin: None,
        };
        self.active.insert(device_id, active);
        active
    }

    pub fn current(&self, device_id: &str, generation: u64) -> Option<ActiveRepeat> {
        self.active
            .get(device_id)
            .copied()
            .filter(|active| active.generation == generation)
    }

    pub fn initial_move(&mut self, device_id: &str, generation: u64) -> Option<(i32, i32)> {
        let active = self.active.get_mut(device_id)?;
        if active.generation != generation {
            return None;
        }
        let RepeatCommand::Move { dx, dy } = active.command else {
            return None;
        };
        active
            .movement
            .as_mut()
            .map(|movement| movement.initial_delta(dx, dy))
    }

    pub fn advance_move(
        &mut self,
        device_id: &str,
        generation: u64,
        now: Instant,
        move_interval_ms: u32,
        pointer_scale_percent: u16,
    ) -> Option<(i32, i32)> {
        let active = self.active.get_mut(device_id)?;
        if active.generation != generation {
            return None;
        }
        let RepeatCommand::Move { dx, dy } = active.command else {
            return None;
        };
        active.movement.as_mut().map(|movement| {
            movement.advance(
                now,
                dx,
                dy,
                move_interval_ms,
                pointer_scale_percent,
                active.acceleration_duration_ms,
            )
        })
    }

    /// Emits the first key tap, which fires immediately when the repeat starts.
    pub fn initial_key(&mut self, device_id: &str, generation: u64) -> Option<RepeatKey> {
        let active = self.active.get_mut(device_id)?;
        if active.generation != generation {
            return None;
        }
        let RepeatCommand::Key { key } = active.command else {
            return None;
        };
        active
            .key
            .as_mut()
            .and_then(|state| state.initial_tap().then_some(key))
    }

    /// Emits a subsequent key tap once the current delay has elapsed.
    pub fn advance_key(&mut self, device_id: &str, generation: u64) -> Option<RepeatKey> {
        let active = self.active.get_mut(device_id)?;
        if active.generation != generation {
            return None;
        }
        let RepeatCommand::Key { key } = active.command else {
            return None;
        };
        active.key.as_mut().map(|state| {
            state.repeat_tap();
            key
        })
    }

    /// How long to wait before the next tick, or `None` once this generation
    /// is no longer the device's repeat. Settings are read fresh on every tick
    /// so a cadence change applies to a repeat already in flight. A key waits
    /// the initial delay after its first tap and the interval after that.
    pub fn next_delay_ms(
        &self,
        device_id: &str,
        generation: u64,
        settings: &AppSettings,
    ) -> Option<u64> {
        let active = self.current(device_id, generation)?;
        match active.command {
            RepeatCommand::Move { .. } => Some(MOVE_TICK_INTERVAL_MS),
            RepeatCommand::Scroll { .. } => {
                Some(u64::from(active.command.interval_ms(settings).max(1)))
            }
            RepeatCommand::Key { .. } => self
                .key_delay_ms(device_id, generation, settings)
                .map(u64::from),
        }
    }

    /// Remembers where the pointer was before a move step was injected.
    pub fn record_move_origin(&mut self, device_id: &str, generation: u64, origin: (f64, f64)) {
        if let Some(active) = self
            .active
            .get_mut(device_id)
            .filter(|active| active.generation == generation)
        {
            active.move_origin = Some(origin);
        }
    }

    /// Takes the origin recorded by the last injected move step, if any.
    pub fn take_move_origin(&mut self, device_id: &str, generation: u64) -> Option<(f64, f64)> {
        self.active
            .get_mut(device_id)
            .filter(|active| active.generation == generation)
            .and_then(|active| active.move_origin.take())
    }

    /// How long to wait before the next key tap.
    fn key_delay_ms(
        &self,
        device_id: &str,
        generation: u64,
        settings: &AppSettings,
    ) -> Option<u32> {
        let active = self.active.get(device_id)?;
        if active.generation != generation {
            return None;
        }
        active.key.map(|state| state.next_delay_ms(settings))
    }

    #[cfg_attr(
        not(target_os = "windows"),
        allow(
            dead_code,
            reason = "macOS ticks on one thread, so it never races a start"
        )
    )]
    pub fn has_repeat(&self, device_id: &str) -> bool {
        self.active.contains_key(device_id)
    }

    pub fn stop(&mut self, device_id: &str) -> Option<ActiveRepeat> {
        self.active.remove(device_id)
    }

    pub fn stop_if_current(&mut self, device_id: &str, generation: u64) -> bool {
        if self.current(device_id, generation).is_some() {
            self.active.remove(device_id);
            true
        } else {
            false
        }
    }

    pub fn stop_all(&mut self) -> Vec<ActiveRepeat> {
        self.active.drain().map(|(_, active)| active).collect()
    }
}

fn acceleration_integral(from_ms: f64, to_ms: f64, duration_ms: u32) -> f64 {
    fn integral_at(elapsed_ms: f64, duration_ms: u32) -> f64 {
        let elapsed_ms = elapsed_ms.max(0.0);
        if duration_ms == 0 {
            return elapsed_ms;
        }
        let duration = f64::from(duration_ms);
        let ramp_elapsed = elapsed_ms.min(duration);
        let progress = ramp_elapsed / duration;
        let ramp = duration
            * (INITIAL_SCALE * progress
                + (1.0 - INITIAL_SCALE) * (progress.powi(3) - 0.5 * progress.powi(4)));
        ramp + (elapsed_ms - duration).max(0.0)
    }

    integral_at(to_ms, duration_ms) - integral_at(from_ms, duration_ms)
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;
    use std::time::Duration;

    #[test]
    fn block_speed_is_scan_speed_or_a_tenth_of_a_second_up_to_ten_seconds() {
        for ms in [0, 100, 500, 1200, 3000, 9900, 10_000] {
            assert!(valid_block_interval(ms), "{ms}");
        }
        for ms in [1, 50, 99, 150, 1250, 10_100, u32::MAX] {
            assert!(!valid_block_interval(ms), "{ms}");
        }
    }

    #[test]
    fn blocks_are_a_share_of_the_shorter_display_side() {
        assert_eq!(block_distance(1920.0, 1080.0, BlockSize::Small), 54);
        assert_eq!(block_distance(1920.0, 1080.0, BlockSize::Medium), 108);
        assert_eq!(block_distance(1920.0, 1080.0, BlockSize::Large), 216);
        assert_eq!(block_distance(1080.0, 1920.0, BlockSize::Medium), 108);
        assert_eq!(block_distance(3.0, 3.0, BlockSize::Small), 1);
        assert_eq!(block_distance(0.0, 1080.0, BlockSize::Large), 1);
        assert_eq!(block_distance(f64::NAN, 1080.0, BlockSize::Large), 1);
    }

    #[test]
    fn block_hops_follow_the_interval_without_bursting() {
        let mut hop = ScanBlockHop::new(108, 0);
        assert_eq!(hop.delta(), (108, 0));
        assert!(!hop.advance(400, 1000));
        assert!(!hop.advance(500, 1000));
        assert!(hop.advance(100, 1000));
        assert!(!hop.advance(999, 1000));
        // A stalled tick hops once, not three times.
        assert!(hop.advance(3000, 1000));
        assert!(!hop.advance(0, 1000));
    }

    #[test]
    fn parses_repeatable_keys_and_rejects_everything_else() {
        for key in RepeatKey::ALL {
            assert_eq!(
                RepeatCommand::parse(
                    &json!({"command":{"type":"keyboard.key","payload":{"key":key.protocol_name()}}})
                ),
                Ok(RepeatCommand::Key { key })
            );
        }
        for key in [
            "a", "A", "Space", "Enter", "Escape", "Ctrl", "Home", "F1", "",
        ] {
            assert_eq!(
                RepeatCommand::parse(
                    &json!({"command":{"type":"keyboard.key","payload":{"key":key}}})
                ),
                Err("Key repeat command is invalid.".to_string())
            );
        }
        assert_eq!(
            RepeatCommand::parse(&json!({"command":{"type":"keyboard.key","payload":{}}})),
            Err("Key repeat command is invalid.".to_string())
        );
    }

    #[test]
    fn key_repeat_fires_immediately_then_waits_the_initial_delay_then_the_interval() {
        let settings = AppSettings {
            key_repeat_interval_ms: 250,
            key_repeat_initial_delay_ms: 500,
            ..AppSettings::default()
        };
        let mut controller = MouseRepeatController::default();
        let active = controller.start(
            "device".into(),
            RepeatCommand::Key {
                key: RepeatKey::ArrowDown,
            },
            0,
            Instant::now(),
        );

        // The first tap is immediate, and only ever emitted once.
        assert_eq!(
            controller.initial_key("device", active.generation),
            Some(RepeatKey::ArrowDown)
        );
        assert_eq!(controller.initial_key("device", active.generation), None);
        assert_eq!(
            controller.key_delay_ms("device", active.generation, &settings),
            Some(500)
        );

        // Every tap after the second one uses the steady-state interval.
        assert_eq!(
            controller.advance_key("device", active.generation),
            Some(RepeatKey::ArrowDown)
        );
        assert_eq!(
            controller.key_delay_ms("device", active.generation, &settings),
            Some(250)
        );
        assert_eq!(
            controller.advance_key("device", active.generation),
            Some(RepeatKey::ArrowDown)
        );
        assert_eq!(
            controller.key_delay_ms("device", active.generation, &settings),
            Some(250)
        );
    }

    #[test]
    fn key_repeat_delay_never_reaches_zero_and_follows_live_settings_changes() {
        let mut controller = MouseRepeatController::default();
        let active = controller.start(
            "device".into(),
            RepeatCommand::Key {
                key: RepeatKey::Tab,
            },
            0,
            Instant::now(),
        );
        controller.initial_key("device", active.generation);

        // A zero initial delay must not spin the tick loop.
        let immediate = AppSettings {
            key_repeat_initial_delay_ms: 0,
            ..AppSettings::default()
        };
        assert_eq!(
            controller.key_delay_ms("device", active.generation, &immediate),
            Some(1)
        );

        // Settings are read per tick, so a cadence change applies mid-repeat.
        controller.advance_key("device", active.generation);
        let faster = AppSettings {
            key_repeat_interval_ms: 100,
            ..AppSettings::default()
        };
        assert_eq!(
            controller.key_delay_ms("device", active.generation, &faster),
            Some(100)
        );
    }

    #[test]
    fn stale_generations_never_emit_key_taps() {
        let mut controller = MouseRepeatController::default();
        let first = controller.start(
            "device".into(),
            RepeatCommand::Key {
                key: RepeatKey::PageDown,
            },
            0,
            Instant::now(),
        );
        let second = controller.start(
            "device".into(),
            RepeatCommand::Key {
                key: RepeatKey::PageUp,
            },
            0,
            Instant::now(),
        );
        assert_ne!(first.generation, second.generation);
        assert_eq!(controller.initial_key("device", first.generation), None);
        assert_eq!(controller.advance_key("device", first.generation), None);
        assert_eq!(
            controller.key_delay_ms("device", first.generation, &AppSettings::default()),
            None
        );
        assert_eq!(
            controller.initial_key("device", second.generation),
            Some(RepeatKey::PageUp)
        );

        controller.stop("device");
        assert_eq!(controller.advance_key("device", second.generation), None);
    }

    #[test]
    fn pointer_repeats_never_emit_key_taps_and_key_repeats_never_move_the_pointer() {
        let mut controller = MouseRepeatController::default();
        let pointer = controller.start(
            "device".into(),
            RepeatCommand::Move { dx: 10, dy: 0 },
            0,
            Instant::now(),
        );
        assert_eq!(controller.initial_key("device", pointer.generation), None);
        assert_eq!(controller.advance_key("device", pointer.generation), None);

        let key = controller.start(
            "device".into(),
            RepeatCommand::Key {
                key: RepeatKey::Backspace,
            },
            0,
            Instant::now(),
        );
        assert_eq!(controller.initial_move("device", key.generation), None);
        assert_eq!(
            controller.advance_move("device", key.generation, Instant::now(), 250, 100),
            None
        );
    }

    #[test]
    fn scanning_motion_matches_remote_repeat_ticks() {
        let step = DIRECTION_MOVE_DELTA;
        for direction in [
            (-step, -step),
            (0, -step),
            (step, -step),
            (-step, 0),
            (step, 0),
            (-step, step),
            (0, step),
            (step, step),
        ] {
            for acceleration in [0, 1000, 2000] {
                for speed in [5, 100, 225, 1350] {
                    for interval in [100, 250, 2000] {
                        let now = Instant::now();
                        let mut scan = ScanMoveRepeat::new(direction.0, direction.1, now);
                        let mut remote = MouseRepeatController::default();
                        let active = remote.start(
                            "remote".into(),
                            RepeatCommand::Move {
                                dx: direction.0,
                                dy: direction.1,
                            },
                            acceleration,
                            now,
                        );
                        assert_eq!(
                            scan.initial_move(),
                            remote.initial_move("remote", active.generation).unwrap()
                        );
                        let mut time = now;
                        for _ in 0..40 {
                            let scanned = scan.advance(32, interval, speed, acceleration);
                            let mut expected = (0, 0);
                            for _ in 0..4 {
                                time += Duration::from_millis(8);
                                let delta = remote
                                    .advance_move(
                                        "remote",
                                        active.generation,
                                        time,
                                        interval,
                                        speed,
                                    )
                                    .unwrap();
                                expected.0 += delta.0;
                                expected.1 += delta.1;
                            }
                            assert_eq!(scanned, expected);
                        }
                    }
                }
            }
        }
    }

    #[test]
    fn maximum_speed_covers_a_display_in_about_three_seconds() {
        let mut scan = ScanMoveRepeat::new(DIRECTION_MOVE_DELTA, 0, Instant::now());
        let mut distance = scan.initial_move().0;
        for _ in 0..125 {
            distance += scan.advance(8, 250, 1350, 0).0;
        }
        assert!((647..=649).contains(&distance));
    }

    #[test]
    fn scanned_scroll_uses_remote_step_and_interval_without_bursting() {
        let mut repeat = ScanScrollRepeat::new(-1);
        assert_eq!(repeat.dy(), -5);
        assert!(!repeat.advance(79, 80));
        assert!(repeat.advance(1, 80));
        assert!(!repeat.advance(40, 80));
        assert!(repeat.advance(40, 80));
        assert!(repeat.advance(250, 80));
        assert!(!repeat.advance(69, 80));
        assert!(repeat.advance(1, 80));
    }

    #[test]
    fn scanned_key_repeat_waits_the_initial_delay_then_the_interval_without_bursting() {
        let mut repeat = ScanKeyRepeat::new();
        assert!(!repeat.advance(499, 500, 250));
        assert!(repeat.advance(1, 500, 250));
        assert!(!repeat.advance(249, 500, 250));
        assert!(repeat.advance(1, 500, 250));
        // A stalled tick presses once and keeps only the remainder.
        assert!(repeat.advance(1000, 500, 250));
        assert!(!repeat.advance(249, 500, 250));
        assert!(repeat.advance(1, 500, 250));

        // No initial delay still waits for the next tick.
        let mut immediate = ScanKeyRepeat::new();
        assert!(!immediate.advance(0, 0, 100));
        assert!(immediate.advance(1, 0, 100));
        assert!(!immediate.advance(99, 0, 100));
        assert!(immediate.advance(1, 0, 100));
    }

    #[test]
    fn parses_only_bounded_move_and_scroll_commands() {
        assert_eq!(
            RepeatCommand::parse(
                &json!({"command":{"type":"mouse.move","payload":{"dx":12,"dy":-6}}})
            ),
            Ok(RepeatCommand::Move { dx: 12, dy: -6 })
        );
        assert!(RepeatCommand::parse(
            &json!({"command":{"type":"mouse.move","payload":{"dx":501,"dy":0}}})
        )
        .is_err());
        assert!(
            RepeatCommand::parse(&json!({"command":{"type":"mouse.click","payload":{}}})).is_err()
        );
    }

    #[test]
    fn stale_generations_cannot_stop_replacements() {
        let mut controller = MouseRepeatController::default();
        let now = Instant::now();
        let first = controller.start(
            "device".into(),
            RepeatCommand::Move { dx: 1, dy: 0 },
            0,
            now,
        );
        let second = controller.start(
            "device".into(),
            RepeatCommand::Scroll { dx: 0, dy: 1 },
            0,
            now + Duration::from_millis(1),
        );
        assert!(!controller.stop_if_current("device", first.generation));
        assert!(controller.current("device", second.generation).is_some());
    }

    #[test]
    fn move_repeat_starts_with_a_directional_pixel_and_debits_it() {
        let now = Instant::now();
        let mut controller = MouseRepeatController::default();
        let active = controller.start(
            "device".into(),
            RepeatCommand::Move { dx: 10, dy: 4 },
            0,
            now,
        );

        assert_eq!(
            controller.initial_move("device", active.generation),
            Some((1, 0))
        );
        assert_eq!(
            controller.initial_move("device", active.generation),
            Some((0, 0))
        );
        assert_eq!(
            controller.advance_move(
                "device",
                active.generation,
                now + Duration::from_millis(10),
                100,
                100,
            ),
            Some((0, 0))
        );
        assert_eq!(
            controller.advance_move(
                "device",
                active.generation,
                now + Duration::from_millis(20),
                100,
                100,
            ),
            Some((1, 0))
        );
    }

    #[test]
    fn move_repeat_accumulates_fractional_scaled_displacement() {
        let now = Instant::now();
        let mut controller = MouseRepeatController::default();
        let active = controller.start(
            "device".into(),
            RepeatCommand::Move { dx: 4, dy: -2 },
            0,
            now,
        );
        assert_eq!(
            controller.initial_move("device", active.generation),
            Some((1, -1))
        );

        let mut emitted = (1, -1);
        for tick in 1..=25 {
            let next = controller
                .advance_move(
                    "device",
                    active.generation,
                    now + Duration::from_millis(tick * MOVE_TICK_INTERVAL_MS),
                    200,
                    50,
                )
                .unwrap();
            emitted.0 += next.0;
            emitted.1 += next.1;
        }
        assert_eq!(emitted, (2, -1));
    }

    #[test]
    fn move_repeat_caps_stall_catch_up() {
        let now = Instant::now();
        let mut controller = MouseRepeatController::default();
        let active = controller.start(
            "device".into(),
            RepeatCommand::Move { dx: 100, dy: 0 },
            0,
            now,
        );
        assert_eq!(
            controller.initial_move("device", active.generation),
            Some((1, 0))
        );
        assert_eq!(
            controller.advance_move(
                "device",
                active.generation,
                now + Duration::from_secs(10),
                100,
                100,
            ),
            Some((15, 0))
        );
    }

    #[test]
    fn move_repeat_acceleration_integrates_from_quarter_speed() {
        let now = Instant::now();
        let mut controller = MouseRepeatController::default();
        let active = controller.start(
            "device".into(),
            RepeatCommand::Move { dx: 1000, dy: 0 },
            1000,
            now,
        );
        assert_eq!(
            controller.initial_move("device", active.generation),
            Some((1, 0))
        );
        let next = controller
            .advance_move(
                "device",
                active.generation,
                now + Duration::from_millis(8),
                1000,
                100,
            )
            .unwrap();
        assert_eq!(next, (1, 0));
    }

    #[test]
    fn initial_move_handles_axes_diagonals_and_zero_vectors() {
        let now = Instant::now();
        for (index, (command, expected)) in [
            (RepeatCommand::Move { dx: 0, dy: -10 }, (0, -1)),
            (RepeatCommand::Move { dx: -10, dy: 0 }, (-1, 0)),
            (RepeatCommand::Move { dx: 10, dy: 10 }, (1, 1)),
            (RepeatCommand::Move { dx: -10, dy: 5 }, (-1, 1)),
            (RepeatCommand::Move { dx: 0, dy: 0 }, (0, 0)),
        ]
        .into_iter()
        .enumerate()
        {
            let device_id = format!("device-{index}");
            let mut controller = MouseRepeatController::default();
            let active = controller.start(device_id.clone(), command, 0, now);
            assert_eq!(
                controller.initial_move(&device_id, active.generation),
                Some(expected)
            );
        }
    }

    #[test]
    fn acceleration_integral_preserves_the_full_ramp_distance() {
        let now = Instant::now();
        let mut controller = MouseRepeatController::default();
        let active = controller.start(
            "device".into(),
            RepeatCommand::Move { dx: 1000, dy: 0 },
            1000,
            now,
        );
        let mut emitted_x = controller
            .initial_move("device", active.generation)
            .unwrap()
            .0;
        for tick in 1..=125 {
            emitted_x += controller
                .advance_move(
                    "device",
                    active.generation,
                    now + Duration::from_millis(tick * MOVE_TICK_INTERVAL_MS),
                    1000,
                    100,
                )
                .unwrap()
                .0;
        }
        assert_eq!(emitted_x, 625);
    }

    #[test]
    fn stale_generations_cannot_advance_replacement_movement() {
        let now = Instant::now();
        let mut controller = MouseRepeatController::default();
        let first = controller.start(
            "device".into(),
            RepeatCommand::Move { dx: 10, dy: 0 },
            0,
            now,
        );
        let second = controller.start(
            "device".into(),
            RepeatCommand::Move { dx: 0, dy: 10 },
            0,
            now,
        );

        assert_eq!(controller.initial_move("device", first.generation), None);
        assert_eq!(
            controller.advance_move(
                "device",
                first.generation,
                now + Duration::from_millis(8),
                100,
                100,
            ),
            None
        );
        assert_eq!(
            controller.initial_move("device", second.generation),
            Some((0, 1))
        );
    }

    fn test_display(x: i32, y: i32, width: u32, height: u32) -> Display {
        Display {
            name: "test".into(),
            scale_factor: 1.0,
            x,
            y,
            width,
            height,
        }
    }

    /// Stands in for a desktop's injection. It keeps a pretend pointer that
    /// the operating system clamps to the displays, and never touches the real
    /// pointer or keyboard.
    #[derive(Default)]
    struct FakeInput {
        cursor: (f64, f64),
        displays: Vec<Display>,
        moves: Vec<(i32, i32)>,
        scrolls: Vec<(i32, i32)>,
        taps: Vec<RepeatKey>,
        releases: usize,
        display_reads: usize,
        fail_moves: bool,
        fail_cursor: bool,
        fail_displays: bool,
        fail_taps: bool,
    }

    impl FakeInput {
        fn on_screen(cursor: (f64, f64)) -> Self {
            Self {
                cursor,
                displays: vec![test_display(0, 0, 1920, 1080)],
                ..Self::default()
            }
        }
    }

    impl RepeatInput for FakeInput {
        fn cursor(&mut self) -> Result<(f64, f64), String> {
            if self.fail_cursor {
                return Err("cursor".into());
            }
            Ok(self.cursor)
        }

        fn displays(&mut self) -> Result<Vec<Display>, String> {
            self.display_reads += 1;
            if self.fail_displays {
                return Err("displays".into());
            }
            Ok(self.displays.clone())
        }

        fn move_pointer(
            &mut self,
            dx: i32,
            dy: i32,
        ) -> Result<((f64, f64), PointerFeedback), String> {
            if self.fail_moves {
                return Err("move".into());
            }
            let before = self.cursor;
            let target = (before.0 + f64::from(dx), before.1 + f64::from(dy));
            if self.displays.iter().any(|display| display.contains(target)) {
                self.cursor = target;
            } else if let Some(display) = self
                .displays
                .iter()
                .find(|display| display.contains(before))
            {
                let max_x = f64::from(display.x) + f64::from(display.width) - 1.0;
                let max_y = f64::from(display.y) + f64::from(display.height) - 1.0;
                self.cursor = (
                    target.0.clamp(f64::from(display.x), max_x),
                    target.1.clamp(f64::from(display.y), max_y),
                );
            }
            self.moves.push((dx, dy));
            Ok((before, PointerFeedback::Move))
        }

        fn move_feedback(&mut self) -> Result<PointerFeedback, String> {
            Ok(PointerFeedback::Move)
        }

        fn scroll(&mut self, dx: i32, dy: i32) -> Result<PointerFeedback, String> {
            self.scrolls.push((dx, dy));
            Ok(PointerFeedback::Scroll { dx, dy })
        }

        fn tap_key(&mut self, key: RepeatKey) -> Result<(), String> {
            if self.fail_taps {
                return Err("tap".into());
            }
            self.taps.push(key);
            Ok(())
        }

        fn release_keys(&mut self) {
            self.releases += 1;
        }
    }

    /// Runs the edge check against a fake pointer that has already moved to
    /// `after`, reporting whether the displays had to be read.
    fn progressing(
        command: RepeatCommand,
        origin: Option<(f64, f64)>,
        after: (f64, f64),
        displays: &[Display],
    ) -> (Result<bool, String>, bool) {
        let mut input = FakeInput {
            cursor: after,
            displays: displays.to_vec(),
            ..FakeInput::default()
        };
        let result = move_still_progressing(command, origin, &mut input);
        (result, input.display_reads > 0)
    }

    #[test]
    fn zero_distance_moves_never_start_but_zero_scrolls_follow_settings() {
        let settings = AppSettings::default();
        assert_eq!(
            start_plan(RepeatCommand::Move { dx: 0, dy: 0 }, &settings),
            StartPlan::Stationary
        );
        assert_eq!(
            start_plan(RepeatCommand::Move { dx: 0, dy: 1 }, &settings),
            StartPlan::Start
        );
        assert_eq!(
            start_plan(RepeatCommand::Scroll { dx: 0, dy: 0 }, &settings),
            StartPlan::Start
        );
        let disabled = AppSettings {
            mouse_repeat_enabled: false,
            key_repeat_enabled: false,
            ..AppSettings::default()
        };
        // A stationary move is ignored even when repeat is off, as before.
        assert_eq!(
            start_plan(RepeatCommand::Move { dx: 0, dy: 0 }, &disabled),
            StartPlan::Stationary
        );
        assert_eq!(
            start_plan(RepeatCommand::Move { dx: 3, dy: 0 }, &disabled),
            StartPlan::Disabled("Mouse repeat is disabled in settings.")
        );
        assert_eq!(
            start_plan(
                RepeatCommand::Key {
                    key: RepeatKey::Tab
                },
                &disabled
            ),
            StartPlan::Disabled("Key repeat is disabled in settings.")
        );
    }

    #[test]
    fn switch_forwarding_blocks_only_key_repeats() {
        let key = RepeatCommand::Key {
            key: RepeatKey::ArrowUp,
        };
        assert!(check_switch_forwarding(key, true).is_err());
        assert!(check_switch_forwarding(key, false).is_ok());
        assert!(check_switch_forwarding(RepeatCommand::Move { dx: 1, dy: 0 }, true).is_ok());
        assert!(check_switch_forwarding(RepeatCommand::Scroll { dx: 0, dy: 1 }, true).is_ok());
    }

    #[test]
    fn stopped_messages_name_the_kind_of_repeat() {
        assert_eq!(
            RepeatCommand::Move { dx: 1, dy: 0 }.stopped_message("x"),
            "Mouse repeat stopped: x"
        );
        assert_eq!(
            RepeatCommand::Key {
                key: RepeatKey::Tab
            }
            .stopped_message("x"),
            "Key repeat stopped: x"
        );
    }

    #[test]
    fn next_delay_follows_the_kind_of_repeat_and_ends_with_the_generation() {
        let settings = AppSettings {
            scroll_repeat_interval_ms: 120,
            key_repeat_initial_delay_ms: 400,
            key_repeat_interval_ms: 60,
            ..AppSettings::default()
        };
        let now = Instant::now();
        let mut controller = MouseRepeatController::default();

        let moving = controller.start("move".into(), RepeatCommand::Move { dx: 1, dy: 0 }, 0, now);
        assert_eq!(
            controller.next_delay_ms("move", moving.generation, &settings),
            Some(MOVE_TICK_INTERVAL_MS)
        );
        let scrolling = controller.start(
            "scroll".into(),
            RepeatCommand::Scroll { dx: 0, dy: 1 },
            0,
            now,
        );
        assert_eq!(
            controller.next_delay_ms("scroll", scrolling.generation, &settings),
            Some(120)
        );
        let key = controller.start(
            "key".into(),
            RepeatCommand::Key {
                key: RepeatKey::ArrowDown,
            },
            0,
            now,
        );
        // Before and after the first tap the next wait is the initial delay.
        assert_eq!(
            controller.next_delay_ms("key", key.generation, &settings),
            Some(400)
        );
        controller.initial_key("key", key.generation);
        assert_eq!(
            controller.next_delay_ms("key", key.generation, &settings),
            Some(400)
        );
        controller.advance_key("key", key.generation);
        assert_eq!(
            controller.next_delay_ms("key", key.generation, &settings),
            Some(60)
        );

        controller.stop("move");
        assert_eq!(
            controller.next_delay_ms("move", moving.generation, &settings),
            None
        );
        assert_eq!(
            controller.next_delay_ms("scroll", moving.generation, &settings),
            None
        );
    }

    #[test]
    fn move_origins_belong_to_one_generation_and_are_taken_once() {
        let now = Instant::now();
        let mut controller = MouseRepeatController::default();
        let first = controller.start(
            "device".into(),
            RepeatCommand::Move { dx: 1, dy: 0 },
            0,
            now,
        );
        assert_eq!(
            controller.take_move_origin("device", first.generation),
            None
        );
        controller.record_move_origin("device", first.generation, (10.0, 20.0));
        assert_eq!(
            controller.take_move_origin("device", first.generation),
            Some((10.0, 20.0))
        );
        assert_eq!(
            controller.take_move_origin("device", first.generation),
            None
        );

        controller.record_move_origin("device", first.generation, (10.0, 20.0));
        let second = controller.start(
            "device".into(),
            RepeatCommand::Move { dx: 0, dy: 1 },
            0,
            now,
        );
        // A replacement never inherits the old origin, and a stale generation
        // can neither record nor take one.
        assert_eq!(
            controller.take_move_origin("device", second.generation),
            None
        );
        controller.record_move_origin("device", first.generation, (1.0, 1.0));
        assert_eq!(
            controller.take_move_origin("device", second.generation),
            None
        );
        controller.record_move_origin("device", second.generation, (5.0, 5.0));
        assert_eq!(
            controller.take_move_origin("device", first.generation),
            None
        );
        controller.stop("device");
        assert_eq!(
            controller.take_move_origin("device", second.generation),
            None
        );
    }

    #[test]
    fn a_move_pinned_at_the_screen_edge_stops() {
        let displays = [test_display(0, 0, 1920, 1080)];
        let right = RepeatCommand::Move { dx: 12, dy: 0 };
        let up = RepeatCommand::Move { dx: 0, dy: -12 };
        let corner = RepeatCommand::Move { dx: 12, dy: 12 };
        assert_eq!(
            progressing(right, Some((1919.0, 540.0)), (1919.0, 540.0), &displays).0,
            Ok(false)
        );
        assert_eq!(
            progressing(up, Some((960.0, 0.0)), (960.0, 0.0), &displays).0,
            Ok(false)
        );
        assert_eq!(
            progressing(corner, Some((1919.0, 1079.0)), (1919.0, 1079.0), &displays).0,
            Ok(false)
        );
    }

    #[test]
    fn a_move_that_progressed_keeps_going_without_reading_the_displays() {
        let displays = [test_display(0, 0, 1920, 1080)];
        let (result, read_displays) = progressing(
            RepeatCommand::Move { dx: 12, dy: 0 },
            Some((100.0, 100.0)),
            (112.0, 100.0),
            &displays,
        );
        assert_eq!(result, Ok(true));
        assert!(!read_displays);
        // A diagonal pinned on one axis continues along the free one.
        assert_eq!(
            progressing(
                RepeatCommand::Move { dx: 12, dy: 12 },
                Some((1919.0, 500.0)),
                (1919.0, 512.0),
                &displays
            )
            .0,
            Ok(true)
        );
        assert_eq!(
            progressing(
                RepeatCommand::Move { dx: -12, dy: -12 },
                Some((0.0, 500.0)),
                (0.0, 488.0),
                &displays
            )
            .0,
            Ok(true)
        );
    }

    #[test]
    fn movement_against_the_requested_direction_is_not_progress() {
        assert!(move_made_progress(0, -12, (100.0, 100.0), (100.0, 88.0)));
        assert!(!move_made_progress(12, 0, (100.0, 100.0), (99.0, 100.0)));
        assert!(!move_made_progress(0, 0, (100.0, 100.0), (112.0, 112.0)));
    }

    #[test]
    fn a_stalled_move_with_space_ahead_keeps_going() {
        // The pointer did not move this tick (for example the step rounded to
        // nothing or the system was slow), but it is not at an edge.
        let displays = [test_display(0, 0, 1920, 1080)];
        let (result, read_displays) = progressing(
            RepeatCommand::Move { dx: 10, dy: 1 },
            Some((1919.0, 500.0)),
            (1919.0, 500.0),
            &displays,
        );
        assert_eq!(result, Ok(true));
        assert!(read_displays);
        assert_eq!(
            progressing(
                RepeatCommand::Move { dx: 10, dy: 1 },
                Some((1919.0, 1079.0)),
                (1919.0, 1079.0),
                &displays
            )
            .0,
            Ok(false)
        );
    }

    #[test]
    fn a_move_crosses_onto_an_adjacent_monitor_and_stops_at_the_far_edge() {
        let displays = [
            test_display(0, 0, 1920, 1080),
            test_display(1920, 0, 1280, 1024),
        ];
        let right = RepeatCommand::Move { dx: 1, dy: 0 };
        assert_eq!(
            progressing(right, Some((1919.0, 500.0)), (1919.0, 500.0), &displays).0,
            Ok(true)
        );
        assert_eq!(
            progressing(right, Some((3199.0, 500.0)), (3199.0, 500.0), &displays).0,
            Ok(false)
        );
        // Below the shorter monitor there is no desktop to move into.
        assert_eq!(
            progressing(
                RepeatCommand::Move { dx: 0, dy: 1 },
                Some((2500.0, 1023.0)),
                (2500.0, 1023.0),
                &displays
            )
            .0,
            Ok(false)
        );
    }

    #[test]
    fn the_edge_check_skips_unmoved_ticks_and_non_moves() {
        let displays = [test_display(0, 0, 1920, 1080)];
        for (command, origin) in [
            (RepeatCommand::Move { dx: 12, dy: 0 }, None),
            (
                RepeatCommand::Scroll { dx: 0, dy: 1 },
                Some((1919.0, 540.0)),
            ),
            (
                RepeatCommand::Key {
                    key: RepeatKey::Tab,
                },
                Some((1919.0, 540.0)),
            ),
        ] {
            let mut input = FakeInput {
                fail_cursor: true,
                displays: displays.to_vec(),
                ..FakeInput::default()
            };
            assert_eq!(
                move_still_progressing(command, origin, &mut input),
                Ok(true)
            );
        }
    }

    #[test]
    fn edge_check_read_failures_reach_the_caller() {
        let command = RepeatCommand::Move { dx: 12, dy: 0 };
        let mut input = FakeInput {
            fail_cursor: true,
            ..FakeInput::on_screen((0.0, 0.0))
        };
        assert_eq!(
            move_still_progressing(command, Some((0.0, 0.0)), &mut input),
            Err("cursor".to_string())
        );
        let mut input = FakeInput {
            fail_displays: true,
            ..FakeInput::on_screen((1919.0, 0.0))
        };
        assert_eq!(
            move_still_progressing(command, Some((1919.0, 0.0)), &mut input),
            Err("displays".to_string())
        );
    }

    #[test]
    fn starting_a_move_injects_its_first_pixel_and_records_where_it_began() {
        let now = Instant::now();
        let settings = AppSettings::default();
        let mut controller = MouseRepeatController::default();
        let mut input = FakeInput::on_screen((100.0, 100.0));
        let started = start_repeat(
            &mut controller,
            "device",
            RepeatCommand::Move { dx: 12, dy: 0 },
            &settings,
            now,
            &mut input,
        )
        .unwrap();

        assert_eq!(input.moves, vec![(1, 0)]);
        assert_eq!(input.cursor, (101.0, 100.0));
        assert_eq!(started.feedback, Some(PointerFeedback::Move));
        assert_eq!(started.delay_ms, Some(MOVE_TICK_INTERVAL_MS));
        assert_eq!(
            controller.take_move_origin("device", started.active.generation),
            Some((100.0, 100.0))
        );
    }

    #[test]
    fn a_repeat_start_queued_before_the_session_ended_is_refused_afterwards() {
        let sessions = crate::control_session::Generation::new();
        let settings = AppSettings::default();
        let mut controller = MouseRepeatController::default();
        let mut input = FakeInput::on_screen((100.0, 100.0));
        // The phone's frame is queued in this session...
        let queued = sessions.current();
        // ...and the session ends before the frame runs.
        sessions.advance();

        let result = sessions.start_if_current(queued, || {
            start_repeat(
                &mut controller,
                "device",
                RepeatCommand::Scroll { dx: 0, dy: 3 },
                &settings,
                Instant::now(),
                &mut input,
            )
        });

        assert_eq!(
            result.map(|_| ()),
            Err(crate::control_session::SESSION_ENDED.to_string())
        );
        assert!(!controller.has_repeat("device"));
        assert!(input.scrolls.is_empty());

        // A frame from the session that is current still starts.
        let current = sessions.current();
        assert!(sessions
            .start_if_current(current, || {
                start_repeat(
                    &mut controller,
                    "device",
                    RepeatCommand::Scroll { dx: 0, dy: 3 },
                    &settings,
                    Instant::now(),
                    &mut input,
                )
            })
            .is_ok());
        assert!(controller.has_repeat("device"));
        assert_eq!(input.scrolls, vec![(0, 3)]);
    }

    #[test]
    fn a_tick_that_moves_less_than_a_pixel_injects_and_records_nothing() {
        let now = Instant::now();
        let settings = AppSettings::default();
        let mut controller = MouseRepeatController::default();
        let mut input = FakeInput::on_screen((100.0, 100.0));
        let started = start_repeat(
            &mut controller,
            "device",
            RepeatCommand::Move { dx: 12, dy: 0 },
            &settings,
            now,
            &mut input,
        )
        .unwrap();
        let generation = started.active.generation;

        // No time has passed, so there is no distance to cover yet.
        assert_eq!(
            run_tick(
                &mut controller,
                "device",
                generation,
                &settings,
                now,
                &mut input
            ),
            TickOutcome::Continue(MOVE_TICK_INTERVAL_MS)
        );
        assert_eq!(input.moves, vec![(1, 0)]);
        assert_eq!(controller.take_move_origin("device", generation), None);
        // The pointer moved last time, so the displays were never needed.
        assert_eq!(input.display_reads, 0);
    }

    #[test]
    fn a_move_keeps_ticking_while_the_pointer_travels() {
        let now = Instant::now();
        let settings = AppSettings::default();
        let mut controller = MouseRepeatController::default();
        let mut input = FakeInput::on_screen((100.0, 100.0));
        let generation = start_repeat(
            &mut controller,
            "device",
            RepeatCommand::Move { dx: 12, dy: 0 },
            &settings,
            now,
            &mut input,
        )
        .unwrap()
        .active
        .generation;
        for tick in 1..=50 {
            assert_eq!(
                run_tick(
                    &mut controller,
                    "device",
                    generation,
                    &settings,
                    now + Duration::from_millis(tick * MOVE_TICK_INTERVAL_MS),
                    &mut input,
                ),
                TickOutcome::Continue(MOVE_TICK_INTERVAL_MS)
            );
        }
        assert!(input.cursor.0 > 101.0);
        assert_eq!(input.cursor.1, 100.0);
        assert_eq!(input.display_reads, 0);
    }

    #[test]
    fn a_move_pinned_at_the_edge_stops_and_arms_dwell() {
        let now = Instant::now();
        let settings = AppSettings::default();
        let mut controller = MouseRepeatController::default();
        let mut input = FakeInput::on_screen((1919.0, 540.0));
        let generation = start_repeat(
            &mut controller,
            "device",
            RepeatCommand::Move { dx: 12, dy: 0 },
            &settings,
            now,
            &mut input,
        )
        .unwrap()
        .active
        .generation;
        assert_eq!(input.cursor, (1919.0, 540.0));

        let outcome = run_tick(
            &mut controller,
            "device",
            generation,
            &settings,
            now + Duration::from_millis(MOVE_TICK_INTERVAL_MS),
            &mut input,
        );
        assert_eq!(outcome, TickOutcome::Stop(RepeatStop::AtEdge));
        let TickOutcome::Stop(stop) = outcome else {
            unreachable!()
        };
        assert!(stop.arms_dwell());
        assert_eq!(stop.message(), None);
        // The edge check happens before the step, so nothing more is injected.
        assert_eq!(input.moves.len(), 1);
    }

    #[test]
    fn a_failed_edge_check_or_step_stops_without_arming_dwell() {
        let now = Instant::now();
        let settings = AppSettings::default();
        let later = now + Duration::from_millis(MOVE_TICK_INTERVAL_MS);
        let mut controller = MouseRepeatController::default();
        let mut input = FakeInput::on_screen((1919.0, 540.0));
        let generation = start_repeat(
            &mut controller,
            "device",
            RepeatCommand::Move { dx: 12, dy: 0 },
            &settings,
            now,
            &mut input,
        )
        .unwrap()
        .active
        .generation;
        input.fail_displays = true;
        let outcome = run_tick(
            &mut controller,
            "device",
            generation,
            &settings,
            later,
            &mut input,
        );
        let TickOutcome::Stop(stop) = outcome else {
            panic!("expected a stop, got {outcome:?}");
        };
        assert!(!stop.arms_dwell());
        assert_eq!(stop.message(), Some("Mouse repeat stopped: displays"));

        let mut input = FakeInput::on_screen((100.0, 100.0));
        let generation = start_repeat(
            &mut controller,
            "device",
            RepeatCommand::Move { dx: 500, dy: 0 },
            &settings,
            now,
            &mut input,
        )
        .unwrap()
        .active
        .generation;
        input.fail_moves = true;
        let outcome = run_tick(
            &mut controller,
            "device",
            generation,
            &settings,
            now + Duration::from_millis(100),
            &mut input,
        );
        assert_eq!(
            outcome,
            TickOutcome::Stop(RepeatStop::Failed("Mouse repeat stopped: move".to_string()))
        );
        assert!(!RepeatStop::Failed(String::new()).arms_dwell());
    }

    #[test]
    fn turning_repeat_off_stops_it_quietly_without_arming_dwell() {
        let now = Instant::now();
        let mut controller = MouseRepeatController::default();
        let mut input = FakeInput::on_screen((100.0, 100.0));
        let generation = start_repeat(
            &mut controller,
            "device",
            RepeatCommand::Scroll { dx: 0, dy: 2 },
            &AppSettings::default(),
            now,
            &mut input,
        )
        .unwrap()
        .active
        .generation;
        let off = AppSettings {
            mouse_repeat_enabled: false,
            ..AppSettings::default()
        };
        let outcome = run_tick(&mut controller, "device", generation, &off, now, &mut input);
        assert_eq!(outcome, TickOutcome::Stop(RepeatStop::Disabled));
        assert!(!RepeatStop::Disabled.arms_dwell());
        assert_eq!(RepeatStop::Disabled.message(), None);
        assert_eq!(input.scrolls, vec![(0, 2)]);
    }

    #[test]
    fn scroll_and_key_repeats_step_on_every_tick_at_their_own_cadence() {
        let now = Instant::now();
        let settings = AppSettings {
            scroll_repeat_interval_ms: 150,
            key_repeat_initial_delay_ms: 500,
            key_repeat_interval_ms: 50,
            ..AppSettings::default()
        };
        let mut controller = MouseRepeatController::default();
        let mut input = FakeInput::on_screen((100.0, 100.0));

        let scroll = start_repeat(
            &mut controller,
            "scroll",
            RepeatCommand::Scroll { dx: 0, dy: -3 },
            &settings,
            now,
            &mut input,
        )
        .unwrap();
        assert_eq!(
            scroll.feedback,
            Some(PointerFeedback::Scroll { dx: 0, dy: -3 })
        );
        assert_eq!(scroll.delay_ms, Some(150));
        assert_eq!(
            run_tick(
                &mut controller,
                "scroll",
                scroll.active.generation,
                &settings,
                now,
                &mut input
            ),
            TickOutcome::Continue(150)
        );
        assert_eq!(input.scrolls, vec![(0, -3), (0, -3)]);

        let key = start_repeat(
            &mut controller,
            "key",
            RepeatCommand::Key {
                key: RepeatKey::Backspace,
            },
            &settings,
            now,
            &mut input,
        )
        .unwrap();
        assert_eq!(key.feedback, None);
        assert_eq!(key.delay_ms, Some(500));
        assert_eq!(
            run_tick(
                &mut controller,
                "key",
                key.active.generation,
                &settings,
                now,
                &mut input
            ),
            TickOutcome::Continue(50)
        );
        assert_eq!(input.taps, vec![RepeatKey::Backspace, RepeatKey::Backspace]);
        assert!(input.moves.is_empty());

        input.fail_taps = true;
        assert_eq!(
            run_tick(
                &mut controller,
                "key",
                key.active.generation,
                &settings,
                now,
                &mut input
            ),
            TickOutcome::Stop(RepeatStop::Failed("Key repeat stopped: tap".to_string()))
        );
    }

    #[test]
    fn a_failed_first_step_removes_the_repeat_and_releases_keys() {
        let now = Instant::now();
        let mut controller = MouseRepeatController::default();
        let mut input = FakeInput {
            fail_taps: true,
            ..FakeInput::on_screen((100.0, 100.0))
        };
        let key = RepeatCommand::Key {
            key: RepeatKey::Delete,
        };
        assert_eq!(
            start_repeat(
                &mut controller,
                "device",
                key,
                &AppSettings::default(),
                now,
                &mut input
            ),
            Err("tap".to_string())
        );
        assert_eq!(input.releases, 1);
        assert!(controller.stop_all().is_empty());

        input.fail_moves = true;
        assert!(start_repeat(
            &mut controller,
            "device",
            RepeatCommand::Move { dx: 0, dy: 5 },
            &AppSettings::default(),
            now,
            &mut input
        )
        .is_err());
        assert!(controller.stop_all().is_empty());
    }

    #[test]
    fn a_replaced_repeat_ends_its_old_ticks_without_injecting() {
        let now = Instant::now();
        let settings = AppSettings::default();
        let mut controller = MouseRepeatController::default();
        let mut input = FakeInput::on_screen((100.0, 100.0));
        let first = start_repeat(
            &mut controller,
            "device",
            RepeatCommand::Scroll { dx: 0, dy: 1 },
            &settings,
            now,
            &mut input,
        )
        .unwrap();
        start_repeat(
            &mut controller,
            "device",
            RepeatCommand::Scroll { dx: 0, dy: -1 },
            &settings,
            now,
            &mut input,
        )
        .unwrap();
        assert_eq!(
            run_tick(
                &mut controller,
                "device",
                first.active.generation,
                &settings,
                now,
                &mut input
            ),
            TickOutcome::Ended
        );
        assert_eq!(input.scrolls, vec![(0, 1), (0, -1)]);
    }

    #[test]
    fn repeat_enabled_follows_the_matching_setting() {
        let mouse_off = AppSettings {
            mouse_repeat_enabled: false,
            key_repeat_enabled: true,
            ..AppSettings::default()
        };
        assert!(!RepeatCommand::Move { dx: 1, dy: 0 }.enabled(&mouse_off));
        assert!(!RepeatCommand::Scroll { dx: 0, dy: 1 }.enabled(&mouse_off));
        assert!(RepeatCommand::Key {
            key: RepeatKey::Tab
        }
        .enabled(&mouse_off));
    }
}
