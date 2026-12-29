//! Switch-owned mouse panel. Native input stays in the scanning adapter.
use crate::{
    custom_panels::Cell,
    panel_extras::PanelExtras,
    point_scan::RadarStart,
    scan_items::{ItemScanner, Policy},
    scan_panel::{Dock, Pages, Panel, PanelKey, PanelPage, Repeat},
    scan_preferences::Resolved,
    scanning::{Action, Frame, Rect, TileRole},
};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum MousePage {
    Movement,
    Speed,
}

impl PanelPage for MousePage {
    const ORDER: &'static [Self] = &[Self::Movement, Self::Speed];

    fn name(self) -> &'static str {
        match self {
            Self::Movement => "Movement",
            Self::Speed => "Speed and more",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Key {
    Move(i8, i8),
    /// Chooses a target with a radar sweep.
    Radar,
    Click,
    RightClick,
    DoubleClick,
    Drag,
    Scroll(i8),
    Speed(i8),
    /// Flips arrows between smooth movement and jumps of a block.
    Blocks,
    Monitor(i8, i8),
    Page(MousePage),
    /// Opens Home, the one menu of app actions, leaving the panel.
    Home,
    /// Opens More clicks: middle, triple and modifier clicks at the pointer.
    MoreClicks,
    Keyboard,
    Dock,
    Position(Dock),
    Back,
    Close,
    /// A tile the user added below the keys: its row and place in the row.
    Extra(usize, usize),
    /// A tile the user added beside the keys: its column and place in it.
    Column(usize, usize),
}

/// The width of a key, before scaling.
const KEY_WIDTH: f64 = 128.0;

pub struct MousePanel {
    pub pages: Pages<MousePage>,
    pub dock: Dock,
    pub dragging: bool,
    pub speed_percent: u16,
    /// Arrows jump a block, as the Blocks tile shows.
    pub blocks: bool,
    pub error: bool,
    notice: Option<&'static str>,
    /// The key chosen last: the one a repeating move or scroll started from.
    chosen: Option<Key>,
    displays: usize,
    /// The user's tiles, shown on the Movement page: rows above its bottom
    /// row, columns down its right.
    extras: PanelExtras,
    rows: Vec<Vec<Key>>,
    radar_start: RadarStart,
    scan: ItemScanner<Key>,
}

impl MousePanel {
    pub fn set_panel_size(&mut self, size: crate::scan_preferences::PanelSize) {
        self.scan.options.panel_size = size;
    }
    pub fn set_panel_theme(&mut self, theme: crate::scan_preferences::PanelTheme) {
        self.scan.options.panel_theme = theme;
    }
    pub fn set_panel_colors(&mut self, colors: bool) {
        self.scan.options.panel_colors = colors;
    }

    pub fn new(options: Resolved, displays: usize, speed_percent: u16) -> Self {
        let radar_start = RadarStart::default();
        let pages = Pages::Showing(MousePage::Movement);
        let rows = Self::rows(pages, displays, &PanelExtras::default(), radar_start);
        let scan = ItemScanner::configured_rows(&rows, Policy::KEYBOARD, options);
        Self {
            pages,
            dock: Dock::default(),
            dragging: false,
            speed_percent,
            blocks: false,
            error: false,
            notice: None,
            chosen: None,
            displays,
            radar_start,
            extras: PanelExtras::default(),
            rows,
            scan,
        }
    }
    pub fn with_radar_start(mut self, start: RadarStart) -> Self {
        if self.radar_start != start {
            self.radar_start = start;
            self.rebuild_rows();
        }
        self
    }
    /// Adds the user's tiles around the keys.
    pub fn with_extras(mut self, extras: PanelExtras) -> Self {
        self.extras = extras;
        self.rebuild_rows();
        self
    }
    /// Replaces the user's tiles while the panel is open. The page and a
    /// pause stay; scanning starts again from its top.
    pub fn set_extras(&mut self, extras: PanelExtras) {
        self.extras = extras;
        self.rebuild_rows_keeping_pause();
    }
    /// Rebuilds the rows without losing a pause, whether the user's or an
    /// error's, and without starting a scan that was waiting for a switch.
    fn rebuild_rows_keeping_pause(&mut self) {
        let (suspended, waiting) = (self.scan.suspended, self.scan.waiting());
        self.rebuild_rows();
        self.scan.suspended = suspended;
        if waiting {
            self.scan.wait();
        }
    }
    /// The built-in keys of the Movement page, for a picture of the panel.
    pub fn fixed_picture() -> Vec<Vec<PanelKey>> {
        let panel = Self::new(Resolved::default(), 1, 100);
        panel
            .rows
            .iter()
            .map(|row| {
                panel
                    .drawn_keys(row)
                    .into_iter()
                    .map(|key| panel.tile(key))
                    .collect()
            })
            .collect()
    }
    /// A row with the current page's key, which is drawn but not scanned.
    fn drawn_keys(&self, row: &[Key]) -> Vec<Key> {
        self.pages.current().drawn_row(row, Key::Page)
    }
    /// The tile a key the user added stands for.
    pub fn cell(&self, key: Key) -> Option<&Cell> {
        match key {
            Key::Extra(row, column) => self.extras.rows.get(row)?.get(column),
            Key::Column(column, index) => self.extras.columns.get(column)?.get(index),
            _ => None,
        }
    }
    /// The width of the panel's own rows, in key widths with their gaps.
    fn keys_width() -> f64 {
        (4.0 * KEY_WIDTH + 3.0 * crate::scan_panel::KEY_GAP) / KEY_WIDTH
    }
    /// The columns drawn on the current page: only the Movement page has them.
    fn drawn_columns(&self) -> usize {
        if self.pages != Pages::Showing(MousePage::Movement) {
            0
        } else {
            self.extras.columns.len()
        }
    }
    /// A key as the panel draws it.
    fn tile(&self, key: Key) -> PanelKey {
        self.tile_repeating(key, None)
    }
    /// What a key says while it keeps acting: an arrow moves the pointer
    /// and a scroll key scrolls until a switch stops it.
    fn repeat_mark(&self, key: Key) -> Option<Repeat> {
        match key {
            Key::Move(..) => Some(Repeat::Moving),
            Key::Scroll(..) => Some(Repeat::Scrolling),
            // A tile the user added, pressing a key that repeats.
            Key::Extra(..) | Key::Column(..) => {
                Some(Repeat::for_key(self.cell(key).map(|cell| &cell.action)))
            }
            _ => None,
        }
    }
    /// A key as the panel draws it while `repeating` moves or scrolls: that
    /// key is marked active and says what it is doing.
    fn tile_repeating(&self, key: Key, repeating: Option<Key>) -> PanelKey {
        let tile = PanelKey {
            icon: self.cell(key).map(Cell::icon),
            text: self.label(key),
            weight: match key {
                Key::Extra(row, column) => {
                    self.extras
                        .row_weight(row, column, Self::keys_width(), KEY_WIDTH)
                }
                Key::Column(column, _) => self.extras.column_width(column),
                // Fit five toolbar keys into four key widths, including the extra gap.
                Key::Home | Key::Dock | Key::Page(_) | Key::Keyboard | Key::Close => {
                    let share = match key {
                        Key::Home | Key::Dock | Key::Close => 0.16,
                        Key::Page(MousePage::Speed) => 0.26,
                        _ => 0.21,
                    };
                    share * (4.0 - crate::scan_panel::KEY_GAP / KEY_WIDTH)
                }
                _ => 1.0,
            },
            role: self.role(key),
            active: match key {
                Key::Page(page) => self.pages == Pages::Showing(page),
                Key::Drag => self.dragging,
                Key::Position(dock) => dock == self.dock,
                _ => false,
            },
            blank: false,
            hidden: false,
        };
        match self.repeat_mark(key) {
            Some(mark) if repeating == Some(key) => tile.repeating(mark),
            _ => tile,
        }
    }
    fn page_row(page: MousePage, first: Key) -> Vec<Key> {
        page.row(first, Key::Page, [Key::Keyboard, Key::Close])
    }
    fn rows(
        pages: Pages<MousePage>,
        displays: usize,
        extras: &PanelExtras,
        radar_start: RadarStart,
    ) -> Vec<Vec<Key>> {
        use Key::*;
        match pages {
            Pages::Position(_) => crate::scan_panel::position_rows(Position, Back),
            Pages::Showing(MousePage::Movement) => {
                let mut rows = vec![
                    vec![Click, RightClick, DoubleClick, Drag],
                    vec![Move(-1, -1), Move(0, -1), Move(1, -1), Scroll(1)],
                    if radar_start == RadarStart::Off {
                        vec![Move(-1, 0), Move(1, 0)]
                    } else {
                        vec![Move(-1, 0), Radar, Move(1, 0)]
                    },
                    vec![Move(-1, 1), Move(0, 1), Move(1, 1), Scroll(-1)],
                ];
                rows.push(Self::page_row(MousePage::Movement, Home));
                extras.insert_rows(&mut rows, Extra);
                extras.append_columns(&mut rows, Column);
                rows
            }
            Pages::Showing(MousePage::Speed) => {
                let mut rows = vec![vec![Speed(-1), Speed(1), Blocks, MoreClicks]];
                if displays > 1 {
                    rows.push(vec![
                        Monitor(-1, 0),
                        Monitor(0, -1),
                        Monitor(0, 1),
                        Monitor(1, 0),
                    ]);
                }
                rows.push(Self::page_row(MousePage::Speed, Dock));
                rows
            }
        }
    }
    pub fn choose(&mut self, key: Key) {
        self.notice = None;
        self.chosen = Some(key);
        match key {
            Key::Page(page) => {
                self.pages = Pages::Showing(page);
                self.show_chosen_page();
            }
            Key::Dock | Key::Back => {
                self.pages.set_positioning(key == Key::Dock);
                self.show_chosen_page();
            }
            Key::Position(dock) => {
                self.dock = dock;
                self.pages.set_positioning(false);
                self.show_chosen_page();
            }
            // The panel is left behind.
            Key::Home | Key::MoreClicks | Key::Keyboard | Key::Close => self.scan.restart(),
            Key::Extra(..) | Key::Column(..)
                if self
                    .cell(key)
                    .is_some_and(|cell| crate::panel_extras::leaves(&cell.action)) =>
            {
                self.scan.restart()
            }
            // The radar returns through `repeat_stopped` or `opened`.
            Key::Radar => {}
            _ => self.scan.continue_after_selection(),
        }
    }
    /// A repeating move or scroll was stopped by a switch, or the radar moved the pointer.
    pub fn repeat_stopped(&mut self) {
        self.scan.continue_after_selection();
    }
    /// A Pause tile the user added: waits for Select.
    pub fn pause(&mut self) {
        self.scan.wait();
    }
    /// A Reverse tile the user added.
    pub fn reverse(&mut self) {
        self.scan.reverse_after_selection();
    }
    /// The page changed by a selection scans from its beginning.
    fn show_chosen_page(&mut self) {
        self.rebuild_rows();
        self.scan.open();
    }
    fn rebuild_rows(&mut self) {
        self.rows = Self::rows(self.pages, self.displays, &self.extras, self.radar_start);
        self.scan = ItemScanner::configured_rows(&self.rows, Policy::KEYBOARD, self.scan.options);
    }
    pub fn handle(&mut self, action: Action) -> Option<Key> {
        if self.scan.suspended && action == Action::Select {
            self.error = false;
        }
        self.scan.handle(action)
    }
    pub(crate) fn reset_scan_clock(&mut self) {
        self.scan.reset_clock();
    }
    pub fn remaining(&self, period: u64) -> Option<crate::scanning::ScanProgress> {
        self.scan.remaining(period, &self.rows)
    }
    pub fn advance(&mut self, ms: u64, period: u64) {
        self.scan.advance(ms, period);
    }
    /// Back on the first page, where the pointer is moved.
    pub fn show_movement(&mut self) {
        if self.pages != Pages::Showing(MousePage::Movement) {
            self.pages = Pages::Showing(MousePage::Movement);
            self.rebuild_rows();
        }
    }
    /// The panel has opened, or been returned to, by a selection.
    pub fn opened(&mut self) {
        self.notice = None;
        self.scan.open();
    }
    /// Waits for Select before scanning from the beginning.
    pub fn wait(&mut self) {
        self.scan.wait();
    }
    pub fn block_actions(&mut self, message: &'static str) {
        self.notice = Some(message);
        self.scan.continue_after_selection();
    }
    pub fn suspended(&self) -> bool {
        self.scan.suspended
    }
    pub fn failed(&mut self) {
        self.scan.restart();
        self.error = true;
        self.scan.suspended = true;
    }
    pub fn set_displays(&mut self, displays: usize) {
        if self.displays != displays {
            let monitors_changed = (self.displays > 1) != (displays > 1);
            self.displays = displays;
            if self.pages == Pages::Showing(MousePage::Speed) && monitors_changed {
                self.rebuild_rows_keeping_pause();
            }
        }
    }
    #[cfg(test)]
    pub fn rows_for_test(&self) -> &[Vec<Key>] {
        &self.rows
    }
    #[cfg(test)]
    pub fn label_for_test(&self, key: Key) -> String {
        self.label(key)
    }
    fn label(&self, key: Key) -> String {
        use Key::*;
        match key {
            Move(-1, -1) => "↖".into(),
            Move(0, -1) => "↑".into(),
            Move(1, -1) => "↗".into(),
            Move(-1, 0) => "←".into(),
            Move(1, 0) => "→".into(),
            Move(-1, 1) => "↙".into(),
            Move(0, 1) => "↓".into(),
            Move(1, 1) => "↘".into(),
            Move(..) => "Move".into(),
            Radar => "Radar".into(),
            Click => "Left click".into(),
            RightClick => "Right click".into(),
            DoubleClick => "Double click".into(),
            Drag => if self.dragging {
                "End drag"
            } else {
                "Start drag"
            }
            .into(),
            Scroll(1) => "Scroll up".into(),
            Scroll(_) => "Scroll down".into(),
            Speed(-1) => format!(
                "Slower\n{}",
                crate::pointer_speed::label(self.speed_percent)
            ),
            Speed(_) => format!(
                "Faster\n{}",
                crate::pointer_speed::label(self.speed_percent)
            ),
            Monitor(-1, 0) => "Monitor left".into(),
            Monitor(0, -1) => "Monitor up".into(),
            Monitor(0, 1) => "Monitor down".into(),
            Monitor(1, 0) => "Monitor right".into(),
            Monitor(..) => "Monitor".into(),
            Blocks => format!("Blocks\n{}", if self.blocks { "On" } else { "Off" }),
            Page(page) => page.name().into(),
            Home => "Home".into(),
            MoreClicks => "More clicks".into(),
            Keyboard => "Keyboard".into(),
            Dock => crate::scan_panel::POSITION_PAGE.into(),
            Position(dock) => crate::scan_panel::position_label(dock, self.dock),
            Back => "Back".into(),
            Close => "Close".into(),
            Extra(..) | Column(..) => self
                .cell(key)
                .map(|cell| cell.label.clone())
                .unwrap_or_default(),
        }
    }
    fn role(&self, key: Key) -> TileRole {
        match key {
            Key::Extra(..) | Key::Column(..) => self
                .cell(key)
                .map_or(TileRole::Utility, crate::panel_extras::role),
            Key::Move(..) => TileRole::Character,
            Key::Page(page) => self.pages.current().role_of(page),
            Key::Home | Key::Keyboard | Key::Dock | Key::Back | Key::Close => TileRole::Toolbar,
            _ => TileRole::Utility,
        }
    }
    /// Draws the panel. A `repeating` move or scroll hides the scan highlight
    /// and marks the key it started from. Only a failure is written out:
    /// waiting, pausing and going back show through the highlight alone.
    pub fn frame(&self, screen: Rect, units: f64, repeating: bool) -> Frame {
        let message = if self.error {
            Some("Mouse action failed · Select to resume".to_owned())
        } else {
            self.notice.map(str::to_owned)
        };
        let scanning = !repeating && !self.scan.suspended;
        let repeating = self
            .chosen
            .filter(|&key| repeating && self.repeat_mark(key).is_some());
        Panel {
            key_width: KEY_WIDTH,
            rows: self
                .rows
                .iter()
                .map(|row| self.drawn_row(row, repeating))
                .collect(),
            message,
            dock: self.dock,
            ..Panel::from_scanner(
                &self.scan,
                &self.rows,
                scanning,
                crate::panel_extras::Target::Mouse.title(),
                crate::builtin_panels::panel_color(crate::panel_actions::BuiltInPanel::Mouse),
            )
        }
        .frame(screen, units)
    }
    /// One row of keys as the panel draws it, with the columns beside it.
    fn drawn_row(&self, row: &[Key], repeating: Option<Key>) -> Vec<PanelKey> {
        let mut keys: Vec<PanelKey> = Vec::new();
        let drawn = self.drawn_keys(row);
        for &key in drawn.iter().filter(|key| !matches!(key, Key::Column(..))) {
            keys.push(self.tile_repeating(key, repeating));
            if key == Key::Move(1, 0)
                || (key == Key::Move(-1, 0) && self.radar_start == RadarStart::Off)
            {
                keys.push(PanelKey::blank());
            }
        }
        self.extras.lay_out_row(
            keys,
            Self::keys_width(),
            KEY_WIDTH,
            self.drawn_columns(),
            |column| {
                row.iter()
                    .find(|key| matches!(key, Key::Column(c, _) if *c == column))
                    .map(|&key| self.tile(key))
            },
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn new_extra_tiles_keep_an_error_pause_and_a_wait() {
        let mut panel = MousePanel::new(Resolved::default(), 1, 100);
        panel.failed();
        assert!(panel.suspended());
        let tile = |label: &str| crate::custom_panels::Cell {
            label: label.into(),
            action: crate::panel_actions::PanelAction::Back,
            span: 1,
            color: None,
            show_icon: false,
        };
        panel.set_extras(PanelExtras::rows(vec![vec![tile("Hello")]]));
        assert!(panel.suspended(), "the error pause survives the new rows");
        assert!(panel
            .rows
            .iter()
            .flatten()
            .any(|key| matches!(key, Key::Extra(0, 0))));
        // A panel waiting for a switch after a selection keeps waiting.
        let mut panel = MousePanel::new(Resolved::default(), 1, 100);
        panel.scan.wait();
        assert!(panel.scan.waiting());
        panel.set_extras(PanelExtras::default());
        assert!(panel.scan.waiting());
    }

    #[test]
    fn compact_geometry_scales_uniformly_and_keeps_direction_columns() {
        use crate::scan_preferences::PanelSize;
        for size in [PanelSize::Small, PanelSize::Medium, PanelSize::Large] {
            for units in [1.0, 1.5, 2.0] {
                for (width, height) in [(1920.0, 1080.0), (320.0, 240.0)] {
                    let screen = Rect {
                        x: -1920.0,
                        y: -100.0,
                        width,
                        height,
                    };
                    let mut mouse = MousePanel::new(
                        Resolved {
                            panel_size: size,
                            ..Default::default()
                        },
                        1,
                        100,
                    );
                    for row in 0..3 {
                        for column in 0..3 {
                            mouse.dock = Dock { row, column };
                            let frame = mouse.frame(screen, units, false);
                            let bounds = frame.tiles[0].rect;
                            let scale = (units * size.scale())
                                .min(width / 568.0)
                                .min(height / 372.0);
                            assert!((bounds.width - 568.0 * scale).abs() < 1e-8);
                            assert!((bounds.height - 372.0 * scale).abs() < 1e-8);
                            for tile in &frame.tiles {
                                assert!(
                                    tile.rect.x >= screen.x - 1e-8
                                        && tile.rect.y >= screen.y - 1e-8
                                );
                                assert!(tile.rect.x + tile.rect.width <= screen.x + width + 1e-8);
                                assert!(tile.rect.y + tile.rect.height <= screen.y + height + 1e-8);
                            }
                            // Background, four actions, four upper directions, then left, Radar, right.
                            assert_eq!(frame.tiles[5].rect.x, frame.tiles[9].rect.x);
                            assert_eq!(frame.tiles[6].rect.x, frame.tiles[10].rect.x);
                            assert_eq!(frame.tiles[7].rect.x, frame.tiles[11].rect.x);
                            assert!((frame.tiles[1].scale - scale).abs() < 1e-8);
                            mouse.error = true;
                            assert_eq!(mouse.frame(screen, units, false).tiles[0].rect, bounds);
                            mouse.error = false;
                        }
                    }
                }
            }
        }
    }

    #[test]
    fn pages_and_monitor_controls_follow_available_displays() {
        let mut panel = MousePanel::new(Resolved::default(), 1, 100);
        use Key::*;
        assert_eq!(
            panel.rows,
            [
                vec![Click, RightClick, DoubleClick, Drag],
                vec![Move(-1, -1), Move(0, -1), Move(1, -1), Scroll(1)],
                vec![Move(-1, 0), Radar, Move(1, 0)],
                vec![Move(-1, 1), Move(0, 1), Move(1, 1), Scroll(-1)],
                vec![Home, Page(MousePage::Speed), Keyboard, Close],
            ]
        );
        panel.choose(Key::Page(MousePage::Speed));
        assert!(panel.rows.iter().flatten().any(|key| *key == Key::Dock));
        assert!(!panel.rows.iter().flatten().any(|key| *key == Key::Home));
        assert_eq!(panel.rows[0], [Speed(-1), Speed(1), Blocks, MoreClicks]);
        assert!(!panel
            .rows
            .iter()
            .flatten()
            .any(|key| matches!(key, Key::Monitor(..) | Key::Scroll(..))));
        panel.set_displays(2);
        assert_eq!(panel.rows[1].len(), 4);
        panel.choose(Key::Page(MousePage::Movement));
        assert_eq!(panel.rows[0][0], Key::Click);
    }

    #[test]
    fn scanning_the_page_row_skips_the_current_page_and_restarts_at_the_top() {
        let screen = Rect {
            x: 0.0,
            y: 0.0,
            width: 1280.0,
            height: 720.0,
        };
        let mut panel = MousePanel::new(Resolved::default(), 1, 100);
        for (next, active, texts) in [
            (
                MousePage::Speed,
                "Speed and more",
                [
                    "Position",
                    "Movement",
                    "Speed and more",
                    "Keyboard",
                    "Close",
                ],
            ),
            (
                MousePage::Movement,
                "Movement",
                ["Home", "Movement", "Speed and more", "Keyboard", "Close"],
            ),
        ] {
            for _ in 1..panel.rows.len() {
                panel.handle(Action::Next);
            }
            panel.handle(Action::Select);
            // Straight from the first key to the other page.
            panel.handle(Action::Next);
            let key = panel.handle(Action::Select).expect("a page key");
            assert_eq!(key, Key::Page(next));
            panel.choose(key);
            assert_eq!(panel.scan.position(&panel.rows), (0, None));
            let frame = panel.frame(screen, 1.0, false);
            let marked: Vec<_> = frame
                .tiles
                .iter()
                .filter(|tile| tile.style.is_some_and(|style| style.active))
                .map(|tile| tile.text.as_str())
                .collect();
            assert_eq!(marked, [active]);
            assert!(!panel
                .rows
                .iter()
                .flatten()
                .any(|&key| key == Key::Page(next)));
            // Both page keys are drawn, always in the same order.
            let last: Vec<_> = frame.tiles[frame.tiles.len() - 5..]
                .iter()
                .map(|tile| tile.text.as_str())
                .collect();
            assert_eq!(last, texts);
        }
    }

    #[test]
    fn position_page_docks_the_panel_and_returns_to_the_previous_page() {
        let screen = Rect {
            x: 0.0,
            y: 0.0,
            width: 1920.0,
            height: 1080.0,
        };
        let mut panel = MousePanel::new(Resolved::default(), 1, 100);
        panel.choose(Key::Page(MousePage::Speed));
        panel.choose(Key::Dock);
        assert_eq!(panel.rows[0][0], Key::Position(Dock { column: 0, row: 0 }));
        assert_eq!(panel.rows[3], [Key::Back]);
        panel.set_displays(2);
        assert_eq!(panel.rows[3], [Key::Back], "position page ignores displays");
        let frame = panel.frame(screen, 1.0, false);
        let current = frame.tiles.iter().find(|tile| tile.text == "Bottom •");
        assert!(current.is_some_and(|tile| tile.style.unwrap().active));
        assert!(frame.label.is_none());

        panel.choose(Key::Back);
        assert!(panel.pages.current() == MousePage::Speed && panel.rows[0][0] == Key::Speed(-1));
        assert_eq!(panel.dock, Dock::default());

        panel.choose(Key::Dock);
        panel.choose(Key::Position(Dock { column: 2, row: 0 }));
        assert_eq!(panel.dock, Dock { column: 2, row: 0 });
        assert_eq!(panel.rows[0][0], Key::Speed(-1));
        let background = panel.frame(screen, 1.0, false).tiles[0].rect;
        assert_eq!(
            (background.x + background.width, background.y),
            (1920.0, 0.0)
        );
    }

    #[test]
    fn after_an_action_the_panel_continues_as_the_user_chose() {
        use crate::scan_preferences::{NextScan, StartFrom};
        let screen = Rect {
            x: 0.0,
            y: 0.0,
            width: 1920.0,
            height: 1080.0,
        };
        // The message floating beside the panel: only a failure, never while scanning.
        let message = |panel: &MousePanel| {
            panel
                .frame(screen, 1.0, false)
                .label
                .map(|label| label.text)
        };
        let mut panel = MousePanel::new(
            Resolved {
                next_scan: NextScan::Wait,
                start_from: StartFrom::Selection,
                ..Default::default()
            },
            1,
            100,
        );
        panel.handle(Action::Select);
        panel.handle(Action::Next);
        assert_eq!(panel.handle(Action::Select), Some(Key::RightClick));
        panel.choose(Key::RightClick);
        assert!(panel.suspended());
        // A wait is not written out; only the missing highlight shows it.
        assert_eq!(message(&panel), None);
        // The monitor keys appearing does not end the wait.
        panel.set_displays(2);
        panel.set_displays(1);
        assert!(panel.suspended());
        panel.advance(1000, 1000);
        assert_eq!(panel.handle(Action::Select), None);
        assert_eq!(message(&panel), None);
        assert_eq!(panel.scan.position(&panel.rows), (0, Some(1)));
        assert_eq!(panel.handle(Action::Select), Some(Key::RightClick));
        // A failure is not a choice, and starts again from the top.
        panel.choose(Key::RightClick);
        panel.failed();
        assert_eq!(
            message(&panel).as_deref(),
            Some("Mouse action failed · Select to resume")
        );
        panel.handle(Action::Select);
        assert_eq!(message(&panel), None);
        assert_eq!(panel.scan.position(&panel.rows), (0, None));
        // Changing page waits too, then scans from the page's beginning.
        for key in [Key::Page(MousePage::Speed), Key::Dock, Key::Back] {
            panel.choose(key);
            assert!(panel.suspended(), "{key:?}");
            assert_eq!(message(&panel), None);
            panel.handle(Action::Select);
            assert!(!panel.suspended(), "{key:?}");
            assert_eq!(panel.scan.position(&panel.rows), (0, None));
        }
        // Leaving the panel does not: there is nothing left to scan.
        panel.handle(Action::Next);
        panel.choose(Key::Keyboard);
        assert!(!panel.suspended());
        assert_eq!(message(&panel), None);
    }
    #[test]
    fn panel_renders_with_selected_tiles_inside_the_screen() {
        let panel = MousePanel::new(Resolved::default(), 2, 100);
        let screen = Rect {
            x: -1280.0,
            y: 0.0,
            width: 1280.0,
            height: 720.0,
        };
        let frame = panel.frame(screen, 1.0, false);
        assert!(frame.tiles.iter().any(|tile| tile.selected));
        assert!(frame
            .tiles
            .iter()
            .all(|tile| tile.rect.x >= screen.x && tile.rect.y >= screen.y));
    }

    #[test]
    fn both_mouse_pages_highlight_the_exit_row_and_return_to_it() {
        use crate::scan_preferences::{Direction, Pattern};
        let screen = Rect {
            x: 0.0,
            y: 0.0,
            width: 1280.0,
            height: 720.0,
        };
        for direction in [Direction::Forward, Direction::Reverse] {
            for more in [false, true] {
                let mut panel = MousePanel::new(
                    Resolved {
                        direction,
                        ..Default::default()
                    },
                    2,
                    100,
                );
                if more {
                    panel.choose(Key::Page(MousePage::Speed));
                }
                let row = panel.scan.position(&panel.rows).0;
                panel.handle(Action::Select);
                panel.handle(match direction {
                    Direction::Forward => Action::Back,
                    Direction::Reverse => Action::Next,
                });
                assert!(panel.scan.nav.escaping());
                let frame = panel.frame(screen, 1.0, false);
                let selected: Vec<_> = frame.tiles.iter().filter(|tile| tile.selected).collect();
                assert_eq!(
                    selected.len(),
                    panel.rows[row].len(),
                    "{direction:?} more={more}"
                );
                assert!(selected
                    .iter()
                    .all(|tile| tile.rect.y == selected[0].rect.y));
                assert!(selected
                    .iter()
                    .all(|tile| tile.style.unwrap().row_scan.is_some()));
                assert!(frame.label.is_none(), "going back is not written out");
                panel.handle(Action::Select);
                assert_eq!(panel.scan.position(&panel.rows), (row, None));
            }
        }
        let mut linear = MousePanel::new(
            Resolved {
                pattern: Pattern::Linear,
                ..Default::default()
            },
            1,
            100,
        );
        linear.handle(Action::Back);
        assert!(!linear.scan.nav.escaping());
        let frame = linear.frame(screen, 1.0, false);
        assert_eq!(frame.tiles.iter().filter(|tile| tile.selected).count(), 1);
        assert!(frame.label.is_none(), "nothing is written beside the panel");
    }

    #[test]
    fn horizontal_arrows_align_with_the_diagonals_and_stay_selectable() {
        let screen = Rect {
            x: 0.0,
            y: 0.0,
            width: 1920.0,
            height: 1080.0,
        };
        let mut panel = MousePanel::new(Resolved::default(), 1, 100);
        let tile = |frame: &Frame, text: &str| {
            frame
                .tiles
                .iter()
                .find(|tile| tile.text == text)
                .unwrap()
                .rect
        };
        let frame = panel.frame(screen, 1.0, false);
        assert_eq!(tile(&frame, "←").x, tile(&frame, "↖").x);
        assert_eq!(tile(&frame, "←").width, tile(&frame, "↖").width);
        assert_eq!(tile(&frame, "→").x, tile(&frame, "↗").x);
        assert_eq!(tile(&frame, "→").width, tile(&frame, "↗").width);
        assert_eq!(frame.tiles.len(), 1 + 2 + 20, "spacers draw no tiles");
        assert_eq!(tile(&frame, "Radar").x, tile(&frame, "↑").x);

        panel.handle(Action::Next);
        panel.handle(Action::Next);
        panel.handle(Action::Select);
        panel.handle(Action::Next);
        assert_eq!(panel.handle(Action::Select), Some(Key::Radar));
        panel.handle(Action::Next);
        let frame = panel.frame(screen, 1.0, false);
        let selected: Vec<_> = frame.tiles.iter().filter(|tile| tile.selected).collect();
        assert_eq!(selected.len(), 1);
        assert_eq!(selected[0].text, "→");
        assert_eq!(panel.handle(Action::Select), Some(Key::Move(1, 0)));
        let mut panel = panel.with_radar_start(RadarStart::Off);
        let without_radar = panel.frame(screen, 1.0, false);
        assert!(!without_radar.tiles.iter().any(|tile| tile.text == "Radar"));
        assert_eq!(tile(&without_radar, "→"), tile(&frame, "→"));
        for action in [Action::Next, Action::Next, Action::Select, Action::Next] {
            panel.handle(action);
        }
        assert_eq!(panel.handle(Action::Select), Some(Key::Move(1, 0)));
    }

    #[test]
    fn panel_is_narrower_than_keyboard_and_reports_its_state() {
        let screen = Rect {
            x: 0.0,
            y: 0.0,
            width: 1920.0,
            height: 1080.0,
        };
        let mut panel = MousePanel::new(Resolved::default(), 1, 100);
        let frame = panel.frame(screen, 1.0, false);
        let keyboard = crate::scan_keyboard::Keyboard::new(false).frame(screen, 1.0);
        assert!(frame.tiles[0].rect.width < keyboard.tiles[0].rect.width);
        assert_eq!(frame.tiles[0].rect.width, 568.0);
        assert!(
            frame.label.is_none(),
            "nothing to say while scanning normally"
        );
        let close = frame.tiles.last().unwrap();
        assert_eq!(close.text, "Close");
        assert_eq!(close.style.unwrap().role, TileRole::Toolbar);

        // The highlight alone shows what Select will choose.
        let highlighted = |panel: &MousePanel| {
            let frame = panel.frame(screen, 1.0, false);
            assert!(frame.label.is_none());
            let selected: Vec<_> = frame
                .tiles
                .into_iter()
                .filter(|tile| tile.selected)
                .map(|tile| tile.text)
                .collect();
            selected
        };
        panel.handle(Action::Select);
        assert_eq!(highlighted(&panel), ["Left click"]);

        panel.choose(Key::Page(MousePage::Speed));
        panel.handle(Action::Select);
        assert_eq!(highlighted(&panel), ["Slower\nLevel 5.0"]);

        // A repeating move highlights nothing and writes nothing; only a
        // failure floats beside the panel.
        let repeating = panel.frame(screen, 1.0, true);
        assert!(repeating.tiles.iter().all(|tile| !tile.selected));
        assert!(repeating.label.is_none());

        panel.failed();
        let failed = panel.frame(screen, 1.0, false);
        assert!(failed.tiles.iter().all(|tile| !tile.selected));
        assert_eq!(
            failed.label.map(|label| label.text).as_deref(),
            Some("Mouse action failed · Select to resume")
        );
    }
}
