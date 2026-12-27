//! Radar pointer targeting for the mouse panel. A quarter of the display, or
//! all of it, is chosen first, scanned as the panels scan their keys. A beam
//! then turns around that area's centre, and the pointer follows a marker out
//! along it to the area's edge, where it stops and waits. Pure geometry; no OS
//! input: it only says where the pointer should go.
use crate::{
    scan_items::{ItemScanner, Policy},
    scan_preferences::{Direction, Resolved},
    scan_sketch::{Shape, Sketch},
    scanning::{Action, Frame, FrameLabel, HudPresentation, Rect},
};
use std::f64::consts::TAU;

/// The beam turns as fast as a point this far out moves at the radar speed.
const SWEEP_RADIUS: f64 = 300.0;
/// Manual steps, in degrees and logical pixels.
const ANGLE_STEP: f64 = 5.0;
const DISTANCE_STEP: f64 = 20.0;
const CELL: f64 = 160.0;
/// Top left, top right, bottom left, bottom right, then the whole display.
const AREAS: usize = 5;
const WHOLE: usize = AREAS - 1;

/// The areas laid out as a panel's keys: the top quarters, the bottom
/// quarters, then the whole display on a row of its own.
static AREA_ROWS: std::sync::LazyLock<Vec<Vec<usize>>> =
    std::sync::LazyLock::new(|| vec![vec![0, 1], vec![2, 3], vec![WHOLE]]);

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Phase {
    Area,
    Angle,
    Distance,
}

/// One of the areas in scan order. Quarters split on whole units, so
/// neighbours share no pixel and together cover the display.
fn area(screen: Rect, index: usize) -> Rect {
    if index >= WHOLE {
        return screen;
    }
    let left = (screen.width / 2.0).floor();
    let top = (screen.height / 2.0).floor();
    let (x, width) = if index.is_multiple_of(2) {
        (screen.x, left)
    } else {
        (screen.x + left, screen.width - left)
    };
    let (y, height) = if index < 2 {
        (screen.y, top)
    } else {
        (screen.y + top, screen.height - top)
    };
    Rect {
        x,
        y,
        width,
        height,
    }
}

fn inset(rect: Rect, by: f64) -> Rect {
    let by = by.min(rect.width / 2.0).min(rect.height / 2.0);
    Rect {
        x: rect.x + by,
        y: rect.y + by,
        width: rect.width - by * 2.0,
        height: rect.height - by * 2.0,
    }
}

fn centre(rect: Rect) -> (f64, f64) {
    (rect.x + rect.width / 2.0, rect.y + rect.height / 2.0)
}

pub struct Radar {
    options: Resolved,
    /// Logical pixels per second, on point scanning's line speed scale.
    speed: f64,
    screen: Rect,
    units: f64,
    /// Scans the areas by the mouse panel's item scanning rules: rows, then
    /// the areas in a row, or one at a time.
    areas: ItemScanner<usize>,
    /// The chosen area. The marker stays inside it.
    area: Rect,
    origin: (f64, f64),
    starts_at_pointer: bool,
    pub phase: Phase,
    /// Radians clockwise from straight up.
    angle: f64,
    /// Display units from the origin along the beam.
    distance: f64,
    direction: f64,
    /// Automatic passes of the beam's current phase: full turns while the
    /// direction is chosen, then scan intervals the marker has waited at an
    /// end of the beam. The area scanner counts its own.
    cycles: usize,
    /// Time since the last counted pass, or since the marker last moved.
    pass_ms: u64,
    /// Where the pointer was last sent since an area was chosen.
    placed: Option<(i32, i32)>,
}

impl Radar {
    /// `speed` is the radar speed index, on the line speed scale. It starts by
    /// choosing an area of `screen`.
    pub fn new(options: Resolved, speed: usize, screen: Rect, units: f64) -> Self {
        let mut radar = Self {
            options,
            speed: [45.0, 75.0, 120.0, 180.0, 270.0][speed.min(4)],
            screen,
            units,
            areas: ItemScanner::configured_rows(&AREA_ROWS, Policy::KEYBOARD, options),
            area: screen,
            origin: centre(screen),
            starts_at_pointer: false,
            phase: Phase::Area,
            angle: 0.0,
            distance: 0.0,
            direction: 1.0,
            cycles: 0,
            pass_ms: 0,
            placed: None,
        };
        radar.choose_area();
        radar
    }
    pub fn start_at_pointer(&mut self, pointer: (f64, f64)) {
        self.starts_at_pointer = true;
        self.phase = Phase::Angle;
        self.origin = pointer;
        self.placed = Some(self.target());
    }
    /// Scans the areas again, from the first in the scan direction.
    fn choose_area(&mut self) {
        self.phase = Phase::Area;
        self.direction = self.initial_direction();
        self.areas.restart();
        self.area = self.screen;
        self.origin = centre(self.screen);
        self.angle = 0.0;
        self.distance = 0.0;
        self.restart_passes();
        // The pointer stays where it is until another area is chosen.
        self.placed = None;
    }
    /// Counts automatic passes from none again.
    fn restart_passes(&mut self) {
        self.cycles = 0;
        self.pass_ms = 0;
    }
    pub fn can_go_back(&self) -> bool {
        self.phase != Phase::Area || !self.areas.nav.path().is_empty()
    }
    pub fn back(&mut self) -> bool {
        if self.starts_at_pointer || !self.can_go_back() {
            return false;
        }
        self.choose_area();
        true
    }
    fn initial_direction(&self) -> f64 {
        if self.options.direction == Direction::Forward {
            1.0
        } else {
            -1.0
        }
    }
    fn unit(&self) -> (f64, f64) {
        (self.angle.sin(), -self.angle.cos())
    }
    /// How far the beam reaches before leaving the chosen area.
    pub fn reach(&self) -> f64 {
        let (dx, dy) = self.unit();
        let (x, y) = self.origin;
        let right = self.area.x + self.area.width - 1.0;
        let bottom = self.area.y + self.area.height - 1.0;
        let along = |position: f64, delta: f64, low: f64, high: f64| {
            if delta > 1e-9 {
                (high - position) / delta
            } else if delta < -1e-9 {
                (low - position) / delta
            } else {
                f64::INFINITY
            }
        };
        along(x, dx, self.area.x, right)
            .min(along(y, dy, self.area.y, bottom))
            .max(0.0)
    }
    fn at(&self, distance: f64) -> (f64, f64) {
        let (dx, dy) = self.unit();
        (self.origin.0 + dx * distance, self.origin.1 + dy * distance)
    }
    pub fn target(&self) -> (i32, i32) {
        let (x, y) = self.at(self.distance);
        let a = self.area;
        (
            x.round().min(a.x + a.width - 1.0).max(a.x) as i32,
            y.round().min(a.y + a.height - 1.0).max(a.y) as i32,
        )
    }
    /// Where the pointer should go, only when it was not sent there already:
    /// the chosen area's centre while the beam turns, then the marker.
    /// Nothing while an area is being chosen.
    pub fn follow(&mut self) -> Option<(i32, i32)> {
        if self.phase == Phase::Area {
            return None;
        }
        let target = self.target();
        (self.placed != Some(target)).then(|| {
            self.placed = Some(target);
            target
        })
    }
    pub fn exhausted(&self) -> bool {
        if self.phase == Phase::Area {
            // The area scanner stops itself at the pass limit.
            self.areas.suspended
        } else {
            self.options.exhausted(self.cycles)
        }
    }
    /// The highlighted area, or the highlighted row of areas, while one is
    /// being chosen.
    fn highlight(&self) -> Rect {
        let (row, columns) = self.areas.highlight(&AREA_ROWS);
        let row = &AREA_ROWS[row.min(AREA_ROWS.len() - 1)];
        let columns = columns.unwrap_or(0..row.len());
        row[columns]
            .iter()
            .map(|&index| area(self.screen, index))
            .reduce(Rect::union)
            .unwrap_or(self.screen)
    }
    /// Select chooses the area, then fixes the angle, then returns the chosen point.
    pub fn handle(&mut self, action: Action) -> Option<(i32, i32)> {
        if self.phase == Phase::Area {
            if let Some(index) = self.areas.handle(action) {
                self.area = area(self.screen, index);
                self.origin = centre(self.area);
                self.angle = 0.0;
                self.distance = 0.0;
                self.phase = Phase::Angle;
                self.restart_passes();
                self.direction = self.initial_direction();
            }
            return None;
        }
        match action {
            Action::Select => {
                self.restart_passes();
                self.direction = self.initial_direction();
                match self.phase {
                    Phase::Area => {}
                    Phase::Angle => {
                        self.phase = Phase::Distance;
                        self.distance = if self.direction > 0.0 {
                            0.0
                        } else {
                            self.reach()
                        };
                    }
                    Phase::Distance => return Some(self.target()),
                }
            }
            Action::Next | Action::Back => {
                self.direction = if action == Action::Next { 1.0 } else { -1.0 };
                match self.phase {
                    Phase::Area => {}
                    Phase::Angle => {
                        self.turn(self.direction * ANGLE_STEP.to_radians());
                    }
                    Phase::Distance => {
                        self.extend(self.direction * DISTANCE_STEP * self.units);
                        // A step is the user's own, so a marker waiting at
                        // an end, or stepped to one, waits afresh.
                        self.restart_passes();
                    }
                }
            }
            Action::Reverse => self.direction = -self.direction,
            _ => {}
        }
        None
    }
    pub fn area_remaining(&self) -> Option<crate::scanning::ScanProgress> {
        if self.phase != Phase::Area {
            return None;
        }
        self.areas.remaining(self.options.interval_ms, &AREA_ROWS)
    }

    /// Moves automatically. Only this counts towards the pass limit: a full
    /// turn of the beam, or a scan interval the marker waits at an end of it.
    /// A pass lasts at least one scan interval.
    pub fn advance(&mut self, ms: u64) {
        self.pass_ms = self.pass_ms.saturating_add(ms);
        let seconds = ms as f64 / 1000.0;
        let passed = match self.phase {
            Phase::Area => {
                // The highlight moves as the panel's keys do, with the same
                // extra time on the first item and inside a row.
                self.pass_ms = 0;
                self.areas.advance(ms, self.options.interval_ms);
                return;
            }
            Phase::Angle => self.turn(self.direction * self.speed / SWEEP_RADIUS * seconds),
            Phase::Distance => {
                let amount = (self.speed * self.units * seconds).max(1.0);
                let moved = self.extend(self.direction * amount);
                if moved {
                    // The wait at an end is timed from when the marker stops,
                    // and starts afresh each time it has moved again.
                    self.restart_passes();
                }
                !moved
            }
        };
        if passed && self.pass_ms >= self.options.interval_ms {
            self.cycles += 1;
            self.pass_ms = 0;
        }
    }
    /// Turns the beam and reports whether it passed straight up. Leaving
    /// straight up backwards at the start is not a pass.
    fn turn(&mut self, delta: f64) -> bool {
        let next = self.angle + delta;
        let wrapped = next >= TAU || (next < 0.0 && self.angle > 0.0);
        self.angle = next.rem_euclid(TAU);
        wrapped
    }
    /// Moves the marker, no further than either end of the beam, and reports
    /// whether it moved. It never jumps from one end to the other, so the
    /// edge of the area can be chosen and the pointer is easy to follow.
    fn extend(&mut self, delta: f64) -> bool {
        let next = (self.distance + delta).min(self.reach()).max(0.0);
        let moved = next != self.distance;
        self.distance = next;
        moved
    }
    /// The dashed sides of `rect`, showing how far the marker can go.
    fn sides(rect: Rect) -> [Shape; 4] {
        let (l, t) = (rect.x, rect.y);
        let (r, b) = (rect.x + rect.width, rect.y + rect.height);
        [
            ((l, t), (r, t)),
            ((r, t), (r, b)),
            ((r, b), (l, b)),
            ((l, b), (l, t)),
        ]
        .map(|(from, to)| Shape::Divider { from, to })
    }
    /// Dashed lines split the display into quarters, and the highlighted
    /// area or row is filled and outlined with rounded corners.
    fn area_shapes(&self, width: f64, fills: &mut Vec<Rect>) -> Vec<Shape> {
        let s = self.screen;
        let quarter = area(s, 0);
        let (x, y) = (s.x + quarter.width, s.y + quarter.height);
        let highlighted = inset(self.highlight(), width * 1.5);
        fills.push(highlighted);
        vec![
            Shape::Divider {
                from: (x, s.y),
                to: (x, s.y + s.height),
            },
            Shape::Divider {
                from: (s.x, y),
                to: (s.x + s.width, y),
            },
            Shape::Outline {
                rect: highlighted,
                radius: width * 2.0,
            },
        ]
    }
    /// A solid line from a ring at the centre. While the direction is chosen
    /// it reaches the edge of the area and ends in a dot. While the distance
    /// is chosen it stops at the pointer, which is its tip, and the rest of
    /// the way is dotted.
    fn beam(&self, width: f64) -> Sketch {
        let mut shapes = Vec::new();
        let reach = self.reach();
        let end = self.at(reach);
        if self.phase == Phase::Angle {
            shapes.push(Shape::Line {
                from: self.origin,
                to: end,
            });
            shapes.push(Shape::Dot {
                centre: end,
                radius: width * 1.25,
            });
        } else {
            let tip = self.at(self.distance);
            // The dots are counted from the centre, so they stay still as
            // the tip passes over them instead of crawling along with it.
            let spacing = crate::scan_sketch::dot_spacing(width);
            let first = (self.distance / spacing).ceil() * spacing;
            if reach - first > 0.5 {
                shapes.push(Shape::Dotted {
                    from: self.at(first),
                    to: end,
                });
            }
            if self.distance > 0.5 {
                shapes.push(Shape::Line {
                    from: self.origin,
                    to: tip,
                });
            }
        }
        let radius = width * 2.25;
        shapes.push(Shape::Ring {
            centre: self.origin,
            radius,
        });
        let margin = radius + width + 2.0;
        let extent = |start: f64, finish: f64, low: f64, size: f64| {
            let first = (start.min(finish) - margin).floor().max(low);
            let last = (start.max(finish) + margin).ceil().min(low + size);
            (first, last - first)
        };
        let (left, horizontal) = extent(self.origin.0, end.0, self.screen.x, self.screen.width);
        let (top, vertical) = extent(self.origin.1, end.1, self.screen.y, self.screen.height);
        self.sketch(
            shapes,
            width,
            Rect {
                x: left,
                y: top,
                width: horizontal,
                height: vertical,
            },
        )
    }
    fn sketch(&self, shapes: Vec<Shape>, width: f64, bounds: Rect) -> Sketch {
        Sketch {
            shapes,
            color: [255; 3],
            width,
            bounds,
            cell: CELL * self.units,
        }
    }
    pub fn frame(&self) -> Frame {
        let t = 2.0 * self.units * self.options.thickness.scale();
        let width = t * 3.0;
        let mut fills = vec![];
        let shapes = match self.phase {
            Phase::Area => Some(self.area_shapes(width, &mut fills)),
            _ if self.area != self.screen => Some(Self::sides(self.area).to_vec()),
            _ => None,
        };
        let mut frame = Frame {
            fills,
            sketch: shapes.map(|shapes| self.sketch(shapes, width, self.screen)),
            foreground: (self.phase != Phase::Area).then(|| self.beam(width)),
            ..Frame::default()
        };
        let width = (480.0 * self.units).min(self.screen.width);
        frame.label = Some(FrameLabel {
            text: match self.phase {
                Phase::Area => "Radar · Select an area",
                Phase::Angle => "Radar · Select a direction",
                Phase::Distance => "Radar · Select a distance",
            }
            .into(),
            rect: Rect {
                x: self.screen.x + (self.screen.width - width) / 2.0,
                y: self.screen.y + 20.0 * self.units,
                width,
                height: (64.0 * self.units).min(self.screen.height),
            },
            scale: self.units,
            hud: Some(HudPresentation {
                screen: self.screen,
                scale: self.units,
            }),
        });
        frame
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const SCREEN: Rect = Rect {
        x: -1000.0,
        y: 100.0,
        width: 1000.0,
        height: 800.0,
    };
    /// Odd sizes left of and above the main display, at 150%.
    const SCALED: Rect = Rect {
        x: -2561.0,
        y: -1441.0,
        width: 2561.0,
        height: 1441.0,
    };

    fn radar() -> Radar {
        Radar::new(Resolved::default(), 2, SCREEN, 1.0)
    }

    /// Steps to area `index` and selects it, a row then an area in it.
    fn pick(r: &mut Radar, index: usize) {
        let (row, column) = if index == WHOLE {
            (2, None)
        } else {
            (index / 2, Some(index % 2))
        };
        for _ in 0..row {
            r.handle(Action::Next);
        }
        assert_eq!(r.handle(Action::Select), None);
        if let Some(column) = column {
            assert_eq!(r.phase, Phase::Area, "a row is entered first");
            for _ in 0..column {
                r.handle(Action::Next);
            }
            assert_eq!(r.handle(Action::Select), None);
        }
    }

    /// A radar sweeping from the centre of area `index`.
    fn chosen(screen: Rect, units: f64, index: usize) -> Radar {
        let mut r = Radar::new(Resolved::default(), 2, screen, units);
        pick(&mut r, index);
        assert_eq!(r.phase, Phase::Angle);
        r
    }

    fn top() -> Rect {
        Rect::union(area(SCREEN, 0), area(SCREEN, 1))
    }

    fn bottom() -> Rect {
        Rect::union(area(SCREEN, 2), area(SCREEN, 3))
    }

    fn inside(rect: Rect, (x, y): (i32, i32)) -> bool {
        let (x, y) = (f64::from(x), f64::from(y));
        x >= rect.x
            && x <= rect.x + rect.width - 1.0
            && y >= rect.y
            && y <= rect.y + rect.height - 1.0
    }

    #[test]
    fn areas_are_the_four_quarters_then_the_whole_display() {
        let quarter = |x, y| Rect {
            x,
            y,
            width: 500.0,
            height: 400.0,
        };
        assert_eq!(area(SCREEN, 0), quarter(-1000.0, 100.0));
        assert_eq!(area(SCREEN, 1), quarter(-500.0, 100.0));
        assert_eq!(area(SCREEN, 2), quarter(-1000.0, 500.0));
        assert_eq!(area(SCREEN, 3), quarter(-500.0, 500.0));
        assert_eq!(area(SCREEN, 4), SCREEN);

        // Odd sizes split on whole units, leaving no gap and no overlap.
        let [top_left, top_right, bottom_left, bottom_right] =
            [0, 1, 2, 3].map(|i| area(SCALED, i));
        assert_eq!(
            top_left,
            Rect {
                x: -2561.0,
                y: -1441.0,
                width: 1280.0,
                height: 720.0
            }
        );
        assert_eq!(top_right.x, top_left.x + top_left.width);
        assert_eq!(top_right.x + top_right.width, 0.0);
        assert_eq!(bottom_left.y, top_left.y + top_left.height);
        assert_eq!(bottom_left.y + bottom_left.height, 0.0);
        assert_eq!(
            (bottom_right.x, bottom_right.y),
            (top_right.x, bottom_left.y)
        );
        assert_eq!(area(SCALED, 4), SCALED);
    }

    /// The highlights in turn, one each `ms`.
    fn order(r: &mut Radar, ms: u64, steps: usize) -> Vec<Rect> {
        let mut order = vec![r.highlight()];
        for _ in 0..steps {
            r.advance(ms - 1);
            assert_eq!(r.highlight(), *order.last().unwrap(), "one move per step");
            r.advance(1);
            order.push(r.highlight());
        }
        order
    }

    #[test]
    fn rows_of_areas_are_scanned_then_the_areas_in_a_row() {
        let a = |index| area(SCREEN, index);
        let mut r = radar();
        assert_eq!(r.phase, Phase::Area);
        assert_eq!(order(&mut r, 1000, 3), [top(), bottom(), SCREEN, top()]);

        // A row's areas, then the slot that leaves the row, which wraps.
        r.handle(Action::Select);
        assert_eq!(r.phase, Phase::Area);
        assert_eq!(order(&mut r, 1000, 3), [a(0), a(1), top(), a(0)]);
        r.advance(1000);
        r.advance(1000);
        assert_eq!(r.handle(Action::Select), None, "leaves the row");
        assert_eq!(r.highlight(), top());
        r.handle(Action::Next);
        assert_eq!(r.handle(Action::Select), None);
        r.handle(Action::Next);
        assert_eq!(r.handle(Action::Select), None);
        assert_eq!(r.phase, Phase::Angle);
        assert_eq!(r.area, a(3));

        // The whole display is chosen from the rows.
        assert_eq!(chosen(SCREEN, 1.0, WHOLE).area, SCREEN);

        // Unattended passes stop at the pass limit, inside a row too.
        let mut r = radar();
        for _ in 0..8 {
            r.advance(1000);
        }
        assert!(!r.exhausted());
        r.advance(1000);
        assert!(r.exhausted(), "three passes over the rows");
        let mut r = radar();
        r.handle(Action::Select);
        for _ in 0..9 {
            r.advance(1000);
        }
        assert!(r.exhausted(), "three passes over a row's areas");

        // Stepping wraps both ways and is not counted.
        let mut r = radar();
        r.handle(Action::Back);
        assert_eq!(r.highlight(), SCREEN);
        r.handle(Action::Next);
        assert_eq!(r.highlight(), top());
        for _ in 0..30 {
            r.handle(Action::Next);
        }
        assert!(!r.exhausted());

        // Reverse direction starts at the whole display and goes backwards,
        // and a row is entered at its end.
        let mut r = Radar::new(
            Resolved {
                direction: Direction::Reverse,
                ..Default::default()
            },
            2,
            SCREEN,
            1.0,
        );
        assert_eq!(order(&mut r, 1000, 1), [SCREEN, bottom()]);
        r.handle(Action::Select);
        assert_eq!(order(&mut r, 1000, 1), [a(3), a(2)]);
    }

    #[test]
    fn one_area_at_a_time_keeps_the_old_order() {
        let mut r = Radar::new(
            Resolved {
                pattern: crate::scan_preferences::Pattern::Linear,
                ..Default::default()
            },
            2,
            SCREEN,
            1.0,
        );
        let areas: Vec<Rect> = (0..AREAS).chain([0]).map(|i| area(SCREEN, i)).collect();
        assert_eq!(order(&mut r, 1000, 5), areas);
        r.handle(Action::Next);
        r.handle(Action::Select);
        assert_eq!(r.phase, Phase::Angle);
        assert_eq!(r.area, area(SCREEN, 1));
    }

    #[test]
    fn area_timing_follows_the_first_item_and_inside_a_row_settings() {
        let mut r = Radar::new(
            Resolved {
                first_item_ms: 500,
                group_rate_percent: 200,
                ..Default::default()
            },
            2,
            SCREEN,
            1.0,
        );
        assert_eq!(order(&mut r, 1500, 1), [top(), bottom()]);
        assert_eq!(order(&mut r, 1000, 1), [bottom(), SCREEN], "no extra time");
        r.advance(1000);
        r.handle(Action::Select);
        let a = |index| area(SCREEN, index);
        assert_eq!(order(&mut r, 2500, 1), [a(0), a(1)], "first item in a row");
        assert_eq!(order(&mut r, 2000, 1), [a(1), top()], "twice the rate");

        // Back to choosing an area starts again with the extra time.
        let mut r = Radar::new(
            Resolved {
                first_item_ms: 500,
                ..Default::default()
            },
            2,
            SCREEN,
            1.0,
        );
        pick(&mut r, 0);
        assert!(r.back());
        assert_eq!(order(&mut r, 1500, 1), [top(), bottom()]);
    }

    #[test]
    fn the_beam_turns_around_the_centre_of_the_chosen_area() {
        for (screen, units) in [(SCREEN, 1.0), (SCALED, 1.5)] {
            for index in 0..AREAS {
                let r = chosen(screen, units, index);
                let a = area(screen, index);
                assert_eq!(r.area, a);
                assert_eq!(r.origin, (a.x + a.width / 2.0, a.y + a.height / 2.0));
                assert_eq!(
                    r.target(),
                    (r.origin.0.round() as i32, r.origin.1.round() as i32)
                );
            }
        }
        assert_eq!(chosen(SCREEN, 1.0, 0).origin, (-750.0, 300.0));
        assert_eq!(chosen(SCREEN, 1.0, 4).origin, (-500.0, 500.0));
    }

    #[test]
    fn the_marker_never_leaves_the_chosen_area() {
        for (screen, units) in [(SCREEN, 1.0), (SCALED, 1.5)] {
            for index in 0..AREAS {
                let mut r = chosen(screen, units, index);
                for degree in 0..360 {
                    r.angle = f64::from(degree).to_radians();
                    r.distance = r.reach();
                    assert!(r.reach() > 0.0);
                    assert!(inside(r.area, r.target()), "{index} at {degree}°");
                    let (x, y) = r.at(r.reach());
                    assert!(x >= r.area.x - 1e-6 && x <= r.area.x + r.area.width - 1.0 + 1e-6);
                    assert!(y >= r.area.y - 1e-6 && y <= r.area.y + r.area.height - 1.0 + 1e-6);
                }
                // Stepping and sweeping out stop at the edge instead of crossing it.
                r.angle = TAU / 8.0;
                r.handle(Action::Select);
                for _ in 0..200 {
                    r.handle(Action::Next);
                    assert!(inside(r.area, r.target()));
                    r.advance(100);
                    assert!(inside(r.area, r.target()));
                }
                assert_eq!(r.distance, r.reach(), "{index} ends at the edge");
            }
        }
    }

    #[test]
    fn back_returns_to_choosing_an_area_then_ends() {
        let mut r = chosen(SCREEN, 1.0, 3);
        r.handle(Action::Next);
        assert!(r.back());
        assert_eq!(r.phase, Phase::Area);
        assert_eq!(
            r.highlight(),
            top(),
            "areas are scanned from the start again"
        );
        assert_eq!(r.area, SCREEN);
        assert_eq!(r.angle, 0.0);

        let mut r = chosen(SCREEN, 1.0, 1);
        r.handle(Action::Select);
        assert_eq!(r.phase, Phase::Distance);
        r.handle(Action::Next);
        for _ in 0..30 {
            r.advance(1000);
        }
        assert!(r.exhausted());
        assert!(r.back());
        assert_eq!(r.phase, Phase::Area);
        assert!(!r.exhausted(), "passes start again");
        assert!(!r.back(), "back from choosing an area ends the radar");

        // Back from inside a row goes to the rows, from the start.
        let mut r = radar();
        r.handle(Action::Next);
        r.handle(Action::Select);
        r.handle(Action::Next);
        assert!(r.can_go_back());
        assert!(r.back());
        assert_eq!(r.phase, Phase::Area);
        assert_eq!(r.highlight(), top());
        assert!(!r.can_go_back());
        assert!(!r.back());
    }

    #[test]
    fn beam_reaches_the_display_edge_in_each_direction() {
        let mut r = chosen(SCREEN, 1.0, 4);
        assert!((r.reach() - 400.0).abs() < 1e-9, "up");
        r.angle = TAU / 4.0;
        assert!((r.reach() - 499.0).abs() < 1e-9, "right");
        r.angle = TAU / 2.0;
        assert!((r.reach() - 399.0).abs() < 1e-9, "down");
        r.angle = TAU * 3.0 / 4.0;
        assert!((r.reach() - 500.0).abs() < 1e-9, "left");
        r.angle = TAU / 8.0;
        let (x, y) = r.at(r.reach());
        assert!((y - 100.0).abs() < 1e-6 && x > -500.0 && x < -1.0);
    }

    #[test]
    fn a_quarter_beam_reaches_the_quarter_edge() {
        // The top left quarter is -1000..-501 by 100..499, around (-750, 300).
        let mut r = chosen(SCREEN, 1.0, 0);
        assert!((r.reach() - 200.0).abs() < 1e-9, "up");
        r.angle = TAU / 4.0;
        assert!((r.reach() - 249.0).abs() < 1e-9, "right");
        r.angle = TAU / 2.0;
        assert!((r.reach() - 199.0).abs() < 1e-9, "down");
        r.angle = TAU * 3.0 / 4.0;
        assert!((r.reach() - 250.0).abs() < 1e-9, "left");
    }

    #[test]
    fn select_fixes_the_angle_then_returns_the_marker_in_the_area() {
        let mut r = chosen(SCREEN, 1.0, 4);
        r.handle(Action::Next);
        r.handle(Action::Next);
        assert!((r.angle - 10f64.to_radians()).abs() < 1e-9);
        assert_eq!(r.handle(Action::Select), None);
        assert_eq!(r.phase, Phase::Distance);
        assert_eq!(r.target(), (-500, 500));
        for _ in 0..10 {
            r.handle(Action::Next);
        }
        let (x, y) = r.target();
        let expected = (
            -500.0 + 200.0 * 10f64.to_radians().sin(),
            500.0 - 200.0 * 10f64.to_radians().cos(),
        );
        assert_eq!(
            (x, y),
            (expected.0.round() as i32, expected.1.round() as i32)
        );
        assert_eq!(r.handle(Action::Select), Some((x, y)));
    }

    #[test]
    fn automatic_passes_count_towards_the_limit_but_manual_steps_do_not() {
        let mut r = chosen(SCREEN, 1.0, 4);
        for _ in 0..200 {
            r.handle(Action::Back);
        }
        assert!(!r.exhausted());
        // Speed 120 at a 300 pixel radius takes about 15.7 s per turn.
        for _ in 0..50 {
            r.advance(1000);
        }
        assert_eq!(r.cycles, 3);
        assert!(r.exhausted());

        r.handle(Action::Select);
        assert_eq!(r.cycles, 0, "Select starts a fresh count");
        assert!(!r.exhausted());
    }

    /// A marker going straight up from the centre of the whole display: 400
    /// pixels at 120 a second.
    fn marker() -> Radar {
        let mut r = chosen(SCREEN, 1.0, 4);
        r.handle(Action::Select);
        assert_eq!(r.phase, Phase::Distance);
        r
    }

    #[test]
    fn the_marker_stops_at_the_edge_and_waits_for_select() {
        let mut r = marker();
        for _ in 0..3 {
            r.advance(1000);
            assert!(r.follow().is_some(), "the pointer travels with it");
        }
        assert_eq!(r.distance, 360.0);
        r.advance(1000);
        assert_eq!(r.distance, 400.0, "no further than the edge");
        assert_eq!(r.follow(), Some((-500, 100)));
        assert_eq!(r.cycles, 0, "travelling there is not a pass");

        // It stays there, and the pointer is not sent again.
        for waited in 1..=2 {
            r.advance(1000);
            assert_eq!(r.target(), (-500, 100), "no jump back to the centre");
            assert_eq!(r.follow(), None);
            assert_eq!(r.cycles, waited, "one pass each interval waited");
        }
        r.advance(999);
        assert!(!r.exhausted());
        r.advance(1);
        assert!(r.exhausted(), "three intervals after it stopped");
        assert_eq!(r.handle(Action::Select), Some((-500, 100)));
    }

    #[test]
    fn the_wait_at_the_edge_is_three_intervals_each_rounded_up_to_the_tick() {
        for tick in [1, 7, 16, 100, 250] {
            let mut r = marker();
            let mut waited = 0;
            let mut ticks = 0;
            while !r.exhausted() {
                let before = r.distance;
                r.advance(tick);
                if r.distance == before {
                    waited += tick;
                }
                assert!(inside(r.area, r.target()));
                ticks += 1;
                assert!(ticks < 100_000, "the wait ends");
            }
            assert_eq!(r.distance, r.reach());
            assert_eq!(waited, 3 * 1000u64.div_ceil(tick) * tick, "{tick} ms");
        }
    }

    #[test]
    fn the_marker_waits_for_ever_with_no_pass_limit() {
        let mut r = Radar::new(
            Resolved {
                pass_limit: 0,
                ..Default::default()
            },
            2,
            SCREEN,
            1.0,
        );
        pick(&mut r, WHOLE);
        r.handle(Action::Select);
        for _ in 0..1000 {
            r.advance(1000);
        }
        assert_eq!(r.target(), (-500, 100));
        assert!(!r.exhausted());
    }

    #[test]
    fn manual_steps_stop_at_both_ends_of_the_beam() {
        let mut r = marker();
        r.handle(Action::Back);
        assert_eq!(r.distance, 0.0, "nothing behind the centre");
        for _ in 0..19 {
            r.handle(Action::Next);
        }
        assert_eq!(r.distance, 380.0);
        for _ in 0..5 {
            r.handle(Action::Next);
            assert_eq!(r.distance, 400.0, "no further than the edge");
        }
        r.handle(Action::Back);
        assert_eq!(r.distance, 380.0, "back from the edge a step at a time");
        assert_eq!(r.cycles, 0);
        assert!(!r.exhausted());
    }

    #[test]
    fn a_manual_step_starts_the_wait_afresh() {
        // A step that cannot move the marker, at the edge.
        let mut r = marker();
        for _ in 0..4 {
            r.advance(1000);
        }
        r.advance(1000);
        r.advance(1000);
        r.advance(900);
        assert_eq!((r.distance, r.cycles, r.pass_ms), (400.0, 2, 900));
        r.handle(Action::Next);
        assert_eq!((r.distance, r.cycles, r.pass_ms), (400.0, 0, 0));
        for _ in 0..29 {
            r.advance(100);
            assert!(!r.exhausted(), "a full wait after the step");
        }
        r.advance(100);
        assert!(r.exhausted());

        // A step that takes the marker to the other end of a short beam:
        // straight up from a pointer 15 pixels below the top edge.
        let mut r = radar();
        r.start_at_pointer((-500.0, 115.0));
        r.handle(Action::Select);
        assert_eq!(r.reach(), 15.0);
        r.advance(1000);
        assert_eq!(r.distance, 15.0);
        for _ in 0..29 {
            r.advance(100);
        }
        assert_eq!((r.cycles, r.pass_ms), (2, 900));
        r.handle(Action::Back);
        assert_eq!(r.distance, 0.0, "one step reaches the centre");
        // Back also turns the marker round, so it stays at the centre.
        for _ in 0..29 {
            r.advance(100);
            assert!(!r.exhausted(), "a full wait at the centre");
        }
        r.advance(100);
        assert!(r.exhausted());
        assert_eq!(r.handle(Action::Select), Some((-500, 115)));
    }

    #[test]
    fn reverse_turns_the_marker_round_and_it_waits_at_the_centre() {
        let mut r = marker();
        for _ in 0..6 {
            r.advance(1000);
        }
        assert_eq!((r.distance, r.cycles), (400.0, 2));
        r.handle(Action::Reverse);
        r.advance(1000);
        assert_eq!(r.distance, 280.0);
        assert_eq!(r.cycles, 0, "a fresh count once it moves again");
        for _ in 0..3 {
            r.advance(1000);
        }
        assert_eq!(r.distance, 0.0, "no further than the centre");
        for _ in 0..2 {
            r.advance(1000);
            assert_eq!(r.distance, 0.0, "no jump out to the edge");
        }
        assert!(!r.exhausted());
        r.advance(1000);
        assert!(r.exhausted());
        assert_eq!(r.handle(Action::Select), Some((-500, 500)));
    }

    #[test]
    fn a_beam_with_no_room_still_gives_each_pass_a_full_interval() {
        let mut r = chosen(SCREEN, 1.0, 4);
        // On the top edge, straight up reaches nowhere.
        r.origin = (-500.0, 100.0);
        r.handle(Action::Select);
        assert_eq!(r.reach(), 0.0);
        for _ in 0..29 {
            r.advance(100);
        }
        assert_eq!(r.cycles, 2, "one pass per 1000 ms interval");
        assert!(!r.exhausted());
        r.advance(100);
        assert!(r.exhausted());
        assert_eq!(r.handle(Action::Select), Some((-500, 100)));
    }

    #[test]
    fn reverse_direction_turns_anticlockwise_and_starts_at_the_edge() {
        let mut r = Radar::new(
            Resolved {
                direction: Direction::Reverse,
                ..Default::default()
            },
            4,
            SCREEN,
            1.0,
        );
        // Reverse highlights the whole display first.
        r.handle(Action::Select);
        assert_eq!(r.area, SCREEN);
        r.advance(100);
        assert!(r.angle > TAU * 0.9);
        assert_eq!(r.cycles, 0, "leaving straight up is not a pass");
        r.handle(Action::Select);
        assert!((r.distance - r.reach()).abs() < 1e-9);
        r.advance(100);
        assert!(r.distance < r.reach());

        // It shrinks to the centre and waits there for the pass limit.
        // At most 640 pixels at 270 a second.
        for _ in 0..30 {
            r.advance(100);
            if r.distance == 0.0 {
                break;
            }
        }
        assert_eq!(r.distance, 0.0, "the marker reaches the centre");
        assert_eq!(r.target(), (-500, 500));
        for _ in 0..30 {
            assert!(!r.exhausted());
            r.advance(100);
            assert_eq!(r.distance, 0.0, "no jump out to the edge");
        }
        assert!(r.exhausted(), "three intervals after it stopped");
    }

    fn shapes(frame: &Frame) -> &[Shape] {
        &frame
            .foreground
            .as_ref()
            .or(frame.sketch.as_ref())
            .expect("radar draws a sketch")
            .shapes
    }

    #[test]
    fn choosing_an_area_draws_the_quarters_and_highlights_one() {
        let mut r = Radar::new(Resolved::default(), 2, SCALED, 1.5);
        let frame = r.frame();
        assert_eq!(frame.label.as_ref().unwrap().text, "Radar · Select an area");
        assert!(frame.strips.is_empty() && frame.grid.is_empty());
        let sketch = frame.sketch.as_ref().unwrap();
        assert_eq!(sketch.bounds, SCALED);
        let dividers = |frame: &Frame| {
            shapes(frame)
                .iter()
                .filter(|s| matches!(s, Shape::Divider { .. }))
                .count()
        };
        assert_eq!(dividers(&frame), 2, "the cross between quarters");
        // The top row is highlighted first, across both its quarters.
        let [row] = frame.fills[..] else {
            panic!("one highlighted row")
        };
        let top = Rect::union(area(SCALED, 0), area(SCALED, 1));
        assert!(row.x > top.x && row.y > top.y);
        assert!(row.width > top.width * 0.95 && row.y + row.height < top.y + top.height);
        // In the row, the highlight is filled and outlined just inside its quarter.
        r.handle(Action::Select);
        let frame = r.frame();
        let quarter = area(SCALED, 0);
        let [fill] = frame.fills[..] else {
            panic!("one highlighted area")
        };
        assert!(fill.x > quarter.x && fill.y > quarter.y);
        assert!(fill.x + fill.width < quarter.x + quarter.width);
        assert!(fill.y + fill.height < quarter.y + quarter.height);
        assert!(shapes(&frame)
            .iter()
            .any(|s| matches!(s, Shape::Outline { rect, .. } if *rect == fill)));
        let mut r = Radar::new(Resolved::default(), 2, SCALED, 1.5);
        for _ in 0..2 {
            r.handle(Action::Next);
        }
        let whole = r.frame().fills[0];
        assert!(whole.width > SCALED.width * 0.95 && whole.height > SCALED.height * 0.95);
    }

    #[test]
    fn frame_draws_a_bounded_beam_inside_the_display_and_labels_the_phase() {
        let mut r = chosen(SCREEN, 1.0, 4);
        r.angle = TAU / 8.0;
        let frame = r.frame();
        assert!(frame.fills.is_empty() && frame.grid.is_empty() && frame.strips.is_empty());
        assert_eq!(
            frame.label.as_ref().unwrap().text,
            "Radar · Select a direction"
        );
        let end = r.at(r.reach());
        // A line from the centre to the edge, a dot at the end and a ring
        // around the centre.
        assert_eq!(
            shapes(&frame),
            [
                Shape::Line {
                    from: r.origin,
                    to: end
                },
                Shape::Dot {
                    centre: end,
                    radius: 7.5
                },
                Shape::Ring {
                    centre: r.origin,
                    radius: 13.5
                },
            ]
        );
        r.handle(Action::Select);
        let frame = r.frame();
        assert_eq!(
            frame.label.as_ref().unwrap().text,
            "Radar · Select a distance"
        );
        assert_eq!(
            shapes(&frame),
            [
                Shape::Dotted {
                    from: r.origin,
                    to: end
                },
                Shape::Ring {
                    centre: r.origin,
                    radius: 13.5
                },
            ],
            "the beam starts at the centre, under the pointer, with the way ahead dotted"
        );

        // It grows to the pointer, which is its tip. The way ahead starts
        // at the next dot counted from the centre.
        let spacing = crate::scan_sketch::dot_spacing(r.frame().foreground.unwrap().width);
        r.distance = spacing * 10.5;
        let tip = r.at(r.distance);
        assert_eq!(
            shapes(&r.frame())[..2],
            [
                Shape::Dotted {
                    from: r.at(spacing * 11.0),
                    to: end
                },
                Shape::Line {
                    from: r.origin,
                    to: tip
                },
            ]
        );
        // Moving the tip by less than a dot leaves the dots where they are.
        let dots = shapes(&r.frame())[0];
        r.distance = spacing * 10.9;
        assert_eq!(shapes(&r.frame())[0], dots, "the dots do not crawl");
        r.distance = r.reach();
        assert!(
            !shapes(&r.frame())
                .iter()
                .any(|s| matches!(s, Shape::Dotted { .. })),
            "nothing is left to go"
        );
        let cell = r.frame().foreground.unwrap().bounds;
        assert!(cell.x >= SCREEN.x && cell.y >= SCREEN.y);
        assert!(cell.x + cell.width <= SCREEN.x + SCREEN.width + 1e-9);
        assert!(cell.y + cell.height <= SCREEN.y + SCREEN.height + 1e-9);
    }

    #[test]
    fn a_pointer_start_beam_reaches_the_far_edge_on_a_retina_display() {
        let screen = Rect {
            width: 3000.0,
            ..SCREEN
        };
        let mut radar = Radar::new(Resolved::default(), 2, screen, 1.0);
        assert!(radar.frame().foreground.is_none());
        radar.start_at_pointer((screen.x, screen.y + 100.0));
        radar.angle = TAU / 4.0;
        for phase in [Phase::Angle, Phase::Distance] {
            let frame = radar.frame();
            assert!(frame.sketch.is_none());
            let beam = frame.foreground.unwrap();
            assert_eq!(beam.bounds.width, screen.width);
            assert!(beam.bounds.height < 100.0);
            let bitmap = beam.draw(beam.bounds, 2.0).unwrap();
            assert_eq!(bitmap.width(), 6000);
            assert!(bitmap
                .pixels()
                .as_chunks::<6000>()
                .0
                .iter()
                .any(|row| row[5998].alpha() > 0));
            assert_eq!(radar.phase, phase);
            radar.handle(Action::Select);
            radar.distance = radar.reach();
        }
    }

    #[test]
    fn only_the_beam_changes_as_it_turns_across_a_quarter() {
        let mut radar = chosen(SCALED, 1.5, 2);
        let initial = radar.frame();
        for _ in 0..72 {
            radar.handle(Action::Next);
            let frame = radar.frame();
            assert_eq!(frame.sketch, initial.sketch);
            let bounds = frame.foreground.unwrap().bounds;
            assert!(inside(bounds, radar.target()));
            let (left, top) = radar.at(radar.reach());
            assert!(inside(bounds, (left.round() as i32, top.round() as i32)));
            assert!(bounds.width * bounds.height < SCALED.width * SCALED.height / 8.0);
        }
        assert!(radar.back());
        assert!(radar.frame().foreground.is_none());
    }

    #[test]
    fn the_beam_follows_the_thickness_setting() {
        let thick = Resolved {
            thickness: crate::scan_preferences::Thickness::Thick,
            ..Resolved::default()
        };
        let mut r = Radar::new(thick, 2, SCALED, 1.5);
        pick(&mut r, 0);
        assert_eq!(r.phase, Phase::Angle);
        assert_eq!(r.frame().foreground.unwrap().width, 2.0 * 1.5 * 2.0 * 3.0);
    }

    #[test]
    fn the_pointer_follows_the_centre_then_the_marker_only_when_it_moves() {
        let mut r = radar();
        assert_eq!(r.follow(), None, "the pointer stays while choosing an area");
        r.advance(1000);
        assert_eq!(r.follow(), None);

        // The top right quarter, around (-250, 300).
        r.handle(Action::Back);
        r.handle(Action::Select);
        assert_eq!(
            r.follow(),
            None,
            "the pointer stays while choosing in a row"
        );
        r.handle(Action::Next);
        r.handle(Action::Select);
        assert_eq!(r.follow(), Some((-250, 300)), "to the chosen centre");
        assert_eq!(r.follow(), None, "only once");
        // The beam turning leaves the pointer at the centre.
        for _ in 0..20 {
            r.advance(100);
            r.handle(Action::Next);
            assert_eq!(r.follow(), None);
        }
        r.angle = TAU / 4.0;
        r.handle(Action::Select);
        assert_eq!(r.follow(), None, "the marker starts at the centre");
        r.handle(Action::Next);
        assert_eq!(r.follow(), Some((-230, 300)));
        assert_eq!(r.follow(), None);
        // Less than a unit along moves nothing.
        r.distance += 0.2;
        assert_eq!(r.follow(), None);
        r.advance(100);
        assert_eq!(r.follow(), Some((-218, 300)));
        assert_eq!(r.handle(Action::Select), Some((-218, 300)));

        // Choosing an area again sends the pointer to its centre again,
        // having left it where it was meanwhile.
        let mut r = chosen(SCREEN, 1.0, 1);
        assert_eq!(r.follow(), Some((-250, 300)));
        r.handle(Action::Select);
        r.handle(Action::Back);
        assert_eq!(r.follow(), None, "nothing behind the centre");
        r.handle(Action::Next);
        assert!(r.follow().is_some());
        assert!(r.back());
        assert_eq!(r.follow(), None);
        pick(&mut r, 1);
        assert_eq!(r.follow(), Some((-250, 300)));
    }

    #[test]
    fn a_chosen_quarter_stays_outlined_around_the_beam() {
        let r = chosen(SCREEN, 1.0, 3);
        let frame = r.frame();
        assert_eq!(frame.sketch.unwrap().shapes, Radar::sides(area(SCREEN, 3)));
        assert!(frame.foreground.is_some());
        let whole = chosen(SCREEN, 1.0, 4);
        assert!(!shapes(&whole.frame())
            .iter()
            .any(|s| matches!(s, Shape::Divider { .. })));
    }
}
